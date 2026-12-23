//! Keeps bodies apart. Ports `PushSystem.cs`: a hashed grid with one layer for people and one for vehicles, a
//! few Jacobi passes, and bodies at rest that cost nothing until somebody touches them.
//!
//! The result does not depend on the number of threads: every pass reads the positions of the pass before.

use crate::nav::NavMap;
use bevy::math::{IVec2, Vec2};
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const PASSES: usize = 4;
/// Overlap that is left alone, in metres.
const SLOP: f32 = 0.05;
/// Bodies at rest dig themselves out of a pile faster than moving ones flow.
const REST_FACTOR: f32 = 1.6;
/// From this ratio of radii on, the bigger body does not give way at all.
const HARD_RATIO: f32 = 2.0;
/// How much a small body slips around a big one instead of straight away from it.
const HARD_SLIDE: f32 = 1.6;
const HARD_COMMIT: f32 = 0.6;
/// The same for two alike that walk into each other.
const SOFT_SLIDE: f32 = 0.8;
const OPPOSED: f32 = -0.5;
const TIE: f32 = 1e-3;
const LIGHT: f32 = 1e-4;
const HEAVY: f32 = 1e8;
/// Contacts one body looks at in a pass. A pile dissolves over more ticks instead of costing without bounds.
const MAX_CONTACTS: u32 = 16;

/// Bodies up to this radius are in the fine layer.
const SMALL: f32 = 0.75;
/// Cells of a layer, along a side. Farther cells share a bucket, which only costs a distance test.
const WRAP: i32 = 512;
const BUCKETS: usize = (WRAP * WRAP) as usize;
/// Ships and aircraft are not on the ground and keep their distance in their own way.
const ELSEWHERE: u32 = u32::MAX;

/// Contact flags of a body.
pub const TOUCHED_RESTING: u8 = 1;
pub const TOUCHED_MOVING: u8 = 2;
pub const TOUCHED: u8 = 4;

#[derive(Clone, Copy, Default)]
struct Body {
    at: Vec2,
    radius: f32,
    /// Its row in the table.
    row: u32,
}

struct Layer {
    cell: f32,
    /// Bodies of bucket `b`: `start[b]..start[b + 1]`.
    start: Vec<u32>,
}

impl Layer {
    fn new(cell: f32) -> Self {
        Self {
            cell,
            start: vec![0; BUCKETS + 1],
        }
    }

    fn cell_of(&self, p: Vec2) -> IVec2 {
        (p / self.cell).floor().as_ivec2()
    }

    fn bucket(&self, p: Vec2) -> usize {
        let c = self.cell_of(p) & (WRAP - 1);
        (c.y * WRAP + c.x) as usize
    }

    /// Calls `visit` with the ranges of bodies that may be within `reach` of `p`, until it returns false.
    fn near(&self, p: Vec2, reach: f32, mut visit: impl FnMut(std::ops::Range<usize>) -> bool) {
        let lo = self.cell_of(p - reach);
        let hi = self.cell_of(p + reach);
        for y in lo.y..=hi.y {
            let row = ((y & (WRAP - 1)) * WRAP) as usize;
            let (first, last) = ((lo.x & (WRAP - 1)) as usize, (hi.x & (WRAP - 1)) as usize);
            let mut run = |from: usize, to: usize| {
                visit(self.start[row + from] as usize..self.start[row + to + 1] as usize)
            };
            let go_on = if first <= last {
                run(first, last)
            } else {
                run(first, WRAP as usize - 1) && run(0, last)
            };
            if !go_on {
                return;
            }
        }
    }
}

/// What the solver needs to know, by row of the unit table.
pub struct Input<'a> {
    pub unit: &'a [crate::sim::Unit],
    pub height: &'a [crate::sim::Height],
    pub at: &'a mut [crate::sim::Pos],
    pub velocity: &'a [crate::sim::Vel],
    pub radius: &'a [crate::sim::Radius],
    pub asleep: &'a mut [crate::sim::Asleep],
    pub contact: &'a mut [crate::sim::Contact],
    pub dt: f32,
}

