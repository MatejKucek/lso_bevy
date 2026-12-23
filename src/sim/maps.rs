//! The maps one can play on: what they are called, how large they can be, where the bases lie, and who makes the
//! land.

use super::OWNERS;
use super::relief;
use super::terrain::Terrain;
use crate::nav::CHUNK;
use bevy::math::{IVec2, Vec2, vec2};
use std::f32::consts::TAU;

/// The large forms of a map.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    /// Hills with a chain of mountains across the way between the first two bases.
    Plains,
    /// Whatever the seed and the wishes for water and mountains give.
    Natural,
    /// The same for everybody: a quarter of the land, turned three times.
    Quad,
    Strait,
    Islands,
    Highland,
    Valley,
    Metropolis,
}

pub struct Map {
    pub name: &'static str,
    pub about: &'static str,
    pub style: Style,
    /// The bases are apart by water, and everybody starts with a harbour.
    pub by_sea: bool,
}

const fn map(name: &'static str, style: Style, about: &'static str) -> Map {
    Map {
        name,
        about,
        style,
        by_sea: matches!(style, Style::Strait | Style::Islands),
    }
}

pub const LIST: [Map; 8] = [
    map(
        "plains",
        Style::Plains,
        "Open hills, a chain of mountains with three passes between the first two bases, lakes.",
    ),
    map(
        "random",
        Style::Natural,
        "Plains, forests, ranges, rivers and lakes as the number of the land has it. You choose how much of each.",
    ),
    map(
        "quad",
        Style::Quad,
        "Four equal quarters around the middle. Nobody has the better land.",
    ),
    map(
        "strait",
        Style::Strait,
        "Two coasts with the sea between them. Everybody has a harbour and some ships.",
    ),
    map(
        "islands",
        Style::Islands,
        "An island for everybody and a volcano in the middle. Only ships and aircraft get across.",
    ),
    map(
        "highland",
        Style::Highland,
        "High plateaus with steep sides. The way leads through the canyons between them.",
    ),
    map(
        "valley",
        Style::Valley,
        "One wide valley between high mountains, with a river that can be crossed at its fords.",
    ),
    map(
        "metropolis",
        Style::Metropolis,
        "A large city in the middle of the land and smaller towns around it. Houses stop views and shots until they fall.",
    ),
];

/// Lengths of a side one can choose, in kilometres of 1024 m.
pub const SIZES: [i32; 5] = [2, 4, 8, 16, 32];

/// A map as it is to be made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Choice {
    /// Place in `LIST`.
    pub map: usize,
    /// One of `SIZES`.
    pub size: i32,
    /// From 0, none, to 3, much. The water and the mountains only count on the random map.
    pub water: u8,
    pub mountains: u8,
    pub forest: u8,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            map: 0,
            size: 4,
            water: 1,
            mountains: 2,
            forest: 2,
        }
    }
}

/// The number in `LIST` of the map with this name.
pub fn find(name: &str) -> Option<usize> {
    LIST.iter().position(|m| m.name == name)
}

