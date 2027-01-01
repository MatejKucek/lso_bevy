//! Flying, airfields, attack runs and parachutes.

use super::air::{Duty, Flight, Phase};
use super::airfield::Airfields;
use super::base;
use super::buildings::BuildingKind;
use super::economy::Economy;
use super::fight::Gun;
use super::orders::Command;
use super::rounds::Target;
use super::scenario;
use super::terrain::Terrain;
use super::transport;
use super::travel::Mode;
use super::units::{Chassis, TICKS, UnitKind};
use super::*;
use crate::same::{self, Same};
use bevy::math::vec2;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

const CHUNKS: IVec2 = IVec2::splat(24);
/// Middle of the map, and of the airfield.
const FIELD: Vec2 = vec2(1536.0, 1536.0);

fn start(terrain: Terrain) -> Sim {
    let land = Land::new(Arc::new(terrain), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 100,
    };
    Sim::new(land, CHUNKS, settings)
}

fn hills() -> Terrain {
    Terrain::from_heights(CHUNKS, |p| {
        40.0 + 25.0 * (p.x / 170.0).same_sin() * (p.y / 230.0).same_cos()
            + 160.0 * (1.0 - (p.x - 900.0).abs() / 200.0).clamp(0.0, 1.0)
    })
}

/// A runway along +x with parking places beside it and a factory at its end.
fn airfield(sim: &mut Sim, parking: usize) {
    use BuildingKind::*;
    let mut list = vec![
        (Runway, 0, FIELD, 0.0),
        (AerialFactory, 0, FIELD + vec2(-60.0, 90.0), 0.0),
    ];
    for i in 0..parking {
        let p = FIELD + vec2(-10.0 + 20.0 * i as f32, 66.0);
        list.push((Parking, 0, p, 0.0));
    }
    sim.install(|world| scenario::build_turned(world, &list));
}

fn kind(chassis: Chassis, role: &str) -> UnitKind {
    UnitKind::find(chassis, role).unwrap_or_else(|| panic!("no {chassis:?} {role}"))
}

fn first(chassis: Chassis) -> UnitKind {
    let mut all = UnitKind::all();
    all.find(|k| k.def().chassis == chassis).expect("a kind")
}

fn put(sim: &mut Sim, kind: UnitKind, owner: u8, at: Vec2, height: f32) -> Entity {
    let mut unit = base::unit(kind, owner, at, 0.0);
    unit.height = Height {
        now: height,
        last: height,
    };
    sim.world.spawn(unit).id()
}

fn run(sim: &mut Sim, seconds: f32) {
    (0..(seconds * TICKS) as u32).for_each(|_| sim.step());
}

fn go(sim: &mut Sim, unit: Entity, goal: Vec2, mode: Mode) {
    sim.send(Command::Go {
        units: vec![unit],
        goal,
        mode,
    });
}

fn at(sim: &Sim, id: Entity) -> Vec2 {
    sim.world.get::<Pos>(id).expect("lives").0
}

fn high(sim: &Sim, id: Entity) -> f32 {
    sim.world.get::<Height>(id).expect("lives").now
}

fn flight(sim: &Sim, id: Entity) -> Flight {
    *sim.world.get::<Flight>(id).expect("lives")
}

fn health(sim: &Sim, id: Entity) -> f32 {
    let health = sim.world.get::<Health>(id);
    health.map_or(0.0, |h| h.0 as f32 / HEALTH_UNIT)
}

/// Runs until `done`, and tells how many seconds that took.
fn until(sim: &mut Sim, most: f32, mut done: impl FnMut(&Sim) -> bool) -> f32 {
    for tick in 0..(most * TICKS) as u32 {
        if done(sim) {
            return tick as f32 / TICKS;
        }
        sim.step();
    }
    panic!("not within {most} s");
}

#[test]
fn a_helicopter_flies_to_the_very_place_and_lands_there() {
    let mut sim = start(hills());
    let heli = put(
        &mut sim,
        kind(Chassis::Vtol, "Multi"),
        0,
        vec2(300.0, 1500.0),
        0.0,
    );
    let goal = vec2(1700.0, 1300.0);
    go(&mut sim, heli, goal, Mode::Move);
    let mut highest = 0f32;
    let mut lowest = f32::MAX;
    until(&mut sim, 40.0, |sim| {
        let (h, p) = (high(sim, heli), at(sim, heli));
        highest = highest.max(h);
        if p.distance(goal) > 600.0 && p.distance(vec2(300.0, 1500.0)) > 300.0 {
            lowest = lowest.min(h);
        }
        h == 0.0 && p.distance(goal) < 1.0
    });
    assert!((120.0..330.0).contains(&highest), "{highest}");
    assert!(lowest > 60.0, "over the ridge at {lowest}");
    // It stays there.
    run(&mut sim, 5.0);
    assert_eq!(high(&sim, heli), 0.0);
    assert!(at(&sim, heli).distance(goal) < 1.0);
}

