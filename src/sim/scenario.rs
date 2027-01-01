//! Matches one can start.

use super::base::{self, Rules};
use super::buildings::BuildingKind;
use super::convoy::Convoys;
use super::economy::Economy;
use super::maps::Style;
use super::nation::{Nations, regard::Regards};
use super::orders::{Command, Ordered};
use super::outcome::{Level, Outcome, Seat, Setup};
use super::pit::{Pit, Pits};
use super::travel::{Mode, Order, Route};
use super::units::{Chassis, UnitKind};
use super::vision::Vision;
use super::works::barter::Barter;
use super::{
    Land, Owners, Relations, Sea, Settings, Sim, airfield, city, course, earth, orders, places,
    terrain::Terrain, transport,
};
use crate::nav::{CHUNK, Nav, NavMap};
use crate::same::{self, SameAngle};
use bevy::math::{IVec2, Vec2, vec2};
use bevy::prelude::*;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Scenario {
    /// A base each, a pit beside it, and an opponent who builds up and attacks in waves.
    Skirmish,
    /// The same as the player has set it up.
    Match(Setup),
    /// The same with so many more units for each of the first two players, who cross the whole map.
    March(Setup, usize),
    /// Two armies of this many units that march into each other.
    Clash(usize),
    /// The same with a working base behind each army.
    War(usize),
    /// Two airfields and so many aircraft that attack each other's base.
    Air(usize),
    /// Units on the 10 km course of the C# benchmark: all to the middle of the spiral, or everybody to a
    /// place of his own.
    Spiral(usize),
    Goals(usize),
    /// All special weapons on a small field.
    Arms,
    /// The skirmish, with everything that `works` has to offer already there.
    Works,
    /// The sea between the two bases; each has a harbour, an oil rig and a small fleet.
    Strait,
    /// Two fleets of this many ships on the same sea.
    Fleets(usize),
    /// Every unit and building side by side, only to look at them.
    Showcase,
}

/// Chunks along a side of the playable map, 4 km.
const LAND: IVec2 = IVec2::splat(32);
const COURSE: IVec2 = IVec2::splat(80);
pub const BASES: [Vec2; 2] = [vec2(720.0, 3376.0), vec2(3376.0, 720.0)];
/// The bases of the strait.
pub const SHORES: [Vec2; 2] = [vec2(820.0, 2048.0), vec2(3276.0, 2048.0)];

/// Small random numbers that are the same on every machine.
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn place(&mut self, size: Vec2) -> Vec2 {
        vec2(self.roll(), self.roll()) * size
    }
}

impl Scenario {
    pub fn start(self, settings: Settings) -> Sim {
        match self {
            Scenario::Skirmish => skirmish(settings),
            Scenario::Showcase => super::showcase::start(settings),
            Scenario::Arms => super::range::start(settings),
            Scenario::Match(setup) => match_of(setup, settings),
            Scenario::March(setup, count) => march(setup, count, settings),
            Scenario::Clash(count) => clash(count, settings),
            Scenario::Works => super::works::stage::start(settings),
            Scenario::War(count) => {
                let mut sim = clash(count, settings);
                sim.install(|world| {
                    let mut rules = world.resource_mut::<Rules>();
                    rules.machine[..2].fill(true);
                    rules.pace = 4.0;
                    for (owner, middle) in BASES.into_iter().enumerate() {
                        settle(world, owner as u8, middle, owner == 1);
                    }
                });
                sim
            }
            Scenario::Strait => strait(settings),
            Scenario::Fleets(count) => fleets(count, settings),
            Scenario::Air(count) => air(count, settings),
            Scenario::Spiral(count) | Scenario::Goals(count) => {
                let land = Land::new(Arc::new(Terrain::flat(COURSE)), course::shapes());
                let mut sim = Sim::new(land, COURSE, settings);
                let own_goal = matches!(self, Scenario::Goals(_));
                sim.install(|world| crowd(world, count, own_goal));
                sim
            }
        }
    }
}

pub fn playable(field: f32, settings: Settings) -> Sim {
    let land = Land::new(
        Arc::new(Terrain::generate(LAND, &BASES, field, 7)),
        Vec::new(),
    );
    Sim::new(land, LAND, settings)
}

/// Puts up finished buildings.
pub fn build(world: &mut World, list: &[(BuildingKind, u8, Vec2)]) {
    let turned: Vec<_> = list.iter().map(|(k, o, at)| (*k, *o, *at, 0.0)).collect();
    build_turned(world, &turned);
}

