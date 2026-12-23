//! Height of the land, and which ground can be walked on.

use super::frame::Frame;
use super::pit::Pit;
use crate::nav::grid::{self, Bits, CHUNK, Shape};
use bevy::math::{IVec2, Vec2, Vec3, ivec2, vec2};
use rayon::prelude::*;
use std::sync::Arc;

/// Metres between two heights.
pub const STEP: i32 = 4;
/// Land units climb up to this slope, 50°.
const STEEP: f32 = 1.19;
/// How far around a levelled place the slopes may go.
pub const FLATTEN_REACH: f32 = 60.0;
/// Deepest water they cross, in metres.
const FORD: f32 = 0.6;

#[derive(Clone)]
pub struct Terrain {
    /// Steps along a side; there is one height more.
    pub steps: i32,
    heights: Vec<f32>,
    /// Heights before anybody dug.
    natural: Arc<[f32]>,
    flat: bool,
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed;
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Gradient noise, about -1 to 1.
fn noise(p: Vec2, seed: u32) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let c = cell.as_ivec2();
    let slope = |dx: i32, dy: i32| {
        let turn = hash(c.x + dx, c.y + dy, seed) * std::f32::consts::TAU;
        Vec2::from_angle(turn).dot(f - vec2(dx as f32, dy as f32))
    };
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let top = slope(0, 0) + (slope(1, 0) - slope(0, 0)) * u.x;
    let bottom = slope(0, 1) + (slope(1, 1) - slope(0, 1)) * u.x;
    (top + (bottom - top) * u.y) * 1.5
}

fn layers(p: Vec2, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut size, mut at) = (0.0, 0.5, p);
    for i in 0..octaves {
        sum += noise(at, seed + i) * size;
        size *= 0.5;
        at = Vec2::from_angle(0.6).rotate(at) * 2.03 + 17.3;
    }
    sum
}

/// Sharp crests, 0 to 1.
fn ridges(p: Vec2, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut size, mut at, mut carry) = (0.0, 0.5, p, 1.0);
    for i in 0..octaves {
        let crest = 1.0 - noise(at, seed + i).abs();
        let crest = crest * crest * carry;
        sum += crest * size;
        carry = crest.clamp(0.0, 1.0);
        size *= 0.5;
        at = Vec2::from_angle(0.9).rotate(at) * 2.07 + 9.1;
    }
    sum
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn distance_to_line(p: Vec2, line: &[Vec2]) -> f32 {
    line.windows(2)
        .map(|w| {
            let way = w[1] - w[0];
            let t = ((p - w[0]).dot(way) / way.length_squared()).clamp(0.0, 1.0);
            p.distance(w[0] + way * t)
        })
        .fold(f32::MAX, f32::min)
}

impl Terrain {
    pub fn flat(chunks: IVec2) -> Self {
        Self {
            steps: chunks.x * CHUNK / STEP,
            heights: Vec::new(),
            natural: Arc::new([]),
            flat: true,
        }
    }

