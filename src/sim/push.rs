//! Keeps bodies apart. Ports `PushSystem.cs`: a hashed grid with one layer for people and one for vehicles, a
//! few Jacobi passes, and bodies at rest that cost nothing until somebody touches them.
//!
//! The result does not depend on the number of threads: every pass reads the positions of the pass before, and the
//! bodies of a bucket are in the order of their rows, whoever has put them there.

use crate::nav::NavMap;
use crate::same;
use bevy::math::{IVec2, Vec2};
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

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
/// Buckets, and bodies, that one thread takes at a time.
const BLOCK: usize = 2048;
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
    start: Vec<AtomicU32>,
}

impl Layer {
    fn new(cell: f32) -> Self {
        Self {
            cell,
            start: zeros(BUCKETS + 1),
        }
    }

    fn start(&self, bucket: usize) -> usize {
        self.start[bucket].load(Relaxed) as usize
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
            let mut run =
                |from: usize, to: usize| visit(self.start(row + from)..self.start(row + to + 1));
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

fn zeros(count: usize) -> Vec<AtomicU32> {
    std::iter::repeat_with(AtomicU32::default)
        .take(count)
        .collect()
}

pub struct Push {
    layers: [Layer; 2],
    bucket: Vec<u32>,
    /// The row of each body, and the body of each row.
    order: Vec<AtomicU32>,
    place: Vec<AtomicU32>,
    /// Sorted by bucket: people first, then vehicles.
    body: Vec<Body>,
    velocity: Vec<Vec2>,
    awake: Vec<bool>,
    wake: Vec<AtomicBool>,
    /// Contact flags of each body.
    touched: Vec<u8>,
    active: Vec<u32>,
    still_active: Vec<u32>,
    moved: Vec<Moved>,
    pub awake_count: usize,
}

/// The bodies of a few buckets, for the thread that fills them in.
struct Block<'a> {
    layer: &'a Layer,
    buckets: std::ops::Range<usize>,
    /// The number of its first body.
    first: usize,
    order: &'a mut [AtomicU32],
    body: &'a mut [Body],
    velocity: &'a mut [Vec2],
    awake: &'a mut [bool],
    wake: &'a mut [AtomicBool],
    touched: &'a mut [u8],
}

/// Cuts the first `count` off what is left.
fn cut<'a, T>(rest: &mut &'a mut [T], count: usize) -> &'a mut [T] {
    let (first, others) = std::mem::take(rest).split_at_mut(count);
    *rest = others;
    first
}

impl Default for Push {
    fn default() -> Self {
        Self {
            // A cell holds the widest pair of its layer: 2 × 0.75 and 2 × 4 metres.
            layers: [Layer::new(1.5), Layer::new(8.0)],
            bucket: Vec::new(),
            order: Vec::new(),
            place: Vec::new(),
            body: Vec::new(),
            velocity: Vec::new(),
            awake: Vec::new(),
            wake: Vec::new(),
            touched: Vec::new(),
            active: Vec::new(),
            still_active: Vec::new(),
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
            bucket,
            place,
            body,
            velocity,
            awake,
            wake,
            touched,
            active,
            still_active,
            moved,
            ..
        } = self;
        active.clear();
        let all = (0..body.len() as u32).into_par_iter().with_min_len(4096);
        active.par_extend(all.filter(|i| awake[*i as usize]));
        self.awake_count = active.len();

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
            active
                .par_iter()
                .with_min_len(512)
                .map(|i| world.solve(*i as usize))
                .collect_into_vec(moved);
            // The active ones are in order, so each part of them has a part of the bodies to itself.
            let (mut bodies, mut flags) = (&mut body[..], &mut touched[..]);
            let mut first = 0;
            let parts: Vec<_> = active
                .chunks(BLOCK)
                .zip(moved.chunks(BLOCK))
                .map(|(who, moved)| {
                    let from = first;
                    first = who[who.len() - 1] as usize + 1;
                    let own = cut(&mut bodies, first - from);
                    (from, who, moved, own, cut(&mut flags, first - from))
                })
                .collect();
            still_active.clear();
            still_active.par_extend(parts.into_par_iter().flat_map_iter(
                |(from, who, moved, body, touched)| {
                    who.iter().zip(moved).filter_map(move |(i, moved)| {
                        if moved.flags == 0 {
                            return None;
                        }
                        let own = *i as usize - from;
                        body[own].at = moved.at;
                        touched[own] |= moved.flags;
                        Some(*i)
                    })
                },
            ));
            std::mem::swap(active, still_active);
        }

