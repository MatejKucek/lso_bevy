//! Reads the GLB models of the C# version and prepares them for drawing in masses: animation baked to
//! frames, coarser levels for the distance, everything in two buffers that a shader indexes. What the files
//! contain is written in the C# version's `projects/blender/ASSET_CONTRACT.md`.

use bevy::math::{Affine3A, Quat, Vec2, Vec3, Vec3Swizzles};
use bevy::platform::collections::HashMap;
use bevy::prelude::Color;
use gltf::animation::util::ReadOutputs;
use std::sync::OnceLock;

/// Where models, textures and shaders are: beside the program, if it has been given to somebody with them, and otherwise
/// where it has been built.
pub fn folder() -> &'static str {
    static FOLDER: OnceLock<String> = OnceLock::new();
    FOLDER.get_or_init(|| {
        let beside = std::env::current_exe().ok();
        let beside = beside.and_then(|exe| Some(exe.parent()?.join("assets")));
        let beside = beside.filter(|folder| folder.join("models").is_dir());
        let beside = beside.and_then(|folder| Some(folder.to_str()?.replace('\\', "/")));
        beside.unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/assets").into())
    })
}

/// What a vertex looks like, and with which part of the model it moves.
#[derive(Clone, Copy, PartialEq)]
pub struct Paint {
    /// With a texture it only multiplies.
    pub color: Vec3,
    /// It is the owner's colour. With a texture, the texture knows.
    pub team: bool,
    pub rough: f32,
    pub metal: f32,
    /// How much of the sky reaches it.
    pub open: f32,
    /// Place in the texture.
    pub uv: Vec2,
    /// Number of the kind of part: wheel, track, barrel, radar and so on; 0 does not move.
    pub part: u8,
    /// Around what the part turns, and how fast or how far it moves.
    pub pivot: Vec2,
    pub pace: f32,
}

impl Paint {
    pub const fn new(color: Vec3, team: bool) -> Self {
        Self {
            color,
            team,
            rough: 0.75,
            metal: 0.0,
            open: 1.0,
            uv: Vec2::ZERO,
            part: 0,
            pivot: Vec2::ZERO,
            pace: 0.0,
        }
    }
}

/// Triangles whose vertices have one position and normal per frame.
#[derive(Clone, Default)]
pub struct Model {
    pub frames: Vec<Vec<(Vec3, Vec3)>>,
    pub paint: Vec<Paint>,
    pub indices: Vec<u32>,
    /// Name of its textures, if it has any, and whether they have holes.
    pub texture: Option<String>,
    pub cutout: bool,
}

/// Colours of the palette: pure reds stand for the owner's colour, skin, cloth and leather
/// (`PaletteSurface` in `InstancedMesh.fx`); everything else is meant as it is.
fn paint([r, g, b]: [f32; 3]) -> Paint {
    let (shown, team) = if g.abs() < 0.003 && b.abs() < 0.003 {
        match r {
            r if r <= 0.08 => ([1.0, 1.0, 1.0], true),
            r if (r - 0.333).abs() < 0.08 => ([0.74, 0.60, 0.47], false),
            r if (r - 0.667).abs() < 0.08 => ([0.34, 0.36, 0.21], false),
            r if r >= 0.92 => ([0.08, 0.07, 0.055], false),
            _ => ([r, g, b], false),
        }
    } else {
        ([r, g, b], false)
    };
    Paint::new(linear(shown), team)
}

fn linear(shown: [f32; 3]) -> Vec3 {
    let color = Color::srgb_from_array(shown).to_linear();
    Vec3::new(color.red, color.green, color.blue)
}

/// What a soldier is made of (`SlotColor` in `VatInstanced.fx`): the colour as it is shown, and how rough it is.
/// The first is the owner's colour.
const CLOTHES: [([f32; 3], f32); 8] = [
    ([1.00, 1.00, 1.00], 0.78),
    ([0.70, 0.50, 0.38], 0.55),
    ([0.38, 0.39, 0.26], 0.90),
    ([0.15, 0.14, 0.12], 0.62),
    ([0.34, 0.31, 0.21], 0.85),
    ([0.28, 0.30, 0.19], 0.85),
    ([0.30, 0.31, 0.32], 0.40),
    ([0.07, 0.09, 0.11], 0.14),
];
const METAL: usize = 6;

