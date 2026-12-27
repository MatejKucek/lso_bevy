//! Draws fire, smoke and dust as soft pictures that face the camera, all of them with one draw call.

use super::fires::{Fires, LAMPS};
use super::units::Eye;
use super::upload::Uploads;
use super::veil::Veil;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::math::{Vec3Swizzles, vec2, vec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bytemuck::{Pod, Zeroable};

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct PuffMaterial {
    #[storage(0, read_only)]
    puffs: Handle<ShaderBuffer>,
    #[storage(1, read_only)]
    lamps: Handle<ShaderBuffer>,
    #[storage(120, read_only)]
    air: Handle<ShaderBuffer>,
}

const SHADER: &str = "shaders/puff.wesl";

impl Material for PuffMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    /// After the water, which is transparent, too.
    fn depth_bias(&self) -> f32 {
        1e6
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// One of them in this frame; the layout is that of `puff.wesl`.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Puff {
    pub at: Vec3,
    pub size: f32,
    color: u32,
    light: f32,
    turn: f32,
    /// Slope of the ground for marks; for others how worn they are, whether they burn or boil, and how they are
    /// stretched.
    lean: u32,
}

/// A fire that shines on others; the layout is that of `puff.wesl`.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Lamp {
    pub at: Vec3,
    /// How far its light can be seen; without one the lamp is off.
    pub range: f32,
    /// Brightness as the camera is exposed, times the square of its radius.
    pub light: Vec3,
    /// Radius of the fire itself.
    size: f32,
}

impl Lamp {
    pub fn new(at: Vec3, range: f32, light: Vec3, size: f32) -> Self {
        Self {
            at,
            range,
            light,
            size,
        }
    }
}

fn pack(color: Vec3, cover: f32) -> u32 {
    let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    part(color.x.sqrt())
        | part(color.y.sqrt()) << 8
        | part(color.z.sqrt()) << 16
        | part(cover) << 24
}

impl Puff {
    /// `cover` says how much of what is behind it can no longer be seen, `light` how bright it is by itself.
    pub fn new(at: Vec3, size: f32, color: Vec3, cover: f32, light: f32, turn: f32) -> Self {
        Self {
            at,
            size,
            color: pack(color, cover),
            light: light.max(0.0),
            turn,
            lean: 0,
        }
    }

    /// From `tail` to `head`, where it is thickest; `half` is half its width there.
    pub fn streak(tail: Vec3, head: Vec3, half: f32, color: Vec3, cover: f32, light: f32) -> Self {
        let way = head - tail;
        let ratio = (way.length() * 0.5 / half).clamp(1.0, 1000.0);
        // Never zero, which means that it is round.
        let long = (ratio.log2() * 25.5) as u32 + 1;
        let way = way.normalize_or(Vec3::Y);
        // Direction as a place on an unfolded octahedron.
        let flat = way.xz() / way.abs().element_sum();
        let flat = if way.y < 0.0 {
            (1.0 - flat.yx().abs()) * vec2(1f32.copysign(flat.x), 1f32.copysign(flat.y))
        } else {
            flat
        };
        let part = |v: f32| ((v * 0.5 + 0.5) * 255.0 + 0.5) as u32;
        Self {
            lean: long.min(255) << 8 | part(flat.x) << 16 | part(flat.y) << 24,
            ..Self::new((tail + head) * 0.5, half, color, cover, light, 0.0)
        }
    }

    /// Holes and rags grow in it; at 1 little is left.
    pub fn worn(mut self, part: f32) -> Self {
        self.lean |= (part.clamp(0.0, 1.0) * 127.0) as u32;
        self
    }

    /// Where the fire goes out there is soot, whatever colour the fire had.
    pub fn burning(mut self) -> Self {
        self.lean |= 128;
        self
    }

