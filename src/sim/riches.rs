//! What lies in the ground, so that it matters where one digs and drills. Oil lies in fields with nothing between them, and
//! there are whole regions without any; the sea has it everywhere, and the deeper it is the more. Ore is poor in flat
//! country and rich in mountains, with veins in it.
//!
//! All of it follows from the land and its number. Whoever plays may know it (`render/heat.rs` shows it).

use super::buildings::BuildingKind;
use super::economy::{OIL_EVERY, RIG_EVERY};
use super::terrain::{STEP, Terrain, layers, smooth};
use super::units::TICKS;
use crate::same::{self, Same};
use bevy::math::{IVec2, Vec2, ivec2, vec2};
use rayon::prelude::*;
use std::f32::consts::TAU;

/// Metres between two places for which it is worked out, and most of them along a side.
const CELL: f32 = 32.0;
const MOST: f32 = 1024.0;
/// What a whole byte stands for.
const WHOLE: f32 = 6.0;

/// Metres between two fields of oil, if there is one everywhere, and their radius: those of the smallest maps.
const APART: f32 = 1000.0;
const WIDE: [f32; 2] = [150.0, 330.0];
/// How many times the usual a refinery brings in the middle of the poorest and of the richest field.
const PEAK: [f32; 2] = [1.5, 4.5];
/// Around each place where somebody could begin there is a little, whether anybody does or not, or one would see where
/// the enemy lives: how much, how far, and where it ends.
const HOME: f32 = 0.75;
const YARD: [f32; 2] = [170.0, 300.0];
/// No field of chance is so close to a base, or somebody would have won before it begins; nor closer than this part of the
/// way between the two nearest bases, where they are close to each other.
const FAIR: f32 = 1000.0;
const BETWEEN: f32 = 0.55;
/// But everybody has one of this kind so far away, below the sea where there is no land for it.
const OWN: [f32; 2] = [2.5, 210.0];
const WALK: [f32; 5] = [800.0, 950.0, 1100.0, 650.0, 520.0];
const SAIL: [f32; 4] = [700.0, 850.0, 1000.0, 1200.0];
/// So far from the others it has to be at least.
const OTHERS: f32 = 750.0;
/// A refinery that brought less than this would be a mistake.
pub const DRY: f32 = 0.15;

/// Share of what a rig can bring in shallow water, and the depths between which that rises to all of it.
const SHALLOW: f32 = 0.2;
const DEEP: [f32; 2] = [2.0, 22.0];
/// What a rig brings where there is no field below it, and how much more for each time the usual in one.
const OPEN: f32 = 0.8;
const BELOW: f32 = 0.35;

/// Ore in flat country and in the mountains, and what the veins make of it at least and at most.
const FLAT: f32 = 0.6;
const MOUNTAIN: f32 = 3.0;
const VEINS: [f32; 2] = [0.7, 1.4];
/// How much more there is in the middle of a lode, of which there are a few in flat country.
const LODE: f32 = 1.3;
/// Everybody has one of his own: how much there is in it, how wide it is, and how far away.
/// Where there is no room for it, it is as small as that.
const VEIN: [f32; 2] = [2.2, 170.0];
const THIN: f32 = 110.0;
const STROLL: [f32; 7] = [560.0, 660.0, 480.0, 400.0, 340.0, 300.0, 250.0];
/// The ore at home is the same for everybody, up to this distance, and further out it is what it is. It is not poor, or
/// nobody would get going.
const START: f32 = 1.0;
const COURT: [f32; 2] = [300.0, 420.0];

/// Empty where everything is the same everywhere.
#[derive(Default, serde::Serialize)]
pub struct Riches {
    across: IVec2,
    cell: f32,
    #[serde(serialize_with = "crate::sim::sums::many")]
    oil: Vec<u8>,
    #[serde(serialize_with = "crate::sim::sums::many")]
    ore: Vec<u8>,
}

