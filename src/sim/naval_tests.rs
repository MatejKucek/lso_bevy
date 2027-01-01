//! Ships, transports, submarines and buildings by the water.

use super::base;
use super::economy::Economy;
use super::ferry::{Ferries, Leg};
use super::fight::Gun;
use super::orders::Command;
use super::outcome::{Level, Seat, Setup};
use super::rounds::Target;
use super::scenario::build;
use super::terrain::Terrain;
use super::transport::Lift;
use super::travel::{Mode, Route};
use super::units::{Chassis, TICKS, UnitKind};
use super::weapons::layer;
use super::*;
use crate::same;
use bevy::math::vec2;

const CHUNKS: IVec2 = IVec2::splat(8);
/// The coast runs along y here: land to the west, the sea to the east.
const SHORE: f32 = 400.0;

/// A straight coast, and an island in the sea.
fn coast() -> Terrain {
    Terrain::from_heights(CHUNKS, |p| {
        let island = 60.0 - p.distance(vec2(800.0, 800.0));
        ((SHORE - p.x).max(island) * 0.3).clamp(-20.0, 5.0)
    })
}

fn start(terrain: Terrain) -> Sim {
    start_with(terrain, true)
}

fn start_with(terrain: Terrain, repeatable: bool) -> Sim {
    let land = Land::new(Arc::new(terrain), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable,
        unit_limit: 100,
    };
    Sim::new(land, CHUNKS, settings)
}

fn kind(chassis: Chassis, role: &str) -> UnitKind {
    UnitKind::find(chassis, role).unwrap_or_else(|| panic!("no {chassis:?} {role}"))
}

fn put(sim: &mut Sim, chassis: Chassis, role: &str, owner: u8, at: Vec2) -> Entity {
    let unit = base::unit(kind(chassis, role), owner, at, 0.0);
    sim.world.spawn(unit).id()
}

fn run(sim: &mut Sim, seconds: f32) {
    (0..(seconds * TICKS) as u32).for_each(|_| sim.step());
}

fn at(sim: &Sim, id: Entity) -> Vec2 {
    sim.world.get::<Pos>(id).expect("a unit").0
}

fn go(sim: &mut Sim, units: Vec<Entity>, goal: Vec2) {
    sim.send(Command::Go {
        units,
        goal,
        mode: Mode::Move,
    });
}

#[test]
fn land_and_sea_share_the_shore() {
    let sim = start(coast());
    let (land, sea) = (
        &sim.world.resource::<Nav>().map,
        &sim.world.resource::<Sea>().0.map,
    );
    for y in [200.5, 700.5] {
        for x in 0..1024 {
            let p = vec2(x as f32 + 0.5, y);
            assert_ne!(land.blocked(p), sea.blocked(p), "{p}");
        }
    }
    assert!(sea.region(vec2(700.0, 200.0)).is_some());
    let dry = start(Terrain::plain(CHUNKS, 5.0));
    assert!(dry.world.resource::<Sea>().0.map.is_closed());
}

#[test]
fn a_ship_goes_bow_first_and_stops_where_it_was_told() {
    let mut sim = start(coast());
    let ship = put(&mut sim, Chassis::Destroyer, "Shore", 0, vec2(600.0, 200.0));
    // Behind the island, and against the way it lies.
    let goal = vec2(560.0, 940.0);
    go(&mut sim, vec![ship], goal);
    let mut sideways = 0.0f32;
    for _ in 0..(20.0 * TICKS) as u32 {
        sim.step();
        let step = at(&sim, ship) - sim.world.get::<Prev>(ship).unwrap().0;
        let bow = same::from_angle(sim.world.get::<Facing>(ship).unwrap().body);
        sideways = sideways.max(step.perp_dot(bow).abs());
    }
    assert!(sideways < 0.01, "slides {sideways} m a tick");
    run(&mut sim, 60.0);
    assert!(at(&sim, ship).distance(goal) < 0.1, "{}", at(&sim, ship));
    assert!(sim.world.get::<Route>(ship).unwrap().arrived);
}