    /// A part of a large ball of fire: soot with glowing cracks in it. Its light then says how hot it is, about 1
    /// when it is orange. Each one needs a `pattern` of its own that stays the same.
    pub fn boiling(mut self, pattern: usize) -> Self {
        self.lean = (pattern as u32 & 255) << 16 | 255 << 24;
        self
    }

    /// White water that lies on the sea.
    pub fn foam(at: Vec3, size: f32, cover: f32, turn: f32) -> Self {
        Self {
            light: -2.0,
            ..Self::mark(at, Vec3::Y, size, Vec3::ONE * 0.62, cover, turn)
        }
    }

    /// A burnt mark on ground with this normal.
    pub fn mark(at: Vec3, normal: Vec3, size: f32, color: Vec3, cover: f32, turn: f32) -> Self {
        let part = |v: f32| ((v.clamp(-1.0, 1.0) * 32767.0) as i16 as u16) as u32;
        Self {
            at,
            size,
            color: pack(color, cover),
            light: -1.0,
            turn,
            lean: part(normal.x) | part(normal.z) << 16,
        }
    }

    /// Light of a fire on a surface with this normal, or in the air if that points at the camera. It covers nothing.
    pub fn glow(at: Vec3, normal: Vec3, size: f32, color: Vec3, strength: f32) -> Self {
        Self {
            light: -3.0,
            ..Self::mark(at, normal, size, color, strength, 0.0)
        }
    }

    fn is_mark(&self) -> bool {
        self.light < 0.0
    }

    /// How bright it is by itself, in each colour. Streaks are too thin to light anything.
    pub fn shine(&self) -> Vec3 {
        let long = self.lean >> 8 & 255 != 0;
        if self.light <= 0.0 || long {
            return Vec3::ZERO;
        }
        if self.lean >> 24 != 0 {
            // It boils, and `light` is how hot it is: dark red, orange, yellow (`blaze` in the shader). Only the cracks
            // are hot.
            let hot = self.light.min(1.45).powi(2);
            return vec3(7.0, 0.75 + 2.1 * hot, 0.3 * hot.powi(3)) * hot * 0.3;
        }
        let part = |shift: u32| ((self.color >> shift & 255) as f32 / 255.0).powi(2);
        vec3(part(0), part(8), part(16)) * self.light * (self.color >> 24) as f32 / 255.0
    }
}

/// Puffs of the three meshes; the smallest that is large enough is shown.
const SIZES: [usize; 3] = [512, 4096, 24_576];

#[derive(Resource)]
pub struct Puffs {
    buffer: Handle<ShaderBuffer>,
    lamps: Handle<ShaderBuffer>,
    /// What burns among them.
    pub fires: Fires,
    meshes: [Entity; 3],
    /// For each one how near it is, and below that its number in the list.
    order: Vec<u64>,
    sorted: Vec<Puff>,
}