/// A number from 0 to 1 for this cell, another one for each `kind`.
fn chance(cell: IVec2, kind: u32, seed: u32) -> f32 {
    let mut h = (cell.x as u32).wrapping_mul(0x9E37_79B1)
        ^ (cell.y as u32).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_add(kind.wrapping_mul(0x27D4_EB2F));
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

struct Field {
    at: Vec2,
    radius: f32,
    peak: f32,
    /// The way it is turned.
    turn: Vec2,
}

impl Field {
    /// `ragged` is how far its edge is from a circle here.
    fn at(&self, p: Vec2, ragged: Vec2) -> f32 {
        let far = (p + ragged * self.radius).distance(self.at) / self.radius;
        self.peak * (1.0 - smooth(0.3, 1.0, far))
    }
}

/// Where the oil is, before it is put into cells.
struct Fields<'a> {
    seed: u32,
    bases: &'a [Vec2],
    /// Where somebody could begin.
    seats: &'a [Vec2],
    /// The oil and the ore of each of them.
    own: Vec<Field>,
    lodes: Vec<Field>,
    /// Metres between two of them, and how much larger than on the smallest maps they are.
    apart: f32,
    wide: f32,
    fair: f32,
    middle: Vec2,
    /// The land is the same four times over.
    four: bool,
}

impl Fields<'_> {
    /// The field that belongs to this cell, if it has one.
    fn of(&self, cell: IVec2) -> Option<Field> {
        let lot = |kind| chance(cell, kind, self.seed);
        let at = (cell.as_vec2() + 0.5 + (vec2(lot(1), lot(2)) - 0.5) * 0.7) * self.apart;
        // Some regions have many, others none at all.
        let region = layers(at / (self.apart * 3.2), 2, self.seed + 90);
        let mut share = 0.15 + 0.8 * smooth(-0.22, 0.22, region);
        if self.four {
            // Each of them is there four times.
            share *= 0.3;
        }
        let near = self.bases.iter().any(|b| b.distance(at) < self.fair);
        if lot(3) > share || near {
            return None;
        }
        Some(Field {
            at,
            radius: (WIDE[0] + (WIDE[1] - WIDE[0]) * lot(4)) * self.wide,
            peak: PEAK[0] + (PEAK[1] - PEAK[0]) * lot(5).same_powf(1.5),
            turn: Vec2::X,
        })
    }

    fn ragged(&self, p: Vec2) -> Vec2 {
        let q = p / (190.0 * self.wide);
        vec2(
            layers(q, 2, self.seed + 91),
            layers(q + 31.0, 2, self.seed + 92),
        ) * 0.7
    }

    /// What everybody has of his own. All of these have the same shape, so that they are as large for everybody.
    fn of_own(&self, fields: &[Field], p: Vec2) -> f32 {
        let all = fields.iter().map(|f| {
            let d = vec2(f.turn.x, -f.turn.y).rotate(p - f.at);
            f.at(p, f.turn.rotate(self.ragged(self.middle + d)) * 0.5)
        });
        all.fold(0.0, f32::max)
    }

    fn at(&self, p: Vec2) -> f32 {
        let chanced = |p: Vec2| {
            let (cell, ragged) = ((p / self.apart).floor().as_ivec2(), self.ragged(p));
            let near = (0..9).filter_map(|i| self.of(cell + ivec2(i % 3 - 1, i / 3 - 1)));
            near.map(|f| f.at(p, ragged)).fold(0.0, f32::max)
        };
        let mut oil = chanced(p);
        if self.four {
            let mut d = p - self.middle;
            for _ in 0..3 {
                d = d.perp();
                oil = oil.max(chanced(self.middle + d));
            }
        }
        oil = oil.max(self.of_own(&self.own, p));
        let home = self.seats.iter().map(|b| b.distance(p));
        let home = home.fold(f32::MAX, f32::min);
        oil.max(HOME * (1.0 - smooth(YARD[0], YARD[1], home)))
    }
}

