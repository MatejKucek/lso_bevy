//! Pictures of single units for the panels, with the weapons they carry. They are small and seldom needed, so a
//! thread of their own paints them without the graphics card, and the picture of the battle does not wait for them.

use super::looks::{self, Looks, is_animated};
use super::models::{Model, Paint, folder};
use super::rotors;
use super::units::{COLORS, round_name};
use crate::sim::designs::Design;
use crate::sim::units::{Chassis, Class, Domain, UnitDef};
use crate::sim::weapons::Weapon;
use bevy::asset::RenderAssetUsages;
use bevy::math::{Mat3, Vec2, Vec3, Vec4, vec2, vec3};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use rayon::prelude::*;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Which picture is wanted: a small one, or the large one that turns.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Size {
    Small,
    Large,
}

impl Size {
    pub fn pixels(self) -> UVec2 {
        match self {
            Size::Small => UVec2::new(210, 84),
            Size::Large => UVec2::new(700, 380),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Wish {
    pub design: Design,
    pub size: Size,
    /// How far the viewer has gone around it.
    pub yaw: f32,
    /// Places whose spots are wanted.
    pub slots: usize,
}

pub struct Portrait {
    pub wish: Wish,
    pub image: Image,
    /// Where each of its weapons is, as shares of the picture.
    pub spots: Vec<Vec2>,
}

/// Where pictures are ordered and fetched.
#[derive(Resource)]
pub struct Studio {
    ask: Mutex<Sender<Wish>>,
    got: Mutex<Receiver<Portrait>>,
}

impl Default for Studio {
    fn default() -> Self {
        let (ask, asked) = channel();
        let (send, got) = channel();
        std::thread::Builder::new()
            .name("portraits".into())
            .spawn(move || work(&asked, &send))
            .expect("a thread");
        Self {
            ask: Mutex::new(ask),
            got: Mutex::new(got),
        }
    }
}

impl Studio {
    pub fn ask(&self, wish: Wish) {
        self.ask.lock().expect("no panic").send(wish).ok();
    }

    pub fn next(&self) -> Option<Portrait> {
        self.got.lock().expect("no panic").try_recv().ok()
    }
}

/// The large picture comes before all small ones, and only the newest wish for it counts.
fn work(asked: &Receiver<Wish>, send: &Sender<Portrait>) {
    let mut store = Store::default();
    let mut small = VecDeque::new();
    let mut large = None;
    loop {
        if small.is_empty() && large.is_none() {
            let Ok(wish) = asked.recv() else { return };
            match wish.size {
                Size::Small => small.push_back(wish),
                Size::Large => large = Some(wish),
            }
        }
        for wish in asked.try_iter() {
            match wish.size {
                Size::Small => small.push_back(wish),
                Size::Large => large = Some(wish),
            }
        }
        if let Some(wish) = large.take().or_else(|| small.pop_front())
            && send.send(store.paint(wish)).is_err()
        {
            return;
        }
    }
}

/// Texels as light, with the owner's part as fourth.
struct Texture {
    size: usize,
    high: usize,
    texels: Vec<Vec4>,
}

impl Texture {
    /// A smaller size of a picture packed as DXT5.
    fn load(name: &str) -> Self {
        let path = format!("{}/textures/models/{name}_c.dds", folder());
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let number =
            |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().expect("bytes")) as usize;
        let (mut high, mut wide, levels) = (number(12), number(16), number(28).max(1));
        let mut at = 128;
        for _ in 1..levels {
            if wide.max(high) <= 512 {
                break;
            }
            at += wide.div_ceil(4) * high.div_ceil(4) * 16;
            (wide, high) = ((wide / 2).max(1), (high / 2).max(1));
        }
        let mut texels = vec![Vec4::ZERO; wide * high];
        let light = |v: f32| (v / 255.0).powf(2.2);
        for (i, block) in data[at..]
            .chunks_exact(16)
            .take(wide.div_ceil(4) * high.div_ceil(4))
            .enumerate()
        {
            let (a, b) = (f32::from(block[0]), f32::from(block[1]));
            let alpha = |n: u64| match n {
                0 => a,
                1 => b,
                _ if a > b => ((8 - n) as f32 * a + (n - 1) as f32 * b) / 7.0,
                6 => 0.0,
                7 => 255.0,
                _ => ((6 - n) as f32 * a + (n - 1) as f32 * b) / 5.0,
            };
            let mut eight = [0; 8];
            eight[..6].copy_from_slice(&block[2..8]);
            let alphas = u64::from_le_bytes(eight);
            let color = |at: usize| {
                let c = u32::from(u16::from_le_bytes([block[at], block[at + 1]]));
                let part = |shift: u32, most: u32| (c >> shift & most) as f32 * 255.0 / most as f32;
                vec3(part(11, 31), part(5, 63), part(0, 31))
            };
            let (c, d) = (color(8), color(10));
            let four = [c, d, c.lerp(d, 1.0 / 3.0), c.lerp(d, 2.0 / 3.0)];
            let which = u32::from_le_bytes(block[12..16].try_into().expect("four bytes"));
            let corner = (i % wide.div_ceil(4) * 4, i / wide.div_ceil(4) * 4);
            for n in 0..16 {
                let (x, y) = (corner.0 + n % 4, corner.1 + n / 4);
                if x < wide && y < high {
                    let c = four[(which >> (2 * n) & 3) as usize];
                    let own = alpha(alphas >> (3 * n) & 7) / 255.0;
                    texels[y * wide + x] =
                        Vec3::new(light(c.x), light(c.y), light(c.z)).extend(own);
                }
            }
        }
        Self {
            size: wide,
            high,
            texels,
        }
    }

    fn at(&self, uv: Vec2) -> Vec4 {
        let x = (uv.x.rem_euclid(1.0) * self.size as f32) as usize;
        let y = (uv.y.rem_euclid(1.0) * self.high as f32) as usize;
        self.texels[y.min(self.high - 1) * self.size + x.min(self.size - 1)]
    }
}

/// Models that have been needed.
#[derive(Default)]
struct Store {
    looks: Looks,
    models: HashMap<&'static str, Model>,
    textures: HashMap<String, Texture>,
}

/// A model at its place.
struct Part<'a> {
    model: &'a Model,
    frame: usize,
    at: Vec3,
    by: f32,
}

#[derive(Clone, Copy)]
struct Corner {
    /// Pixels to the right and down, and how near it is.
    at: Vec3,
    normal: Vec3,
    paint: Paint,
}

struct Triangle<'a> {
    corners: [Corner; 3],
    texture: Option<&'a Texture>,
    cutout: bool,
}