/// The same with the angle of each.
pub fn build_turned(world: &mut World, list: &[(BuildingKind, u8, Vec2, f32)]) {
    world.resource_scope(|world, mut land: Mut<Land>| {
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for (kind, owner, at, angle) in list {
            let frame = base::site(*kind, *at, *angle);
            let (min, max) = frame.bounds();
            (lo, hi) = (lo.min(min), hi.max(max));
            if let Some((min, max)) = airfield::level(&mut land, *kind, frame) {
                (lo, hi) = (lo.min(min), hi.max(max));
                let mut vision = world.resource_mut::<Vision>();
                vision.survey(&land, min, max);
            }
            base::put_up_turned(&mut world.commands(), &mut land, *kind, *owner, frame, true);
        }
        world.flush();
        land.changed(&mut world.resource_mut::<Nav>(), lo, hi);
        land.sea_changed(&mut world.resource_mut::<Sea>(), lo, hi);
    });
}

/// A base that can do everything, as seen by the owner whose enemy is towards +x and -y.
const START: [(BuildingKind, f32, f32); 12] = {
    use BuildingKind::*;
    [
        (Headquarters, 0.0, 0.0),
        (SteelMill, -70.0, 0.0),
        (Refinery, 0.0, 80.0),
        (ChipFactory, -72.0, 75.0),
        (Fundraising, 60.0, 50.0),
        (Fundraising, 96.0, 50.0),
        (Enlistment, 76.0, 92.0),
        (Storage, -10.0, -55.0),
        (VehicleFactory, 80.0, -15.0),
        (Barracks, 48.0, -66.0),
        (Bunker, 135.0, -60.0),
        (Bunker, 60.0, -135.0),
    ]
};
const START_PIT: (Vec2, f32) = (vec2(-195.0, 10.0), 90.0);

/// The base of `owner` with workers and something to begin with.
pub fn settle(world: &mut World, owner: u8, middle: Vec2, turned: bool) {
    let place = |p: Vec2| middle + if turned { -p } else { p };
    let list = START.map(|(kind, x, y)| (kind, owner, place(vec2(x, y))));
    build(world, &list);
    let mut buildings = world.query::<&mut super::Building>();
    for mut building in buildings.iter_mut(world) {
        if building.owner == owner && building.kind == BuildingKind::Headquarters {
            building.stock = [150, 60, 30];
        }
    }
    let side = &mut world.resource_mut::<Economy>().side[owner as usize];
    (side.money, side.people) = (300.0, 60.0);
    let (at, radius) = START_PIT;
    let terrain = world.resource::<Land>().terrain.clone();
    let pit = Pit::staked(owner, place(at), radius, &terrain);
    world.resource_mut::<Pits>().0.push(pit);
    let map = world.resource::<Nav>().map.clone();
    // Who has convoys needs no trucks for goods.
    let trucks = if world.resource::<Convoys>().on[owner as usize] {
        0
    } else {
        2
    };
    let crew = [(UnitKind::WORKER, 30, 2.0), (UnitKind::TRUCK, trucks, 10.0)];
    let mut list = Vec::new();
    for (row, (kind, count, pitch)) in crew.into_iter().enumerate() {
        for i in 0..count {
            let p = vec2(-24.0 + i as f32 * pitch, 26.0 + row as f32 * 12.0);
            let p = map.nearest_free(place(p), None, 40).unwrap_or(place(p));
            list.push(base::unit(kind, owner, p, 0.0));
        }
    }
    world.spawn_batch(list);
}

pub fn skirmish(settings: Settings) -> Sim {
    let mut sim = playable(0.0, settings);
    sim.install(|world| {
        let mut rules = world.resource_mut::<Rules>();
        rules.machine[1] = true;
        rules.pace = 4.0;
        world.resource_mut::<Outcome>().counts = true;
        for (owner, middle) in BASES.into_iter().enumerate() {
            let front = (BASES[1 - owner] - middle).normalize();
            settle(world, owner as u8, middle, owner == 1);
            army(world, owner as u8, middle + front * 230.0, front, 80, None);
            world.resource_mut::<Rules>().rally[owner] = Some(middle + front * 180.0);
        }
        let mut buildings = world.query::<&mut super::Building>();
        for mut building in buildings.iter_mut(world) {
            let home = BASES[building.owner as usize];
            let front = (BASES[1 - building.owner as usize] - home).normalize();
            building.rally = home + front * 180.0 + (building.at - home) * 0.4;
        }
    });
    sim
}

/// Where the bases lie, in the order in which seats are taken.
pub const SEATS: [Vec2; 8] = [
    BASES[0],
    BASES[1],
    vec2(720.0, 720.0),
    vec2(3376.0, 3376.0),
    vec2(2048.0, 3400.0),
    vec2(2048.0, 700.0),
    vec2(700.0, 2048.0),
    vec2(3400.0, 2048.0),
];

