//! Height of the land, and which ground can be walked on.

use super::frame::Frame;
use super::pit::Pit;
use super::relief::{Lane, nearest_lane, toward};
use super::riches::Riches;
use crate::nav::grid::{self, Bits, CHUNK, Shape};
use crate::same::{self, Same, SameAngle};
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
pub const FORD: f32 = 0.6;

/// Steps along the side of a tile in which roofs, trees and the picture of the land are kept.
pub const TILE: i32 = 64;

/// Steps along the side of a piece, and heights: those on the edge are in both pieces, so that everything about one
/// step is found in one of them. Larger ones would be too large for what gives small bits of memory quickly.
const PIECE: i32 = 32;
const ROW: usize = PIECE as usize + 1;
type Piece = [f32; ROW * ROW];
/// Pieces along the side of a group.
const GROUP: i32 = 16;
const PER_GROUP: usize = (GROUP * GROUP) as usize;

/// Heights now, and those before anybody dug.
#[derive(Clone)]
struct Group {
    heights: [Arc<Piece>; PER_GROUP],
    natural: [Arc<Piece>; PER_GROUP],
}

/// The land is kept in pieces that copies share, so whoever digs copies only the pieces he digs in; and these in
/// groups, so that he does not even copy the list of all pieces.
#[derive(Clone)]
pub struct Terrain {
    /// Steps along each side; there is one height more.
    pub steps: IVec2,
    /// Pieces along each side, and groups along the first.
    across: IVec2,
    groups_across: i32,
    groups: Vec<Arc<Group>>,
    flat: bool,
    pub cover: Arc<Cover>,
    /// Oil and ore in the ground.
    pub riches: Arc<Riches>,
}

/// Heights of each piece, and those before anybody dug if they are others.
#[derive(serde::Serialize)]
struct Pieces<'a>(
    #[serde(serialize_with = "super::sums::many")] Vec<(&'a [f32], Option<&'a [f32]>)>,
);

impl serde::Serialize for Terrain {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        // What is not looked at follows from the rest.
        let Self {
            steps,
            across: _,
            groups_across: _,
            groups,
            flat,
            cover,
            riches,
        } = self;
        let pieces = groups.iter();
        let pieces = pieces.flat_map(|g| g.heights.iter().zip(&g.natural));
        // Most of the land is as it was made, and shares both.
        let pieces = pieces.map(|(now, natural)| {
            let dug = !Arc::ptr_eq(now, natural) && now != natural;
            (&now[..], dug.then_some(&natural[..]))
        });
        let pieces = Pieces(pieces.collect());
        (steps, flat, pieces, cover, riches).serialize(to)
    }
}

/// What grows on the land; only the picture shows it.
#[derive(Default, serde::Serialize)]
pub struct Cover {
    /// Cells of `COVER` metres along each side, and how dense the forest is in each.
    pub across: IVec2,
    pub forest: Vec<u8>,
    /// The climate in each cell (see `Terrain::clime`), or once for all of them.
    pub clime: Vec<[u8; 3]>,
}

pub const COVER: f32 = 32.0;

impl Cover {
    /// The four cells around a place, and where it lies between them.
    fn around(&self, p: Vec2) -> ([usize; 4], Vec2) {
        let q = (p / COVER - 0.5).clamp(Vec2::ZERO, self.across.as_vec2() - 1.0);
        let c = q.as_ivec2();
        let cells = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| {
            let c = (c + ivec2(dx, dy)).min(self.across - 1);
            (c.y * self.across.x + c.x) as usize
        });
        (cells, q.fract())
    }
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed;
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Which way the noise rises at the four corners of a cell.
#[derive(Clone, Copy)]
struct Corners {
    cell: IVec2,
    way: [Vec2; 4],
}

impl Corners {
    fn new(cell: IVec2, seed: u32) -> Self {
        let way = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| {
            let turn = hash(cell.x + dx, cell.y + dy, seed) * std::f32::consts::TAU;
            same::from_angle(turn)
        });
        Self { cell, way }
    }

    /// The noise at this place of the cell.
    fn at(&self, f: Vec2) -> f32 {
        let [a, b, c, d] = self.way;
        let (a, b) = (a.dot(f), b.dot(f - Vec2::X));
        let (c, d) = (c.dot(f - Vec2::Y), d.dot(f - Vec2::ONE));
        let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
        let top = a + (b - a) * u.x;
        let bottom = c + (d - c) * u.x;
        (top + (bottom - top) * u.y) * 1.5
    }
}

