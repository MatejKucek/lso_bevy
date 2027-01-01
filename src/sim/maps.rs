//! The maps one can play on: what they are called, how large they can be, where the bases lie, and who makes the
//! land.

use crate::same;
use super::earth;
use super::kept::Kept;
use super::places;
use super::relief::{self, RING};
use super::riches::Riches;
use super::terrain::Terrain;
use crate::nav::CHUNK;
use bevy::math::{IVec2, Vec2, Vec3, ivec2, vec2, vec3};
use std::f32::consts::TAU;
use std::sync::Arc;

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
    /// Table mountains with canyons between them.
    Canyons,
    /// Mountains everywhere but on the ways.
    Alpine,
    /// The sea reaches far into high land.
    Fjords,
    /// A lake in an old volcano.
    Caldera,
    /// Two lands in opposite corners with the sea in the other two, and one way across between them.
    Isthmus,
    /// The Earth.
    World,
}

/// What the ground is like and what grows on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Clime {
    #[default]
    Temperate,
    Desert,
    Boreal,
    Volcanic,
}

impl Clime {
    pub const ALL: [Self; 4] = [Self::Temperate, Self::Desert, Self::Boreal, Self::Volcanic];

    pub fn name(self) -> &'static str {
        ["temperate", "desert", "northern", "volcanic"][self as usize]
    }

    /// What `Terrain::clime` says, and how much more forest grows than in the temperate one.
    pub fn numbers(self) -> (Vec3, f32) {
        match self {
            Self::Temperate => (Vec3::ZERO, 0.0),
            Self::Desert => (Vec3::X, -0.34),
            Self::Boreal => (vec3(0.0, 0.72, 0.0), 0.06),
            Self::Volcanic => (Vec3::Z, -0.10),
        }
    }
}

/// Under which heading a map is listed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Earth,
    Ready,
    Land,
    Sea,
}

impl Group {
    pub const ALL: [Self; 4] = [Self::Earth, Self::Ready, Self::Land, Self::Sea];

    pub fn name(self) -> &'static str {
        ["The Earth", "Wild places", "By land", "By sea"][self as usize]
    }
}

pub struct Map {
    pub name: &'static str,
    pub about: &'static str,
    pub style: Style,
    /// The bases are apart by water, and everybody starts with a harbour.
    pub by_sea: bool,
    pub group: Group,
    /// The climate and the number of the land it has at first.
    pub clime: Clime,
    pub seed: u32,
}

const fn map(name: &'static str, style: Style, about: &'static str) -> Map {
    Map {
        name,
        about,
        style,
        by_sea: matches!(style, Style::Strait | Style::Islands),
        group: match style {
            Style::Strait | Style::Islands => Group::Sea,
            Style::World => Group::Earth,
            _ => Group::Land,
        },
        clime: Clime::Temperate,
        seed: 7,
    }
}

/// A map with a climate and a number that go well together.
const fn ready(
    name: &'static str,
    style: Style,
    clime: Clime,
    seed: u32,
    about: &'static str,
) -> Map {
    Map {
        group: Group::Ready,
        clime,
        seed,
        ..map(name, style, about)
    }
}

pub const LIST: [Map; 15] = [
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
    ready(
        "red canyon",
        Style::Canyons,
        Clime::Desert,
        7,
        "Table mountains of red stone in two storeys. Everything goes through the canyons between them.",
    ),
    ready(
        "frozen crown",
        Style::Alpine,
        Clime::Boreal,
        7,
        "Snowy mountains all around, and narrow valleys from each base to the middle and to its neighbours.",
    ),
    ready(
        "emerald fjords",
        Style::Fjords,
        Clime::Temperate,
        7,
        "Arms of the sea between high walls part the bases. By land the way leads through the middle.",
    ),
    ready(
        "crater lake",
        Style::Caldera,
        Clime::Volcanic,
        7,
        "A lake in an old volcano with a young one in it. The wall around it has a gap towards each base.",
    ),
    ready(
        "fire isles",
        Style::Islands,
        Clime::Volcanic,
        5,
        "Black islands around a volcano. Only ships and aircraft get across.",
    ),
    ready(
        "supreme isthmus",
        Style::Isthmus,
        Clime::Temperate,
        7,
        "Two large lands, two seas, and one bridge of land between them that everybody wants to hold. Best in two teams.",
    ),
    map(
        "world",
        Style::World,
        "The whole Earth, twice as wide as high, with its mountains, deserts, straits, rivers and cities.",
    ),
];