fn match_of(setup: Setup, settings: Settings) -> Sim {
    let owners: Vec<usize> = setup.owners().collect();
    let bases = setup.bases();
    let chunks = setup.map.chunks();
    let terrain = setup.map.terrain_again(setup.seed, &bases);
    let towns = city::towns(&setup.map);
    let houses = city::plan(&terrain, &towns, &bases, setup.seed);
    let mut land = Land::new(Arc::new(terrain), Vec::new());
    let city = city::City::new(houses, &mut land);
    let mut sim = Sim::new(land, chunks, settings);
    // A resource more moves the numbers of all units, and with them the ticks in which each of them looks around:
    // maps without houses stay exactly as they were.
    if !city.houses.is_empty() {
        sim.world.insert_resource(city);
    }
    sim.install(|world| {
        world.insert_resource(setup.relations());
        let mut outcome = world.resource_mut::<Outcome>();
        (outcome.counts, outcome.endless) = (true, setup.world);
        if setup.world {
            let people = |o: &usize| setup.seats[*o] == Seat::Player;
            let people = owners.iter().filter(|o| people(o));
            let people = people.fold(0 as Owners, |bits, o| bits | 1 << o);
            world.resource_mut::<Nations>().deaf = !people;
            world.insert_resource(Regards::new(&setup));
            world.insert_resource(Barter::default());
        }
        let seats = setup.map.seats(setup.seed);
        if seats.len() > 8 {
            world.resource_mut::<Rules>().seats = seats;
        }
        let middle = chunks.as_vec2() * CHUNK as f32 * 0.5;
        // Where there is hardly any room between them, all bases lie the same way round.
        let tight = places::closest(&bases) < places::TIGHT;
        let style = setup.map.map().style;
        let front_of = |home: Vec2| match style {
            // Straight to the sea.
            Style::Strait => Vec2::X * (middle.x - home.x).signum(),
            _ => (middle - home).normalize(),
        };
        let sea = world.resource::<Sea>().0.map.clone();
        let ocean = (style == Style::World)
            .then(|| sea.region(earth::ocean(setup.map.extent())))
            .flatten();
        let ports = owners.iter().filter_map(|owner| {
            let home = setup.home(*owner);
            let out = if setup.map.map().by_sea {
                front_of(home)
            } else {
                way_to(&sea, home, Some(ocean?))?
            };
            Some(Port {
                owner: *owner as u8,
                home,
                out,
                water: ocean,
            })
        });
        let ports: Vec<Port> = ports.collect();
        let mut ports = harbours(world, ports);
        for (port, fleet) in &mut ports {
            if setup.seats[port.owner as usize] == Seat::Machine(Level::Easy) {
                fleet.iter_mut().for_each(Fleet::halve);
            }
        }
        for owner in owners {
            let home = setup.home(owner);
            let front = front_of(home);
            let mut rules = world.resource_mut::<Rules>();
            rules.pace = setup.pace;
            rules.rally[owner] = Some(home + front * 180.0);
            if let Seat::Machine(level) = setup.seats[owner] {
                rules.machine[owner] = true;
                rules.level[owner] = level;
                rules.character[owner] = setup.characters[owner];
            } else if let Some(level) = setup.usual(owner) {
                // For the machine that goes on with the state if its person leaves.
                rules.level[owner] = level;
                rules.character[owner] = setup.characters[owner];
            }
            world.resource_mut::<Convoys>().on[owner] = setup.convoys[owner];
            settle(
                world,
                owner as u8,
                home,
                !tight && front.dot(vec2(1.0, -1.0)) < 0.0,
            );
            let side = &mut world.resource_mut::<Economy>().side[owner];
            side.money = f64::from(setup.money);
            let mut men = 80;
            if let Some(state) = setup.state(owner) {
                let start = state.tier.start();
                (side.money, side.people, men) = (start.money, start.people, start.army);
                let mut rules = world.resource_mut::<Rules>();
                (rules.limit[owner], rules.wealth[owner]) = (start.limit, start.wealth);
            }
            army(world, owner as u8, home + front * 230.0, front, men, None);
            if let Some((port, fleet)) = ports.iter().find(|p| p.0.owner as usize == owner) {
                harbour(world, port, fleet.as_ref());
            }
            let mut buildings = world.query::<&mut super::Building>();
            for mut b in buildings.iter_mut(world) {
                if b.owner == owner as u8 {
                    b.rally = home + front * 180.0 + (b.at - home) * 0.4;
                }
            }
        }
    });
    sim
}

/// Two large armies in front of their bases, each on its way to the other's.
fn march(setup: Setup, count: usize, settings: Settings) -> Sim {
    let mut sim = match_of(setup, settings);
    sim.world.resource_mut::<Vision>().show_all();
    if count == 0 {
        return sim;
    }
    sim.install(|world| {
        world.resource_mut::<Outcome>().counts = false;
        let homes = [setup.home(0), setup.home(1)];
        for (owner, home) in homes.into_iter().enumerate() {
            let front = (homes[1 - owner] - home).normalize();
            let at = home + front * 700.0;
            army(world, owner as u8, at, front, count, Some(homes[1 - owner]));
        }
    });
    sim
}