#[derive(Clone, Copy, Default)]
struct Moved {
    at: Vec2,
    flags: u8,
}

pub struct Push {
    layers: [Layer; 2],
    bucket: Vec<u32>,
    /// Sorted by bucket: people first, then vehicles.
    body: Vec<Body>,
    velocity: Vec<Vec2>,
    awake: Vec<bool>,
    wake: Vec<AtomicBool>,
    active: Vec<u32>,
    moved: Vec<Moved>,
    pub awake_count: usize,
}

impl Default for Push {
    fn default() -> Self {
        Self {
            // A cell holds the widest pair of its layer: 2 × 0.75 and 2 × 4 metres.
            layers: [Layer::new(1.5), Layer::new(8.0)],
            bucket: Vec::new(),
            body: Vec::new(),
            velocity: Vec::new(),
            awake: Vec::new(),
            wake: Vec::new(),
            active: Vec::new(),
            moved: Vec::new(),
            awake_count: 0,
        }
    }
}

impl Push {
    pub fn step(&mut self, map: &NavMap, input: Input) {
        self.sort(&input);
        let Self {
            layers,
            body,
            velocity,
            awake,
            wake,
            active,
            moved,
            ..
        } = self;
        let count = body.len();
        active.clear();
        active.extend((0..count as u32).filter(|i| awake[*i as usize]));
        self.awake_count = active.len();
        input.contact.fill(crate::sim::Contact(0));

        for pass in 0..PASSES {
            if active.is_empty() {
                break;
            }
            let world = Bodies {
                layers,
                body,
                velocity,
                awake,
                wake,
                map,
                dt: input.dt,
                first: pass == 0,
            };
            moved.clear();
            moved.resize(active.len(), Moved::default());
            moved
                .par_iter_mut()
                .zip(active.par_iter())
                .with_min_len(512)
                .for_each(|(out, i)| *out = world.solve(*i as usize));
            let mut kept = 0;
            for k in 0..active.len() {
                let i = active[k];
                let Moved { at, flags } = moved[k];
                if flags != 0 {
                    let b = &mut body[i as usize];
                    b.at = at;
                    input.contact[b.row as usize].0 |= flags;
                    active[kept] = i;
                    kept += 1;
                }
            }
            active.truncate(kept);
        }

        for (i, b) in body.iter().enumerate() {
            let row = b.row as usize;
            let resting = velocity[i] == Vec2::ZERO;
            if awake[i] {
                input.at[row].0 = b.at;
                // At rest and nothing touches it: it sleeps until somebody does.
                input.asleep[row].0 = resting && input.contact[row].0 == 0;
            }
            if wake[i].load(Relaxed) {
                input.asleep[row].0 = false;
            }
        }
    }

    /// Counting sort of all bodies into the buckets of their layer.
    fn sort(&mut self, input: &Input) {
        let count = input.at.len();
        self.bucket.resize(count, 0);
        let layers = &self.layers;
        self.bucket
            .par_iter_mut()
            .with_min_len(4096)
            .enumerate()
            .for_each(|(row, bucket)| {
                // Whoever is inside a building has no size, and nobody is in the way in the air.
                if !input.unit[row].kind.walks()
                    || input.radius[row].0 == 0.0
                    || input.height[row].now > 0.0
                {
                    *bucket = ELSEWHERE;
                    return;
                }
                let big = input.radius[row].0 > SMALL;
                let own = layers[usize::from(big)].bucket(input.at[row].0) as u32;
                *bucket = own | u32::from(big) << 31;
            });
        for layer in &mut self.layers {
            layer.start.fill(0);
        }
        for bucket in self.bucket.iter().filter(|b| **b != ELSEWHERE) {
            self.layers[(bucket >> 31) as usize].start[(bucket & !(1 << 31)) as usize] += 1;
        }
        let mut total = 0;
        for layer in &mut self.layers {
            for start in &mut layer.start {
                total += *start;
                *start = total;
            }
        }
        let bodies = total as usize;
        self.body.resize(bodies, Body::default());
        self.velocity.resize(bodies, Vec2::ZERO);
        self.awake.resize(bodies, false);
        self.wake.resize_with(bodies, AtomicBool::default);
        // Backwards, so that every start ends up at the first body of its bucket and the order of rows stays.
        for row in (0..count).rev() {
            let bucket = self.bucket[row];
            if bucket == ELSEWHERE {
                continue;
            }
            let start =
                &mut self.layers[(bucket >> 31) as usize].start[(bucket & !(1 << 31)) as usize];
            *start -= 1;
            let i = *start as usize;
            self.body[i] = Body {
                at: input.at[row].0,
                radius: input.radius[row].0,
                row: row as u32,
            };
            self.velocity[i] = input.velocity[row].0;
            self.awake[i] = !input.asleep[row].0 || input.velocity[row].0 != Vec2::ZERO;
            *self.wake[i].get_mut() = false;
        }
    }