/// `slot` holds the number of the material and how open the place is, `shade` how light: 0.5 is as it should be.
fn clothes(slot: [f32; 2], shade: f32) -> Paint {
    let number = ((slot[0] * 8.0) as usize).min(7);
    let (color, rough) = CLOTHES[number];
    let light = 0.40 + 1.20 * shade;
    let mut paint = Paint::new(linear(color.map(|c| (c * light).min(1.0))), number == 0);
    paint.rough = rough;
    paint.metal = if number == METAL { 0.7 } else { 0.0 };
    paint.open = slot[1];
    paint
}

/// Whether there is a file for this level of a model.
pub fn exists(name: &str) -> bool {
    std::path::Path::new(&format!("{}/models/{name}.glb", folder())).exists()
}

fn open(name: &str) -> (gltf::Document, Vec<u8>) {
    let path = format!("{}/models/{name}.glb", folder());
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("{path}: {e}; tools/import_assets.sh copies the models"));
    let file = gltf::Gltf::from_slice(&bytes).expect("a valid GLB");
    (file.document, file.blob.expect("a GLB with embedded data"))
}

/// The fourth part of the colour of each vertex, in the order of `Model::load`.
pub fn alphas(name: &str) -> Vec<f32> {
    let (document, blob) = open(name);
    let mut all = Vec::new();
    for mesh in document.nodes().filter_map(|n| n.mesh()) {
        for primitive in mesh.primitives() {
            let reader = primitive.reader(|_| Some(&blob));
            let colors = reader.read_colors(0).expect("colours").into_rgba_f32();
            all.extend(colors.map(|c| c[3]));
        }
    }
    all
}

impl Model {
    /// A model that does not move.
    pub fn load(name: &str) -> Self {
        let (document, blob) = open(name);
        let mut model = Self {
            frames: vec![Vec::new()],
            ..Self::default()
        };
        for node in document.nodes() {
            let Some(mesh) = node.mesh() else { continue };
            for primitive in mesh.primitives() {
                let reader = primitive.reader(|_| Some(&blob));
                let first = model.paint.len() as u32;
                let positions = reader.read_positions().expect("positions").map(Vec3::from);
                let normals = reader.read_normals().expect("normals").map(Vec3::from);
                model.frames[0].extend(positions.zip(normals));
                match reader.read_colors(0) {
                    Some(colors) => model.paint.extend(colors.into_rgb_f32().map(paint)),
                    // Runways and parking places are of one colour.
                    None => {
                        let plain = Paint::new(Vec3::splat(0.16), false);
                        model.paint.resize(model.frames[0].len(), plain);
                    }
                }
                let new = &mut model.paint[first as usize..];
                let material = primitive.material();
                if let Some(set) = material.name().and_then(|n| n.strip_prefix("tex_")) {
                    let cut = set.strip_prefix("cut_");
                    model.cutout = cut.is_some();
                    model.texture = Some(cut.unwrap_or(set).to_owned());
                }
                let set = |n: u32| reader.read_tex_coords(n).map(|t| t.into_f32());
                // Only finished models have the fourth set; in others the first ones mean nothing.
                if let (Some(a), Some(b), Some(c), Some(d)) = (set(0), set(1), set(2), set(3)) {
                    let all = a.zip(b).zip(c.zip(d));
                    for (paint, ((a, b), (c, d))) in new.iter_mut().zip(all) {
                        if model.texture.is_some() {
                            paint.uv = a.into();
                        } else {
                            [paint.rough, paint.metal] = a;
                        }
                        paint.open = b[0];
                        paint.pivot = c.into();
                        paint.part = (d[0] * 16.0).round() as u8;
                        paint.pace = (d[1] - 0.5) * 16.0;
                    }
                }
                let indices = reader.read_indices().expect("indices").into_u32();
                model.indices.extend(indices.map(|i| i + first));
            }
        }
        model
    }