/// Gradient noise, about -1 to 1.
fn noise(p: Vec2, seed: u32) -> f32 {
    let cell = p.floor();
    Corners::new(cell.as_ivec2(), seed).at(p - cell)
}

pub(super) fn layers(p: Vec2, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut size, mut at) = (0.0, 0.5, p);
    let turn = same::from_angle(0.6);
    for i in 0..octaves {
        sum += noise(at, seed.wrapping_add(i)) * size;
        size *= 0.5;
        at = turn.rotate(at) * 2.03 + 17.3;
    }
    sum
}

/// The same as `layers` for many places close to each other: what is known of the last place is kept.
pub(super) struct Layers<const N: usize> {
    seed: u32,
    turn: Vec2,
    last: [Corners; N],
}

impl<const N: usize> Layers<N> {
    pub fn new(seed: u32) -> Self {
        let last = std::array::from_fn(|i| Corners::new(IVec2::ZERO, seed.wrapping_add(i as u32)));
        let turn = same::from_angle(0.6);
        Self { seed, turn, last }
    }

    pub fn at(&mut self, p: Vec2) -> f32 {
        let (mut sum, mut size, mut at) = (0.0, 0.5, p);
        for (i, last) in self.last.iter_mut().enumerate() {
            let cell = at.floor();
            if last.cell != cell.as_ivec2() {
                *last = Corners::new(cell.as_ivec2(), self.seed.wrapping_add(i as u32));
            }
            sum += last.at(at - cell) * size;
            size *= 0.5;
            at = self.turn.rotate(at) * 2.03 + 17.3;
        }
        sum
    }
}

/// Sharp crests, 0 to 1.
pub(super) fn ridges(p: Vec2, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut size, mut at, mut carry) = (0.0, 0.5, p, 1.0);
    let turn = same::from_angle(0.9);
    for i in 0..octaves {
        let crest = 1.0 - noise(at, seed.wrapping_add(i)).abs();
        let crest = crest * crest * carry;
        sum += crest * size;
        carry = crest.clamp(0.0, 1.0);
        size *= 0.5;
        at = turn.rotate(at) * 2.07 + 9.1;
    }
    sum
}