#[test]
fn a_plane_circles_over_its_goal_and_never_stands_still() {
    let mut sim = start(hills());
    let jet = put(
        &mut sim,
        kind(Chassis::Jet, "AG"),
        0,
        vec2(300.0, 300.0),
        140.0,
    );
    let goal = vec2(1800.0, 1700.0);
    go(&mut sim, jet, goal, Mode::Move);
    run(&mut sim, 12.0);
    for _ in 0..600 {
        let before = at(&sim, jet);
        sim.step();
        let p = at(&sim, jet);
        assert!(p.distance(goal) < 520.0, "{} away", p.distance(goal));
        assert!(before.distance(p) * TICKS > 100.0);
        let h = high(&sim, jet);
        assert!((60.0..260.0).contains(&h), "{h}");
    }
    // Lower, when told so.
    sim.send(Command::Altitude {
        units: vec![jet],
        height: 50.0,
    });
    run(&mut sim, 6.0);
    assert!(high(&sim, jet) < 110.0);
}

#[test]
fn a_plane_starts_and_lands_on_the_runway() {
    let mut sim = start(hills());
    airfield(&mut sim, 2);
    let spot = FIELD + vec2(-10.0, 66.0);
    let jet = put(&mut sim, kind(Chassis::Jet, "AG"), 0, spot, 0.0);
    run(&mut sim, 1.0);
    assert!(flight(&sim, jet).home.is_some());
    assert_eq!(at(&sim, jet), spot);
    let goal = vec2(2300.0, 700.0);
    go(&mut sim, jet, goal, Mode::Move);
    let frame = |sim: &Sim| sim.world.resource::<Airfields>().strips[0].frame;
    // It leaves the ground over the runway and nowhere else.
    until(&mut sim, 30.0, |sim| high(sim, jet) > 0.0);
    let p = frame(&sim).inner(at(&sim, jet));
    assert!(p.y.abs() < 3.0 && p.x.abs() < 95.0, "{p}");
    until(&mut sim, 30.0, |sim| at(sim, jet).distance(goal) < 500.0);
    sim.send(Command::Home {
        units: vec![jet],
        near: None,
    });
    until(&mut sim, 60.0, |sim| high(sim, jet) == 0.0);
    let p = frame(&sim).inner(at(&sim, jet));
    assert!(p.y.abs() < 4.0 && p.x.abs() < 95.0, "came down at {p}");
    until(&mut sim, 30.0, |sim| {
        flight(sim, jet).phase == Phase::Parked
    });
    assert!(at(&sim, jet).distance(spot) < 1.0);
    run(&mut sim, 5.0);
    assert!(at(&sim, jet).distance(spot) < 1.0);
}

#[test]
fn many_planes_share_one_runway() {
    let mut sim = start(Terrain::plain(CHUNKS, 9.0));
    airfield(&mut sim, 6);
    let kinds = [
        Chassis::Jet,
        Chassis::LightAttack,
        Chassis::HeavyFighter,
        Chassis::CargoPlane,
        Chassis::Awacs,
        Chassis::LightFighter,
    ];
    let place = |(i, chassis): (usize, &Chassis)| {
        let p = FIELD + vec2(-10.0 + 20.0 * i as f32, 66.0);
        put(&mut sim, first(*chassis), 0, p, 0.0)
    };
    let planes: Vec<Entity> = kinds.iter().enumerate().map(place).collect();
    run(&mut sim, 1.0);
    // Nobody rolls into another one.
    let apart = |sim: &Sim| {
        let rolls = |p: &&Entity| {
            let phase = flight(sim, **p).phase;
            matches!(phase, Phase::Out | Phase::Start | Phase::Brake)
        };
        let rolling: Vec<Vec2> = planes.iter().filter(rolls).map(|p| at(sim, *p)).collect();
        for (i, a) in rolling.iter().enumerate() {
            assert!(rolling[i + 1..].iter().all(|b| a.distance(*b) > 10.0));
        }
    };
    sim.send(Command::Go {
        units: planes.clone(),
        goal: vec2(2400.0, 2300.0),
        mode: Mode::Move,
    });
    until(&mut sim, 90.0, |sim| {
        apart(sim);
        planes.iter().all(|p| high(sim, *p) > 100.0)
    });
    sim.send(Command::Home {
        units: planes.clone(),
        near: None,
    });
    until(&mut sim, 200.0, |sim| {
        apart(sim);
        let phase = |p: &Entity| flight(sim, *p).phase;
        planes.iter().all(|p| phase(p) == Phase::Parked)
    });
    let places: Vec<Vec2> = planes.iter().map(|p| at(&sim, *p)).collect();
    for (i, a) in places.iter().enumerate() {
        assert!(places[i + 1..].iter().all(|b| a.distance(*b) > 15.0));
    }
}

