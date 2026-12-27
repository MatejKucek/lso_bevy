//! Draws very many copies of a few models. One entity holds a mesh of, say, 200 copies of a tank and a tag that
//! says which copies of the frame it shows. So 100 000 units are some hundred entities, and light, shadows and
//! fog are Bevy's own.

use super::models::Model;
use super::rays;
use super::upload::Uploads;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, BufferUsages};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bytemuck::{Pod, Zeroable};
use std::ops::{Index, IndexMut, Range};
use std::sync::Arc;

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
    /// Colour and the owner's parts, or holes; then slopes, roughness and metal.
    #[texture(104)]
    #[sampler(106)]
    color: Option<Handle<Image>>,
    #[texture(105)]
    surface: Option<Handle<Image>>,
    #[storage(107, read_only)]
    steps: Handle<ShaderBuffer>,
    #[storage(120, read_only)]
    air: Handle<ShaderBuffer>,
    /// What rays have found out about the light.
    #[texture(125)]
    lit: Handle<Image>,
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

    fn prepass_fragment_shader() -> ShaderRef {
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

    /// Moves the parts of a model without animation: metres driven, seconds since its last shot, and seconds for
    /// which what turns has been turning, 0 if it stands still.
    pub fn moved(mut self, way: f32, shot: Option<f32>, spin: f32) -> Self {
        let part = |v: f32, most: f32| (v / most * 65535.0) as u32 & 0xffff;
        let shot = shot
            .filter(|s| *s < SHOT_STAYS)
            .map_or(0, |s| part(s, SHOT_STAYS).max(1));
        self.frames = part(way.rem_euclid(WAY), WAY) | shot << 16;
        self.mix_and_size &= 0xffff_0000;
        if spin > 0.0 {
            self.mix_and_size |= part(spin % SPIN, SPIN).max(1);
        }
        self
    }

    /// Folds the wings of a satellite: 0 is wide open, 1 closed.
    pub fn folded(self, share: f32) -> Self {
        self.moved(share.clamp(0.0, 0.999) * WAY, None, 0.0)
    }

    /// For models that are added as stretched: another size along each of its axes.
    pub fn sized(mut self, size: Vec3) -> Self {
        self.frames = u32::from(half(size.x)) | u32::from(half(size.z)) << 16;
        self.mix_and_size = ((size.y * 256.0).clamp(1.0, 65535.0) as u32) << 16;
        self
    }

    /// For streaks: this long and with this rise per metre.
    pub fn stretched(mut self, length: f32, rise: f32) -> Self {
        self.up = u32::from(half(length)) | u32::from(half(rise)) << 16;
        self
    }
}

/// How far a copy has come since the last picture: metres along x, y and z, and how far it has turned, as 16 bit
/// floats. Only what puts several pictures together asks for it (`dlss.rs`).
#[derive(Clone, Copy, Pod, Zeroable, Default)]
#[repr(C)]
pub struct Step([u32; 2]);

impl Step {
    pub fn new(way: Vec3, turn: f32) -> Self {
        let pair = |a: f32, b: f32| u32::from(half(a)) | u32::from(half(b)) << 16;
        Self([pair(way.x, way.z), pair(way.y, turn)])
    }
}

/// For copies that stand still.
static STAND: [Step; 4096] = [Step([0; 2]); 4096];

/// Where the numbers of `Copy::moved` begin again; `mass.wesl` knows them too.
pub const WAY: f32 = 256.0;
const SHOT_STAYS: f32 = 8.0;
const SPIN: f32 = 60.0;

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
    /// Of a wreck: everything is charred.
    pub const BURNT: Self = Self(255 << 24);

    pub fn new(color: Vec3, glow: f32) -> Self {
        let part = |v: f32| (v.clamp(0.0, 1.0).sqrt() * 255.0 + 0.5) as u32;
        Self(
            part(color.x)
                | part(color.y) << 8
                | part(color.z) << 16
                | ((glow.clamp(0.0, 1.0) * 254.0) as u32) << 24,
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

/// Bits of `Batch::kind`.
mod flag {
    pub const STREAK: u32 = 1;
    pub const ANIMATED: u32 = 2;
    pub const TEXTURED: u32 = 4;
    pub const VEILED: u32 = 8;
    pub const STRETCHED: u32 = 16;
    pub const PARTS: u32 = 32;
    pub const CUTOUT: u32 = 64;
}

/// How a model is drawn.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Way {
    #[default]
    Usual,
    /// Tracers: as long as each copy says.
    Streak,
    /// What stands on the land, and is dark where nobody looks.
    Veiled,
    /// The same, and each copy has its own width, height and depth.
    Stretched,
}

/// What a vertex looks like; the layout is that of `mass.wesl`.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Skin {
    color: u32,
    /// Roughness, metal, openness, kind of part.
    surface: u32,
    uv: Vec2,
    pivot: Vec2,
    pace: f32,
    unused: u32,
}