        (input.at, input.asleep, input.contact, bucket, place)
            .into_par_iter()
            .with_min_len(4096)
            .for_each(|(at, asleep, contact, bucket, place)| {
                contact.0 = 0;
                if *bucket == ELSEWHERE {
                    return;
                }
                let i = *place.get_mut() as usize;
                contact.0 = touched[i];
                if awake[i] {
                    at.0 = body[i].at;
                    // At rest and nothing touches it: it sleeps until somebody does.
                    asleep.0 = velocity[i] == Vec2::ZERO && touched[i] == 0;
                }
                if wake[i].load(Relaxed) {
                    asleep.0 = false;
                }
            });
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
        let bodies = self.count();
        self.order.resize_with(bodies, AtomicU32::default);
        self.place.resize_with(count, AtomicU32::default);
        // Every start ends up at the first body of its bucket. Who comes where in it is a matter of chance for now.
        let all = self.bucket.par_iter().with_min_len(4096).enumerate();
        all.filter(|(_, b)| **b != ELSEWHERE)
            .for_each(|(row, bucket)| {
                let start = &self.layers[(bucket >> 31) as usize].start;
                let end = start[(bucket & !(1 << 31)) as usize].fetch_sub(1, Relaxed);
                self.order[end as usize - 1].store(row as u32, Relaxed);
            });