#[test]
fn an_empty_plane_gets_new_bombs_and_goes_on_with_its_order() {
    let mut sim = start(Terrain::plain(CHUNKS, 9.0));
    airfield(&mut sim, 1);
    let list = [
        (BuildingKind::Storage, 1, vec2(2300.0, 2000.0)),
        (BuildingKind::Radar, 0, vec2(1500.0, 1700.0)),
    ];
    sim.install(|world| scenario::build(world, &list));
    let bomber = kind(Chassis::Jet, "AG");
    let plane = put(&mut sim, bomber, 0, FIELD + vec2(-10.0, 66.0), 0.0);
    let scout = put(
        &mut sim,
        kind(Chassis::Awacs, "Scout"),
        0,
        vec2(2300.0, 1900.0),
        140.0,
    );
    let foe = {
        let mut all = sim.world.query::<(Entity, &Building)>();
        let all: Vec<_> = all.iter(&sim.world).filter(|b| b.1.owner == 1).collect();
        all[0].0
    };
    run(&mut sim, 1.0);
    sim.send(Command::Attack {
        units: vec![plane],
        target: Target::Building(foe),
    });
    let before = health(&sim, foe);
    let rounds = |sim: &Sim| sim.world.get::<Gun>(plane).unwrap().rounds[0];
    let full = rounds(&sim);
    until(&mut sim, 60.0, |sim| rounds(sim) == 0);
    until(&mut sim, 60.0, |sim| {
        flight(sim, plane).phase == Phase::Parked
    });
    assert_eq!(flight(&sim, plane).duty, Duty::Home { back: true });
    until(&mut sim, 60.0, |sim| rounds(sim) == full);
    until(&mut sim, 90.0, |sim| rounds(sim) == 0);
    assert!(health(&sim, foe) < before);
    assert!(high(&sim, scout) > 60.0);
}

#[test]
fn strafing_planes_come_down_and_come_back() {
    let mut sim = start(Terrain::plain(CHUNKS, 9.0));
    let plane = put(
        &mut sim,
        kind(Chassis::ArmoredAttack, "Multi"),
        0,
        vec2(900.0, 1500.0),
        140.0,
    );
    let truck = put(&mut sim, UnitKind::TRUCK, 1, vec2(1900.0, 1500.0), 0.0);
    sim.world.get_mut::<Health>(truck).unwrap().0 *= 100;
    sim.world.get_mut::<Gun>(plane).unwrap().rounds = [40, 0, 0, 0, 0, 0];
    sim.send(Command::Attack {
        units: vec![plane],
        target: Target::Unit(truck),
    });
    // Counts how often it flies towards the target and away again.
    let (mut passes, mut near, mut lowest) = (0, false, f32::MAX);
    for _ in 0..(40.0 * TICKS) as u32 {
        sim.step();
        let away = at(&sim, plane).distance(vec2(1900.0, 1500.0));
        if away < 160.0 && !near {
            (passes, near) = (passes + 1, true);
            lowest = lowest.min(high(&sim, plane));
        }
        near &= away < 400.0;
    }
    assert!(passes >= 2, "{passes}");
    assert!(lowest < 80.0, "{lowest}");
    assert!(sim.world.get::<Gun>(plane).unwrap().rounds[0] < 40);
}