fn quads(count: usize) -> Mesh {
    const CORNERS: [[f32; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
    let positions: Vec<[f32; 3]> = (0..count)
        .flat_map(|n| CORNERS.map(|[x, y]| [x, y, n as f32]))
        .collect();
    let indices: Vec<u32> = (0..count as u32)
        .flat_map(|n| [0, 1, 2, 0, 2, 3].map(|i| i + n * 4))
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_indices(Indices::U32(indices))
}

pub fn setup(
    mut commands: Commands,
    veil: Res<Veil>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut materials: ResMut<Assets<PuffMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let bytes = (SIZES[2] * size_of::<Puff>()) as u64;
    let buffer = buffers.add(ShaderBuffer::with_size(
        bytes,
        RenderAssetUsages::RENDER_WORLD,
    ));
    let lamps = buffers.add(ShaderBuffer::new(
        vec![Lamp::zeroed(); LAMPS],
        RenderAssetUsages::RENDER_WORLD,
    ));
    let material = materials.add(PuffMaterial {
        puffs: buffer.clone(),
        lamps: lamps.clone(),
        air: veil.buffer.clone(),
    });
    let meshes = SIZES.map(|count| {
        let parts = (
            Mesh3d(meshes.add(quads(count))),
            MeshMaterial3d(material.clone()),
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
            Visibility::Hidden,
        );
        commands.spawn(parts).id()
    });
    commands.insert_resource(Puffs {
        buffer,
        lamps,
        fires: default(),
        meshes,
        order: Vec::new(),
        sorted: Vec::new(),
    });
}

impl Puffs {
    /// Shows exactly these in the next picture, the farthest first.
    pub fn show(
        &mut self,
        list: &[Puff],
        eye: &Eye,
        uploads: &mut Uploads,
        visibility: &mut Query<&mut Visibility>,
    ) {
        self.fires.find(list, eye);
        let mut lamps = [Lamp::zeroed(); LAMPS];
        lamps[..self.fires.lamps.len()].copy_from_slice(&self.fires.lamps);
        uploads.write(&self.lamps, [&lamps[..]]);
        let eye = eye.place();
        self.order.clear();
        self.order.extend(list.iter().zip(0..).map(|(p, i)| {
            // Marks lie below everything.
            let far = if p.is_mark() { 1e12 } else { 0.0 };
            let far = far + p.at.distance_squared(eye);
            // The bits of positive numbers are in the same order as the numbers, and whole ones are sorted faster.
            u64::from(!far.to_bits()) << 32 | i
        }));
        self.order.sort_unstable();
        // If there are too many the farthest are left out.
        let extra = self.order.len().saturating_sub(SIZES[2]);
        self.sorted.clear();
        let order = self.order[extra..].iter();
        self.sorted.extend(order.map(|o| list[*o as u32 as usize]));
        let size = SIZES.iter().position(|s| *s >= self.sorted.len());
        let size = size.filter(|_| !self.sorted.is_empty());
        for (i, id) in self.meshes.iter().enumerate() {
            if let Ok(mut now) = visibility.get_mut(*id) {
                now.set_if_neq(if size == Some(i) {
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                });
            }
        }
        if let Some(size) = size {
            self.sorted.resize(SIZES[size], Puff::zeroed());
            uploads.write(&self.buffer, [&self.sorted[..]]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shader gets back direction and length of a streak, and what is round is not taken for one.
    #[test]
    fn streaks_are_packed() {
        for way in [
            Vec3::X,
            Vec3::NEG_Y,
            Vec3::new(-3.0, -1.0, 2.0),
            Vec3::new(1.0, 5.0, -2.0),
        ] {
            let puff = Puff::streak(Vec3::ZERO, way, 0.05, Vec3::ONE, 1.0, 1.0);
            let part = |shift: u32| (puff.lean >> shift & 255) as f32 / 255.0 * 2.0 - 1.0;
            let (x, z) = (part(16), part(24));
            let mut back = Vec3::new(x, 1.0 - x.abs() - z.abs(), z);
            if back.y < 0.0 {
                back.x = (1.0 - z.abs()) * 1f32.copysign(x);
                back.z = (1.0 - x.abs()) * 1f32.copysign(z);
            }
            assert!(back.normalize().dot(way.normalize()) > 0.999);
            let long = (((puff.lean >> 8 & 255) - 1) as f32 / 25.5).exp2() * 0.05 * 2.0;
            assert!((long / way.length() - 1.0).abs() < 0.04);
        }
        let round = Puff::new(Vec3::ZERO, 1.0, Vec3::ONE, 1.0, 1.0, 0.0)
            .worn(1.0)
            .burning();
        assert_eq!(round.lean, 255);
        let boiling = Puff::new(Vec3::ZERO, 1.0, Vec3::ONE, 1.0, 1.0, 0.0).boiling(300);
        assert_eq!(boiling.lean >> 8 & 255, 0);
        assert_eq!(boiling.lean >> 16 & 255, 300 - 256);
        assert_eq!(boiling.lean >> 24, 255);
    }
}