impl Choice {
    pub fn map(&self) -> &'static Map {
        &LIST[self.map]
    }

    pub fn chunks(&self) -> IVec2 {
        IVec2::splat(self.size * 1024 / CHUNK)
    }

    pub fn side(&self) -> f32 {
        (self.size * 1024) as f32
    }

    /// Players that find room.
    pub fn most_players(&self) -> usize {
        if self.size < 4 { 4 } else { OWNERS }
    }

    /// Where the bases lie, in the order in which seats are taken: the first two are far from each other.
    pub fn seats(&self, seed: u32) -> [Vec2; OWNERS] {
        let side = self.side();
        match self.map().style {
            Style::Plains if self.size == 4 => super::scenario::SEATS,
            Style::Strait => std::array::from_fn(|i| {
                let west = i % 2 == 0;
                // The two in the middle of each coast come first.
                let row = [1.0, 2.0, 0.0, 3.0][i / 2];
                let row = if west { row } else { 3.0 - row };
                let rows = if self.size < 4 { 2.0 } else { 4.0 };
                let y = side * ((row % rows) + 0.5) / rows;
                let shore = relief::strait_shore(side, y, west);
                let x = if west { shore - 480.0 } else { shore + 480.0 };
                vec2(x.clamp(330.0, side - 330.0), y)
            }),
            Style::Islands => std::array::from_fn(|i| {
                // Opposite each other, then those between.
                let turn = [0.0, 4.0, 2.0, 6.0, 1.0, 5.0, 3.0, 7.0][i] / 8.0;
                let way = Vec2::from_angle((turn + 0.0625) * TAU);
                side * 0.5 + way * side * 0.37
            }),
            Style::Valley => std::array::from_fn(|i| {
                let columns = if self.size < 4 { 2.0 } else { 4.0 };
                let column = [0.0, 3.0, 0.0, 3.0, 1.0, 2.0, 1.0, 2.0][i] % columns;
                let x = side * (column + 0.5) / columns;
                let above = matches!(i, 0 | 3 | 4 | 7);
                let away = (side * 0.1).clamp(500.0, 1100.0);
                let y = relief::valley_line(side, seed, x);
                vec2(x, if above { y - away } else { y + away })
            }),
            _ => {
                let low = (side * 0.176).max(430.0);
                let (high, middle) = (side - low, side * 0.5);
                [
                    vec2(low, high),
                    vec2(high, low),
                    vec2(low, low),
                    vec2(high, high),
                    vec2(middle, high),
                    vec2(middle, low),
                    vec2(low, middle),
                    vec2(high, middle),
                ]
            }
        }
    }

    /// Makes the land for the bases at these places.
    pub fn terrain(&self, seed: u32, bases: &[Vec2]) -> Terrain {
        // The same land for everybody means the same place for everybody, whoever plays.
        let seats = self.seats(seed);
        let bases = match self.map().style {
            Style::Quad if bases.iter().any(|b| seats[4..].contains(b)) => &seats[..],
            Style::Quad => &seats[..4],
            _ => bases,
        };
        if self.map().style == Style::Plains {
            let land = Terrain::generate(self.chunks(), bases, 0.0, seed);
            return relief::with_forest(land, self.forest, seed, bases);
        }
        relief::make(self, seed, bases)
    }
}

#[cfg(test)]
mod tests {
    use super::super::buildings::BuildingKind;
    use super::super::outcome::{Seat, Setup};
    use super::super::terrain::STEP;
    use super::super::units::Domain;
    use super::super::{Building, Land, Sea, Settings, base, scenario::Scenario};
    use super::*;
    use std::sync::Arc;

    fn choice(name: &str, size: i32) -> Choice {
        Choice {
            map: find(name).unwrap(),
            size,
            ..Choice::default()
        }
    }

    /// Everybody can walk to everybody, or go there by ship, on every map and with every number.
    #[test]
    fn all_bases_can_be_reached() {
        for (map, about) in LIST.iter().enumerate() {
            for (size, seed) in [(2, 1), (2, 2), (4, 3)] {
                let choice = Choice {
                    map,
                    size,
                    water: 3,
                    mountains: 3,
                    ..Choice::default()
                };
                let bases = &choice.seats(seed)[..choice.most_players()];
                let land = Land::new(Arc::new(choice.terrain(seed, bases)), Vec::new());
                let nav = land.map(choice.chunks());
                let place = format!("{} of {size} km, number {seed}", about.name);
                for base in bases {
                    assert!(
                        base::fits(
                            &nav,
                            &land.sea_map(choice.chunks()),
                            &[],
                            BuildingKind::Headquarters,
                            *base
                        ),
                        "no room at {base} on {place}"
                    );
                    let same = nav.region(*base) == nav.region(bases[0]);
                    assert!(nav.region(*base).is_some(), "{base} is blocked on {place}");
                    assert!(same || about.by_sea, "no way to {base} on {place}");
                }
            }
        }
    }

