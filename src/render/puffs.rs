//! Draws fire, smoke and dust as soft pictures that face the camera, all of them with one draw call.

use super::upload::Uploads;
use super::veil::Veil;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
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
    lean: u32,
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

    fn is_mark(&self) -> bool {
        self.light < 0.0
    }
}

/// Puffs of the three meshes; the smallest that is large enough is shown.
const SIZES: [usize; 3] = [512, 4096, 24_576];

#[derive(Resource)]
pub struct Puffs {
    buffer: Handle<ShaderBuffer>,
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
    let material = materials.add(PuffMaterial {
        puffs: buffer.clone(),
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
        eye: Vec3,
        uploads: &mut Uploads,
        visibility: &mut Query<&mut Visibility>,
    ) {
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