/// Lengths of a side one can choose, in kilometres of 1024 m.
pub const SIZES: [i32; 7] = [2, 4, 8, 16, 32, 64, 128];

/// A map as it is to be made.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Choice {
    /// Place in `LIST`.
    pub map: usize,
    /// One of `SIZES`.
    pub size: i32,
    /// From 0, none, to 3, much. The water and the mountains only count on the random map.
    pub water: u8,
    pub mountains: u8,
    pub forest: u8,
    /// Does not count on the map of the Earth, which has its own.
    pub clime: Clime,
    /// Places where one can begin, one of `places::COUNTS`. The map may have room for fewer.
    pub slots: u8,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            map: 0,
            size: 4,
            water: 1,
            mountains: 2,
            forest: 2,
            clime: Clime::Temperate,
            slots: 8,
        }
    }
}

/// The number in `LIST` of the map with this name.
pub fn find(name: &str) -> Option<usize> {
    LIST.iter().position(|m| m.name == name)
}

impl Choice {
    /// The map with this name, as it is at first, in the smallest size it has from this one on.
    pub fn named(name: &str, size: Option<i32>) -> Option<Self> {
        let mut choice = Self::default().of(find(name)?);
        if let Some(size) = size {
            choice.size = *choice.sizes().iter().find(|s| **s >= size)?;
        }
        Some(choice)
    }

