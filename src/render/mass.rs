//! Draws very many copies of a few models. One entity holds a mesh of, say, 200 copies of a tank and a tag that
//! says which copies of the frame it shows. So 100 000 units are some hundred entities, and light, shadows and
//! fog are Bevy's own.

use super::models::Model;
use super::upload::Uploads;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bytemuck::{Pod, Zeroable};

pub type MassMaterial = ExtendedMaterial<StandardMaterial, MassExtension>;

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct MassExtension {
    #[storage(100, read_only)]
    points: Handle<ShaderBuffer>,
    #[storage(101, read_only)]
    paint: Handle<ShaderBuffer>,
    #[storage(102, read_only)]
    copies: Handle<ShaderBuffer>,
    #[storage(103, read_only)]
    batches: Handle<ShaderBuffer>,
    #[storage(120, read_only)]
    air: Handle<ShaderBuffer>,
}

const SHADER: &str = "shaders/mass.wesl";

impl MaterialExtension for MassExtension {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
}

/// One copy of a model in this frame; the layout is that of `mass.wesl`.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Copy {
    pub at: Vec3,
    pub yaw: f32,
    up: u32,
    tint: u32,
    frames: u32,
    mix_and_size: u32,
}

impl Copy {
    pub fn new(at: Vec3, yaw: f32, size: f32, tint: Tint) -> Self {
        Self {
            at,
            yaw,
            up: 0,
            tint: tint.0,
            frames: 0,
            mix_and_size: ((size * 256.0).clamp(1.0, 65535.0) as u32) << 16,
        }
    }

    /// Stands on ground with this normal.
    pub fn leaning(mut self, normal: Vec3) -> Self {
        let part = |v: f32| ((v.clamp(-1.0, 1.0) * 32767.0) as i16 as u16) as u32;
        self.up = part(normal.x) | part(normal.z) << 16;
        self
    }

    /// Shows the animation between two frames.
    pub fn posed(mut self, a: u32, b: u32, share: f32) -> Self {
        self.frames = a | b << 16;
        self.mix_and_size |= (share.clamp(0.0, 1.0) * 65535.0) as u32;
        self
    }

    /// For streaks: this long and with this rise per metre.
    pub fn stretched(mut self, length: f32, rise: f32) -> Self {
        self.up = u32::from(half(length)) | u32::from(half(rise)) << 16;
        self
    }
}

/// 16 bit float of a number that is not extreme.
fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    let exponent = (bits >> 23 & 0xff) as i32 - 112;
    if exponent <= 0 {
        return sign;
    }
    if exponent >= 31 {
        return sign | 0x7bff;
    }
    sign | (exponent as u16) << 10 | (bits >> 13 & 0x3ff) as u16
}

/// Colour of the owner's parts, and how much the whole thing glows.
#[derive(Clone, Copy)]
pub struct Tint(u32);

impl Tint {
    pub fn new(color: Vec3, glow: f32) -> Self {
        let part = |v: f32| (v.clamp(0.0, 1.0).sqrt() * 255.0 + 0.5) as u32;
        Self(
            part(color.x)
                | part(color.y) << 8
                | part(color.z) << 16
                | ((glow.clamp(0.0, 1.0) * 255.0) as u32) << 24,
        )
    }
}

#[derive(Clone, Copy, Pod, Zeroable, Default)]
#[repr(C)]
struct Batch {
    first: u32,
    count: u32,
    points: u32,
    paint: u32,
    vertices: u32,
    kind: u32,
    unused: [u32; 2],
}

struct Kind {
    points: u32,
    paint: u32,
    vertices: u32,
    streak: bool,
    shadow: bool,
    indices: Vec<u32>,
    /// The mesh with many copies and the one with few, for the rest. Made when they are first needed: all of them
    /// together would take a gigabyte.
    meshes: [(Option<Handle<Mesh>>, u32); 2],
    /// Batches of either mesh.
    pool: [Vec<u32>; 2],
}

/// Vertices in the two meshes of a model.
const SIZES: [usize; 2] = [90_000, 9_000];
/// Copies in one frame, of all models together.
const MOST_COPIES: usize = 400_000;
const MOST_BATCHES: usize = 4096;

#[derive(Default)]
pub struct Builder {
    points: Vec<UVec4>,
    paint: Vec<u32>,
    kinds: Vec<Kind>,
}

impl Builder {
    /// Adds a model and returns its number.
    pub fn add(&mut self, model: &Model, shadow: bool, streak: bool) -> usize {
        let vertices = model.paint.len();
        let kind = Kind {
            points: self.points.len() as u32,
            paint: self.paint.len() as u32,
            vertices: vertices as u32,
            streak,
            shadow,
            indices: model.indices.clone(),
            meshes: SIZES.map(|s| (None, (s / vertices).max(1) as u32)),
            pool: default(),
        };
        for (p, n) in model.frames.iter().flatten() {
            let part = |v: f32| u32::from((v.clamp(-1.0, 1.0) * 127.0) as i8 as u8);
            let normal = part(n.x) | part(n.y) << 8 | part(n.z) << 16;
            self.points.push(UVec4::new(
                p.x.to_bits(),
                p.y.to_bits(),
                p.z.to_bits(),
                normal,
            ));
        }
        self.paint.extend(model.paint.iter().map(|p| {
            let part = |v: f32| (v.clamp(0.0, 1.0).sqrt() * 255.0 + 0.5) as u32;
            let c = p.color;
            part(c.x) | part(c.y) << 8 | part(c.z) << 16 | (u32::from(p.team) * 255) << 24
        }));
        self.kinds.push(kind);
        self.kinds.len() - 1
    }