#[test]
fn the_factory_makes_planes_only_with_a_place_for_them() {
    let mut sim = start(Terrain::plain(CHUNKS, 9.0));
    use BuildingKind::*;
    sim.install(|world| {
        let works = FIELD + vec2(-60.0, 90.0);
        scenario::build(world, &[(AerialFactory, 0, works), (Runway, 0, FIELD)]);
        let side = &mut world.resource_mut::<Economy>().side[0];
        (side.money, side.people) = (1000.0, 100.0);
    });
    for mut b in sim.world.query::<&mut Building>().iter_mut(&mut sim.world) {
        b.stock = b.kind.def().room;
    }
    let jet = kind(Chassis::Jet, "AG");
    sim.send(Command::Make {
        owner: 0,
        kind: jet,
        count: 1,
    });
    run(&mut sim, 30.0);
    let planes = |sim: &mut Sim| -> Vec<Entity> {
        let mut all = sim.world.query::<(Entity, &Unit)>();
        all.iter(&sim.world).map(|u| u.0).collect()
    };
    assert!(planes(&mut sim).is_empty(), "nowhere to live");
    let spot = FIELD + vec2(40.0, 66.0);
    sim.send(Command::Build {
        kind: Parking,
        owner: 0,
        at: spot,
        angle: 0.0,
    });
    run(&mut sim, 40.0);
    let made = planes(&mut sim);
    assert_eq!(made.len(), 1);
    assert!(
        at(&sim, made[0]).distance(spot) < 1.0,
        "it rolls to its place"
    );
    assert_eq!(high(&sim, made[0]), 0.0);
    // Nothing can be built on the taxiway between them.
    sim.send(Command::Build {
        kind: Bunker,
        owner: 0,
        at: FIELD + vec2(0.0, 40.0),
        angle: 0.0,
    });
    run(&mut sim, 0.5);
    let mut all = sim.world.query::<&Building>();
    assert!(all.iter(&sim.world).all(|b| b.kind != Bunker));
}

#[test]
fn runways_level_the_ground_and_units_drive_over_them() {
    let mut sim = start(hills());
    let place = vec2(1700.0, 1400.0);
    let relief = |sim: &Sim, frame: &frame::Frame| {
        let [low, _, high] = sim.world.resource::<Land>().terrain.relief(frame);
        high - low
    };
    let frame = base::site(BuildingKind::Runway, place, FRAC_PI_4);
    assert!(relief(&sim, &frame) > 5.0);
    sim.send(Command::Build {
        kind: BuildingKind::Runway,
        owner: 0,
        at: place,
        angle: FRAC_PI_4,
    });
    run(&mut sim, 0.5);
    let mut all = sim.world.query::<&Building>();
    assert_eq!(all.iter(&sim.world).count(), 1);
    assert!(relief(&sim, &frame) < 0.1);
    let across = same::from_angle(FRAC_PI_4 + FRAC_PI_2) * 60.0;
    let tank = put(&mut sim, UnitKind::TANK, 0, place - across, 0.0);
    go(&mut sim, tank, place + across, Mode::Move);
    until(&mut sim, 9.0, |sim| {
        at(sim, tank).distance(place + across) < 1.0
    });
}

#[test]
fn men_jump_where_they_are_told_to() {
    let mut sim = start(Terrain::plain(CHUNKS, 9.0));
    let plane = put(
        &mut sim,
        first(Chassis::CargoPlane),
        0,
        vec2(400.0, 1500.0),
        140.0,
    );
    let rifleman = UnitKind::RIFLEMAN;
    transport::fill(&mut sim.world, plane, rifleman, 12);
    let place = vec2(1700.0, 1600.0);
    sim.send(Command::Drop {
        units: vec![plane],
        at: place,
    });
    let men = |sim: &mut Sim| -> Vec<(Vec2, f32)> {
        let mut all = sim.world.query::<(&Pos, &Height, &Unit)>();
        let all = all.iter(&sim.world).filter(|u| u.2.kind == rifleman);
        all.map(|u| (u.0.0, u.1.now)).collect()
    };
    let mut falling = 0;
    for _ in 0..(20.0 * TICKS) as u32 {
        sim.step();
        falling = falling.max(men(&mut sim).iter().filter(|m| m.1 > 10.0).count());
    }
    assert!(falling > 3, "{falling} on their way down");
    run(&mut sim, 240.0);
    let landed = men(&mut sim);
    assert_eq!(landed.len(), 12);
    assert!(
        landed
            .iter()
            .all(|m| m.1 == 0.0 && m.0.distance(place) < 12.0)
    );
}