/// Bases as in the skirmish, but each on its own side of the water.
fn strait(settings: Settings) -> Sim {
    let land = Terrain::strait(LAND, &SHORES, 7);
    let mut sim = Sim::new(Land::new(Arc::new(land), Vec::new()), LAND, settings);
    sim.install(|world| {
        let mut rules = world.resource_mut::<Rules>();
        rules.machine[1] = true;
        rules.pace = 4.0;
        let ports = [0, 1].map(|owner| Port {
            owner: owner as u8,
            home: SHORES[owner],
            out: (SHORES[1 - owner] - SHORES[owner]).normalize(),
            water: None,
        });
        let ports = harbours(world, ports.into());
        for (owner, home) in SHORES.into_iter().enumerate() {
            let out = ports[owner].0.out;
            world.resource_mut::<Rules>().rally[owner] = Some(home + out * 180.0);
            settle(world, owner as u8, home, owner == 1);
            army(world, owner as u8, home + out * 230.0, out, 40, None);
            harbour(world, &ports[owner].0, ports[owner].1.as_ref());
        }
        let mut buildings = world.query::<&mut super::Building>();
        for mut building in buildings.iter_mut(world) {
            let owner = building.owner as usize;
            let out = (SHORES[1 - owner] - SHORES[owner]).normalize();
            building.rally = SHORES[owner] + out * 180.0 + (building.at - SHORES[owner]) * 0.4;
        }
    });
    sim
}

/// The direction in which this water is nearest, if it is not too far for a harbour.
fn way_to(sea: &NavMap, home: Vec2, water: Option<u32>) -> Option<Vec2> {
    let ways = (0..32).map(|i| same::from_angle(i as f32 / 32.0 * std::f32::consts::TAU));
    let shores = ways.filter_map(|out| {
        let away = coast(sea, home, out, water)?.distance(home);
        (away < 2200.0).then_some((out, away))
    });
    Some(shores.min_by(|a, b| a.1.total_cmp(&b.1))?.0)
}

/// Where somebody has a harbour: on the coast in direction `out` of the base. `water` is the region of the sea it has
/// to be, if there are lakes and rivers too.
struct Port {
    owner: u8,
    home: Vec2,
    out: Vec2,
    water: Option<u32>,
}

/// The middles of two fleets have to be this far apart in the beginning, so that no gun reaches the other one. Otherwise
/// the war at sea would be over before anybody has given an order.
const APART: f32 = 1800.0;
/// How far off the coast the middle of a fleet is.
const OFF: f32 = 230.0;
/// By so many degrees the first ships lie farther aside with each step, and so many steps at most.
const STEP: f32 = 15.0;
const STEPS: i32 = 4;

/// The first ships, those that lie nearest to the coast first.
const FLEET: [(Chassis, &str, usize); 5] = [
    (Chassis::CargoShip, "Cargo", 2),
    (Chassis::Corvette, "ASW", 2),
    (Chassis::Destroyer, "Shore", 3),
    (Chassis::Destroyer, "Multi", 2),
    (Chassis::Submarine, "ASW", 2),
];

/// Where each of them lies off this place on the coast, with the open sea in direction `out`.
fn moor(sea: &NavMap, coast: Vec2, out: Vec2) -> Vec<(UnitKind, Vec2)> {
    let mut list = Vec::new();
    for (row, (chassis, role, count)) in FLEET.into_iter().enumerate() {
        let kind = UnitKind::find(chassis, role).expect("a ship");
        for i in 0..count {
            let across = (i as f32 - (count - 1) as f32 * 0.5) * 75.0;
            let p = coast + out * (110.0 + row as f32 * 62.0) + out.perp() * across;
            if let Some(p) = sea.nearest_free(p, sea.region(coast), 60) {
                list.push((kind, p));
            }
        }
    }
    list
}

/// The first ships of somebody, the middle of them, and the way out to sea.
struct Fleet {
    ships: Vec<(UnitKind, Vec2)>,
    middle: Vec2,
    out: Vec2,
}

impl Fleet {
    /// Leaves every second warship out. An Easy one begins like that: the first fight at sea mostly decides the match, and
    /// between equal fleets luck decides that.
    fn halve(&mut self) {
        let mut stays = false;
        self.ships.retain(|(kind, _)| {
            stays ^= kind.fights();
            stays || !kind.fights()
        });
    }
}