/// A place for something that everybody has: not steep, and nearer to him than to others. It is looked for the same way
/// round for all, so that whoever has the same land has it in the same place.
fn own_place(
    size: Vec2,
    bases: &[Vec2],
    home: Vec2,
    (first, radius, walk): (f32, f32, &[f32]),
    good: &dyn Fn(Vec2) -> bool,
) -> Option<Vec2> {
    let way = (size * 0.5 - home).normalize_or(Vec2::X);
    let fits = |at: &Vec2| {
        let inside = at.min(size - *at).min_element() > radius + 40.0;
        let mut others = bases.iter().filter(|b| **b != home);
        let near = |other: &Vec2| {
            other.distance(*at)
                < home
                    .distance(*at)
                    .max(OTHERS.min(other.distance(home) * 0.5))
        };
        let mut parts =
            (0..9).map(|i| *at + vec2((i % 3 - 1) as f32, (i / 3 - 1) as f32) * radius * 0.45);
        inside && !others.any(near) && parts.all(good)
    };
    let mut places = walk.iter().flat_map(|far| {
        (0..16).map(move |i| {
            // To both sides in turn, so that it is as near to the first direction as can be.
            let turn = ((i + 1) / 2) as f32 * if i % 2 == 0 { 1.0 } else { -1.0 };
            home + same::from_angle(first + turn * TAU / 16.0).rotate(way) * far
        })
    });
    places.find(fits)
}

/// The field of oil and the ore that this base has of its own.
fn own_fields(
    terrain: &Terrain,
    bases: &[Vec2],
    home: Vec2,
    seed: u32,
) -> (Option<Field>, Option<Field>) {
    let size = terrain.size();
    let turn = (size * 0.5 - home).normalize_or(Vec2::X);
    let first = |kind| chance(IVec2::ZERO, kind, seed) * TAU;
    // Not on another island: somebody who goes there straight may wade through a river, but not swim.
    let walks = |p: Vec2| {
        let wet = (1..16).filter(|i| terrain.nature(home.lerp(p, *i as f32 / 16.0)) < 0.0);
        wet.count() < 4
    };
    let dry = |p: Vec2| terrain.nature(p) > 1.0 && terrain.normal(p).y > 0.9 && walks(p);
    let wet = |p: Vec2| terrain.nature(p) < -0.6 * DEEP[1];
    let field = |[peak, radius]: [f32; 2]| {
        move |at| Field {
            at,
            radius,
            peak,
            turn,
        }
    };
    let find = |lot: (f32, f32, &[f32]), good: &dyn Fn(Vec2) -> bool| {
        own_place(size, bases, home, lot, good)
    };
    let oil = find((first(7), OWN[1], &WALK), &dry);
    let oil = oil.or_else(|| find((first(7), OWN[1], &SAIL), &wet));
    // Nobody builds in a pit.
    let apart = |p: Vec2| oil.is_none_or(|o| o.distance(p) > OWN[1] + VEIN[1] * 0.5);
    let ore = [VEIN, [VEIN[0], THIN]].into_iter().find_map(|vein| {
        find((first(8), vein[1], &STROLL), &|p| dry(p) && apart(p)).map(field(vein))
    });
    (oil.map(field(OWN)), ore)
}

/// How much of a mountain this place is part of, from 0 to 1: high up, or with much higher or lower ground around it.
fn mountain(terrain: &Terrain, p: Vec2) -> f32 {
    let here = terrain.nature(p).max(0.0);
    let (mut low, mut high) = (here, here);
    for i in 0..16 {
        let far = [130.0, 300.0][i / 8];
        let turn = (i as f32 + 0.5 * (i / 8) as f32) * TAU / 8.0;
        let height = terrain.nature(p + same::from_angle(turn) * far).max(0.0);
        (low, high) = (low.min(height), high.max(height));
    }
    let rough = smooth(20.0, 180.0, high - low);
    let tall = smooth(60.0, 240.0, here) * 0.8;
    rough.max(tall)
}