#[test]
fn planes_live_on_a_carrier_that_moves() {
    let mut sim = start(Terrain::from_heights(CHUNKS, |_| -20.0));
    let ship = put(&mut sim, first(Chassis::Carrier), 0, FIELD, 0.0);
    let jet = put(
        &mut sim,
        kind(Chassis::Jet, "AG"),
        0,
        vec2(600.0, 700.0),
        140.0,
    );
    sim.send(Command::Home {
        units: vec![jet],
        near: Some(ship),
    });
    let sail = |sim: &mut Sim| {
        sim.world.get_mut::<Pos>(ship).unwrap().0.x += 0.5;
        sim.world.get_mut::<Vel>(ship).unwrap().0.x = 10.0;
    };
    sim.step();
    let mut ticks = 0;
    while flight(&sim, jet).phase != Phase::Parked {
        sail(&mut sim);
        sim.step();
        ticks += 1;
        assert!(ticks < 1200, "never came down");
    }
    for _ in 0..60 {
        sail(&mut sim);
        sim.step();
    }
    assert!(at(&sim, jet).distance(at(&sim, ship)) < 70.0);
    assert!(flight(&sim, jet).deck > 10.0);
    go(&mut sim, jet, vec2(2500.0, 2500.0), Mode::Move);
    run(&mut sim, 5.0);
    assert!(high(&sim, jet) > 60.0);
    // Whoever is aboard goes down with the ship.
    sim.send(Command::Home {
        units: vec![jet],
        near: None,
    });
    until(&mut sim, 60.0, |sim| {
        flight(sim, jet).phase == Phase::Parked
    });
    sim.world.get_mut::<Health>(ship).unwrap().0 = 0;
    run(&mut sim, 0.5);
    assert!(sim.world.get::<Pos>(jet).is_none());
}

#[test]
fn the_same_air_battle_whatever_the_number_of_threads() {
    let result = |threads: usize| {
        let mut sim = Scenario::Air(60).start(Settings {
            threads,
            nav_threads: threads,
            repeatable: true,
            unit_limit: 0,
        });
        run(&mut sim, 60.0);
        let mut units = sim.world.query::<(Entity, &Pos, &Height, &Health)>();
        let units: Vec<_> = units
            .iter(&sim.world)
            .map(|(id, at, height, health)| {
                (
                    id.to_bits(),
                    at.0.to_array().map(f32::to_bits),
                    height.now.to_bits(),
                    health.0,
                )
            })
            .collect();
        (
            sim.world.resource::<Stats>().lost.iter().sum::<u32>(),
            units,
        )
    };
    let one = result(1);
    assert!(one.0 > 5, "only {} lost", one.0);
    assert!(one == result(6), "different battles");
}

/// Land to the west and to the east, and three hundred metres of water between them.
fn strait() -> Terrain {
    Terrain::from_heights(CHUNKS, |p| {
        (((p.x - FIELD.x).abs() - 150.0) * 0.3).clamp(-20.0, 5.0)
    })
}

fn stock(sim: &mut Sim, kind: BuildingKind) -> (bool, [i32; 3]) {
    let mut all = sim.world.query::<&Building>();
    let b = all.iter(&sim.world).find(|b| b.kind == kind);
    b.map(|b| (b.done, b.stock)).expect("a building")
}

#[test]
fn helicopters_bring_goods_over_water_and_to_a_rig() {
    let mut sim = start(strait());
    let (west, east) = (FIELD - vec2(300.0, 0.0), FIELD + vec2(300.0, 0.0));
    let list = [(BuildingKind::Storage, 0, west)];
    sim.install(|world| scenario::build(world, &list));
    let mut buildings = sim.world.query::<&mut Building>();
    buildings.single_mut(&mut sim.world).unwrap().stock = [200; 3];
    let side = &mut sim.world.resource_mut::<Economy>().side[0];
    (side.money, side.people) = (5000.0, 100.0);
    let build = |kind, at| Command::Build {
        kind,
        owner: 0,
        at,
        angle: 0.0,
    };
    sim.send(build(BuildingKind::Barracks, east));
    sim.send(build(BuildingKind::OilRig, FIELD));
    run(&mut sim, 1.0);
    // It waits in the air over the water.
    let cargo = kind(Chassis::CargoHelicopter, "Cargo");
    put(&mut sim, cargo, 0, FIELD + vec2(0.0, 300.0), 140.0);
    for _ in 0..300 {
        run(&mut sim, 1.0);
        let done = [BuildingKind::Barracks, BuildingKind::OilRig].map(|k| stock(&mut sim, k).0);
        if done == [true; 2] {
            break;
        }
    }
    assert!(stock(&mut sim, BuildingKind::Barracks).0);
    assert!(stock(&mut sim, BuildingKind::OilRig).0);
    // Then it takes the oil ashore.
    let before = stock(&mut sim, BuildingKind::Storage).1[1];
    run(&mut sim, 120.0);
    let after = stock(&mut sim, BuildingKind::Storage).1[1];
    assert!(after > before + 20, "{before} {after}");
}