    /// Hills, a mountain chain between the two bases with passes through it, and lakes at height 0. Around the
    /// middle, `field` metres are open country.
    pub fn generate(chunks: IVec2, bases: &[Vec2], field: f32, seed: u32) -> Self {
        let steps = chunks.x * CHUNK / STEP;
        let size = (chunks.x * CHUNK) as f32;
        // Valleys that surely lead from one base to the other.
        let mut roads: Vec<Vec<Vec2>> = Vec::new();
        if let [a, b, ..] = bases {
            let side = (*b - *a).perp() * 0.5;
            for bow in [-0.62, 0.0, 0.62] {
                roads.push(
                    (0..=16)
                        .map(|i| {
                            let t = i as f32 / 16.0;
                            let out = (t * std::f32::consts::PI).sin();
                            let wave = (t * 15.0 + bow * 9.0).sin() * 70.0 * out;
                            a.lerp(*b, t) + side * bow * out + side.normalize() * wave
                        })
                        .collect(),
                );
            }
        }
        let height = |p: Vec2| {
            let warp = vec2(
                layers(p / 900.0, 3, seed + 50),
                layers(p / 900.0 + 40.0, 3, seed + 60),
            );
            let q = p + warp * 260.0;
            let hills = layers(q / 1100.0, 6, seed) * 85.0 + 14.0;
            let along = if let [a, b, ..] = bases {
                // The chain runs across the way between the bases.
                let middle = (*a + *b) * 0.5;
                ((q - middle).dot((*b - *a).normalize()) / (size * 0.17)).abs()
            } else {
                0.0
            };
            let chain = (1.0 - smooth(0.35, 1.25, along))
                * smooth(-0.35, 0.35, layers(p / 1500.0, 2, seed + 9) + 0.2);
            let mountains = ridges(q / 780.0, 7, seed + 20).powf(1.6) * 420.0 * chain;
            let mut h = hills + mountains;
            // Lakes are wide and shallow at the shore.
            if h < 6.0 {
                h = 6.0 - (6.0 - h) * 0.6;
            }
            let nearest = roads
                .iter()
                .map(|r| distance_to_line(p, r))
                .fold(f32::MAX, f32::min);
            let valley = 9.0 + layers(p / 420.0, 3, seed + 70) * 9.0;
            h = valley.lerp_to(h, smooth(45.0, 330.0, nearest));
            let middle = p.distance(Vec2::splat(size * 0.5));
            h = valley.lerp_to(
                h,
                smooth(
                    field,
                    field + 420.0,
                    middle + 420.0 * f32::from(field == 0.0),
                ),
            );
            for base in bases {
                h = 9.0f32.lerp_to(h, smooth(210.0, 520.0, p.distance(*base)));
            }
            // The rim rises, so that the map has an end one can see.
            let rim = (p.min(Vec2::splat(size) - p)).min_element();
            h + (1.0 - smooth(0.0, 90.0, rim)) * 26.0
        };
        let side = steps + 1;
        let heights: Vec<f32> = (0..side * side)
            .into_par_iter()
            .map(|i| height(vec2((i % side) as f32, (i / side) as f32) * STEP as f32))
            .collect();
        Self {
            steps,
            natural: heights.as_slice().into(),
            heights,
            flat: false,
        }
    }

    /// Two coasts with the sea between them, which takes up two fifths of the width, and two islands in it. The
    /// land around the `bases` is level, and hills rise behind them.
    pub fn strait(chunks: IVec2, bases: &[Vec2], seed: u32) -> Self {
        let size = (chunks.x * CHUNK) as f32;
        Self::from_heights(chunks, |p| {
            let wave = |phase: f32| {
                let y = p.y + phase * 900.0;
                (y / 310.0).sin() * 90.0 + (y / 127.0).sin() * 40.0
            };
            let west = size * 0.29 + wave(0.0) - p.x;
            let east = p.x - size * 0.71 - wave(1.0);
            let island = |y: f32| {
                let way = p - vec2(size * 0.5, size * y);
                let bays = (way.to_angle() * 3.0 + y * 9.0).sin() * 40.0;
                size * 0.055 + bays - way.length()
            };
            // Metres from the shore, below 0 out at sea.
            let inland = west.max(east).max(island(0.27)).max(island(0.73));
            if inland < 0.0 {
                return (inland * 0.25).max(-24.0);
            }
            let beach = 8.0 * (1.0 - (-inland / 40.0).exp());
            let rough = layers(p / 900.0, 6, seed) * 90.0 + 30.0;
            let h = beach + rough.max(0.0) * smooth(200.0, 900.0, inland);
            bases.iter().fold(h, |h, base| {
                beach.lerp_to(h, smooth(330.0, 600.0, p.distance(*base)))
            })
        })
    }

    /// All of it has the same height.
    pub fn is_level(&self) -> bool {
        self.flat
    }