impl Riches {
    /// `bases` are the places where somebody begins, `seats` those where somebody could. `four`: the land is the same four
    /// times over.
    pub fn new(terrain: &Terrain, bases: &[Vec2], seats: &[Vec2], four: bool, seed: u32) -> Self {
        let size = terrain.size();
        let cell = CELL.max(size.max_element() / MOST);
        let across = (size / cell).ceil().as_ivec2();
        let scale = terrain.scale();
        let others = |b: &Vec2| {
            let all = bases.iter().filter(move |o| *o != b);
            all.map(|o| o.distance(*b)).fold(f32::MAX, f32::min)
        };
        let closest = bases.iter().map(others).fold(f32::MAX, f32::min);
        let own = bases.iter().map(|b| own_fields(terrain, bases, *b, seed));
        let (own, lodes): (Vec<_>, Vec<_>) = own.unzip();
        let fields = Fields {
            seed,
            bases,
            seats,
            own: own.into_iter().flatten().collect(),
            lodes: lodes.into_iter().flatten().collect(),
            apart: APART * scale.same_powf(0.5),
            wide: scale.same_powf(0.35),
            fair: FAIR.min(closest * BETWEEN),
            middle: size * 0.5,
            four,
        };
        // The mean of all four, where there are as many.
        let noise = |p: Vec2, wide: f32, seed: u32| {
            let mut sum = layers(p / wide, 3, seed);
            if four {
                let mut d = p - size * 0.5;
                for _ in 0..3 {
                    d = d.perp();
                    sum += layers((size * 0.5 + d) / wide, 3, seed);
                }
                sum *= 0.5;
            }
            sum
        };
        let count = (across.x * across.y) as usize;
        let whole = |v: f32| (v / WHOLE * 255.0).round().clamp(0.0, 255.0) as u8;
        let cells = (0..count).into_par_iter().map(|i| {
            let c = ivec2(i as i32 % across.x, i as i32 / across.x);
            let p = (c.as_vec2() + 0.5) * cell;
            let high = mountain(terrain, p);
            let vein = smooth(-0.35, 0.35, noise(p, 420.0, seed + 93));
            let lode = smooth(0.18, 0.42, noise(p, 640.0, seed + 97));
            let ore = (FLAT + (MOUNTAIN - FLAT) * high) * (VEINS[0] + (VEINS[1] - VEINS[0]) * vein)
                + LODE * lode * (1.0 - high);
            let home = seats.iter().map(|b| b.distance(p));
            let away = smooth(COURT[0], COURT[1], home.fold(f32::MAX, f32::min));
            let ore = START + (ore - START) * away;
            let ore = ore.max(fields.of_own(&fields.lodes, p));
            (whole(fields.at(p)), whole(ore))
        });
        let (oil, ore) = cells.unzip();
        Self {
            across,
            cell,
            oil,
            ore,
        }
    }

    /// Everything is the same everywhere.
    pub fn is_even(&self) -> bool {
        self.oil.is_empty()
    }

    /// What the cells around the place say.
    fn read(&self, cells: &[u8], p: Vec2) -> f32 {
        let q = (p / self.cell - 0.5).clamp(Vec2::ZERO, self.across.as_vec2() - 1.0);
        let (c, f) = (q.as_ivec2(), q.fract());
        let at = |dx: i32, dy: i32| {
            let c = (c + ivec2(dx, dy)).min(self.across - 1);
            f32::from(cells[(c.y * self.across.x + c.x) as usize])
        };
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let top = mix(at(0, 0), at(1, 0), f.x);
        mix(top, mix(at(0, 1), at(1, 1), f.x), f.y) * (WHOLE / 255.0)
    }
}

/// Oil a building of this kind would bring each second here.
pub fn rate(terrain: &Terrain, kind: BuildingKind, p: Vec2) -> f32 {
    let every = match kind {
        BuildingKind::Refinery => OIL_EVERY,
        BuildingKind::OilRig => RIG_EVERY,
        _ => return 0.0,
    };
    TICKS / every as f32 * terrain.yields(kind, p)
}

impl Terrain {
    /// Height of the ground before anybody dug in it.
    pub fn nature(&self, p: Vec2) -> f32 {
        let q = (p / STEP as f32)
            .round()
            .as_ivec2()
            .clamp(IVec2::ZERO, self.steps);
        self.at_step(q.x, q.y) + self.dug(q.x, q.y)
    }

    /// How many times the usual ore there is in a load from here.
    pub fn ore(&self, p: Vec2) -> f32 {
        match self.riches.is_even() {
            true => 1.0,
            false => self.riches.read(&self.riches.ore, p),
        }
    }

    /// How many times the usual oil a refinery brings here.
    pub fn oil(&self, p: Vec2) -> f32 {
        match self.riches.is_even() {
            true => 1.0,
            false => self.riches.read(&self.riches.oil, p),
        }
    }

    /// How many times the usual oil a rig brings here.
    pub fn deep_oil(&self, p: Vec2) -> f32 {
        if self.riches.is_even() {
            return 1.0;
        }
        let depth = smooth(DEEP[0], DEEP[1], -self.nature(p));
        let below = OPEN + BELOW * self.riches.read(&self.riches.oil, p);
        (SHALLOW + (1.0 - SHALLOW) * depth) * below
    }