/// Colour picture and surface picture of a set of textures.
pub type Pictures = HashMap<String, [Handle<Image>; 2]>;

struct Kind {
    points: u32,
    paint: u32,
    vertices: u32,
    flags: u32,
    /// Place in the list of materials.
    material: usize,
    shadow: bool,
    /// Whether rays hit it.
    traced: bool,
    frames: u32,
    high: f32,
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

/// The models as rays see them (`rays/scene.rs`).
pub struct Solids {
    pub points: Handle<ShaderBuffer>,
    pub paint: Handle<ShaderBuffer>,
    pub copies: Handle<ShaderBuffer>,
    /// Corners of all triangles, one model after the other.
    pub indices: Handle<ShaderBuffer>,
    /// Colour pictures of all materials.
    pub pictures: Vec<Handle<Image>>,
    pub list: Vec<Solid>,
}

pub struct Solid {
    pub points: u32,
    pub paint: u32,
    pub vertices: u32,
    pub indices: Range<u32>,
    pub frames: u32,
    pub flags: u32,
    pub picture: u32,
    pub high: f32,
    pub traced: bool,
    pub cutout: bool,
}

/// Copies that stand still although their model sways with the wind.
const STILL: u32 = 1 << 31;

#[derive(Default)]
pub struct Builder {
    points: Vec<UVec4>,
    paint: Vec<Skin>,
    kinds: Vec<Kind>,
    /// The textures each material needs, and whether they have holes.
    looks: Vec<(Option<String>, bool)>,
}

impl Builder {
    /// Adds a model and returns its number.
    pub fn add(&mut self, model: &Model, shadow: bool, way: Way) -> usize {
        let vertices = model.paint.len();
        let look = (model.texture.clone(), model.cutout);
        let material = self.looks.iter().position(|l| *l == look);
        let material = material.unwrap_or_else(|| {
            self.looks.push(look);
            self.looks.len() - 1
        });
        let mut flags = match way {
            Way::Usual => 0,
            Way::Streak => flag::STREAK,
            Way::Veiled => flag::VEILED,
            Way::Stretched => flag::VEILED | flag::STRETCHED,
        };
        for (bit, is) in [
            (flag::ANIMATED, model.frames.len() > 1),
            (flag::TEXTURED, model.texture.is_some()),
            (flag::PARTS, model.paint.iter().any(|p| p.part != 0)),
            (flag::CUTOUT, model.cutout),
        ] {
            flags |= if is { bit } else { 0 };
        }
        let kind = Kind {
            points: self.points.len() as u32,
            paint: self.paint.len() as u32,
            vertices: vertices as u32,
            flags,
            material,
            shadow,
            traced: shadow,
            frames: model.frames.len() as u32,
            high: model.frames[0].iter().map(|p| p.0.y).fold(0.0, f32::max),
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
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
            let root = |v: f32| byte(v.clamp(0.0, 1.0).sqrt());
            let c = p.color;
            Skin {
                color: root(c.x)
                    | root(c.y) << 8
                    | root(c.z) << 16
                    | (u32::from(p.team) * 255) << 24,
                surface: byte(p.rough)
                    | byte(p.metal) << 8
                    | byte(p.open) << 16
                    | u32::from(p.part) << 24,
                uv: p.uv,
                pivot: p.pivot,
                pace: p.pace,
                unused: 0,
            }
        }));
        self.kinds.push(kind);
        self.kinds.len() - 1
    }

    /// Lets rays hit a model that throws no shadow otherwise, since it is only seen from far away.
    pub fn trace(&mut self, model: usize) {
        self.kinds[model].traced = true;
    }

    /// With `rays` the models are also laid out so that rays can hit them.
    pub fn finish(
        self,
        buffers: &mut Assets<ShaderBuffer>,
        materials: &mut Assets<MassMaterial>,
        pictures: &Pictures,
        air: Handle<ShaderBuffer>,
        rays: bool,
    ) -> Mass {
        let room =
            |bytes: usize| ShaderBuffer::with_size(bytes as u64, RenderAssetUsages::RENDER_WORLD);
        let copies = buffers.add(room(MOST_COPIES * size_of::<Copy>()));
        let batches = buffers.add(room(MOST_BATCHES * size_of::<Batch>()));
        let steps = buffers.add(room(MOST_COPIES * size_of::<Step>()));
        let mut points = ShaderBuffer::from(self.points);
        if rays {
            points.buffer_usage |= BufferUsages::BLAS_INPUT;
        }
        let points = buffers.add(points);
        let paint = buffers.add(ShaderBuffer::from(self.paint));
        let solids = rays.then(|| {
            let mut indices: Vec<u32> = Vec::new();
            let list = self.kinds.iter().map(|k| {
                let first = indices.len() as u32;
                indices.extend(&k.indices);
                Solid {
                    points: k.points,
                    paint: k.paint,
                    vertices: k.vertices,
                    indices: first..indices.len() as u32,
                    frames: k.frames,
                    flags: k.flags,
                    picture: k.material as u32,
                    high: k.high,
                    traced: k.traced,
                    cutout: k.flags & flag::CUTOUT != 0,
                }
            });
            let list = list.collect();
            let mut indices = ShaderBuffer::from(indices);
            indices.buffer_usage |= BufferUsages::BLAS_INPUT;
            let looks = self.looks.iter().map(|(set, _)| {
                let set = set.as_ref().and_then(|s| pictures.get(s));
                set.map(|s| s[0].clone()).unwrap_or_default()
            });
            Arc::new(Solids {
                points: points.clone(),
                paint: paint.clone(),
                copies: copies.clone(),
                indices: buffers.add(indices),
                pictures: looks.collect(),
                list,
            })
        });
        let looks = self.looks.into_iter().map(|(set, cutout)| {
            let [color, surface] = match set.and_then(|s| pictures.get(&s)) {
                Some([color, surface]) => [Some(color.clone()), Some(surface.clone())],
                None => [None, None],
            };
            materials.add(MassMaterial {
                base: StandardMaterial {
                    reflectance: 0.4,
                    double_sided: true,
                    cull_mode: None,
                    alpha_mode: if cutout {
                        AlphaMode::Mask(0.5)
                    } else {
                        AlphaMode::Opaque
                    },
                    ..default()
                },
                extension: MassExtension {
                    points: points.clone(),
                    paint: paint.clone(),
                    copies: copies.clone(),
                    batches: batches.clone(),
                    color,
                    surface,
                    steps: steps.clone(),
                    air: air.clone(),
                    lit: rays::LIT,
                },
            })
        });
        let materials = looks.collect();
        Mass {
            kinds: self.kinds,
            materials,
            copies,
            batches,
            steps,
            follows: false,
            table: Vec::new(),
            entities: Vec::new(),
            shown: Vec::new(),
            drawn: 0,
            took: 0.0,
            solids,
            stretches: Vec::new(),
            copied: 0,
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
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_indices(Indices::U32(indices))
}

#[derive(Resource)]
pub struct Mass {
    kinds: Vec<Kind>,
    materials: Vec<Handle<MassMaterial>>,
    copies: Handle<ShaderBuffer>,
    batches: Handle<ShaderBuffer>,
    steps: Handle<ShaderBuffer>,
    /// Whether anybody wants to know how far each copy has come since the last picture.
    pub follows: bool,
    table: Vec<Batch>,
    entities: Vec<Entity>,
    shown: Vec<bool>,
    pub drawn: usize,
    /// Milliseconds it took to find out what to draw.
    pub took: f32,
    /// If the graphics card can follow rays.
    pub solids: Option<Arc<Solids>>,
    /// The first copy of each run of copies of one model, and which model that is.
    pub stretches: Vec<[u32; 2]>,
    /// All copies of this frame, also those that only rays see.
    pub copied: u32,
}

/// Copies to draw, by model.
#[derive(Clone, Default)]
pub struct Lists {
    copies: Vec<Vec<Copy>>,
    /// How far each has come. A list may end before that of the copies: the others stand still.
    steps: Vec<Vec<Step>>,
    follows: bool,
}

impl Lists {
    /// Adds a copy that has moved since the last picture.
    pub fn moving(&mut self, model: usize, copy: Copy, step: Step) {
        if self.follows {
            let steps = &mut self.steps[model];
            steps.resize(self.copies[model].len(), Step::default());
            steps.push(step);
        }
        self.copies[model].push(copy);
    }

    /// The copies of each model.
    pub fn into_copies(self) -> Vec<Vec<Copy>> {
        self.copies
    }
}

impl Index<usize> for Lists {
    type Output = Vec<Copy>;

    fn index(&self, model: usize) -> &Vec<Copy> {
        &self.copies[model]
    }
}

impl IndexMut<usize> for Lists {
    fn index_mut(&mut self, model: usize) -> &mut Vec<Copy> {
        &mut self.copies[model]
    }
}

impl Mass {
    pub fn lists(&self) -> Lists {
        Lists {
            copies: vec![Vec::new(); self.kinds.len()],
            steps: vec![Vec::new(); if self.follows { self.kinds.len() } else { 0 }],
            follows: self.follows,
        }
    }

    /// Shows exactly these copies in the next picture. The lists of several threads simply add up. Those in `unseen`
    /// are only there for rays, in place of something that is drawn in another way.
    pub fn show(
        &mut self,
        parts: &[Lists],
        unseen: &[(usize, Vec<Copy>)],
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        uploads: &mut Uploads,
        visibility: &mut Query<&mut Visibility>,
    ) {
        for batch in &mut self.table {
            batch.count = 0;
        }
        let mut order: Vec<&[Copy]> = Vec::new();
        let mut steps: Vec<&[Step]> = Vec::new();
        self.stretches.clear();
        let mut first = 0u32;
        for k in 0..self.kinds.len() {
            let start = first;
            for part in parts {
                let room = MOST_COPIES - first as usize;
                let list = &part[k][..part[k].len().min(room)];
                if list.is_empty() {
                    continue;
                }
                order.push(list);
                first += list.len() as u32;
                if self.follows {
                    let some = part.steps.get(k).map_or(&[][..], |s| s);
                    let some = &some[..some.len().min(list.len())];
                    steps.push(some);
                    let mut rest = list.len() - some.len();
                    while rest > 0 {
                        let stand = &STAND[..rest.min(STAND.len())];
                        steps.push(stand);
                        rest -= stand.len();
                    }
                }
            }
            let mut left = first - start;
            if left > 0 {
                self.stretches.push([start, k as u32]);
            }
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
                    kind: kind.flags,
                    unused: [0; 2],
                };
                left -= count;
            }
        }
        self.drawn = first as usize;
        for (k, list) in unseen {
            let list = &list[..list.len().min(MOST_COPIES - first as usize)];
            if !list.is_empty() {
                self.stretches.push([first, *k as u32 | STILL]);
                order.push(list);
                first += list.len() as u32;
            }
        }
        self.copied = first;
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
        if self.follows {
            uploads.write(&self.steps, steps);
        }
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
            MeshMaterial3d(self.materials[kind.material].clone()),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn lists(follows: bool) -> Lists {
        Lists {
            copies: vec![Vec::new(); 2],
            steps: vec![Vec::new(); if follows { 2 } else { 0 }],
            follows,
        }
    }

    /// Steps have to lie at the same place as their copies, whatever stood still before them.
    #[test]
    fn steps_belong_to_their_copies() {
        let copy = Copy::new(Vec3::ZERO, 0.0, 1.0, Tint::BURNT);
        let step = Step::new(Vec3::new(1.0, 2.0, -0.5), 0.25);
        let mut all = lists(true);
        all[1].push(copy);
        all[1].push(copy);
        all.moving(1, copy, step);
        all[1].push(copy);
        assert_eq!(all.steps[1].len(), 3);
        assert_eq!(all.steps[1][1].0, [0; 2]);
        assert_eq!(all.steps[1][2].0, step.0);
        let mut none = lists(false);
        none.moving(1, copy, step);
        assert_eq!((none.copies[1].len(), none.steps.len()), (1, 0));
    }

    /// 16 bit floats, in the order in which `mass.wesl` takes them apart.
    #[test]
    fn steps_are_packed() {
        let Step([flat, rest]) = Step::new(Vec3::new(1.0, 2.0, -0.5), 0.25);
        assert_eq!((flat & 0xffff, flat >> 16), (0x3c00, 0xb800));
        assert_eq!((rest & 0xffff, rest >> 16), (0x4000, 0x3400));
    }
}