/// Where the first ships lie: right before the base, or as far aside as it takes to be away from those of the enemies.
/// Those of `before` have their places already.
fn anchorage(world: &World, ports: &[Port], before: &[Option<Fleet>]) -> Option<Fleet> {
    let sea = &world.resource::<Sea>().0.map;
    let port = &ports[before.len()];
    let enemies = world.resource::<Relations>().enemies(port.owner);
    let foes = ports
        .iter()
        .enumerate()
        .filter(|(_, p)| enemies >> p.owner & 1 != 0);
    let foes = foes.filter(|(_, p)| p.owner != port.owner);
    let foes = foes.filter_map(|(i, p)| match before.get(i) {
        Some(fleet) => fleet.as_ref().map(|f| f.middle),
        None => Some(coast(sea, p.home, p.out, p.water)? + p.out * OFF),
    });
    let foes: Vec<Vec2> = foes.collect();
    let ahead = coast(sea, port.home, port.out, port.water)?.distance(port.home);
    let places = (0..=2 * STEPS).filter_map(|i| {
        let aside = (i + 1) / 2 * if i % 2 == 0 { -1 } else { 1 };
        let out = same::from_angle((aside as f32 * STEP).to_radians()).rotate(port.out);
        let at = coast(sea, port.home, out, port.water)?;
        let middle = at + out * OFF;
        let far = foes
            .iter()
            .map(|f| f.distance(middle))
            .fold(APART, f32::min);
        // Not behind some other land.
        let near = at.distance(port.home) < ahead * 2.0 + 100.0;
        let ships = moor(sea, at, out);
        near.then_some((far, Fleet { ships, middle, out }))
    });
    // First of all there has to be room for all of them. Of equals the first one, which is the nearest.
    let best = places.min_by(|a, b| {
        let room = b.1.ships.len().cmp(&a.1.ships.len());
        room.then(b.0.total_cmp(&a.0))
    });
    best.map(|b| b.1)
}

/// All harbours, with the first ships in them.
fn harbours(world: &World, ports: Vec<Port>) -> Vec<(Port, Option<Fleet>)> {
    let mut fleets = Vec::new();
    while fleets.len() < ports.len() {
        fleets.push(anchorage(world, &ports, &fleets));
    }
    ports.into_iter().zip(fleets).collect()
}

/// Shipyard, storage and oil rig, and the first ships.
fn harbour(world: &mut World, port: &Port, fleet: Option<&Fleet>) {
    let Port {
        owner,
        home,
        out,
        water,
    } = *port;
    let list = [
        (BuildingKind::Shipyard, -110.0, 2.0),
        (BuildingKind::Storage, 40.0, -2.0),
        (BuildingKind::OilRig, 150.0, 2.0),
    ];
    for (kind, aside, step) in list {
        let map = world.resource::<Nav>().map.clone();
        let sea = world.resource::<Sea>().0.map.clone();
        let row = home + out.perp() * aside;
        let Some(shore) = coast(&sea, row, out, water) else {
            continue;
        };
        // The yard as far out as it stands on land, the storage right at the water, the rig out at sea.
        let from = match kind {
            BuildingKind::Shipyard => shore - out * 60.0,
            BuildingKind::Storage => shore,
            _ => shore + out * 230.0,
        };
        let at = (0..300)
            .map(|i| from + out * i as f32 * step)
            .find(|p| base::fits(&map, &sea, &[], kind, *p));
        if let Some(at) = at {
            build(world, &[(kind, owner, at)]);
        }
    }
    if let Some(Fleet { ships, out, .. }) = fleet {
        let ships = ships.iter();
        let ships = ships.map(|(kind, p)| base::unit(*kind, owner, *p, out.same_to_angle()));
        world.spawn_batch(ships.collect::<Vec<_>>());
    }
}

/// The first place on the way `out` that is deep enough for a ship, and in this water if one is given.
fn coast(sea: &NavMap, from: Vec2, out: Vec2, water: Option<u32>) -> Option<Vec2> {
    let way = (0..3000).map(|i| from + out * i as f32);
    way.take_while(|p| p.cmpgt(Vec2::ZERO).all() && p.cmplt(sea.size()).all())
        .find(|p| !sea.blocked(*p) && (water.is_none() || sea.region(*p) == water))
}