    /// How many times the usual a building of this kind brings here.
    pub fn yields(&self, kind: BuildingKind, p: Vec2) -> f32 {
        match kind {
            BuildingKind::Refinery => self.oil(p),
            BuildingKind::OilRig => self.deep_oil(p),
            _ => 1.0,
        }
    }

    /// Nobody drills where nothing is.
    pub fn has_oil_for(&self, kind: BuildingKind, p: Vec2) -> bool {
        kind != BuildingKind::Refinery || self.oil(p) >= DRY
    }

    /// The same for a pit of this size: the mean of what is under it.
    pub fn pit_ore(&self, at: Vec2, radius: f32) -> f32 {
        let around = (0..8).map(|i| at + same::from_angle(i as f32 * TAU / 8.0) * radius * 0.6);
        (self.ore(at) + around.map(|p| self.ore(p)).sum::<f32>()) / 9.0
    }
}

#[cfg(test)]
mod tests {
    use super::super::maps::Choice;
    use super::super::orders::Command;
    use super::super::outcome::Setup;
    use super::super::{Building, Land, Scenario, Settings, pit};
    use super::*;

    const REFINERY: BuildingKind = BuildingKind::Refinery;

    fn land(name: &str, seed: u32) -> (Terrain, Vec<Vec2>, Choice) {
        let choice = Choice::named(name, Some(4)).unwrap();
        let bases = choice.seats(seed)[..2].to_vec();
        (choice.terrain(seed, &bases), bases, choice)
    }

    fn places(size: Vec2, pitch: f32) -> impl Iterator<Item = Vec2> {
        let n = (size / pitch).as_ivec2();
        (0..n.x * n.y).map(move |i| (ivec2(i % n.x, i / n.x).as_vec2() + 0.5) * pitch)
    }

    /// Everybody can begin at home, and has much better places in reach; but most of the land holds no oil at all.
    #[test]
    fn the_best_is_not_at_home() {
        for (name, seed) in [("plains", 5), ("plains", 6), ("random", 5), ("highland", 5)] {
            let (terrain, bases, choice) = land(name, seed);
            let dry = || places(terrain.size(), 32.0).filter(|p| terrain.nature(*p) > 1.0);
            let none = dry().filter(|p| terrain.oil(*p) < DRY).count();
            let share = none as f32 / dry().count() as f32;
            assert!(share > 0.6, "{name}: {share} of the land has no oil");
            let nav = Land::new(terrain.clone().into(), Vec::new()).map(choice.chunks());
            for home in &bases {
                let home = *home;
                assert!(terrain.oil(home + Vec2::Y * 80.0) > 0.6, "{name}");
                let near = || dry().filter(|p| p.distance(home) < 1300.0);
                let oil = near().map(|p| terrain.oil(p)).fold(0.0, f32::max);
                assert!(oil > 2.2, "{name}: at most {oil} near {home}");
                let mut best = 0.0f32;
                let far = dry().filter(|p| p.distance(home) < 2200.0);
                for p in far.filter(|p| terrain.ore(*p) > 1.5) {
                    if best < 2.0 && pit::fits(&nav, &terrain, &[], std::iter::empty(), p, 75.0) {
                        best = best.max(terrain.pit_ore(p, 75.0));
                    }
                }
                let own = terrain.pit_ore(home + vec2(-195.0, 10.0), 90.0);
                assert!(
                    (own - START).abs() < 0.15 && best > own * 1.7,
                    "{name}: {own} at home, {best} beyond"
                );
            }
        }
    }

    /// Whoever begins on an island has ore on it, and oil below the sea around it.
    #[test]
    fn an_island_has_its_own() {
        for seed in [5, 6] {
            let (terrain, bases, _) = land("islands", seed);
            for home in bases {
                let near =
                    |far: f32| places(terrain.size(), 24.0).filter(move |p| p.distance(home) < far);
                let dry = near(700.0).filter(|p| terrain.nature(*p) > 1.0);
                let ore = dry.map(|p| terrain.pit_ore(p, 75.0)).fold(0.0, f32::max);
                let sea = near(1400.0).filter(|p| terrain.nature(*p) < -5.0);
                let oil = sea.map(|p| terrain.deep_oil(p)).fold(0.0, f32::max);
                assert!(
                    ore > 1.5 && oil > 1.3,
                    "{seed} {home}: ore {ore}, oil {oil}"
                );
            }
        }
    }