fn aboard(sim: &Sim, carrier: Entity) -> u16 {
    let lift = sim.world.resource::<transport::Lift>();
    lift.load(carrier).map_or(0, |load| load.heads)
}

fn squad(sim: &mut Sim, middle: Vec2) -> Vec<Entity> {
    let place = |i: i32| middle + vec2((i % 5) as f32, (i / 5) as f32) * 2.0;
    (0..20)
        .map(|i| put(sim, UnitKind::RIFLEMAN, 0, place(i), 0.0))
        .collect()
}

#[test]
fn a_helicopter_picks_men_up_and_lets_them_out_across_the_water() {
    let mut sim = start(strait());
    let cargo = kind(Chassis::CargoHelicopter, "Cargo");
    // It hovers over the water, where nobody can walk to.
    let heli = put(&mut sim, cargo, 0, FIELD, 140.0);
    let men = squad(&mut sim, FIELD - vec2(400.0, 0.0));
    run(&mut sim, 2.0);
    sim.send(Command::Board {
        units: men.clone(),
        carrier: heli,
    });
    until(&mut sim, 60.0, |sim| aboard(sim, heli) == 20);
    assert!(at(&sim, heli).x < FIELD.x - 150.0);
    // A little out in the water: they get out on the nearest land.
    let place = FIELD + vec2(120.0, 0.0);
    sim.send(Command::Unload {
        units: vec![heli],
        at: place,
    });
    until(&mut sim, 60.0, |sim| aboard(sim, heli) == 0);
    run(&mut sim, 1.0);
    let land = sim.world.resource::<Nav>().map.clone();
    let shore = land.region(FIELD + vec2(300.0, 0.0));
    assert!(shore.is_some());
    for man in men {
        let p = at(&sim, man);
        assert_eq!(land.region(p), shore, "{p}");
        assert!(p.distance(place) < 120.0, "{p}");
    }
    // Empty again, it stays where it is until it is told something else.
    let there = at(&sim, heli);
    run(&mut sim, 10.0);
    assert!(at(&sim, heli).distance(there) < 1.0 && high(&sim, heli) == 0.0);
}

#[test]
fn men_get_into_a_plane_where_it_lives() {
    let mut sim = start(Terrain::plain(CHUNKS, 9.0));
    airfield(&mut sim, 1);
    let home = FIELD + vec2(-10.0, 66.0);
    let plane = put(&mut sim, first(Chassis::CargoPlane), 0, home, 0.0);
    let men = squad(&mut sim, home + vec2(60.0, 60.0));
    run(&mut sim, 1.0);
    go(&mut sim, plane, vec2(2300.0, 2300.0), Mode::Move);
    until(&mut sim, 60.0, |sim| high(sim, plane) > 100.0);
    sim.send(Command::Board {
        units: men,
        carrier: plane,
    });
    until(&mut sim, 150.0, |sim| aboard(sim, plane) == 20);
    assert!(at(&sim, plane).distance(home) < 40.0);
}

#[test]
fn a_helicopter_makes_room_for_a_building() {
    let mut sim = start(Terrain::plain(CHUNKS, 9.0));
    let heli = put(&mut sim, kind(Chassis::Vtol, "Multi"), 0, FIELD, 0.0);
    let side = &mut sim.world.resource_mut::<Economy>().side[0];
    (side.money, side.people) = (5000.0, 100.0);
    run(&mut sim, 1.0);
    sim.send(Command::Build {
        kind: BuildingKind::Barracks,
        owner: 0,
        at: FIELD,
        angle: 0.0,
    });
    run(&mut sim, 40.0);
    let site = {
        let mut all = sim.world.query::<&Building>();
        all.single(&sim.world).expect("the site").frame()
    };
    let p = at(&sim, heli);
    assert!(
        site.near(p).distance(p) > 0.0 && p.distance(FIELD) < 60.0,
        "{p}"
    );
    assert_eq!(high(&sim, heli), 0.0);
}