    pub fn at_step(&self, x: i32, y: i32) -> f32 {
        if self.flat {
            return 0.0;
        }
        let (x, y) = (x.clamp(0, self.steps), y.clamp(0, self.steps));
        self.heights[(y * (self.steps + 1) + x) as usize]
    }

    /// Land at this height everywhere, that can be dug into.
    pub fn plain(chunks: IVec2, height: f32) -> Self {
        let steps = chunks.x * CHUNK / STEP;
        let heights = vec![height; ((steps + 1) * (steps + 1)) as usize];
        Self {
            steps,
            natural: heights.as_slice().into(),
            heights,
            flat: false,
        }
    }

    /// Land with the height that `shape` gives for each place.
    pub fn from_heights(chunks: IVec2, shape: impl Fn(Vec2) -> f32 + Sync) -> Self {
        let mut land = Self::plain(chunks, 0.0);
        let side = land.steps + 1;
        let heights = land.heights.par_iter_mut().enumerate();
        heights.with_min_len(4096).for_each(|(i, height)| {
            let i = i as i32;
            *height = shape(ivec2(i % side, i / side).as_vec2() * STEP as f32);
        });
        land.natural = land.heights.as_slice().into();
        land
    }

    /// Metres that have been dug away here.
    pub fn dug(&self, x: i32, y: i32) -> f32 {
        if self.flat {
            return 0.0;
        }
        let i = (y.clamp(0, self.steps) * (self.steps + 1) + x.clamp(0, self.steps)) as usize;
        self.natural[i] - self.heights[i]
    }

    /// Water stands only where the land was low by nature; a pit stays dry, and so does what was filled up.
    pub fn is_wet(&self, x: i32, y: i32) -> bool {
        let height = self.at_step(x, y);
        height < 0.0 && height + self.dug(x, y) < 0.0
    }