fn fleets(count: usize, settings: Settings) -> Sim {
    let land = Terrain::strait(LAND, &SHORES, 7);
    let mut sim = Sim::new(Land::new(Arc::new(land), Vec::new()), LAND, settings);
    sim.install(|world| {
        let sea = world.resource::<Sea>().0.map.clone();
        let kinds = [
            (Chassis::Corvette, "ASW"),
            (Chassis::Destroyer, "Shore"),
            (Chassis::Destroyer, "AA"),
            (Chassis::Destroyer, "Multi"),
            (Chassis::Submarine, "ASW"),
            (Chassis::Destroyer, "Shore"),
            (Chassis::DroneBoat, "Scout"),
            (Chassis::Battleship, "Multi"),
        ];
        let kinds: Vec<UnitKind> = kinds
            .iter()
            .map(|(chassis, role)| {
                UnitKind::find(*chassis, role).unwrap_or_else(|| panic!("no {chassis:?} {role}"))
            })
            .collect();
        let middle = (SHORES[0] + SHORES[1]) * 0.5;
        for (owner, home) in SHORES.into_iter().enumerate() {
            let front = (middle - home).normalize();
            let columns = ((count * 7) as f32).sqrt().ceil().max(1.0) as usize;
            let list: Vec<_> = (0..count)
                .filter_map(|i| {
                    let across = (i % columns) as f32 - (columns - 1) as f32 * 0.5;
                    let back = 300.0 + (i / columns) as f32 * 85.0;
                    let p = middle + front.perp() * across * 60.0 - front * back;
                    let p = sea.nearest_free(p, sea.region(middle), 300)?;
                    let kind = kinds[i % kinds.len()];
                    Some(base::unit(kind, owner as u8, p, front.same_to_angle()))
                })
                .collect();
            world.spawn_batch(list);
            let goal = middle + front * 300.0;
            order_all(world, &sea, owner as u8, goal, Mode::Attack);
        }
    });
    sim
}

fn clash(count: usize, settings: Settings) -> Sim {
    let mut sim = playable(
        850.0,
        Settings {
            unit_limit: 0,
            ..settings
        },
    );
    sim.install(|world| {
        let middle = (BASES[0] + BASES[1]) * 0.5;
        for (owner, base) in BASES.into_iter().enumerate() {
            let front = (middle - base).normalize();
            // Close enough for the tanks to open fire at once; the people behind them come up later.
            army(
                world,
                owner as u8,
                middle - front * 190.0,
                front,
                count,
                Some(middle + front * 400.0),
            );
        }
    });
    sim
}

/// Runways of a side in this scenario, as seen from its base.
const RUNWAYS: [Vec2; 4] = [
    vec2(0.0, 290.0),
    vec2(0.0, 500.0),
    vec2(330.0, 290.0),
    vec2(330.0, 500.0),
];
/// Parking places and hangars at each of them.
const PLACES: usize = 12;

fn air(count: usize, settings: Settings) -> Sim {
    use Chassis::*;
    let unit_limit = 2000.max(count as u32);
    let mut sim = playable(
        0.0,
        Settings {
            unit_limit,
            ..settings
        },
    );
    let each = count / 2;
    let kind = |chassis, role| UnitKind::find(chassis, role).expect("in the catalog");
    let small = [
        kind(Jet, "Multi"),
        kind(LightAttack, "Multi"),
        kind(Vtol, "Multi"),
        kind(StrikeJet, "AG"),
        kind(HeavyFighter, "AA"),
        kind(ArmoredAttack, "Multi"),
        kind(LightFighter, "AA"),
        kind(Drone, "AG"),
    ];
    let large = [
        kind(HeavyBomber, "AG"),
        kind(StealthBomber, "AG"),
        kind(CargoPlane, "Scout"),
        kind(Awacs, "Scout"),
    ];
    let mut orders = Vec::new();
    sim.install(|world| {
        for (owner, middle) in BASES.into_iter().enumerate() {
            let turned = owner == 1;
            settle(world, owner as u8, middle, turned);
            let place = |p: Vec2| middle + if turned { -p } else { p };
            let far = BASES[1 - owner];
            let mut list = vec![
                (BuildingKind::Radar, vec2(-60.0, 200.0)),
                (BuildingKind::AntiAir, vec2(-120.0, 120.0)),
                (BuildingKind::AntiAir, vec2(150.0, 150.0)),
                (BuildingKind::AerialFactory, RUNWAYS[0] + vec2(-62.0, 80.0)),
            ];
            let runways = each.div_ceil(PLACES).clamp(1, RUNWAYS.len());
            let mut homes = Vec::new();
            for runway in &RUNWAYS[..runways] {
                list.push((BuildingKind::Runway, *runway));
                for i in 0..PLACES {
                    let (kind, p) = if i % 3 != 2 {
                        let i = (i / 3 * 2 + i % 3) as f32;
                        (BuildingKind::Parking, vec2(-70.0 + 20.0 * i, -66.0))
                    } else {
                        let i = (i / 3) as f32;
                        (BuildingKind::Hangar, vec2(-20.0 + 28.0 * i, 70.0))
                    };
                    list.push((kind, *runway + p));
                    homes.push((kind, *runway + p));
                }
            }
            let list: Vec<_> = list
                .into_iter()
                .map(|(kind, p)| (kind, owner as u8, place(p)))
                .collect();
            build(world, &list);
            let side = &mut world.resource_mut::<Economy>().side[owner];
            (side.money, side.people) = (3000.0, 200.0);
            let mut buildings = world.query::<&mut super::Building>();
            for mut b in buildings.iter_mut(world) {
                if b.kind == BuildingKind::AerialFactory {
                    b.stock = b.kind.def().room;
                }
            }
            // Those that find no place on the ground are in the air already.
            let mut fighters = Vec::new();
            for i in 0..each {
                let home = homes.get(i);
                let kind = match home {
                    Some((BuildingKind::Hangar, _)) => large[i / 3 % large.len()],
                    _ => small[(i * 2 / 3) % small.len()],
                };
                let columns = 24;
                let (row, column) = (i / columns, i % columns);
                let p = vec2(column as f32 * 45.0 - 200.0, 130.0 - row as f32 * 45.0);
                let p = place(home.map_or(p, |h| h.1));
                let mut unit = base::unit(kind, owner as u8, p, (far - middle).same_to_angle());
                if home.is_none() {
                    (unit.height.now, unit.height.last) = (super::air::USUAL, super::air::USUAL);
                }
                let id = world.spawn(unit).id();
                match kind.def().chassis {
                    CargoPlane => {
                        transport::fill(world, id, UnitKind::RIFLEMAN, 30);
                        orders.push(Command::Drop {
                            units: vec![id],
                            at: far.lerp(middle, 0.12),
                        });
                    }
                    Awacs => orders.push(Command::Go {
                        units: vec![id],
                        goal: far.lerp(middle, 0.45),
                        mode: Mode::Move,
                    }),
                    _ => fighters.push(id),
                }
            }
            orders.push(Command::Go {
                units: fighters,
                goal: far,
                mode: Mode::Attack,
            });
        }
    });
    for order in orders {
        sim.send(order);
    }
    sim
}