    /// A model with a skeleton: `clips` names each animation and how many frames are taken from it.
    pub fn load_animated(name: &str, clips: &[(&str, usize)]) -> Self {
        let (document, blob) = open(name);
        let node = document
            .nodes()
            .find(|n| n.mesh().is_some() && n.skin().is_some());
        let node = node.expect("a skinned mesh");
        let skin = node.skin().expect("a skin");
        let mesh = node.mesh().expect("a mesh");
        let primitive = mesh.primitives().next().expect("a primitive");
        let reader = primitive.reader(|_| Some(&blob));
        let positions: Vec<Vec3> = reader.read_positions().unwrap().map(Vec3::from).collect();
        let normals: Vec<Vec3> = reader.read_normals().unwrap().map(Vec3::from).collect();
        let joints: Vec<[u16; 4]> = reader.read_joints(0).unwrap().into_u16().collect();
        let weights: Vec<[f32; 4]> = reader.read_weights(0).unwrap().into_f32().collect();
        let inverse: Vec<Affine3A> = skin
            .reader(|_| Some(&blob))
            .read_inverse_bind_matrices()
            .expect("bind matrices")
            .map(|m| Affine3A::from_mat4(bevy::math::Mat4::from_cols_array_2d(&m)))
            .collect();

        let count = document.nodes().count();
        let mut parent = vec![None; count];
        let mut rest = Vec::with_capacity(count);
        for node in document.nodes() {
            for child in node.children() {
                parent[child.index()] = Some(node.index());
            }
            let (t, r, s) = node.transform().decomposed();
            rest.push((Vec3::from(t), Quat::from_array(r), Vec3::from(s)));
        }

        let mut frames = Vec::new();
        for &(clip, samples) in clips {
            let animation = document
                .animations()
                .find(|a| a.name() == Some(clip))
                .unwrap_or_else(|| panic!("{name} has no animation {clip}"));
            let length = animation
                .samplers()
                .filter_map(|s| Some(s.input().max()?.as_array()?[0].as_f64()? as f32))
                .fold(0.0, f32::max);
            for i in 0..samples {
                let time = length * i as f32 / samples as f32;
                let mut pose = rest.clone();
                for channel in animation.channels() {
                    let reader = channel.reader(|_| Some(&blob));
                    let times: Vec<f32> = reader.read_inputs().unwrap().collect();
                    let next = times.partition_point(|t| *t <= time);
                    let (a, b) = (next.saturating_sub(1), next.min(times.len() - 1));
                    let share = if a == b {
                        0.0
                    } else {
                        (time - times[a]) / (times[b] - times[a])
                    };
                    let own = &mut pose[channel.target().node().index()];
                    let blend = |v: Vec<Vec3>| v[a].lerp(v[b], share);
                    match reader.read_outputs().unwrap() {
                        ReadOutputs::Translations(v) => own.0 = blend(v.map(Vec3::from).collect()),
                        ReadOutputs::Scales(v) => own.2 = blend(v.map(Vec3::from).collect()),
                        ReadOutputs::Rotations(v) => {
                            let v: Vec<Quat> = v.into_f32().map(Quat::from_array).collect();
                            own.1 = v[a].slerp(v[b], share);
                        }
                        ReadOutputs::MorphTargetWeights(_) => {}
                    }
                }
                let global = |mut node: usize| {
                    let own = |n: usize| {
                        let (t, r, s) = pose[n];
                        Affine3A::from_scale_rotation_translation(s, r, t)
                    };
                    let mut at = own(node);
                    while let Some(up) = parent[node] {
                        at = own(up) * at;
                        node = up;
                    }
                    at
                };
                let bones: Vec<Affine3A> = skin
                    .joints()
                    .zip(&inverse)
                    .map(|(joint, inverse)| global(joint.index()) * *inverse)
                    .collect();
                frames.push(
                    (0..positions.len())
                        .map(|v| {
                            let (mut p, mut n) = (Vec3::ZERO, Vec3::ZERO);
                            for (joint, weight) in joints[v].iter().zip(weights[v]) {
                                if weight > 0.0 {
                                    let bone = &bones[*joint as usize];
                                    p += bone.transform_point3(positions[v]) * weight;
                                    n += bone.transform_vector3(normals[v]) * weight;
                                }
                            }
                            (p, n.normalize_or_zero())
                        })
                        .collect(),
                );
            }
        }
        let set = |n: u32| reader.read_tex_coords(n).expect("materials").into_f32();
        Self {
            frames,
            paint: set(0).zip(set(1)).map(|(a, b)| clothes(a, b[0])).collect(),
            indices: reader.read_indices().expect("indices").into_u32().collect(),
            ..Self::default()
        }
    }