    /// On the maps of the sea everybody gets a yard at the same water.
    #[test]
    fn harbours_lie_at_one_sea() {
        for (name, size) in [("strait", 2), ("islands", 2), ("strait", 4), ("islands", 4)] {
            let mut setup = Setup {
                map: choice(name, size),
                ..Setup::default()
            };
            setup
                .seats
                .fill(Seat::Machine(super::super::outcome::Level::Easy));
            setup.fit();
            let mut sim = Scenario::Match(setup).start(Settings::default());
            let world = &mut sim.world;
            let yards: Vec<(u8, Vec2)> = world
                .query::<&Building>()
                .iter(world)
                .filter(|b| b.kind == BuildingKind::Shipyard)
                .map(|b| (b.owner, b.at))
                .collect();
            assert_eq!(yards.len(), setup.map.most_players(), "{name} of {size} km");
            let mut regions: Vec<Option<u32>> = Vec::new();
            let ships: Vec<Vec2> = world
                .query::<(&super::super::Pos, &super::super::Unit)>()
                .iter(world)
                .filter(|(_, u)| {
                    let domain = u.kind.def().domain;
                    matches!(domain, Domain::Water | Domain::Deep)
                })
                .map(|(p, _)| p.0)
                .collect();
            let sea = &world.resource::<Sea>().0.map;
            regions.extend(ships.iter().map(|p| sea.region(*p)));
            regions.dedup();
            assert_eq!(regions.len(), 1, "{name} of {size} km");
        }
    }

    /// The same number gives the same land, however many threads there are, and another number another one.
    #[test]
    fn land_only_depends_on_its_number() {
        let choice = choice("random", 2);
        let bases = &choice.seats(5)[..2];
        let make = |threads: usize, seed: u32| {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap();
            let land = pool.install(|| choice.terrain(seed, bases));
            let all = (0..=land.steps).flat_map(|y| (0..=land.steps).map(move |x| (x, y)));
            all.map(|(x, y)| land.at_step(x, y).to_bits())
                .collect::<Vec<u32>>()
        };
        let first = make(1, 5);
        assert!(first == make(7, 5));
        assert!(first != make(7, 6));
    }

    /// There is as much water as was asked for, more or less.
    #[test]
    fn water_is_what_was_asked_for() {
        let mut last = -0.01;
        for water in 0..=3 {
            let choice = Choice {
                water,
                ..choice("random", 4)
            };
            let bases = &choice.seats(9)[..2];
            let land = choice.terrain(9, bases);
            let all = (0..land.steps * land.steps / 16).map(|i| {
                let across = land.steps / 4;
                land.at_step(i % across * 4, i / across * 4)
            });
            let wet =
                all.filter(|h| *h < 0.0).count() as f32 * 16.0 / (land.steps * land.steps) as f32;
            assert!(wet > last, "{wet} with {water}");
            assert!(
                (0.0..0.5).contains(&wet) && (water > 0) == (wet > 0.0),
                "{wet} with {water}"
            );
            last = wet;
        }
        assert!(last > 0.15, "{last}");
        assert_eq!(STEP, 4);
    }

    /// The edge of a tile is kept twice. Whoever digs across it must change both, or the land would tear, and only the
    /// tiles he digs in are copied.
    #[test]
    fn digging_across_tiles_leaves_no_step() {
        let mut land = choice("random", 2).terrain(3, &[Vec2::splat(600.0)]);
        let before = land.clone();
        let edge = super::super::terrain::TILE;
        let at = IVec2::splat(edge * 2);
        land.shape(at - 3, at + 3, false, |_, old| old - 5.0);
        let place = (at * STEP).as_vec2();
        for i in -40..=40 {
            for way in [Vec2::X, Vec2::Y, Vec2::ONE] {
                let p = place + way * i as f32 * 0.5;
                let near = land.height(p + way * 0.01) - land.height(p - way * 0.01);
                assert!(near.abs() < 0.3, "a step of {near} at {p}");
            }
        }
        for y in -5..=5 {
            for x in -5..=5 {
                let c = at + IVec2::new(x, y);
                let dug = if x.abs() <= 3 && y.abs() <= 3 {
                    5.0
                } else {
                    0.0
                };
                assert!((land.dug(c.x, c.y) - dug).abs() < 1e-3, "at {c}");
                assert!((before.at_step(c.x, c.y) - land.at_step(c.x, c.y) - dug).abs() < 1e-3);
            }
        }
        assert_eq!(land.copied(&before), 4);
    }
}