/// Two blocks of one kind each, that go for each other on flat ground.
pub fn duel(a: (UnitKind, usize), b: (UnitKind, usize), settings: Settings) -> Sim {
    let chunks = IVec2::splat(2048 / CHUNK);
    let land = Land::new(Arc::new(Terrain::flat(chunks)), Vec::new());
    let mut sim = Sim::new(land, chunks, settings);
    let places = [vec2(300.0, 1024.0), vec2(1750.0, 1024.0)];
    for (owner, (kind, count)) in [a, b].into_iter().enumerate() {
        let (at, goal) = (places[owner], places[1 - owner]);
        let pitch = 2.0 * kind.def().radius + 1.75;
        let columns = (2.0 * count as f32).sqrt().ceil().max(1.0) as usize;
        let list = (0..count).map(|i| {
            let (x, y) = ((i / columns) as f32, (i % columns) as f32);
            let p = at + vec2(x, y - columns as f32 * 0.5) * pitch;
            base::unit(kind, owner as u8, p, (goal - at).same_to_angle())
        });
        let list: Vec<_> = list.collect();
        let ids: Vec<Entity> = sim.world.spawn_batch(list).collect();
        sim.send(Command::Go {
            units: ids,
            goal,
            mode: Mode::Attack,
        });
    }
    sim
}

/// Where `battle` is fought: on land, on land with an airfield behind each army, or at sea.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Land,
    Air,
    Sea,
}

/// Two armies of several kinds that go for each other. Those with the shortest reach stand in front, aircraft begin in
/// the air. `gap` is how far apart the fronts are, `dice` moves everybody a little.
pub fn battle(
    field: Field,
    armies: [&[(UnitKind, usize)]; 2],
    gap: f32,
    dice: u64,
    settings: Settings,
) -> Sim {
    /// Along the front.
    const WIDTH: f32 = 420.0;
    let chunks = IVec2::splat(4096 / CHUNK);
    let terrain = match field {
        Field::Sea => Terrain::from_heights(chunks, |_| -20.0),
        _ => Terrain::plain(chunks, 9.0),
    };
    let mut sim = Sim::new(Land::new(Arc::new(terrain), Vec::new()), chunks, settings);
    let middle = Vec2::splat(2048.0);
    let mut dice = Dice(dice * 7919 + 1);
    let mut orders = Vec::new();
    sim.install(|world| {
        for (owner, army) in armies.into_iter().enumerate() {
            let front = if owner == 0 { Vec2::X } else { -Vec2::X };
            if field == Field::Air {
                let at = |back: f32, across: f32| middle - front * back + front.perp() * across;
                let mut list = vec![(BuildingKind::Runway, owner as u8, at(1300.0, 0.0), 0.0)];
                for i in 0..8 {
                    let across = if i < 4 { 66.0 } else { -66.0 };
                    let p = at(1300.0 - 60.0 + 30.0 * (i % 4) as f32, across);
                    list.push((BuildingKind::Hangar, owner as u8, p, 0.0));
                }
                build_turned(world, &list);
            }
            let mut kinds: Vec<_> = army.iter().filter(|k| k.1 > 0).copied().collect();
            kinds.sort_by(|a, b| a.0.def().range.total_cmp(&b.0.def().range));
            let mut back = 0.5 * gap;
            let mut ids = Vec::new();
            for (kind, count) in kinds {
                let def = kind.def();
                let pitch = if kind.sails() { 30.0 } else { 4.0 } + 2.0 * def.radius;
                let columns = ((WIDTH / pitch) as usize).clamp(1, count);
                for i in 0..count {
                    let (row, column) = (i / columns, i % columns);
                    // Few of a kind stand apart from each other, many shoulder to shoulder.
                    let across = (column as f32 + 0.5) / columns as f32 - 0.5;
                    let off = vec2(dice.roll() - 0.5, dice.roll() - 0.5) * pitch * 0.3;
                    let p = middle - front * (back + row as f32 * pitch)
                        + front.perp() * across * WIDTH
                        + off;
                    let mut unit = base::unit(kind, owner as u8, p, front.same_to_angle());
                    if kind.flies() {
                        (unit.height.now, unit.height.last) =
                            (super::air::USUAL, super::air::USUAL);
                    }
                    ids.push(world.spawn(unit).id());
                }
                back += if kind.flies() {
                    0.0
                } else {
                    count.div_ceil(columns) as f32 * pitch
                };
            }
            orders.push(Command::Go {
                units: ids,
                goal: middle + front * gap * 0.6,
                mode: Mode::Attack,
            });
        }
    });
    for order in orders {
        sim.send(order);
    }
    sim
}