    /// Makes it larger or smaller. For models without moving parts.
    pub fn scale(&mut self, by: f32) {
        for frame in &mut self.frames {
            for (at, _) in frame {
                *at *= by;
            }
        }
    }

    /// Moves it, and makes it larger or smaller around its new middle.
    pub fn fit(&mut self, by: f32, shift: Vec3) {
        for (at, _) in self.frames.iter_mut().flatten() {
            *at = (*at + shift) * by;
        }
        for paint in &mut self.paint {
            let shift = match paint.part {
                1 | 7 | 8 => Vec2::new(shift.x, shift.y),
                4 => Vec2::new(shift.x, shift.z),
                5 | 6 => Vec2::new(shift.y, shift.z),
                _ => continue,
            };
            paint.pivot = (paint.pivot + shift) * by;
            // These paces are lengths, the others turns per second.
            if matches!(paint.part, 1 | 7 | 8) {
                paint.pace *= by;
            }
        }
    }

    /// Half the edges of the box around the first frame, and its middle.
    pub fn extent(&self) -> (Vec3, Vec3) {
        let points = self.frames[0].iter().map(|p| p.0);
        let (lo, hi) = points.fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        ((hi - lo) * 0.5, (hi + lo) * 0.5)
    }

    /// Largest extent of the first frame.
    pub fn size(&self) -> f32 {
        self.extent().0.max_element() * 2.0
    }

    /// Melts all vertices within cubes of side `cell` together, for models without a texture. Faces that look in different directions keep
    /// vertices of their own, so that edges stay sharp.
    pub fn coarser(&self, cell: f32) -> Self {
        let mut cubes: HashMap<[i32; 3], usize> = HashMap::default();
        let mut corners: HashMap<(usize, u8), u32> = HashMap::default();
        let mut members: Vec<Vec<usize>> = Vec::new();
        let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
        let of: Vec<u32> = self.frames[0]
            .iter()
            .enumerate()
            .map(|(v, (p, n))| {
                let cube = *cubes
                    .entry((*p / cell).round().as_ivec3().to_array())
                    .or_insert_with(|| {
                        members.push(Vec::new());
                        members.len() - 1
                    });
                members[cube].push(v);
                let a = n.abs();
                let axis = if a.x > a.y && a.x > a.z {
                    0
                } else if a.y > a.z {
                    1
                } else {
                    2
                };
                let side = axis * 2 + u8::from(n[axis as usize] < 0.0);
                let corner = *corners.entry((cube, side)).or_insert_with(|| {
                    groups.push((cube, Vec::new()));
                    groups.len() as u32 - 1
                });
                groups[corner as usize].1.push(v);
                corner
            })
            .collect();
        let frames = self
            .frames
            .iter()
            .map(|frame| {
                let middle =
                    |m: &Vec<usize>| m.iter().map(|v| frame[*v].0).sum::<Vec3>() / m.len() as f32;
                let middles: Vec<Vec3> = members.iter().map(middle).collect();
                groups
                    .iter()
                    .map(|(cube, own)| {
                        let normal = own.iter().map(|v| frame[*v].1).sum::<Vec3>();
                        (middles[*cube], normal.normalize_or(Vec3::Y))
                    })
                    .collect()
            })
            .collect();
        let paint = groups
            .iter()
            .map(|(_, own)| {
                let team = own.iter().filter(|v| self.paint[**v].team).count() * 2 > own.len();
                let same = own.iter().filter(|v| self.paint[**v].team == team);
                let count = same.clone().count().max(1) as f32;
                let mean = |of: fn(&Paint) -> f32| {
                    same.clone().map(|v| of(&self.paint[*v])).sum::<f32>() / count
                };
                let sum = same.clone().map(|v| self.paint[*v].color).sum::<Vec3>();
                let mut paint = Paint::new(sum / count, team);
                paint.rough = mean(|p| p.rough);
                paint.metal = mean(|p| p.metal);
                paint.open = mean(|p| p.open);
                paint
            })
            .collect();
        let mut seen = bevy::platform::collections::HashSet::<[usize; 3]>::default();
        let indices = self
            .indices
            .chunks_exact(3)
            .map(|t| [of[t[0] as usize], of[t[1] as usize], of[t[2] as usize]])
            .filter(|t| {
                let mut key = t.map(|c| groups[c as usize].0);
                if key[0] == key[1] || key[1] == key[2] || key[2] == key[0] {
                    return false;
                }
                // The same triangle from the other side stays, a second copy goes.
                let least = (0..3).min_by_key(|i| key[*i]).unwrap();
                key.rotate_left(least);
                seen.insert(key)
            })
            .flatten()
            .collect();
        Self {
            frames,
            paint,
            indices,
            ..Self::default()
        }
    }