/// Pixels of the painting for each one of the picture, in both directions.
const FINER: usize = 2;

impl Store {
    fn need(&mut self, name: &'static str) {
        if self.models.contains_key(name) {
            return;
        }
        let model = if is_animated(name) {
            Model::load_animated(name, &[("Idle", 1), ("Aim", 1)])
        } else if !rotors::of(name).is_empty() {
            rotors::load(name)
        } else {
            Model::load(name)
        };
        if let Some(set) = &model.texture
            && !self.textures.contains_key(set)
        {
            self.textures.insert(set.clone(), Texture::load(set));
        }
        self.models.insert(name, model);
    }

    fn paint(&mut self, wish: Wish) -> Portrait {
        let def = UnitDef::of(&wish.design, "");
        let look = self.looks.put_together(&def);
        let body = self.looks.models[look.body];
        self.need(body);
        let weapons: Vec<Weapon> = wish.design.armed().collect();
        let air = def.domain == Domain::Air;
        // Things on the body: a model, where it is, and half its length if that is not its own.
        let mut on: Vec<(&'static str, Vec3, f32)> = Vec::new();
        for mount in look.mounts.iter().flatten() {
            on.push((self.looks.models[mount.model], mount.seat, 0.0));
        }
        let places = places(def.chassis);
        let long = self.models[body].extent().0.x * 2.0;
        if air {
            for (weapon, at) in weapons.iter().zip(&places) {
                if let Some((name, half)) = round_name(*weapon) {
                    on.push((name, *at, (half * 0.6).min(long * 0.11)));
                }
            }
        }
        on.iter().for_each(|(name, ..)| self.need(name));
        let hands: Vec<Model> = if look.person {
            weapons
                .iter()
                .take(3)
                .enumerate()
                .map(|(i, w)| in_hand(*w, i))
                .collect()
        } else {
            Vec::new()
        };
        let mut parts = vec![Part {
            model: &self.models[body],
            frame: usize::from(look.person && !weapons.is_empty()),
            at: Vec3::ZERO,
            by: 1.0,
        }];
        for (name, at, half) in &on {
            let model = &self.models[name];
            let by = if *half > 0.0 {
                half / (model.size() * 0.5)
            } else {
                1.0
            };
            let (at, by) = (*at, by);
            parts.push(Part {
                model,
                frame: 0,
                at,
                by,
            });
        }
        parts.extend(hands.iter().map(|model| Part {
            model,
            frame: 0,
            at: Vec3::ZERO,
            by: 1.0,
        }));

        // The viewer stands at `eye`; the picture has `right` and `up`.
        let pitch: f32 = match (def.domain, look.person) {
            (_, true) => 0.1,
            (Domain::Land, _) => 0.42,
            (Domain::Air, _) => 0.5,
            _ => 0.38,
        };
        let (s, c) = wish.yaw.sin_cos();
        let eye = vec3(s * pitch.cos(), pitch.sin(), c * pitch.cos());
        let right = vec3(c, 0.0, -s);
        let up = eye.cross(right);
        let view = Mat3::from_cols(right, up, eye).transpose();

        let size = wish.size.pixels().as_vec2();
        let points = || {
            parts.iter().flat_map(|p| {
                let frame = &p.model.frames[p.frame.min(p.model.frames.len() - 1)];
                frame.iter().map(|v| v.0 * p.by + p.at)
            })
        };
        let (lo, hi) = points().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let mut middle = (lo + hi) * 0.5;
        let scale = if wish.size == Size::Large {
            // It keeps its size while it turns.
            let wide = points()
                .map(|p| vec2(p.x - middle.x, p.z - middle.z).length())
                .fold(0.0, f32::max);
            let high = (hi.y - lo.y) * 0.5 * pitch.cos() + wide * pitch.sin();
            (size.x * 0.46 / wide).min(size.y * 0.47 / high)
        } else {
            let (mut a, mut b) = (Vec3::MAX, Vec3::MIN);
            for p in points() {
                let p = view * p;
                (a, b) = (a.min(p), b.max(p));
            }
            if look.person {
                // Head and arms: a whole man would be too small to tell one from the other.
                (a.y, a.x, b.x) = (b.y - 0.95, a.x.min(-0.6), b.x.max(0.6));
            }
            middle = view.transpose() * ((a + b) * 0.5);
            let half = (b - a) * 0.5;
            (size.x * 0.48 / half.x).min(size.y * 0.48 / half.y)
        };
        let onto = |p: Vec3| {
            let p = view * (p - middle) * scale;
            vec3(size.x * 0.5 + p.x, size.y * 0.5 - p.y, p.z)
        };

        let mut triangles = Vec::new();
        let finer = Vec3::splat(FINER as f32);
        for p in &parts {
            let frame = &p.model.frames[p.frame.min(p.model.frames.len() - 1)];
            let texture = p.model.texture.as_ref().and_then(|t| self.textures.get(t));
            let corner = |i: u32| {
                let (at, normal) = frame[i as usize];
                Corner {
                    at: onto(at * p.by + p.at) * finer,
                    normal: view * normal,
                    paint: p.model.paint[i as usize],
                }
            };
            for t in p.model.indices.chunks_exact(3) {
                triangles.push(Triangle {
                    corners: [corner(t[0]), corner(t[1]), corner(t[2])],
                    texture,
                    cutout: p.model.cutout,
                });
            }
        }
        let image = fill(&triangles, wish.size.pixels());
        let spots = spots(&def, &places, (lo, hi), wish.slots);
        Portrait {
            wish,
            image,
            // A number must not hang over the edge.
            spots: spots
                .into_iter()
                .map(|p| (onto(p).truncate() / size).clamp(Vec2::splat(0.05), Vec2::splat(0.95)))
                .collect(),
        }
    }
}

/// Paints the triangles, rows of them at the same time.
fn fill(triangles: &[Triangle], size: UVec2) -> Image {
    const BAND: usize = 24;
    let (wide, high) = (size.x as usize * FINER, size.y as usize * FINER);
    let mut fine = vec![Vec4::ZERO; wide * high];
    fine.par_chunks_mut(wide * BAND)
        .enumerate()
        .for_each(|(band, texels)| {
            let first = band * BAND;
            let rows = texels.len() / wide;
            let mut near = vec![f32::MIN; texels.len()];
            for t in triangles {
                let [a, b, c] = t.corners.map(|c| c.at);
                let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
                if hi.y < first as f32
                    || lo.y > (first + rows) as f32
                    || hi.x < 0.0
                    || lo.x > wide as f32
                {
                    continue;
                }
                let area = (b - a).truncate().perp_dot((c - a).truncate());
                if area.abs() < 1e-6 {
                    continue;
                }
                let within = |v: f32, most: usize| (v.max(0.0) as usize).min(most);
                let from = within(lo.y - first as f32, rows);
                let to = within((hi.y - first as f32).ceil(), rows);
                for y in from..to {
                    for x in within(lo.x, wide)..within(hi.x.ceil(), wide) {
                        let p = vec2(x as f32 + 0.5, (y + first) as f32 + 0.5);
                        let share = |a: Vec3, b: Vec3| {
                            (b.truncate() - a.truncate()).perp_dot(p - a.truncate()) / area
                        };
                        let w = vec3(share(b, c), share(c, a), share(a, b));
                        if w.min_element() < 0.0 {
                            continue;
                        }
                        let depth = w.dot(vec3(a.z, b.z, c.z));
                        let i = y * wide + x;
                        if depth <= near[i] {
                            continue;
                        }
                        if let Some(color) = shade(t, w) {
                            near[i] = depth;
                            texels[i] = color.extend(1.0);
                        }
                    }
                }
            }
        });
    let few = (FINER * FINER) as f32;
    let shown = |v: f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8;
    let data = (0..size.x as usize * size.y as usize).flat_map(|i| {
        let (x, y) = (i % size.x as usize * FINER, i / size.x as usize * FINER);
        let mut sum = Vec4::ZERO;
        for dy in 0..FINER {
            for dx in 0..FINER {
                sum += fine[(y + dy) * wide + x + dx];
            }
        }
        let color = sum.truncate() / sum.w.max(1.0);
        let alpha = (sum.w / few * 255.0 + 0.5) as u8;
        [shown(color.x), shown(color.y), shown(color.z), alpha]
    });
    Image::new(
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data.collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    )
}

/// The light a place of a triangle sends to the viewer; nothing where the texture has a hole.
fn shade(t: &Triangle, w: Vec3) -> Option<Vec3> {
    let [a, b, c] = &t.corners;
    let mean = |of: fn(&Corner) -> f32| w.dot(vec3(of(a), of(b), of(c)));
    let mix = |of: fn(&Corner) -> Vec3| of(a) * w.x + of(b) * w.y + of(c) * w.z;
    let owner = COLORS[0];
    let mut color = mix(|c| c.paint.color);
    if let Some(texture) = t.texture {
        let uv = a.paint.uv * w.x + b.paint.uv * w.y + c.paint.uv * w.z;
        let texel = texture.at(uv);
        if t.cutout {
            if texel.w < 0.5 {
                return None;
            }
            color *= texel.truncate();
        } else {
            let own = texel.truncate();
            let light = vec3(own.x.sqrt(), own.y.sqrt(), own.z.sqrt());
            let light = (0.55 + light.dot(vec3(0.2126, 0.7152, 0.0722))).min(1.3);
            color = (color * own).lerp(owner * light * light, texel.w);
        }
    } else if a.paint.team {
        color *= owner;
    }
    let mut normal = mix(|c| c.normal).normalize_or(Vec3::Z);
    if normal.z < 0.0 {
        normal = -normal;
    }
    // The light comes over the viewer's left shoulder, whichever way the unit is turned.
    let sun = vec3(-0.42, 0.72, 0.55);
    let open = mean(|c| c.paint.open);
    let gloss = 1.0 - mean(|c| c.paint.rough);
    let lit = 0.55 * open * (0.75 + 0.25 * normal.y) + 2.1 * normal.dot(sun).max(0.0);
    let shine = normal.dot((sun + Vec3::Z).normalize()).max(0.0).powf(24.0) * gloss;
    Some(color * lit + Vec3::splat(shine * 0.35))
}

/// Under the wings of aircraft, and along the hull of submarines: where each weapon hangs.
fn places(chassis: Chassis) -> Vec<Vec3> {
    use Chassis::*;
    // Pairs to both sides, and then those in the middle.
    let (pairs, middle): (&[[f32; 3]], &[[f32; 2]]) = match chassis {
        Drone => (&[[0.0, 0.2, 0.32]], &[]),
        CargoDrone => (&[[0.0, 0.2, 0.32]], &[[0.0, 0.15]]),
        CargoHelicopter => (&[[3.0, 0.9, 1.7], [-3.0, 0.9, 1.7]], &[]),
        Vtol => (&[[0.3, 0.6, 1.9], [0.3, 1.2, 2.7]], &[[4.6, 0.3]]),
        LoiterDrone => (&[[-0.3, 0.35, 0.45]], &[]),
        GlideDrone => (&[[0.41, 1.94, 4.52]], &[[0.1, 0.7]]),
        LightFighter => (&[[-2.32, 0.56, 1.95]], &[]),
        Jet => (&[[-1.71, 1.31, 1.91], [-2.14, 1.31, 2.77]], &[]),
        HeavyFighter => (&[[-2.5, 0.69, 2.59], [-3.06, 0.99, 3.75]], &[]),
        AdvancedFighter => (&[[-4.58, 1.03, 3.27], [-3.88, 1.03, 4.74]], &[]),
        LightAttack => (&[[-0.79, 1.57, 2.62]], &[[0.0, 0.01]]),
        ArmoredAttack => (&[[-0.23, 0.85, 3.94]], &[[0.0, 0.35]]),
        StrikeJet => (&[[-2.76, 2.14, 3.85], [-2.76, 2.13, 5.58]], &[]),
        HeavyBomber => (&[[2.18, 1.82, 5.25], [0.0, 1.58, 8.74]], &[[0.0, 0.19]]),
        StealthBomber => (&[[0.5, 0.1, 2.4], [-0.5, 0.2, 6.0]], &[[0.0, 0.0]]),
        Awacs => (
            &[[-1.63, 2.65, 4.79], [-1.63, 0.3, 7.19], [-4.3, 2.65, 9.58]],
            &[],
        ),
        CargoPlane => (
            &[[1.2, 3.59, 3.0], [0.91, 3.66, 4.5], [0.91, 3.73, 6.0]],
            &[],
        ),
        SubDrone => (&[], &[[5.26, -0.3]]),
        Submarine => (&[], &[[15.8, 0.0], [-4.77, 0.5], [-9.17, 0.26]]),
        MissileSub => (&[], &[[21.07, -0.99], [-6.3, 0.6], [-12.14, 0.4]]),
        _ => (&[], &[]),
    };
    let both = pairs
        .iter()
        .flat_map(|[x, y, z]| [vec3(*x, *y, *z), vec3(*x, *y, -*z)]);
    both.chain(middle.iter().map(|[x, y]| vec3(*x, *y, 0.0)))
        .collect()
}

/// A spot for the number of each place for a weapon.
fn spots(def: &UnitDef, places: &[Vec3], (lo, hi): (Vec3, Vec3), slots: usize) -> Vec<Vec3> {
    let seats = looks::seats(looks::body(def));
    let known: Vec<Vec3> = if def.class == Class::Human {
        (0..3).map(|i| hold(i).1).collect()
    } else if places.is_empty() {
        seats
    } else {
        places.to_vec()
    };
    // Where there is no turret for it, along the hull.
    let along = |i: usize| {
        let share = 0.78 - 0.22 * i as f32;
        vec3(
            lo.x + (hi.x - lo.x) * share,
            lo.y + (hi.y - lo.y) * 0.45,
            hi.z * 0.9,
        )
    };
    (0..slots)
        .map(|i| known.get(i).copied().unwrap_or_else(|| along(i)))
        .collect()
}

/// How a soldier has his weapons: the first in his hands, the others across his back.
fn hold(place: usize) -> (Mat3, Vec3) {
    if place == 0 {
        return (Mat3::IDENTITY, vec3(0.28, 1.39, 0.14));
    }
    let (side, far) = if place == 1 {
        (0.5, 0.24)
    } else {
        (-0.5, 0.33)
    };
    let back = vec3(-0.76, 0.0, -0.65);
    let out = Vec3::Y.cross(back);
    let along = vec3(out.x * side, 1.0, out.z * side).normalize();
    let at = vec3(back.x * far, 1.18, back.z * far);
    (Mat3::from_cols(along, back, along.cross(back)), at)
}

/// The game has no models of what soldiers carry, so they are put together here from boxes and tubes. They point
/// along x, with the grip at 0.
fn in_hand(weapon: Weapon, place: usize) -> Model {
    const BLACK: Vec3 = Vec3::new(0.045, 0.05, 0.055);
    const STEEL: Vec3 = Vec3::new(0.07, 0.085, 0.05);
    const GREEN: Vec3 = Vec3::new(0.16, 0.17, 0.12);
    const YELLOW: Vec3 = Vec3::new(0.5, 0.42, 0.16);
    let mut model = Model {
        frames: vec![Vec::new()],
        ..Model::default()
    };
    let (turn, shift) = hold(place);
    let mut face = |corners: [Vec3; 4], normals: [Vec3; 4], color: Vec3| {
        let first = model.paint.len() as u32;
        for (at, normal) in corners.into_iter().zip(normals) {
            model.frames[0].push((turn * at + shift, turn * normal));
            model.paint.push(Paint::new(color, false));
        }
        model.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    };
    let mut block = |at: [f32; 3], size: [f32; 3], color: Vec3| {
        let (at, half) = (Vec3::from(at), Vec3::from(size) * 0.5);
        for axis in 0..3 {
            for side in [-1.0, 1.0] {
                let (mut n, mut u, mut v) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
                (n[axis], u[(axis + 1) % 3], v[(axis + 2) % 3]) = (side, 1.0, 1.0);
                let corner = |a: f32, b: f32| at + (n + u * a + v * b) * half;
                let corners = [
                    corner(-1.0, -1.0),
                    corner(1.0, -1.0),
                    corner(1.0, 1.0),
                    corner(-1.0, 1.0),
                ];
                face(corners, [n; 4], color);
            }
        }
    };
    let blocks: &[([f32; 3], [f32; 3], Vec3)] = match weapon {
        Weapon::Rifle => &[
            ([0.02, 0.02, 0.0], [0.34, 0.07, 0.045], STEEL),
            ([0.27, 0.02, 0.0], [0.2, 0.05, 0.05], BLACK),
            ([-0.2, 0.0, 0.0], [0.18, 0.08, 0.04], STEEL),
            ([0.1, -0.08, 0.0], [0.05, 0.13, 0.03], BLACK),
            ([0.0, -0.06, 0.0], [0.035, 0.09, 0.03], BLACK),
        ],
        Weapon::MachineGun => &[
            ([0.03, 0.02, 0.0], [0.42, 0.1, 0.07], BLACK),
            ([-0.26, 0.0, 0.0], [0.2, 0.1, 0.05], STEEL),
            ([0.08, -0.12, 0.0], [0.16, 0.16, 0.11], STEEL),
            ([0.55, -0.08, 0.06], [0.02, 0.22, 0.02], BLACK),
            ([0.55, -0.08, -0.06], [0.02, 0.22, 0.02], BLACK),
        ],
        Weapon::Sniper => &[
            ([0.02, 0.0, 0.0], [0.4, 0.07, 0.045], STEEL),
            ([-0.27, -0.01, 0.0], [0.24, 0.1, 0.045], STEEL),
            ([0.06, 0.07, 0.0], [0.03, 0.05, 0.02], BLACK),
            ([0.08, -0.07, 0.0], [0.07, 0.08, 0.03], BLACK),
        ],
        Weapon::Grenades => &[
            ([-0.02, 0.02, 0.0], [0.26, 0.08, 0.06], STEEL),
            ([-0.24, 0.0, 0.0], [0.2, 0.09, 0.045], STEEL),
            ([-0.04, -0.08, 0.0], [0.035, 0.1, 0.035], BLACK),
        ],
        Weapon::AntiTank => &[
            ([0.04, 0.02, 0.0], [0.05, 0.18, 0.045], BLACK),
            ([0.08, 0.18, -0.11], [0.16, 0.09, 0.07], BLACK),
            ([0.24, 0.02, 0.0], [0.04, 0.16, 0.04], BLACK),
        ],
        Weapon::Manpads => &[
            ([0.06, 0.05, 0.0], [0.2, 0.12, 0.06], STEEL),
            ([0.0, -0.03, 0.0], [0.04, 0.12, 0.04], BLACK),
            ([0.12, 0.25, 0.0], [0.12, 0.05, 0.03], BLACK),
        ],
        Weapon::Mortar => &[
            ([-0.4, 0.03, 0.0], [0.03, 0.26, 0.26], STEEL),
            ([0.38, -0.06, 0.07], [0.02, 0.24, 0.02], BLACK),
            ([0.38, -0.06, -0.07], [0.02, 0.24, 0.02], BLACK),
        ],
        _ => &[],
    };
    blocks
        .iter()
        .for_each(|(at, size, color)| block(*at, *size, *color));
    // Tubes: from where to where, how high, how thick at both ends.
    let tubes: &[([f32; 5], Vec3)] = match weapon {
        Weapon::Rifle => &[
            ([0.18, 0.52, 0.03, 0.013, 0.013], BLACK),
            ([-0.03, 0.13, 0.085, 0.02, 0.02], BLACK),
        ],
        Weapon::MachineGun => &[
            ([0.22, 0.72, 0.03, 0.02, 0.02], BLACK),
            ([0.24, 0.5, 0.03, 0.032, 0.032], STEEL),
        ],
        Weapon::Sniper => &[
            ([0.2, 0.95, 0.03, 0.014, 0.014], BLACK),
            ([0.95, 1.04, 0.03, 0.026, 0.026], BLACK),
            ([-0.08, 0.2, 0.105, 0.027, 0.027], BLACK),
        ],
        Weapon::Grenades => &[
            ([0.06, 0.22, -0.01, 0.075, 0.075], BLACK),
            ([0.2, 0.5, 0.03, 0.036, 0.036], STEEL),
        ],
        Weapon::AntiTank => &[
            ([-0.62, 0.5, 0.17, 0.07, 0.07], GREEN),
            ([0.5, 0.6, 0.17, 0.07, 0.1], STEEL),
            ([-0.74, -0.62, 0.17, 0.1, 0.07], STEEL),
            ([0.3, 0.34, 0.17, 0.078, 0.078], YELLOW),
        ],
        Weapon::Manpads => &[
            ([-0.75, 0.72, 0.17, 0.042, 0.042], GREEN),
            ([0.72, 0.78, 0.17, 0.058, 0.058], BLACK),
            ([-0.8, -0.75, 0.17, 0.055, 0.055], BLACK),
        ],
        Weapon::Mortar => &[
            ([-0.3, 0.75, 0.03, 0.05, 0.05], STEEL),
            ([0.75, 0.8, 0.03, 0.062, 0.062], BLACK),
            ([-0.38, -0.3, 0.03, 0.075, 0.075], BLACK),
        ],
        Weapon::MineLayer => &[
            ([0.09, 0.16, 0.0, 0.15, 0.15], GREEN),
            ([0.165, 0.235, 0.0, 0.15, 0.15], STEEL),
            ([0.235, 0.26, 0.0, 0.055, 0.055], YELLOW),
        ],
        _ => &[],
    };
    const SIDES: usize = 14;
    for ([from, to, high, a, b], color) in tubes {
        for i in 0..SIDES {
            let ray = |i: usize| {
                let (s, c) = (i as f32 / SIDES as f32 * std::f32::consts::TAU).sin_cos();
                vec3(0.0, c, s)
            };
            let (n, m) = (ray(i), ray(i + 1));
            let at = |x: f32, r: f32, n: Vec3| vec3(x, *high, 0.0) + n * r;
            face(
                [
                    at(*from, *a, n),
                    at(*to, *b, n),
                    at(*to, *b, m),
                    at(*from, *a, m),
                ],
                [n, n, m, m],
                *color,
            );
            for (x, r, way) in [(*from, *a, -Vec3::X), (*to, *b, Vec3::X)] {
                let middle = vec3(x, *high, 0.0);
                face([middle, at(x, r, n), at(x, r, m), middle], [way; 4], *color);
            }
        }
    }
    model
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::units::Category;

    /// Every chassis has something to show, and all spots lie in the picture. With `PORTRAITS` set to a folder the
    /// pictures are written there.
    #[test]
    fn all_units_can_be_painted() {
        let mut store = Store::default();
        for chassis in Category::ALL.iter().flat_map(|c| c.rows()) {
            let mut design = Design::bare(*chassis);
            let list = crate::sim::designs::weapons(*chassis);
            let slots = design.room().0;
            (0..slots).for_each(|i| {
                if !list.is_empty() {
                    design.arm(list[(i * 2 + 1) % list.len()]);
                }
            });
            for size in [Size::Small, Size::Large] {
                let picture = store.paint(Wish {
                    design,
                    size,
                    yaw: 0.7,
                    slots,
                });
                let data = picture.image.data.as_ref().expect("texels");
                let seen = data.chunks_exact(4).filter(|t| t[3] > 0).count();
                let share = seen as f32 * 4.0 / data.len() as f32;
                assert!(share > 0.03, "{chassis:?} fills only {share}");
                assert_eq!(picture.spots.len(), slots);
                if size == Size::Large {
                    let inside = |s: &Vec2| s.min_element() > 0.0 && s.max_element() < 1.0;
                    assert!(picture.spots.iter().all(inside), "{chassis:?}");
                }
                if let Ok(folder) = std::env::var("PORTRAITS") {
                    let pixels = size.pixels();
                    let mut file = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", pixels.x, pixels.y).into_bytes();
                    file.extend(data);
                    std::fs::write(format!("{folder}/{size:?}-{chassis:?}.pam"), file).unwrap();
                }
            }
        }
    }
}