        self.body.resize(bodies, Body::default());
        self.velocity.resize(bodies, Vec2::ZERO);
        self.awake.resize(bodies, false);
        self.wake.resize_with(bodies, AtomicBool::default);
        self.touched.resize(bodies, 0);
        let place = std::mem::take(&mut self.place);
        self.blocks().into_par_iter().for_each(|block| {
            let Block { first, order, .. } = block;
            for bucket in block.buckets {
                let from = block.layer.start(bucket) - first;
                let to = block.layer.start(bucket + 1) - first;
                if to - from > 1 {
                    order[from..to].sort_unstable_by_key(|row| row.load(Relaxed));
                }
            }
            for (i, row) in order.iter_mut().enumerate() {
                let row = *row.get_mut();
                place[row as usize].store((first + i) as u32, Relaxed);
                let row = row as usize;
                block.body[i] = Body {
                    at: input.at[row].0,
                    radius: input.radius[row].0,
                    row: row as u32,
                };
                block.velocity[i] = input.velocity[row].0;
                block.awake[i] = !input.asleep[row].0 || input.velocity[row].0 != Vec2::ZERO;
                *block.wake[i].get_mut() = false;
                block.touched[i] = 0;
            }
        });
        self.place = place;
    }

    /// Lets every start be the end of its bucket, and says how many bodies there are.
    fn count(&mut self) -> usize {
        for layer in &mut self.layers {
            let blocks = layer.start.par_chunks_mut(BLOCK).with_min_len(16);
            blocks.for_each(|block| block.fill_with(AtomicU32::default));
        }
        let all = self.bucket.par_iter().with_min_len(4096);
        all.filter(|b| **b != ELSEWHERE).for_each(|bucket| {
            let start = &self.layers[(bucket >> 31) as usize].start;
            start[(bucket & !(1 << 31)) as usize].fetch_add(1, Relaxed);
        });
        let mut total = 0;
        for layer in &mut self.layers {
            let blocks = layer.start.par_chunks_mut(BLOCK).with_min_len(16);
            let mut sums: Vec<u32> = Vec::new();
            let sum = |block: &mut [AtomicU32]| block.iter_mut().map(|s| *s.get_mut()).sum();
            blocks.map(sum).collect_into_vec(&mut sums);
            for sum in &mut sums {
                total += std::mem::replace(sum, total);
            }
            let blocks = layer.start.par_chunks_mut(BLOCK).with_min_len(16);
            blocks.zip(sums).for_each(|(block, mut end)| {
                for start in block {
                    end += *start.get_mut();
                    *start.get_mut() = end;
                }
            });
        }
        total as usize
    }

    /// Parts of the bodies that end where a bucket ends.
    fn blocks(&mut self) -> Vec<Block<'_>> {
        let mut order = &mut self.order[..];
        let mut body = &mut self.body[..];
        let mut velocity = &mut self.velocity[..];
        let mut awake = &mut self.awake[..];
        let mut wake = &mut self.wake[..];
        let mut touched = &mut self.touched[..];
        let mut list = Vec::with_capacity(2 * BUCKETS / BLOCK);
        for layer in &self.layers {
            for from in (0..BUCKETS).step_by(BLOCK) {
                let first = layer.start(from);
                let count = layer.start(from + BLOCK) - first;
                if count == 0 {
                    continue;
                }
                list.push(Block {
                    layer,
                    buckets: from..from + BLOCK,
                    first,
                    order: cut(&mut order, count),
                    body: cut(&mut body, count),
                    velocity: cut(&mut velocity, count),
                    awake: cut(&mut awake, count),
                    wake: cut(&mut wake, count),
                    touched: cut(&mut touched, count),
                });
            }
        }
        list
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
    let way = same::from_angle((mix & 0xffff) as f32 * std::f32::consts::TAU / 65536.0);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::units::UnitKind;
    use crate::sim::{Asleep, Contact, Height, Pos, Radius, Unit, Vel};

    /// People and vehicles in heaps and far from each other, some asleep, some in the air, some inside of a house.
    struct Crowd {
        unit: Vec<Unit>,
        height: Vec<Height>,
        at: Vec<Pos>,
        velocity: Vec<Vel>,
        radius: Vec<Radius>,
        asleep: Vec<Asleep>,
        contact: Vec<Contact>,
    }

    impl Crowd {
        fn new(count: usize) -> Self {
            let mut dice = 1u32;
            let mut roll = move |most: f32| {
                dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (dice >> 8) as f32 / (1 << 24) as f32 * most
            };
            let mut crowd = Self {
                unit: vec![
                    Unit {
                        kind: UnitKind::TANK,
                        owner: 0
                    };
                    count
                ],
                height: vec![Height::default(); count],
                at: Vec::new(),
                velocity: Vec::new(),
                radius: Vec::new(),
                asleep: Vec::new(),
                contact: vec![Contact(7); count],
            };
            for i in 0..count {
                let wide = if i % 3 == 0 { 60.0 } else { 1900.0 };
                crowd.at.push(Pos(Vec2::new(roll(wide), roll(wide)) + 40.0));
                let still = roll(1.0) < 0.5;
                let way = Vec2::new(roll(8.0) - 4.0, roll(8.0) - 4.0);
                crowd
                    .velocity
                    .push(Vel(if still { Vec2::ZERO } else { way }));
                crowd.asleep.push(Asleep(still && roll(1.0) < 0.5));
                let inside = i % 50 == 7;
                let radius = if roll(1.0) < 0.6 {
                    0.4
                } else {
                    1.0 + roll(2.5)
                };
                crowd.radius.push(Radius(if inside { 0.0 } else { radius }));
                if i % 50 == 9 {
                    crowd.height[i].now = 30.0;
                }
            }
            crowd
        }

        fn input(&mut self) -> Input<'_> {
            Input {
                unit: &self.unit,
                height: &self.height,
                at: &mut self.at,
                velocity: &self.velocity,
                radius: &self.radius,
                asleep: &mut self.asleep,
                contact: &mut self.contact,
                dt: 0.05,
            }
        }
    }

    fn on<R: Send>(threads: usize, job: impl FnOnce() -> R + Send) -> R {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads);
        pool.build().unwrap().install(job)
    }

    /// Everybody is in the bucket of his place, and in each bucket in the order of the table, as if one thread had
    /// put them there one after the other.
    #[test]
    fn bodies_are_sorted_as_by_one_thread() {
        let mut crowd = Crowd::new(30_000);
        let mut push = Push::default();
        // The second time, there is something left from the first.
        for count in [30_000, 20_000] {
            crowd.unit.truncate(count);
            crowd.height.truncate(count);
            crowd.at.truncate(count);
            crowd.velocity.truncate(count);
            crowd.radius.truncate(count);
            crowd.asleep.truncate(count);
            crowd.contact.truncate(count);
            on(8, || push.sort(&crowd.input()));
            let there = |row: &usize| crowd.radius[*row].0 > 0.0 && crowd.height[*row].now == 0.0;
            let mut rows: Vec<usize> = (0..count).filter(there).collect();
            let bucket = |row: usize| {
                let big = crowd.radius[row].0 > SMALL;
                (big, push.layers[usize::from(big)].bucket(crowd.at[row].0))
            };
            rows.sort_by_key(|row| bucket(*row));
            let sorted: Vec<usize> = push.body.iter().map(|b| b.row as usize).collect();
            assert!(sorted == rows);
            for (i, row) in rows.iter().enumerate() {
                let (big, bucket) = bucket(*row);
                let layer = &push.layers[usize::from(big)];
                assert!((layer.start(bucket)..layer.start(bucket + 1)).contains(&i));
                assert_eq!(push.place[*row].load(Relaxed) as usize, i);
                assert_eq!(push.body[i].at, crowd.at[*row].0);
                assert_eq!(push.velocity[i], crowd.velocity[*row].0);
            }
        }
    }

    /// However many threads there are, everybody ends up in the very same place.
    #[test]
    fn threads_do_not_change_the_result() {
        let map = crate::sim::Land::new(
            std::sync::Arc::new(crate::sim::terrain::Terrain::flat(IVec2::splat(16))),
            Vec::new(),
        )
        .map(IVec2::splat(16));
        let after = |threads: usize| {
            let (mut crowd, mut push) = (Crowd::new(20_000), Push::default());
            on(threads, || {
                for _ in 0..5 {
                    push.step(&map, crowd.input());
                }
            });
            let place = crowd.at.iter().map(|p| p.0.to_array().map(f32::to_bits));
            let rest = crowd.asleep.iter().zip(&crowd.contact);
            let all: Vec<_> = place.zip(rest.map(|(a, c)| (a.0, c.0))).collect();
            (all, push.awake_count)
        };
        let first = after(1);
        assert!(
            first
                .0
                .iter()
                .any(|(_, (_, touched))| touched & TOUCHED != 0)
        );
        assert!(first == after(3));
        assert!(first == after(8));
    }
}