    #[test]
    fn four_quarters_are_equally_rich() {
        let choice = Choice::named("quad", Some(4)).unwrap();
        let terrain = choice.terrain(6, &choice.seats(6)[..4]);
        let middle = terrain.size() * 0.5;
        for p in places(terrain.size(), 97.0) {
            let turned = middle + (p - middle).perp();
            for (a, b) in [
                (terrain.oil(p), terrain.oil(turned)),
                (terrain.ore(p), terrain.ore(turned)),
            ] {
                assert!((a - b).abs() < 0.12, "{a} and {b} at {p}");
            }
        }
    }

    /// A rig in deep water brings more than the best refinery, and one at the shore hardly anything.
    #[test]
    fn the_deeper_the_sea_the_more_oil() {
        let (terrain, ..) = land("strait", 5);
        let brings = |low: f32, high: f32| {
            let sea = places(terrain.size(), 24.0);
            let there = sea.filter(|p| (low..high).contains(&-terrain.nature(*p)));
            let all: Vec<f32> = there
                .map(|p| rate(&terrain, BuildingKind::OilRig, p))
                .collect();
            all.iter().sum::<f32>() / all.len() as f32
        };
        let [shore, middle, deep] = [brings(1.0, 4.0), brings(8.0, 14.0), brings(22.0, 99.0)];
        assert!(
            shore * 2.0 < middle && middle * 1.3 < deep,
            "{shore} {middle} {deep}"
        );
        assert!(deep > 0.5 * PEAK[1], "{deep}");
    }

    /// Nobody can drill where nothing is, and a good place brings as much more as it says.
    #[test]
    fn a_refinery_brings_what_its_place_holds() {
        let setup = Setup::default();
        let home = setup.home(0);
        let mut sim = Scenario::Match(setup).start(Settings::default());
        let terrain = sim.world.resource::<Land>().terrain.clone();
        let near = || places(terrain.size(), 24.0).filter(|p| p.distance(home) < 1500.0);
        let mut best: Vec<Vec2> = near().collect();
        best.sort_by(|a, b| terrain.oil(*b).total_cmp(&terrain.oil(*a)));
        let none = near().filter(|p| terrain.oil(*p) == 0.0 && p.distance(home) > 500.0);
        let build = |at| Command::Build {
            kind: REFINERY,
            owner: 0,
            at,
            angle: 0.0,
        };
        let count = |sim: &mut super::super::Sim| {
            let mut all = sim.world.query::<&Building>();
            let own = all
                .iter(&sim.world)
                .filter(|b| b.kind == REFINERY && b.owner == 0);
            own.map(|b| b.at).collect::<Vec<_>>()
        };
        none.take(40).for_each(|p| sim.send(build(p)));
        sim.step();
        assert_eq!(count(&mut sim).len(), 1);
        best.iter()
            .step_by(9)
            .take(40)
            .for_each(|p| sim.send(build(*p)));
        sim.step();
        let there = count(&mut sim);
        assert!(there.len() > 1);
        // Both work from now on.
        let world = &mut sim.world;
        let mut all = world.query::<&mut Building>();
        for mut b in all.iter_mut(world).filter(|b| b.kind == REFINERY) {
            (b.done, b.stock[1]) = (true, 0);
        }
        (0..600).for_each(|_| sim.step());
        let made = sim.world.resource::<crate::sim::economy::Economy>().side[0].made[1] as f32;
        let says: f32 = there.iter().map(|p| rate(&terrain, REFINERY, *p)).sum();
        assert!(says > 1.4, "{says}");
        assert!(
            (made / 30.0 - says).abs() < 0.25,
            "{made} made, {says} a second said"
        );
    }

    #[test]
    fn everything_is_the_same_on_a_test_field() {
        let terrain = Terrain::plain(IVec2::splat(8), 9.0);
        let p = Vec2::splat(300.0);
        assert_eq!(
            [terrain.oil(p), terrain.ore(p), terrain.deep_oil(p)],
            [1.0; 3]
        );
    }
}