pub(super) fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Terrain {
    pub fn flat(chunks: IVec2) -> Self {
        Self {
            steps: chunks * CHUNK / STEP,
            across: IVec2::ZERO,
            groups_across: 0,
            groups: Vec::new(),
            flat: true,
            cover: Arc::default(),
            riches: Arc::default(),
        }
    }

    /// Hills, a mountain chain between the two bases with passes through it, and lakes at height 0. Around the
    /// middle, `field` metres are open country.
    pub fn generate(chunks: IVec2, bases: &[Vec2], field: f32, seed: u32) -> Self {
        Self::from_heights(chunks, Self::hills(chunks, bases, field, seed))
    }

    /// The height of each place of that land.
    pub(super) fn hills(
        chunks: IVec2,
        bases: &[Vec2],
        field: f32,
        seed: u32,
    ) -> impl Fn(Vec2) -> f32 + Sync {
        let bases = bases.to_vec();
        let size = (chunks.x * CHUNK) as f32;
        // Valleys that surely lead from one base to the other.
        let mut roads: Vec<Lane> = Vec::new();
        if let [a, b, ..] = &bases[..] {
            let side = (*b - *a).perp() * 0.5;
            for bow in [-0.62, 0.0, 0.62] {
                roads.push(Lane::new(
                    (0..=16)
                        .map(|i| {
                            let t = i as f32 / 16.0;
                            let out = (t * std::f32::consts::PI).same_sin();
                            let wave = (t * 15.0 + bow * 9.0).same_sin() * 70.0 * out;
                            a.lerp(*b, t) + side * bow * out + side.normalize() * wave
                        })
                        .collect(),
                ));
            }
        }
        // Everybody else reaches them through the middle.
        for base in bases.iter().skip(2) {
            let way = toward(&bases, *base, Vec2::splat(size * 0.5)) - *base;
            let bow = |t: f32| {
                (t * std::f32::consts::PI).same_sin() * (t * 9.0 + base.x).same_sin() * 60.0
            };
            let place = |i: i32| {
                let t = i as f32 / 16.0;
                *base + way * t + way.perp().normalize() * bow(t)
            };
            roads.push(Lane::new((0..=16).map(place).collect()));
        }
        move |p: Vec2| {
            let warp = vec2(
                layers(p / 900.0, 3, seed + 50),
                layers(p / 900.0 + 40.0, 3, seed + 60),
            );
            let q = p + warp * 260.0;
            let hills = layers(q / 1100.0, 6, seed) * 85.0 + 14.0;
            let along = if let [a, b, ..] = &bases[..] {
                // The chain runs across the way between the bases.
                let middle = (*a + *b) * 0.5;
                ((q - middle).dot((*b - *a).normalize()) / (size * 0.17)).abs()
            } else {
                0.0
            };
            let chain = (1.0 - smooth(0.35, 1.25, along))
                * smooth(-0.35, 0.35, layers(p / 1500.0, 2, seed + 9) + 0.2);
            let mountains = ridges(q / 780.0, 7, seed + 20).same_powf(1.6) * 420.0 * chain;
            let mut h = hills + mountains;
            // Lakes are wide and shallow at the shore.
            if h < 6.0 {
                h = 6.0 - (6.0 - h) * 0.6;
            }
            let nearest = nearest_lane(&roads, p, 330.0);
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
            for base in &bases {
                h = 9.0f32.lerp_to(h, smooth(210.0, 520.0, p.distance(*base)));
            }
            // The rim rises, so that the map has an end one can see.
            let rim = (p.min(Vec2::splat(size) - p)).min_element();
            h + (1.0 - smooth(0.0, 90.0, rim)) * 26.0
        }
    }

    /// Two coasts with the sea between them, which takes up two fifths of the width, and two islands in it. The
    /// land around the `bases` is level, and hills rise behind them.
    pub fn strait(chunks: IVec2, bases: &[Vec2], seed: u32) -> Self {
        let size = (chunks.x * CHUNK) as f32;
        Self::from_heights(chunks, |p| {
            let wave = |phase: f32| {
                let y = p.y + phase * 900.0;
                (y / 310.0).same_sin() * 90.0 + (y / 127.0).same_sin() * 40.0
            };
            let west = size * 0.29 + wave(0.0) - p.x;
            let east = p.x - size * 0.71 - wave(1.0);
            let island = |y: f32| {
                let way = p - vec2(size * 0.5, size * y);
                let bays = (way.same_to_angle() * 3.0 + y * 9.0).same_sin() * 40.0;
                size * 0.055 + bays - way.length()
            };
            // Metres from the shore, below 0 out at sea.
            let inland = west.max(east).max(island(0.27)).max(island(0.73));
            if inland < 0.0 {
                return (inland * 0.25).max(-24.0);
            }
            let beach = 8.0 * (1.0 - (-inland / 40.0).same_exp());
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
        let (group, piece, i) = self.find(x, y);
        self.groups[group].heights[piece][i]
    }

    /// The group and piece with this corner and its place in there; places off the map count as on its edge.
    fn find(&self, x: i32, y: i32) -> (usize, usize, usize) {
        let at = ivec2(x, y).clamp(IVec2::ZERO, self.steps);
        let piece = (at / PIECE).min(self.across - 1);
        let d = at - piece * PIECE;
        let (group, piece) = self.locate(piece);
        (group, piece, d.y as usize * ROW + d.x as usize)
    }

    /// The group of a piece, and its place in there.
    fn locate(&self, piece: IVec2) -> (usize, usize) {
        let (group, d) = (piece / GROUP, piece % GROUP);
        (
            (group.y * self.groups_across + group.x) as usize,
            (d.y * GROUP + d.x) as usize,
        )
    }

    /// Land at this height everywhere, that can be dug into.
    pub fn plain(chunks: IVec2, height: f32) -> Self {
        let steps = chunks * CHUNK / STEP;
        let across = (steps + PIECE - 1) / PIECE;
        let groups = (across + GROUP - 1) / GROUP;
        let piece = Arc::new([height; ROW * ROW]);
        let all: [_; PER_GROUP] = std::array::from_fn(|_| piece.clone());
        let group = Arc::new(Group {
            natural: all.clone(),
            heights: all,
        });
        Self {
            steps,
            across,
            groups_across: groups.x,
            groups: vec![group; groups.element_product() as usize],
            flat: false,
            cover: Arc::default(),
            riches: Arc::default(),
        }
    }

    /// Land with the height that `shape` gives for each place.
    pub fn from_heights(chunks: IVec2, shape: impl Fn(Vec2) -> f32 + Sync) -> Self {
        Self::from_pieces(chunks, false, || |p| shape(p))
    }

    /// The same, where `shape` makes a new function for each piece, which may keep something from one place to the next.
    /// `half` asks it only for every other corner both ways, and those between are as high as the mean of their
    /// neighbours: a square map of 128 km has a thousand million corners.
    pub(super) fn from_pieces<F: FnMut(Vec2) -> f32>(
        chunks: IVec2,
        half: bool,
        shape: impl Fn() -> F + Sync,
    ) -> Self {
        let mut land = Self::plain(chunks, 0.0);
        let (across, groups) = (land.across, land.groups_across);
        let all = land.groups.par_iter_mut().enumerate();
        all.for_each(|(group, pieces)| {
            let first = ivec2(group as i32 % groups, group as i32 / groups) * GROUP;
            // Nobody else has it yet, or it is the empty one of all.
            let pieces = Arc::make_mut(pieces);
            let list = pieces.heights.par_iter_mut().enumerate();
            list.for_each(|(i, heights)| {
                let piece = first + ivec2(i as i32 % GROUP, i as i32 / GROUP);
                if piece.cmpge(across).any() {
                    return;
                }
                let mut shape = shape();
                let between = |i: usize| half && (i % ROW % 2 == 1 || i / ROW % 2 == 1);
                let mut new: Piece = std::array::from_fn(|i| {
                    if between(i) {
                        return 0.0;
                    }
                    let at = piece * PIECE + ivec2((i % ROW) as i32, (i / ROW) as i32);
                    shape(at.as_vec2() * STEP as f32)
                });
                for i in (0..ROW * ROW).filter(|i| between(*i)) {
                    let (x, y) = (i % ROW % 2, i / ROW % 2);
                    let near = [(0, 0), (x, 0), (0, y), (x, y)];
                    let sum: f32 = near
                        .iter()
                        .map(|(dx, dy)| new[i - x - y * ROW + (dx + dy * ROW) * 2])
                        .sum();
                    new[i] = sum / 4.0;
                }
                *heights = Arc::new(new);
            });
            // Pieces nobody has dug in are the same as by nature.
            pieces.natural = pieces.heights.clone();
        });
        land
    }

    /// Gives the corners from `lo` to `hi` new heights: now, and by nature.
    fn edit(&mut self, lo: IVec2, hi: IVec2, new: impl Fn(IVec2, f32, f32) -> (f32, f32)) {
        let (lo, hi) = (lo.max(IVec2::ZERO), hi.min(self.steps));
        if self.flat || lo.cmpgt(hi).any() {
            return;
        }
        // A corner on the edge of a piece is also the last one of the piece before.
        let first = (lo - 1).max(IVec2::ZERO) / PIECE;
        let last = (hi / PIECE).min(self.across - 1);
        for ty in first.y..=last.y {
            for tx in first.x..=last.x {
                let corner = ivec2(tx, ty) * PIECE;
                let (group, piece) = self.locate(ivec2(tx, ty));
                let group = Arc::make_mut(&mut self.groups[group]);
                let (heights, natural) = (&mut group.heights[piece], &mut group.natural[piece]);
                let (from, to) = (
                    (lo - corner).max(IVec2::ZERO),
                    (hi - corner).min(IVec2::splat(PIECE)),
                );
                for y in from.y..=to.y {
                    for x in from.x..=to.x {
                        let i = y as usize * ROW + x as usize;
                        let old = (heights[i], natural[i]);
                        let now = new(corner + ivec2(x, y), old.0, old.1);
                        if now.0 != old.0 {
                            Arc::make_mut(heights)[i] = now.0;
                        }
                        if now.1 != old.1 {
                            Arc::make_mut(natural)[i] = now.1;
                        }
                    }
                }
            }
        }
    }

    /// Metres that have been dug away here.
    pub fn dug(&self, x: i32, y: i32) -> f32 {
        if self.flat {
            return 0.0;
        }
        let (group, piece, i) = self.find(x, y);
        let group = &self.groups[group];
        group.natural[piece][i] - group.heights[piece][i]
    }

    /// Water stands only where the land was low by nature; a pit stays dry, and so does what was filled up.
    pub fn is_wet(&self, x: i32, y: i32) -> bool {
        let height = self.at_step(x, y);
        height < 0.0 && height + self.dug(x, y) < 0.0
    }

    /// Pieces that this land does not share with the other.
    #[cfg(test)]
    pub fn copied(&self, other: &Self) -> usize {
        let pieces = |land: &'_ Self| -> Vec<Arc<Piece>> {
            let all = land.groups.iter().flat_map(|g| &g.heights);
            all.cloned().collect()
        };
        let both = pieces(self).into_iter().zip(pieces(other));
        both.filter(|(a, b)| !Arc::ptr_eq(a, b)).count()
    }

    /// How many times larger than 4 km the map is, at least 1.
    pub fn scale(&self) -> f32 {
        (self.size().max_element() / 4096.0).max(1.0)
    }

    /// Metres along each side.
    pub fn size(&self) -> Vec2 {
        (self.steps * STEP).as_vec2()
    }

    /// How thick the wood is at this place, from 0 to 1.
    pub fn wood(&self, p: Vec2) -> f32 {
        let cover = &*self.cover;
        if cover.forest.is_empty() {
            return 0.0;
        }
        let (cells, f) = cover.around(p);
        let [a, b, c, d] = cells.map(|i| f32::from(cover.forest[i]) / 255.0);
        a.lerp_to(b, f.x).lerp_to(c.lerp_to(d, f.x), f.y)
    }

    /// The climate at this place, each from 0 to 1: how dry it is, how cold, and how much of the ground is lava and
    /// ash. All 0 is meadows and woods.
    pub fn clime(&self, p: Vec2) -> Vec3 {
        let cover = &*self.cover;
        let read = |c: [u8; 3]| Vec3::from(c.map(f32::from)) / 255.0;
        match cover.clime[..] {
            [] => Vec3::ZERO,
            [all] => read(all),
            _ => {
                let (cells, f) = cover.around(p);
                let [a, b, c, d] = cells.map(|i| read(cover.clime[i]));
                a.lerp(b, f.x).lerp(c.lerp(d, f.x), f.y)
            }
        }
    }

    /// Gives the corners from `lo` to `hi` a new height. If this is how it stays, nothing tells afterwards that
    /// somebody has dug there.
    pub fn shape(&mut self, lo: IVec2, hi: IVec2, stays: bool, height: impl Fn(IVec2, f32) -> f32) {
        self.edit(lo, hi, |at, old, natural| {
            let new = height(at, old);
            match (stays, natural < 0.0) {
                (false, _) => (new, natural),
                (true, true) => (new, new),
                // No lake comes from digging.
                (true, false) => (new, new.max(0.0)),
            }
        });
    }

    /// Takes the ground down to what the pit is by now.
    pub fn lower(&mut self, pit: &Pit) {
        let lo = ((pit.at - pit.radius) / STEP as f32).floor().as_ivec2();
        let hi = ((pit.at + pit.radius) / STEP as f32).ceil().as_ivec2();
        self.edit(lo, hi, |at, old, natural| {
            let cut = pit.cut(at.as_vec2() * STEP as f32);
            (old.min(natural - cut), natural)
        });
    }

    /// Blows a hole into dry ground, except where `stands` something. Says whether there is one now.
    pub fn crater(
        &mut self,
        middle: Vec2,
        radius: f32,
        depth: f32,
        stands: impl Fn(Vec2) -> bool,
    ) -> bool {
        let c = (middle / STEP as f32).round().as_ivec2();
        if self.flat || self.is_wet(c.x, c.y) {
            return false;
        }
        let lo = ((middle - radius) / STEP as f32).floor().as_ivec2();
        let hi = ((middle + radius) / STEP as f32).ceil().as_ivec2();
        self.edit(lo, hi, |at, old, natural| {
            let p = at.as_vec2() * STEP as f32;
            let far = p.distance(middle) / radius;
            let wet = old < 0.0 && natural < 0.0;
            if far >= 1.0 || wet || stands(p) {
                return (old, natural);
            }
            (old - depth * (1.0 - far * far).powi(2), natural)
        });
        true
    }

    /// Makes the ground under `pad` level at this height, with gentle slopes around it. What `keep` covers and
    /// what has been dug stays as it is.
    pub fn flatten(&mut self, pad: &Frame, height: f32, keep: &[Frame]) {
        /// Of the slopes around it, 25°.
        const BATTER: f32 = 0.466;
        let step = STEP as f32;
        // The triangles that reach under the pad are level, too.
        let pad = pad.grown(step);
        let (min, max) = pad.grown(FLATTEN_REACH).bounds();
        let lo = (min / step).ceil().as_ivec2();
        let hi = (max / step).floor().as_ivec2();
        self.edit(lo, hi, |at, old, natural| {
            let p = at.as_vec2() * step;
            let away = pad.near(p).distance(p);
            let dug = natural - old;
            let kept = |k: &Frame| k.near(p).distance(p) < step;
            if away > FLATTEN_REACH || dug > 0.1 || (away > 0.01 && keep.iter().any(kept)) {
                return (old, natural);
            }
            let give = away * BATTER;
            let to = old.clamp(height - give, height + give);
            (to, to + dug)
        });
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
        let q = (p / STEP as f32).clamp(Vec2::ZERO, self.steps.as_vec2() - 0.001);
        const SIDE: usize = PIECE as usize;
        let (x, y) = (q.x as usize, q.y as usize);
        let f = q - vec2(x as f32, y as f32);
        let (group, piece) = self.locate(ivec2((x / SIDE) as i32, (y / SIDE) as i32));
        let tile = &*self.groups[group].heights[piece];
        let row = y % SIDE * ROW + x % SIDE;
        let (a, b) = (tile[row], tile[row + 1]);
        let (c, d) = (tile[row + ROW], tile[row + ROW + 1]);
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

    /// The ground of a chunk, which is just one piece.
    fn ground_of(&self, chunk: IVec2) -> Ground<'_> {
        const _: () = assert!(PIECE * STEP == CHUNK);
        let (group, piece) = self.locate(chunk);
        let group = &self.groups[group];
        let (heights, natural) = (&group.heights[piece], &group.natural[piece]);
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for h in heights.iter() {
            (low, high) = (low.min(*h), high.max(*h));
        }
        Ground {
            heights,
            natural,
            dry: low > -FORD,
            sunk: high < -FORD && Arc::ptr_eq(heights, natural),
        }
    }

    /// What ships cannot use of a chunk: all the ground that is too high for the water to stop land units, and
    /// the given footprints. So there is no strip along the shore that belongs to nobody.
    pub fn sea(&self, at: IVec2, shapes: &[Shape]) -> Option<Box<Bits>> {
        let mut bits = Some(Box::new([u64::MAX; grid::CELLS / 64]));
        if self.flat {
            return bits;
        }
        let ground = self.ground_of(at);
        if ground.sunk {
            bits = Some(Box::new([0; grid::CELLS / 64]));
        }
        let steps = if ground.sunk || ground.dry { 0 } else { PIECE };
        for sy in 0..steps {
            for sx in 0..steps {
                if !ground.drowns(sx, sy) {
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
        let ground = (!self.flat).then(|| self.ground_of(at));
        if let Some(ground) = &ground
            && ground.sunk
        {
            bits = Some(Box::new([u64::MAX; grid::CELLS / 64]));
        } else if let Some(ground) = &ground {
            for sy in 0..PIECE {
                for sx in 0..PIECE {
                    let [a, b, c, d] = ground.corners(sx, sy);
                    let across = (b - a).abs().max((d - c).abs());
                    let down = (c - a).abs().max((d - b).abs());
                    let slope = vec2(across, down).length() / STEP as f32;
                    let steep = slope > STEEP;
                    let wet = !ground.dry && ground.drowns(sx, sy);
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

/// Heights of a chunk, now and by nature, and what holds for all of it.
struct Ground<'a> {
    heights: &'a Arc<Piece>,
    natural: &'a Arc<Piece>,
    /// No water that land units do not cross.
    dry: bool,
    /// Nothing but such water.
    sunk: bool,
}

impl Ground<'_> {
    /// Heights at the corners of a step.
    fn corners(&self, x: i32, y: i32) -> [f32; 4] {
        let i = y as usize * ROW + x as usize;
        let h = self.heights;
        [h[i], h[i + 1], h[i + ROW], h[i + ROW + 1]]
    }

    /// The step has water in it that land units do not cross.
    fn drowns(&self, x: i32, y: i32) -> bool {
        let i = y as usize * ROW + x as usize;
        let lowest = self.corners(x, y).into_iter().fold(f32::MAX, f32::min);
        lowest <= -FORD && self.natural[i] - self.heights[i] < 0.1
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