    /// Rows of the bodies whose middle is within `reach` of `p`. Positions are those of the last tick.
    pub fn around(&self, p: Vec2, reach: f32, mut visit: impl FnMut(usize)) {
        for layer in &self.layers {
            layer.near(p, reach, |range| {
                for b in &self.body[range] {
                    if b.at.distance_squared(p) <= reach * reach {
                        visit(b.row as usize);
                    }
                }
                true
            });
        }
    }
}

struct Bodies<'a> {
    layers: &'a [Layer; 2],
    body: &'a [Body],
    velocity: &'a [Vec2],
    awake: &'a [bool],
    wake: &'a [AtomicBool],
    map: &'a NavMap,
    dt: f32,
    first: bool,
}

impl Bodies<'_> {
    fn solve(&self, i: usize) -> Moved {
        let me = self.body[i];
        let v = self.velocity[i];
        let moving = v != Vec2::ZERO;
        let big = me.radius > SMALL;
        let weight = if moving { HEAVY } else { LIGHT };
        let mut soft = Vec2::ZERO;
        let mut hard = Vec2::ZERO;
        let mut contacts = 0u32;
        let mut moving_contacts = 0u32;
        let mut flags = 0u8;

        for (l, layer) in self.layers.iter().enumerate() {
            if big && l == 0 {
                // A vehicle does not give way to people, it only wakes those it is about to run into.
                if self.first && moving {
                    self.wake_people(&me, v);
                }
                continue;
            }
            layer.near(
                me.at,
                layer.cell * 0.5 + me.radius.min(layer.cell * 0.5),
                |range| {
                    for j in range {
                        let other = &self.body[j];
                        let d = me.at - other.at;
                        let reach = me.radius + other.radius;
                        let d2 = d.length_squared();
                        if d2 >= reach * reach || j == i {
                            continue;
                        }
                        let distance = d2.sqrt();
                        let depth = reach - distance;
                        if depth <= SLOP {
                            continue;
                        }
                        if !self.awake[j] {
                            self.wake[j].store(true, Relaxed);
                        }
                        let other_moves = self.velocity[j] != Vec2::ZERO;
                        flags |= if other_moves {
                            TOUCHED_MOVING
                        } else {
                            TOUCHED_RESTING
                        };
                        if me.radius >= other.radius * HARD_RATIO {
                            continue;
                        }
                        let normal = if distance > 1e-4 {
                            d / distance
                        } else {
                            same_place(me.row, other.row)
                        };
                        if other.radius >= me.radius * HARD_RATIO {
                            hard += depth * (normal + self.slide_around(i, j, normal));
                        } else {
                            let theirs = if other_moves { HEAVY } else { LIGHT };
                            let share = theirs / (weight + theirs);
                            soft += share * depth * (normal + self.slide_past(i, j, normal));
                        }
                        contacts += 1;
                        moving_contacts += u32::from(other_moves);
                        if contacts >= MAX_CONTACTS {
                            return false;
                        }
                    }
                    true
                },
            );
        }
        if contacts == 0 {
            return Moved {
                at: me.at,
                flags: 0,
            };
        }
        let plowed = contacts == 1 && moving_contacts == 1;
        let factor = if moving || plowed { 1.0 } else { REST_FACTOR };
        let push = soft * (factor / contacts as f32) + hard;
        Moved {
            at: slide(self.map, me.at, push),
            flags: flags | TOUCHED,
        }
    }

    fn wake_people(&self, me: &Body, v: Vec2) {
        let reach = me.radius + SMALL + v.length() * self.dt;
        self.layers[0].near(me.at, reach, |range| {
            for j in range {
                if !self.awake[j] && self.body[j].at.distance_squared(me.at) < reach * reach {
                    self.wake[j].store(true, Relaxed);
                }
            }
            true
        });
    }

    /// Turns the push of something immovable sideways, so that a body in the lane of a vehicle steps out of it
    /// and one that walks into a parked vehicle goes around.
    fn slide_around(&self, i: usize, j: usize, normal: Vec2) -> Vec2 {
        let along = if self.velocity[j] != Vec2::ZERO {
            self.velocity[j]
        } else {
            self.velocity[i]
        }
        .normalize_or_zero();
        let head_on = normal.dot(along).abs();
        if along == Vec2::ZERO || head_on < TIE {
            return Vec2::ZERO;
        }
        let mut side = along.perp();
        let mut lateral = normal.dot(side);
        if lateral.abs() < TIE {
            let cell = self.body[j].at.floor().as_ivec2();
            let mix = cell.x.wrapping_mul(73856093) ^ cell.y.wrapping_mul(19349663);
            lateral = if mix & 1 == 0 { 1.0 } else { -1.0 };
        }
        if lateral < 0.0 {
            side = -side;
        }
        if lateral.abs() < HARD_COMMIT {
            let reach = side * (self.body[i].radius + self.body[j].radius);
            let middle = self.body[j].at;
            if self.map.blocked(middle + reach) && !self.map.blocked(middle - reach) {
                side = -side;
            }
        }
        side * HARD_SLIDE * head_on
    }

    /// Two that walk into each other pass on opposite sides.
    fn slide_past(&self, i: usize, j: usize, normal: Vec2) -> Vec2 {
        let (a, b) = (self.velocity[i], self.velocity[j]);
        let dot = a.dot(b);
        if dot >= 0.0 || dot > OPPOSED * a.length() * b.length() {
            return Vec2::ZERO;
        }
        let along = (a - b).normalize_or_zero();
        let side = along.perp();
        let head_on = normal.dot(along).abs();
        let lateral = normal.dot(side);
        let sign = if lateral.abs() < TIE {
            1.0
        } else {
            lateral.signum()
        };
        side * sign * SOFT_SLIDE * head_on
    }
}

/// Direction apart for two bodies in the very same place.
fn same_place(own: u32, other: u32) -> Vec2 {
    let (lo, hi) = (own.min(other), own.max(other));
    let mix = lo.wrapping_mul(73856093) ^ hi.wrapping_mul(19349663);
    let way = Vec2::from_angle((mix & 0xffff) as f32 * std::f32::consts::TAU / 65536.0);
    if own < other { way } else { -way }
}

/// Moves by `way`, or along one axis if something is in the way, or not at all. Whoever is inside an obstacle,
/// because it was put up around him, can walk out of it.
pub fn slide(map: &NavMap, from: Vec2, way: Vec2) -> Vec2 {
    const LEAST: f32 = 0.05;
    let free = |to: Vec2| map.clear(from, to) || (map.blocked(from) && map.locate(to).is_some());
    let to = from + way;
    if free(to) {
        return to;
    }
    if way.x.abs() > LEAST && free(Vec2::new(to.x, from.y)) {
        return Vec2::new(to.x, from.y);
    }
    if way.y.abs() > LEAST && free(Vec2::new(from.x, to.y)) {
        return Vec2::new(from.x, to.y);
    }
    from
}