    /// A box, for tracers and the like.
    pub fn block(half: Vec3, middle: Vec3, color: Vec3, team: bool) -> Self {
        let mut model = Self {
            frames: vec![Vec::new()],
            ..Self::default()
        };
        for axis in 0..3 {
            for sign in [-1.0f32, 1.0] {
                let mut normal = Vec3::ZERO;
                normal[axis] = sign;
                let (u, v) = (normal.zxy(), normal.yzx());
                let first = model.paint.len() as u32;
                for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let corner = normal + (u * a + v * b) * sign;
                    model.frames[0].push((middle + corner * half, normal));
                    model.paint.push(Paint::new(color, team));
                }
                let order = if sign > 0.0 {
                    [0, 1, 2, 0, 2, 3]
                } else {
                    [0, 2, 1, 0, 3, 2]
                };
                model.indices.extend(order.map(|i| i + first));
            }
        }
        model
    }

    /// A flat ring on the ground.
    pub fn ring(inner: f32, outer: f32, corners: u32) -> Self {
        let mut model = Self {
            frames: vec![Vec::new()],
            ..Self::default()
        };
        for i in 0..corners {
            let (s, c) = (i as f32 * std::f32::consts::TAU / corners as f32).sin_cos();
            for r in [inner, outer] {
                model.frames[0].push((Vec3::new(c * r, 0.0, s * r), Vec3::Y));
                model.paint.push(Paint::new(Vec3::ONE, true));
            }
            let (a, b) = (i * 2, (i + 1) % corners * 2);
            model.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
        model
    }

    /// A rough ball.
    pub fn ball(rings: u32) -> Self {
        let mut model = Self {
            frames: vec![Vec::new()],
            ..Self::default()
        };
        let around = rings * 2;
        for r in 0..=rings {
            let (s, c) = (r as f32 * std::f32::consts::PI / rings as f32).sin_cos();
            for a in 0..around {
                let (sa, ca) = (a as f32 * std::f32::consts::TAU / around as f32).sin_cos();
                let p = Vec3::new(s * ca, c, s * sa);
                model.frames[0].push((p, p));
                model.paint.push(Paint::new(Vec3::ONE, true));
                if r < rings {
                    let (b, down) = ((a + 1) % around, around);
                    let row = r * around;
                    model.indices.extend([
                        row + a,
                        row + b,
                        row + down + a,
                        row + b,
                        row + down + b,
                        row + down + a,
                    ]);
                }
            }
        }
        model
    }
}