    pub fn finish(
        self,
        buffers: &mut Assets<ShaderBuffer>,
        materials: &mut Assets<MassMaterial>,
        air: Handle<ShaderBuffer>,
    ) -> Mass {
        let room =
            |bytes: usize| ShaderBuffer::with_size(bytes as u64, RenderAssetUsages::RENDER_WORLD);
        let copies = buffers.add(room(MOST_COPIES * size_of::<Copy>()));
        let batches = buffers.add(room(MOST_BATCHES * size_of::<Batch>()));
        let material = materials.add(MassMaterial {
            base: StandardMaterial {
                perceptual_roughness: 0.75,
                reflectance: 0.3,
                double_sided: true,
                cull_mode: None,
                ..default()
            },
            extension: MassExtension {
                points: buffers.add(ShaderBuffer::from(self.points)),
                paint: buffers.add(ShaderBuffer::from(self.paint)),
                copies: copies.clone(),
                batches: batches.clone(),
                air,
            },
        });
        Mass {
            kinds: self.kinds,
            material,
            copies,
            batches,
            table: Vec::new(),
            entities: Vec::new(),
            shown: Vec::new(),
            drawn: 0,
            took: 0.0,
        }
    }
}

/// Mesh of `copies` times the same triangles. A corner's position is the number of its vertex and its copy.
fn many(indices: &[u32], vertices: u32, copies: u32) -> Mesh {
    let positions: Vec<[f32; 3]> = (0..copies)
        .flat_map(|c| (0..vertices).map(move |v| [v as f32, c as f32, 0.0]))
        .collect();
    let indices: Vec<u32> = (0..copies)
        .flat_map(|c| indices.iter().map(move |i| i + c * vertices))
        .collect();
    let colors = vec![[1.0f32; 4]; positions.len()];
    let normals = vec![[0.0f32, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

#[derive(Resource)]
pub struct Mass {
    kinds: Vec<Kind>,
    material: Handle<MassMaterial>,
    copies: Handle<ShaderBuffer>,
    batches: Handle<ShaderBuffer>,
    table: Vec<Batch>,
    entities: Vec<Entity>,
    shown: Vec<bool>,
    pub drawn: usize,
    /// Milliseconds it took to find out what to draw.
    pub took: f32,
}

/// Copies to draw, by model.
pub type Lists = Vec<Vec<Copy>>;

impl Mass {
    pub fn lists(&self) -> Lists {
        vec![Vec::new(); self.kinds.len()]
    }

    /// Shows exactly these copies in the next picture. The lists of several threads simply add up.
    pub fn show(
        &mut self,
        parts: &[Lists],
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        uploads: &mut Uploads,
        visibility: &mut Query<&mut Visibility>,
    ) {
        for batch in &mut self.table {
            batch.count = 0;
        }
        let mut order: Vec<&[Copy]> = Vec::new();
        let mut first = 0u32;
        for k in 0..self.kinds.len() {
            let start = first;
            for part in parts {
                let room = MOST_COPIES - first as usize;
                let list = &part[k][..part[k].len().min(room)];
                if !list.is_empty() {
                    order.push(list);
                    first += list.len() as u32;
                }
            }
            let mut left = first - start;
            let mut used = [0usize; 2];
            while left > 0 {
                let big = self.kinds[k].meshes[0].1;
                let size = usize::from(left * 2 < big);
                let Some(batch) = self.batch(k, size, used[size], commands, meshes) else {
                    break;
                };
                used[size] += 1;
                let kind = &self.kinds[k];
                let count = left.min(kind.meshes[size].1);
                self.table[batch as usize] = Batch {
                    first: first - left,
                    count,
                    points: kind.points,
                    paint: kind.paint,
                    vertices: kind.vertices,
                    kind: u32::from(kind.streak),
                    unused: [0; 2],
                };
                left -= count;
            }
        }
        self.drawn = first as usize;
        for (i, batch) in self.table.iter().enumerate() {
            let show = batch.count > 0;
            if self.shown[i] != show
                && let Ok(mut visibility) = visibility.get_mut(self.entities[i])
            {
                *visibility = if show {
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                };
                self.shown[i] = show;
            }
        }
        uploads.write(&self.copies, order);
        uploads.write(&self.batches, [&self.table[..]]);
    }

    /// The `n`th batch of a model with its big or small mesh.
    fn batch(
        &mut self,
        k: usize,
        size: usize,
        n: usize,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
    ) -> Option<u32> {
        if let Some(batch) = self.kinds[k].pool[size].get(n) {
            return Some(*batch);
        }
        let number = self.table.len();
        if number == MOST_BATCHES {
            return None;
        }
        let kind = &mut self.kinds[k];
        kind.pool[size].push(number as u32);
        let (mesh, copies) = &mut kind.meshes[size];
        let mesh =
            mesh.get_or_insert_with(|| meshes.add(many(&kind.indices, kind.vertices, *copies)));
        let mut entity = commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(self.material.clone()),
            MeshTag::new(number as u32),
            NoFrustumCulling,
            Visibility::Visible,
        ));
        if !kind.shadow {
            entity.insert(NotShadowCaster);
        }
        self.entities.push(entity.id());
        self.shown.push(true);
        self.table.push(Batch::default());
        Some(number as u32)
    }
}