/// An army of three quarters people and one quarter vehicles, that goes for `goal`.
fn army(world: &mut World, owner: u8, at: Vec2, front: Vec2, count: usize, goal: Option<Vec2>) {
    let kinds = |i: usize| match i % 16 {
        0 | 8 => UnitKind::TANK,
        4 => UnitKind::IFV,
        12 => UnitKind::CAR,
        _ => UnitKind::RIFLEMAN,
    };
    // They stand in a loose block, vehicles in front, and close up to a formation when they set off.
    let map = world.resource::<Nav>().map.clone();
    let vehicles = count / 4;
    let mut list = Vec::with_capacity(count);
    let mut fill = |amount: usize, pitch: f32, from: f32, pick: &dyn Fn(usize) -> UnitKind| {
        let columns = ((amount as f32 * 3.0).sqrt().ceil() as usize).max(1);
        for i in 0..amount {
            let across = (i % columns) as f32 - (columns - 1) as f32 * 0.5;
            let back = from + (i / columns) as f32 * pitch;
            let p = at + front.perp() * across * pitch - front * back;
            let p = p.clamp(Vec2::splat(4.0), map.size() - 4.0);
            if let Some(p) = map.nearest_free(p, map.region(at), 200) {
                list.push(base::unit(pick(i), owner, p, front.same_to_angle()));
            }
        }
        (amount.div_ceil(columns)) as f32 * pitch
    };
    let deep = fill(vehicles, 8.4, 0.0, &|i| kinds(i * 4));
    fill(count - vehicles, 2.25, deep + 4.0, &|_| UnitKind::RIFLEMAN);
    world.spawn_batch(list);
    if let Some(goal) = goal {
        order_all(world, &map, owner, goal, Mode::Attack);
    }
}

/// Sends all units of a side; `map` is the one they use.
fn order_all(world: &mut World, map: &NavMap, owner: u8, goal: Vec2, mode: Mode) {
    let mut state = world.query::<Ordered>();
    let mut units = state.query_mut(world);
    let rows: Vec<usize> = units
        .contiguous_iter_mut()
        .unwrap()
        .next()
        .map(|(_, unit, ..)| {
            (0..unit.len())
                .filter(|r| unit[*r].owner == owner)
                .collect()
        })
        .unwrap_or_default();
    orders::send(map, &mut units, &rows, goal, mode);
}

/// People all over the course. They have no enemies, so only finding ways and pushing is measured.
fn crowd(world: &mut World, count: usize, own_goal: bool) {
    let map = world.resource::<Nav>().map.clone();
    let mut dice = Dice(12345);
    let free = |dice: &mut Dice| {
        loop {
            let p = dice.place(map.size() - 240.0);
            if !map.blocked(p) {
                return p;
            }
        }
    };
    let list: Vec<_> = (0..count)
        .map(|_| {
            let at = free(&mut dice);
            let goal = if own_goal {
                free(&mut dice)
            } else {
                map.nearest_free(course::SPIRAL, None, 60).expect("spiral")
            };
            let reach = if own_goal {
                3.0
            } else {
                (count as f32).sqrt() * 0.5
            };
            (
                at,
                Order {
                    mode: Mode::Move,
                    goal,
                    reach,
                },
            )
        })
        .collect();
    world.spawn_batch(list.into_iter().map(|(at, order)| base::NewUnit {
        order,
        route: Route::NEW,
        ..base::unit(UnitKind::RIFLEMAN, 0, at, 0.0)
    }));
}