#[test]
fn ways_at_sea_are_found_in_a_real_game_too() {
    // There nobody waits for the threads that look for a way.
    let mut sim = start_with(coast(), false);
    let ship = put(&mut sim, Chassis::Corvette, "ASW", 0, vec2(700.0, 700.0));
    // The island is between.
    let goal = vec2(900.0, 900.0);
    go(&mut sim, vec![ship], goal);
    for _ in 0..(60.0 * TICKS) as u32 {
        sim.step();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(at(&sim, ship).distance(goal) < 1.0, "{}", at(&sim, ship));
}

#[test]
fn a_ship_sent_ashore_goes_to_the_nearest_water() {
    let mut sim = start(coast());
    let ship = put(&mut sim, Chassis::Corvette, "ASW", 0, vec2(600.0, 200.0));
    go(&mut sim, vec![ship], vec2(300.0, 500.0));
    run(&mut sim, 60.0);
    let p = at(&sim, ship);
    assert!(p.distance(vec2(402.0, 500.0)) < 6.0, "{p}");
}

/// Metres two hulls lie across each other.
fn overlap(sim: &Sim, a: Entity, b: Entity) -> f32 {
    let line = |id: Entity| {
        let def = sim.world.get::<Unit>(id).unwrap().kind.def();
        let bow = same::from_angle(sim.world.get::<Facing>(id).unwrap().body);
        let keel = def.radius - def.beam;
        let points = (-20..=20).map(move |i| i as f32 / 20.0 * keel);
        let middle = at(sim, id);
        (
            points.map(move |k| middle + bow * k).collect::<Vec<_>>(),
            def.beam,
        )
    };
    let ((p, wide_p), (q, wide_q)) = (line(a), line(b));
    let gap = p
        .iter()
        .flat_map(|p| q.iter().map(move |q| p.distance(*q)))
        .fold(f32::MAX, f32::min);
    wide_p + wide_q - gap
}

#[test]
fn ships_that_meet_go_around_each_other() {
    let mut sim = start(coast());
    let left = put(&mut sim, Chassis::Destroyer, "Shore", 0, vec2(500.0, 400.0));
    let right = put(&mut sim, Chassis::Destroyer, "Shore", 0, vec2(960.0, 400.0));
    sim.world.get_mut::<Facing>(right).unwrap().body = std::f32::consts::PI;
    let goals = [vec2(940.0, 400.0), vec2(520.0, 400.0)];
    go(&mut sim, vec![left], goals[0]);
    go(&mut sim, vec![right], goals[1]);
    for _ in 0..(50.0 * TICKS) as u32 {
        sim.step();
        let over = overlap(&sim, left, right);
        assert!(over < 0.8, "{over} m across each other");
    }
    assert!(at(&sim, left).distance(goals[0]) < 0.1);
    assert!(at(&sim, right).distance(goals[1]) < 0.1);
}

#[test]
fn a_fleet_keeps_its_formation() {
    let mut sim = start(coast());
    let ships: Vec<Entity> = (0..12)
        .map(|i| {
            let p = vec2(480.0 + (i % 4) as f32 * 60.0, 120.0 + (i / 4) as f32 * 40.0);
            let (chassis, role) = if i % 3 == 0 {
                (Chassis::Destroyer, "Shore")
            } else {
                (Chassis::Corvette, "ASW")
            };
            put(&mut sim, chassis, role, 0, p)
        })
        .collect();
    go(&mut sim, ships.clone(), vec2(620.0, 760.0));
    run(&mut sim, 90.0);
    for (i, a) in ships.iter().enumerate() {
        let order = sim.world.get::<travel::Order>(*a).unwrap();
        assert!(at(&sim, *a).distance(order.goal) < 0.6, "ship {i}");
        for b in &ships[i + 1..] {
            assert!(overlap(&sim, *a, *b) < 0.1);
        }
    }
}

#[test]
fn hulls_do_not_cross_in_a_fight() {
    let settings = Settings {
        repeatable: true,
        ..Settings::default()
    };
    let mut sim = Scenario::Fleets(40).start(settings);
    let mut widest = 0.0f32;
    for _ in 0..20 {
        run(&mut sim, 2.0);
        let mut units = sim.world.query::<(Entity, &Pos, &Height)>();
        let ships: Vec<(Entity, Vec2, bool)> = units
            .iter(&sim.world)
            .map(|(id, p, height)| (id, p.0, height.now < units::SUBMERGED))
            .collect();
        for (i, a) in ships.iter().enumerate() {
            for b in &ships[i + 1..] {
                if a.2 == b.2 && a.1.distance(b.1) < 80.0 {
                    widest = widest.max(overlap(&sim, a.0, b.0));
                }
            }
        }
    }
    assert!(widest < 1.0, "{widest} m across each other");
}

#[test]
fn a_fight_at_sea_is_the_same_for_any_number_of_threads() {
    let fight = |threads| {
        let settings = Settings {
            threads,
            nav_threads: threads,
            repeatable: true,
            ..Settings::default()
        };
        let mut sim = Scenario::Fleets(30).start(settings);
        run(&mut sim, 25.0);
        let mut units = sim.world.query::<(&Pos, &Facing, &Health)>();
        units
            .iter(&sim.world)
            .map(|(p, facing, health)| (p.0, facing.body, health.0))
            .collect::<Vec<_>>()
    };
    let one = fight(1);
    assert!(one.len() < 60, "somebody was hit");
    assert_eq!(one, fight(7));
}

#[test]
fn buildings_need_their_kind_of_ground() {
    let sim = start(coast());
    let (land, sea) = (
        &sim.world.resource::<Nav>().map,
        &sim.world.resource::<Sea>().0.map,
    );
    let fits = |kind, x: f32| base::fits(land, sea, &[], kind, vec2(x, 300.0));
    use BuildingKind::*;
    assert!(fits(OilRig, 600.0) && !fits(OilRig, 405.0) && !fits(OilRig, 200.0));
    assert!(fits(Shipyard, 385.0) && !fits(Shipyard, 200.0) && !fits(Shipyard, 600.0));
    assert!(fits(Barracks, 200.0) && !fits(Barracks, 600.0) && !fits(Barracks, 402.0));
}

#[test]
fn levelling_the_ground_for_a_yard_leaves_the_sea() {
    let mut sim = start(coast());
    let at = vec2(385.0, 500.0);
    let half = BuildingKind::Shipyard.def().half;
    sim.install(|world| {
        world.resource_scope(|world, mut land: Mut<Land>| {
            let (min, max) = works::level::pad(&mut land, at, half).expect("a slope");
            land.sea_changed(&mut world.resource_mut::<Sea>(), min, max);
            assert!((land.terrain.height(at) - 5.0).abs() < 3.0);
        });
        let sea = &world.resource::<Sea>().0.map;
        let way = base::water_beside(sea, BuildingKind::Shipyard, at).expect("water");
        assert!(!sea.blocked(at + way * 40.0) && way.x > 0.9);
    });
}

/// Two players begin with fleets that have to sail before they can fight.
#[test]
fn the_first_fleets_are_out_of_each_others_reach() {
    for (name, seed, size) in [
        ("strait", 1, 2),
        ("strait", 1, 4),
        ("islands", 1, 4),
        ("islands", 2, 4),
        ("islands", 3, 4),
    ] {
        let mut setup = Setup {
            seed,
            ..Setup::default()
        };
        setup.map.map = maps::find(name).unwrap();
        setup.map.size = size;
        setup.fit();
        let mut sim = Scenario::Match(setup).start(Settings {
            threads: 2,
            nav_threads: 1,
            ..Settings::default()
        });
        let mut all = sim.world.query::<(&Unit, &Pos)>();
        let ships = all.iter(&sim.world).filter(|(u, _)| u.kind.sails());
        let ships: Vec<(Unit, Vec2)> = ships.map(|(u, p)| (*u, p.0)).collect();
        let of = |owner: u8| ships.iter().filter(move |s| s.0.owner == owner);
        assert_eq!((of(0).count(), of(1).count()), (11, 11), "{name}");
        for (unit, p) in &ships {
            let guns = unit.kind.def().armed().map(|w| w.def());
            let guns = guns.filter(|d| d.hits & layer::SURFACE != 0);
            let reach = guns.map(|d| d.range).fold(0.0, f32::max);
            let near = of(1 - unit.owner).map(|s| s.1.distance(*p));
            let near = near.fold(f32::MAX, f32::min);
            assert!(near > reach + 100.0, "{name} {seed}: {near} of {reach}");
        }
    }
}

/// Between equal fleets the first fight at sea is a matter of luck, and an Easy one is meant to lose it.
#[test]
fn an_easy_one_begins_with_half_the_warships() {
    let mut setup = Setup::default();
    setup.map.map = maps::find("islands").unwrap();
    setup.map.size = 4;
    setup.fit();
    setup.seats[0] = Seat::Machine(Level::Medium);
    setup.seats[1] = Seat::Machine(Level::Easy);
    let mut sim = Scenario::Match(setup).start(Settings {
        threads: 2,
        nav_threads: 1,
        ..Settings::default()
    });
    let mut all = sim.world.query::<&Unit>();
    let ships: Vec<Unit> = all.iter(&sim.world).copied().collect();
    let count = |owner: u8, chassis: Chassis| {
        let own = ships.iter().filter(|u| u.owner == owner);
        own.filter(|u| u.kind.def().chassis == chassis).count()
    };
    let fleet = |owner: u8| {
        use Chassis::*;
        [CargoShip, Corvette, Destroyer, Submarine].map(|c| count(owner, c))
    };
    assert_eq!(fleet(0), [2, 2, 5, 2]);
    assert_eq!(fleet(1), [2, 1, 3, 1]);
}

/// Where the coast runs past a corner of the yard, the water it was built for must not all be under it.
#[test]
fn wherever_a_yard_fits_it_can_launch_ships() {
    let slanted = Terrain::from_heights(CHUNKS, |p| ((1000.0 - p.x - p.y) * 0.3).clamp(-20.0, 5.0));
    let mut sim = start(slanted);
    let yard = BuildingKind::Shipyard;
    // Each a bit farther from the water than the one before.
    let places = (0..10).map(|i| {
        let along = 170.0 + 70.0 * i as f32;
        base::snap(vec2(along, 1000.0 - along) - Vec2::splat(6.0 + 2.0 * i as f32))
    });
    let (land, sea) = (
        sim.world.resource::<Nav>().map.clone(),
        sim.world.resource::<Sea>().0.map.clone(),
    );
    let places: Vec<Vec2> = places
        .filter(|p| base::fits(&land, &sea, &[], yard, *p))
        .collect();
    assert!(places.len() > 3, "{places:?}");
    let list: Vec<_> = places.iter().map(|p| (yard, 0, *p)).collect();
    sim.install(|world| build(world, &list));
    let sea = &sim.world.resource::<Sea>().0.map;
    for p in &places {
        assert!(base::water_beside(sea, yard, *p).is_some(), "{p}");
    }
    // One of them has no water as near as its walls are.
    let near = |p: &Vec2| {
        let ways = (0..24).map(|i| same::from_angle(i as f32 * std::f32::consts::TAU / 24.0));
        ways.into_iter().any(|way| !sea.blocked(*p + way * 33.0))
    };
    assert!(!places.iter().all(near));
}

#[test]
fn a_yard_puts_ships_into_the_water() {
    let mut sim = start(coast());
    let yard = vec2(385.0, 500.0);
    sim.install(|world| build(world, &[(BuildingKind::Shipyard, 0, yard)]));
    sim.world
        .query::<&mut Building>()
        .single_mut(&mut sim.world)
        .unwrap()
        .stock = [100; 3];
    let side = &mut sim.world.resource_mut::<Economy>().side[0];
    (side.money, side.people) = (1000.0, 100.0);
    let ship = kind(Chassis::Corvette, "ASW");
    sim.send(Command::Make {
        owner: 0,
        kind: ship,
        count: 2,
    });
    run(&mut sim, 2.0 * ship.def().build + 30.0);
    let mut units = sim.world.query::<(&Unit, &Pos, &Route)>();
    let sea = sim.world.resource::<Sea>().0.map.clone();
    let made: Vec<_> = units.iter(&sim.world).collect();
    assert_eq!(made.len(), 2);
    for (unit, p, route) in made {
        assert_eq!(unit.kind, ship);
        assert!(!sea.blocked(p.0) && route.arrived, "{}", p.0);
    }
}

#[test]
fn a_cargo_ship_fetches_the_oil_of_a_rig() {
    let mut sim = start(coast());
    let list = [
        (BuildingKind::Shipyard, 0, vec2(385.0, 300.0)),
        (BuildingKind::OilRig, 0, vec2(640.0, 340.0)),
    ];
    sim.install(|world| build(world, &list));
    put(&mut sim, Chassis::CargoShip, "Cargo", 0, vec2(500.0, 200.0));
    run(&mut sim, 150.0);
    let mut buildings = sim.world.query::<&Building>();
    let yard = buildings
        .iter(&sim.world)
        .find(|b| b.kind == BuildingKind::Shipyard)
        .unwrap();
    assert!(yard.stock[1] > 200, "{:?}", yard.stock);
}

#[test]
fn a_cargo_ship_brings_what_a_rig_is_built_of() {
    let mut sim = start(coast());
    let yard = [(BuildingKind::Shipyard, 0, vec2(385.0, 300.0))];
    sim.install(|world| build(world, &yard));
    sim.world
        .query::<&mut Building>()
        .single_mut(&mut sim.world)
        .unwrap()
        .stock = [30; 3];
    let side = &mut sim.world.resource_mut::<Economy>().side[0];
    (side.money, side.people) = (1000.0, 100.0);
    put(&mut sim, Chassis::CargoShip, "Cargo", 0, vec2(500.0, 200.0));
    sim.send(Command::Build {
        kind: BuildingKind::OilRig,
        owner: 0,
        at: vec2(640.0, 400.0),
        angle: 0.0,
    });
    run(&mut sim, 200.0);
    let mut buildings = sim.world.query::<&Building>();
    let rig = buildings
        .iter(&sim.world)
        .find(|b| b.kind == BuildingKind::OilRig)
        .unwrap();
    assert!(rig.done, "{:?}", rig.stock);
}

fn aboard(sim: &Sim) -> u16 {
    let loads = &sim.world.resource::<Lift>().loads;
    loads.iter().map(|l| l.heads).sum()
}

#[test]
fn a_ship_takes_an_army_to_an_island() {
    let mut sim = start(coast());
    let ship = put(&mut sim, Chassis::CargoShip, "Cargo", 0, vec2(700.0, 200.0));
    let mut army: Vec<Entity> = (0..20)
        .map(|i| {
            let p = vec2(340.0 + (i % 5) as f32 * 2.0, 200.0 + (i / 5) as f32 * 2.0);
            put(&mut sim, Chassis::LightInfantry, "Rifle", 0, p)
        })
        .collect();
    army.push(put(
        &mut sim,
        Chassis::Tank,
        "Tank gun",
        0,
        vec2(330.0, 210.0),
    ));
    // The ship is on its way far out and has to come to the shore first.
    go(&mut sim, vec![ship], vec2(900.0, 300.0));
    run(&mut sim, 2.0);
    sim.send(Command::Board {
        units: army.clone(),
        carrier: ship,
    });
    run(&mut sim, 60.0);
    assert_eq!(aboard(&sim), 21);
    assert_eq!(sim.world.resource::<Stats>().units[0], 22);
    // Nobody can see or hit those who are aboard.
    assert_eq!(sim.world.query::<&Unit>().iter(&sim.world).len(), 1);

    let island = vec2(800.0, 800.0);
    sim.send(Command::Unload {
        units: vec![ship],
        at: island,
    });
    run(&mut sim, 90.0);
    assert_eq!(aboard(&sim), 0);
    for unit in army {
        let far = at(&sim, unit).distance(island);
        assert!(far < 30.0, "{far} m from the middle of the island");
    }
}

#[test]
fn passengers_share_the_fate_of_their_carrier() {
    let mut sim = start(coast());
    let truck = put(&mut sim, Chassis::Truck, "Cargo", 0, vec2(200.0, 200.0));
    let men: Vec<Entity> = (0..15)
        .map(|i| {
            let p = vec2(205.0 + i as f32 * 2.0, 215.0);
            put(&mut sim, Chassis::LightInfantry, "Rifle", 0, p)
        })
        .collect();
    let tank = put(&mut sim, Chassis::Tank, "Tank gun", 0, vec2(190.0, 215.0));
    let mut units = men.clone();
    units.push(tank);
    sim.send(Command::Board {
        units,
        carrier: truck,
    });
    run(&mut sim, 20.0);
    // Twelve seats, and none for a tank.
    assert_eq!(aboard(&sim), 12);
    assert_eq!(sim.world.resource::<Stats>().units[0], 17);
    sim.world.get_mut::<Health>(truck).unwrap().0 = 0;
    run(&mut sim, 1.0);
    let left = men.iter().filter(|m| sim.world.get_entity(**m).is_ok());
    assert_eq!(left.count(), 3);
    let stats = sim.world.resource::<Stats>();
    assert_eq!((stats.units[0], stats.lost[0]), (4, 13));
}

#[test]
fn an_order_to_go_elsewhere_ends_boarding() {
    let mut sim = start(coast());
    let truck = put(&mut sim, Chassis::Truck, "Cargo", 0, vec2(300.0, 200.0));
    let man = put(
        &mut sim,
        Chassis::LightInfantry,
        "Rifle",
        0,
        vec2(200.0, 200.0),
    );
    sim.send(Command::Board {
        units: vec![man],
        carrier: truck,
    });
    run(&mut sim, 5.0);
    let goal = vec2(200.0, 260.0);
    go(&mut sim, vec![man], goal);
    run(&mut sim, 60.0);
    assert!(at(&sim, man).distance(goal) < 0.2);
    assert_eq!(aboard(&sim), 0);
}

#[test]
fn who_is_late_does_not_get_in_when_everybody_gets_out() {
    let mut sim = start(coast());
    let truck = put(&mut sim, Chassis::Truck, "Cargo", 0, vec2(200.0, 200.0));
    let men: Vec<Entity> = (0..10)
        .map(|i| {
            let p = vec2(205.0 + i as f32 * 12.0, 215.0);
            put(&mut sim, Chassis::LightInfantry, "Rifle", 0, p)
        })
        .collect();
    sim.send(Command::Board {
        units: men,
        carrier: truck,
    });
    while aboard(&sim) < 3 {
        run(&mut sim, 0.1);
    }
    sim.send(Command::Unload {
        units: vec![truck],
        at: vec2(200.0, 240.0),
    });
    run(&mut sim, 60.0);
    assert_eq!(aboard(&sim), 0);
}

#[test]
fn divers_are_hidden_until_they_come_up() {
    let mut sim = start(coast());
    let boat = put(&mut sim, Chassis::Submarine, "ASW", 0, vec2(700.0, 300.0));
    // It has guns, but no sonar. The torpedoes of the boat must not end this too soon.
    let ship = put(&mut sim, Chassis::Destroyer, "Shore", 1, vec2(900.0, 300.0));
    sim.world.get_mut::<Health>(ship).unwrap().0 *= 20;
    let seen = |sim: &Sim| {
        let seen = sim.world.get::<Seen>(boat).unwrap();
        (seen.eyes | seen.found) >> 1 & 1
    };
    run(&mut sim, 10.0);
    assert_eq!(seen(&sim), 0, "under water");
    sim.send(Command::Dive {
        units: vec![boat],
        down: false,
    });
    run(&mut sim, 4.0);
    assert_eq!(seen(&sim), 1, "at the surface");
    sim.send(Command::Dive {
        units: vec![boat],
        down: true,
    });
    run(&mut sim, 6.0);
    assert_eq!(seen(&sim), 0, "under water again");
}

#[test]
fn sonar_finds_divers_and_depth_charges_sink_them() {
    let mut sim = start(coast());
    let boat = put(&mut sim, Chassis::Submarine, "ASW", 0, vec2(700.0, 300.0));
    let ship = put(&mut sim, Chassis::Corvette, "ASW", 1, vec2(860.0, 300.0));
    sim.world.get_mut::<Health>(ship).unwrap().0 *= 20;
    run(&mut sim, 60.0);
    assert!(sim.world.get_entity(boat).is_err());
}

/// A submarine does not shoot at an enemy behind an island, but goes around it.
#[test]
fn torpedoes_do_not_go_through_land() {
    let ridge = Terrain::from_heights(CHUNKS, |p| {
        let island = 30.0 - (p.x - 500.0).abs().max(p.y - 560.0);
        (island * 0.3).clamp(-20.0, 5.0)
    });
    let mut sim = start(ridge);
    let boat = put(&mut sim, Chassis::Submarine, "ASW", 0, vec2(300.0, 300.0));
    let ship = put(&mut sim, Chassis::Destroyer, "Shore", 1, vec2(700.0, 300.0));
    run(&mut sim, 20.0);
    assert!(sim.world.get::<Gun>(boat).unwrap().target().is_none());
    assert!(sim.world.get_entity(ship).is_ok());
    go(&mut sim, vec![boat], vec2(700.0, 500.0));
    run(&mut sim, 120.0);
    assert!(sim.world.get_entity(ship).is_err());
}

#[test]
fn a_ship_hunts_what_it_is_told_to() {
    let mut sim = start(coast());
    let ship = put(&mut sim, Chassis::Destroyer, "Shore", 0, vec2(480.0, 950.0));
    let list = [(BuildingKind::OilRig, 1, vec2(900.0, 100.0))];
    sim.install(|world| build(world, &list));
    let mut buildings = sim.world.query_filtered::<Entity, With<Building>>();
    let rig = buildings.single(&sim.world).unwrap();
    // Somebody has to see it.
    put(&mut sim, Chassis::Destroyer, "AA", 0, vec2(700.0, 100.0));
    sim.send(Command::Attack {
        units: vec![ship],
        target: Target::Building(rig),
    });
    run(&mut sim, 120.0);
    assert!(sim.world.get_entity(rig).is_err());
    let sea = &sim.world.resource::<Sea>().0.map;
    assert!(!sea.blocked(vec2(900.0, 100.0)), "free again");
}

/// One ship has nobody on board any more while another one still takes some in and somebody waits for a third one.
/// The first ones leave the list in the same tick in which it is looked through again for those who wait.
#[test]
fn ships_come_and_go_while_others_wait() {
    let mut sim = start(coast());
    let y = [300.0, 700.0];
    for y in y {
        put(
            &mut sim,
            Chassis::CargoShip,
            "Cargo",
            0,
            vec2(SHORE + 100.0, y),
        );
    }
    // Far from the water, so that nobody is on board yet.
    for (y, count) in [(y[0], 4), (y[1], 4), (500.0, 1)] {
        let places = (0..count).map(|i| vec2(60.0, y + i as f32 * 14.0));
        let units = places.map(|p| put(&mut sim, Chassis::Tank, "Tank gun", 0, p));
        let units = units.collect();
        sim.send(Command::Ferry(super::ferry::Job::Go {
            owner: 0,
            units,
            goal: vec2(SHORE - 60.0, y),
        }));
        (0..25).for_each(|_| sim.step());
    }
    // Those who wait are looked at every second.
    while !(sim.world.resource::<Nav>().tick + 1).is_multiple_of(20) {
        sim.step();
    }
    let mut ferries = sim.world.resource_mut::<Ferries>();
    assert_eq!((ferries.trips.len(), ferries.rides.len()), (2, 9));
    assert!(ferries.trips.iter().all(|t| t.leg == Leg::Loading));
    assert_eq!(
        ferries.rides.iter().filter(|r| r.carrier.is_none()).count(),
        1
    );
    let first = ferries.rides[0].carrier.unwrap();
    let trip = ferries.trips.iter_mut().find(|t| t.carrier == first);
    trip.unwrap().leg = Leg::Going;
    (0..20).for_each(|_| sim.step());
    let ferries = sim.world.resource::<Ferries>();
    assert!(ferries.rides.len() == 5, "{}", ferries.rides.len());
}

#[test]
fn a_ship_comes_for_those_who_shall_go_by_transport() {
    // Also when nobody waits for the threads that look for a way.
    for repeatable in [true, false] {
        by_ship(start_with(coast(), repeatable), repeatable);
    }
}

fn by_ship(mut sim: Sim, repeatable: bool) {
    let ship = put(&mut sim, Chassis::CargoShip, "Cargo", 0, vec2(600.0, 300.0));
    let home = at(&sim, ship);
    let mut party: Vec<Entity> = (0..5)
        .map(|i| {
            let place = vec2(300.0 + i as f32 * 2.0, 400.0);
            put(&mut sim, Chassis::LightInfantry, "Rifle", 0, place)
        })
        .collect();
    party.push(put(
        &mut sim,
        Chassis::Tank,
        "Tank gun",
        0,
        vec2(290.0, 420.0),
    ));
    let island = vec2(800.0, 800.0);
    sim.send(Command::Ferry(super::ferry::Job::Go {
        owner: 0,
        units: party.clone(),
        goal: island,
    }));
    for _ in 0..(200.0 * TICKS) as u32 {
        sim.step();
        if !repeatable {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    for id in &party {
        let far = sim.world.get::<Pos>(*id).map(|p| p.0.distance(island));
        assert!(far.is_some_and(|far| far < 45.0), "{far:?}");
    }
    assert!(at(&sim, ship).distance(home) < 120.0);
    assert!(sim.world.resource::<Lift>().loads.is_empty());
}