    /// Gives the corners from `lo` to `hi` a new height. If this is how it stays, nothing tells afterwards that
    /// somebody has dug there.
    pub fn shape(&mut self, lo: IVec2, hi: IVec2, stays: bool, height: impl Fn(IVec2, f32) -> f32) {
        if self.flat {
            return;
        }
        let (lo, hi) = (lo.max(IVec2::ZERO), hi.min(IVec2::splat(self.steps)));
        let mut natural = stays.then(|| self.natural.to_vec());
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let i = (y * (self.steps + 1) + x) as usize;
                let new = height(ivec2(x, y), self.heights[i]);
                self.heights[i] = new;
                if let Some(natural) = &mut natural {
                    // No lake comes from digging.
                    natural[i] = if natural[i] < 0.0 { new } else { new.max(0.0) };
                }
            }
        }
        if let Some(natural) = natural {
            self.natural = natural.into();
        }
    }

    /// Takes the ground down to what the pit is by now.
    pub fn lower(&mut self, pit: &Pit) {
        if self.flat {
            return;
        }
        let lo = ((pit.at - pit.radius) / STEP as f32).floor().as_ivec2();
        let hi = ((pit.at + pit.radius) / STEP as f32).ceil().as_ivec2();
        for y in lo.y.max(0)..=hi.y.min(self.steps) {
            for x in lo.x.max(0)..=hi.x.min(self.steps) {
                let cut = pit.cut(ivec2(x, y).as_vec2() * STEP as f32);
                let i = (y * (self.steps + 1) + x) as usize;
                self.heights[i] = self.heights[i].min(self.natural[i] - cut);
            }
        }
    }

    /// Makes the ground under `pad` level at this height, with gentle slopes around it. What `keep` covers and
    /// what has been dug stays as it is.
    pub fn flatten(&mut self, pad: &Frame, height: f32, keep: &[Frame]) {
        /// Of the slopes around it, 25°.
        const BATTER: f32 = 0.466;
        if self.flat {
            return;
        }
        let step = STEP as f32;
        // The triangles that reach under the pad are level, too.
        let pad = pad.grown(step);
        let (min, max) = pad.grown(FLATTEN_REACH).bounds();
        let lo = (min / step).ceil().as_ivec2().max(IVec2::ZERO);
        let hi = (max / step).floor().as_ivec2();
        let hi = hi.min(IVec2::splat(self.steps));
        let natural = Arc::make_mut(&mut self.natural);
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let p = ivec2(x, y).as_vec2() * step;
                let away = pad.near(p).distance(p);
                let i = (y * (self.steps + 1) + x) as usize;
                let dug = natural[i] - self.heights[i];
                let kept = |k: &Frame| k.near(p).distance(p) < step;
                if away > FLATTEN_REACH || dug > 0.1 || (away > 0.01 && keep.iter().any(kept)) {
                    continue;
                }
                let give = away * BATTER;
                let to = self.heights[i].clamp(height - give, height + give);
                (self.heights[i], natural[i]) = (to, to + dug);
            }
        }
    }

    /// Lowest, mean and highest ground under it.
    pub fn relief(&self, pad: &Frame) -> [f32; 3] {
        let n = (pad.half / 4.0).ceil().as_ivec2();
        let (mut low, mut sum, mut high) = (f32::MAX, 0.0, f32::MIN);
        for y in -n.y..=n.y {
            for x in -n.x..=n.x {
                let p = pad.outer(pad.half * ivec2(x, y).as_vec2() / n.as_vec2());
                let height = self.height(p);
                (low, high) = (low.min(height), high.max(height));
                sum += height;
            }
        }
        [low, sum / ((2 * n.x + 1) * (2 * n.y + 1)) as f32, high]
    }

    /// Height of what one sees from above: the land or the water on it.
    pub fn top(&self, p: Vec2) -> f32 {
        let height = self.height(p);
        let q = (p / STEP as f32).round().as_ivec2();
        if height < 0.0 && self.is_wet(q.x, q.y) {
            0.0
        } else {
            height
        }
    }

    /// Height of the drawn surface, which is two triangles per step.
    pub fn height(&self, p: Vec2) -> f32 {
        if self.flat {
            return 0.0;
        }
        let q = (p / STEP as f32).clamp(Vec2::ZERO, Vec2::splat(self.steps as f32 - 0.001));
        let (x, y) = (q.x as i32, q.y as i32);
        let f = q - vec2(x as f32, y as f32);
        let row = (y * (self.steps + 1) + x) as usize;
        let below = row + self.steps as usize + 1;
        let (a, b) = (self.heights[row], self.heights[row + 1]);
        let (c, d) = (self.heights[below], self.heights[below + 1]);
        if f.x + f.y < 1.0 {
            a + (b - a) * f.x + (c - a) * f.y
        } else {
            d + (c - d) * (1.0 - f.x) + (b - d) * (1.0 - f.y)
        }
    }

    pub fn normal(&self, p: Vec2) -> Vec3 {
        let r = STEP as f32;
        Vec3::new(
            self.height(p - vec2(r, 0.0)) - self.height(p + vec2(r, 0.0)),
            2.0 * r,
            self.height(p - vec2(0.0, r)) - self.height(p + vec2(0.0, r)),
        )
        .normalize()
    }

    /// The step from this corner on has water in it that land units do not cross.
    fn drowns(&self, s: IVec2) -> bool {
        let lowest = [(0, 0), (1, 0), (0, 1), (1, 1)]
            .map(|(dx, dy)| self.at_step(s.x + dx, s.y + dy))
            .into_iter()
            .fold(f32::MAX, f32::min);
        lowest <= -FORD && self.dug(s.x, s.y) < 0.1
    }

    /// What ships cannot use of a chunk: all the ground that is too high for the water to stop land units, and
    /// the given footprints. So there is no strip along the shore that belongs to nobody.
    pub fn sea(&self, at: IVec2, shapes: &[Shape]) -> Option<Box<Bits>> {
        let mut bits = Some(Box::new([u64::MAX; grid::CELLS / 64]));
        if self.flat {
            return bits;
        }
        let per_chunk = CHUNK / STEP;
        for sy in 0..per_chunk {
            for sx in 0..per_chunk {
                if !self.drowns(at * per_chunk + ivec2(sx, sy)) {
                    continue;
                }
                for y in 0..STEP {
                    for x in 0..STEP {
                        let cell = ivec2(sx, sy) * STEP + ivec2(x, y);
                        let middle = (at * CHUNK + cell).as_vec2() + 0.5;
                        if self.height(middle) < -FORD {
                            grid::open(&mut bits, grid::index(cell.x, cell.y));
                        }
                    }
                }
            }
        }
        stamp(at, shapes, &mut bits);
        bits
    }

    /// Blocked ground of a chunk: cliffs, deep water and the given footprints.
    pub fn ground(&self, at: IVec2, shapes: &[Shape]) -> Option<Box<Bits>> {
        let mut bits = None;
        if !self.flat {
            let per_chunk = CHUNK / STEP;
            for sy in 0..per_chunk {
                for sx in 0..per_chunk {
                    let s = at * per_chunk + ivec2(sx, sy);
                    let corners = [(0, 0), (1, 0), (0, 1), (1, 1)]
                        .map(|(dx, dy)| self.at_step(s.x + dx, s.y + dy));
                    let [a, b, c, d] = corners;
                    let across = (b - a).abs().max((d - c).abs());
                    let down = (c - a).abs().max((d - b).abs());
                    let slope = vec2(across, down).length() / STEP as f32;
                    let steep = slope > STEEP;
                    let wet = self.drowns(s);
                    if !steep && !wet {
                        continue;
                    }
                    for y in 0..STEP {
                        for x in 0..STEP {
                            let cell = ivec2(sx, sy) * STEP + ivec2(x, y);
                            let middle = (at * CHUNK + cell).as_vec2() + 0.5;
                            if steep || (wet && self.height(middle) < -FORD) {
                                grid::block(&mut bits, grid::index(cell.x, cell.y));
                            }
                        }
                    }
                }
            }
        }
        stamp(at, shapes, &mut bits);
        bits
    }

    /// Where a ray from the camera meets the land.
    pub fn hit(&self, from: Vec3, way: Vec3) -> Option<Vec3> {
        let mut t = if from.y > 700.0 && way.y < 0.0 {
            (700.0 - from.y) / way.y
        } else {
            0.0
        };
        let mut last = t;
        for _ in 0..2000 {
            let p = from + way * t;
            let above = p.y - self.top(p.xz());
            if above <= 0.0 {
                let (mut lo, mut hi) = (last, t);
                for _ in 0..24 {
                    let middle = (lo + hi) * 0.5;
                    let q = from + way * middle;
                    if q.y > self.top(q.xz()) {
                        lo = middle
                    } else {
                        hi = middle
                    }
                }
                return Some(from + way * hi);
            }
            last = t;
            t += (above * 0.4).clamp(0.5, 200.0);
            if t > 60000.0 {
                break;
            }
        }
        None
    }
}

/// Blocks the cells of a chunk that lie under the shapes.
fn stamp(at: IVec2, shapes: &[Shape], bits: &mut Option<Box<Bits>>) {
    let lo = (at * CHUNK).as_vec2();
    let hi = lo + CHUNK as f32;
    for shape in shapes {
        let (min, max) = shape.bounds();
        if min.cmplt(hi).all() && max.cmpgt(lo).all() {
            shape.stamp(at, bits);
        }
    }
}

use bevy::math::Vec3Swizzles;

trait LerpTo {
    fn lerp_to(self, to: f32, t: f32) -> f32;
}

impl LerpTo for f32 {
    fn lerp_to(self, to: f32, t: f32) -> f32 {
        self + (to - self) * t
    }
}