    pub fn map(&self) -> &'static Map {
        &LIST[self.map]
    }

    /// This map as it is at first; only its size stays, as far as it can.
    pub fn of(self, map: usize) -> Self {
        let mut choice = Self {
            map,
            clime: LIST[map].clime,
            ..self
        };
        let sizes = choice.sizes();
        let least = match choice.map().style {
            Style::World if self.map != map => 32,
            _ => sizes[0],
        };
        choice.size = self.size.clamp(least, sizes[sizes.len() - 1]);
        choice
    }

    /// Those of `SIZES` that this map can have.
    pub fn sizes(&self) -> &'static [i32] {
        match self.map().style {
            // Smaller ones have no room between Europe and Russia.
            Style::World => &SIZES[3..],
            Style::Isthmus => &SIZES[4..6],
            Style::Canyons | Style::Alpine | Style::Fjords | Style::Caldera => &SIZES[1..],
            _ => &SIZES,
        }
    }

    /// Kilometres both ways.
    pub fn kilometres(&self) -> IVec2 {
        match self.map().style {
            Style::World => ivec2(self.size, self.size / 2),
            _ => IVec2::splat(self.size),
        }
    }

    pub fn chunks(&self) -> IVec2 {
        self.kilometres() * 1024 / CHUNK
    }

    /// Metres both ways.
    pub fn extent(&self) -> Vec2 {
        (self.kilometres() * 1024).as_vec2()
    }

    /// Metres of the longer side.
    pub fn side(&self) -> f32 {
        (self.size * 1024) as f32
    }

    /// Players that would find room on it.
    pub fn room(&self) -> usize {
        let side = self.side();
        let room = match self.map().style {
            Style::Strait => places::strait_room(side),
            Style::World => earth::room(self.extent()),
            Style::Isthmus => 64,
            Style::Fjords | Style::Caldera => places::sector_room(side),
            Style::Valley => places::valley_room(side),
            // Every island has its own water around it.
            Style::Islands => places::field_room(side, relief::ISLE),
            _ => places::field_room(side, places::APART),
        };
        room.max(if self.size < 4 { 4 } else { 8 })
    }

    /// Players that can take part: as many as there are to be places, if they find room.
    pub fn most_players(&self) -> usize {
        usize::from(self.slots).min(self.room())
    }

    /// The same map with so many places, larger if it has to be.
    pub fn with_slots(mut self, slots: usize) -> Self {
        self.slots = slots as u8;
        for size in self.sizes() {
            if *size > self.size && self.room() < slots {
                self.size = *size;
            }
        }
        self
    }

    /// Where the bases lie, in the order in which seats are taken: the first two are far from each other.
    pub fn seats(&self, seed: u32) -> Vec<Vec2> {
        let (side, count) = (self.side(), self.most_players());
        let style = self.map().style;
        if style == Style::World {
            return earth::seats(self.extent(), count);
        }
        if style == Style::Isthmus {
            return places::isthmus(side, count);
        }
        if count > 8 {
            return match style {
                Style::Strait => places::strait(side, count),
                Style::Fjords | Style::Caldera => places::sectors(side, count),
                Style::Valley => places::valley(side, seed, count),
                _ => places::field(side, count),
            };
        }
        let mut seats = self.eight(seed).to_vec();
        seats.truncate(count);
        seats
    }

    /// The places of up to eight players.
    fn eight(&self, seed: u32) -> [Vec2; 8] {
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
            Style::Islands | Style::Canyons | Style::Alpine | Style::Fjords | Style::Caldera => {
                std::array::from_fn(|i| {
                    // Opposite each other, then those between.
                    let turn = [0.0, 4.0, 2.0, 6.0, 1.0, 5.0, 3.0, 7.0][i] / 8.0;
                    let way = same::from_angle((turn + 0.0625) * TAU);
                    side * 0.5 + way * side * RING
                })
            }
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
        self.make(seed, bases, false)
    }

    /// The same land, but quicker if it has been made before on this computer.
    pub fn terrain_again(&self, seed: u32, bases: &[Vec2]) -> Terrain {
        self.make(seed, bases, true)
    }

    fn make(&self, seed: u32, bases: &[Vec2], again: bool) -> Terrain {
        // The same land for everybody means the same place for everybody, whoever plays.
        let seats = match self.most_players() {
            ..=8 => self.eight(seed).to_vec(),
            _ => self.seats(seed),
        };
        let begin = bases;
        let bases = match self.map().style {
            Style::Quad if seats.len() > 8 || bases.iter().any(|b| seats[4..].contains(b)) => {
                &seats[..]
            }
            Style::Quad => &seats[..4],
            _ => bases,
        };
        let mut land = self.shape(seed, bases, again);
        let four = self.map().style == Style::Quad;
        land.riches = Arc::new(Riches::new(&land, begin, &seats, four, seed));
        land
    }

    fn shape(&self, seed: u32, bases: &[Vec2], again: bool) -> Terrain {
        // On the largest maps it is made like all others, on a grid, or it would take minutes.
        if self.map().style == Style::Plains && self.size <= 32 {
            let land = Terrain::generate(self.chunks(), bases, 0.0, seed);
            return relief::with_forest(land, self, seed, bases);
        }
        let kept = again.then(|| Kept::new(self, seed, bases)).flatten();
        relief::make(self, seed, bases, kept.as_ref())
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

    fn choice(name: &str, size: i32) -> Choice {
        Choice {
            map: find(name).unwrap(),
            size,
            ..Choice::default()
        }
    }

    /// Every map has as many places as are asked for, on the map and apart from each other, whatever its size.
    #[test]
    fn every_number_of_places_has_room() {
        for (map, about) in LIST.iter().enumerate() {
            let first = Choice::default().of(map);
            for size in first.sizes().iter().copied() {
                let room = Choice { size, ..first }.room();
                for slots in places::COUNTS.into_iter().filter(|c| *c <= room) {
                    let slots = slots as u8;
                    let choice = Choice {
                        size,
                        slots,
                        ..first
                    };
                    let place = format!("{slots} on {} of {size} km", about.name);
                    let (seats, edge) = (choice.seats(5), choice.chunks() * crate::nav::CHUNK);
                    assert!(seats.len() >= slots as usize, "{place}: {}", seats.len());
                    assert_eq!(choice.most_players(), slots as usize, "{place}");
                    let seats = &seats[..slots as usize];
                    let near = 250.0;
                    let inside = |p: &Vec2| {
                        p.min_element() > near && (edge.as_vec2() - *p).min_element() > near
                    };
                    assert!(seats.iter().all(inside), "off the map: {place}");
                    let least = places::closest(seats);
                    assert!(least >= places::APART - 1.0, "{place}: {least} m apart");
                }
            }
            let most = first.with_slots(64);
            assert_eq!(most.most_players(), 64, "{}", about.name);
        }
    }

    /// The same as below with 64 players, whose bases lie where nobody has looked.
    #[test]
    fn bases_of_many_can_be_reached() {
        use rayon::prelude::*;
        (0..LIST.len()).into_par_iter().for_each(|map| {
            let about = &LIST[map];
            let choice = Choice::default().of(map).with_slots(64);
            let bases = choice.seats(3);
            let land = Land::new(Arc::new(choice.terrain(3, &bases)), Vec::new());
            let (nav, sea) = (land.map(choice.chunks()), land.sea_map(choice.chunks()));
            let place = format!("{} of {} km", about.name, choice.size);
            for (seat, base) in bases.iter().enumerate() {
                // On the Earth everybody reaches those of the same land.
                let first = match about.style {
                    Style::World => {
                        let lands = earth::starts(bases.len());
                        lands.iter().position(|s| s.land == lands[seat].land).unwrap()
                    }
                    _ => 0,
                };
                let kind = BuildingKind::Headquarters;
                assert!(
                    base::fits(&nav, &sea, &[], kind, *base),
                    "no room at {base} on {place}"
                );
                let there = nav.region(*base);
                assert!(there.is_some(), "{base} is blocked on {place}");
                let same = there == nav.region(bases[first]);
                assert!(same || about.by_sea, "no way to {base} on {place}");
            }
        });
    }

    /// Everybody can walk to everybody, or go there by ship, on every map and with every number.
    #[test]
    fn all_bases_can_be_reached() {
        for (map, about) in LIST.iter().enumerate() {
            let sizes = Choice::default().of(map).sizes();
            for (size, seed) in [(sizes[0], 1), (sizes[0], 2), (sizes[1], 3)] {
                // The Earth is large, and has the same coasts whatever its number.
                if about.style == Style::World && seed == 2 {
                    continue;
                }
                let choice = Choice {
                    map,
                    size,
                    water: 3,
                    mountains: 3,
                    ..Choice::default()
                };
                let bases = &choice.seats(seed);
                let land = Land::new(Arc::new(choice.terrain(seed, bases)), Vec::new());
                let nav = land.map(choice.chunks());
                let place = format!("{} of {size} km, number {seed}", about.name);
                for (seat, base) in bases.iter().enumerate() {
                    let first = match about.style {
                        Style::World => {
                            let lands: Vec<u8> =
                                earth::starts(bases.len()).iter().map(|s| s.land).collect();
                            bases[lands.iter().position(|l| *l == lands[seat]).unwrap()]
                        }
                        _ => bases[0],
                    };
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
                    let same = nav.region(*base) == nav.region(first);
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
            let steps = land.steps;
            let all = (0..=steps.y).flat_map(|y| (0..=steps.x).map(move |x| (x, y)));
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
            let count = land.steps.element_product();
            let all = (0..count / 16).map(|i| {
                let across = land.steps.x / 4;
                land.at_step(i % across * 4, i / across * 4)
            });
            let wet = all.filter(|h| *h < 0.0).count() as f32 * 16.0 / count as f32;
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
