use super::base::{self, Rules};
use super::buildings::BuildingKind;
use super::orders::Command;
use super::scenario::Dice;
use super::terrain::Terrain;
use super::travel::{Mode, Route};
use super::units::{TICKS, UnitKind};
use super::*;
use bevy::math::vec2;

const CHUNKS: IVec2 = IVec2::splat(4);

fn flat(fixed: Vec<Shape>) -> Sim {
    let land = Land::new(Arc::new(Terrain::flat(CHUNKS)), fixed);
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 0,
    };
    Sim::new(land, CHUNKS, settings)
}

fn block(
    sim: &mut Sim,
    kind: UnitKind,
    owner: u8,
    count: usize,
    at: Vec2,
    pitch: f32,
) -> Vec<Entity> {
    let side = (count as f32).sqrt().ceil() as usize;
    (0..count)
        .map(|i| {
            let p = at + vec2((i % side) as f32, (i / side) as f32) * pitch;
            sim.world.spawn(base::unit(kind, owner, p, 0.0)).id()
        })
        .collect()
}

/// Money and people for some buildings.
fn enrich(sim: &mut Sim) {
    let side = &mut sim.world.resource_mut::<economy::Economy>().side[0];
    (side.money, side.people) = (1000.0, 100.0);
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * TICKS) as u32 {
        sim.step();
    }
}

fn places(sim: &mut Sim) -> Vec<(Entity, Vec2, f32)> {
    let mut units = sim.world.query::<(Entity, &Pos, &Radius)>();
    units
        .iter(&sim.world)
        .map(|(e, p, r)| (e, p.0, r.0))
        .collect()
}

/// Deepest overlap of two units, in metres.
fn deepest(sim: &mut Sim) -> f32 {
    let list = places(sim);
    let mut worst = 0f32;
    for (i, a) in list.iter().enumerate() {
        for b in &list[i + 1..] {
            worst = worst.max(a.2 + b.2 - a.1.distance(b.1));
        }
    }
    worst
}

#[test]
fn units_go_where_they_are_sent() {
    let wall = Shape::Box {
        middle: vec2(250.0, 100.0),
        half: vec2(3.0, 100.0),
        angle: 0.0,
    };
    let mut sim = flat(vec![wall]);
    let mut units = block(
        &mut sim,
        UnitKind::RIFLEMAN,
        0,
        150,
        vec2(100.0, 100.0),
        1.5,
    );
    units.extend(block(
        &mut sim,
        UnitKind::TANK,
        0,
        16,
        vec2(60.0, 100.0),
        8.0,
    ));
    let goal = vec2(420.0, 150.0);
    sim.send(Command::Go {
        units: units.clone(),
        goal,
        mode: Mode::Move,
    });
    run(&mut sim, 200.0);
    let list = places(&mut sim);
    for (_, at, _) in &list {
        assert!(at.distance(goal) < 45.0, "{at} is far from {goal}");
    }
    let middle = list.iter().map(|p| p.1).sum::<Vec2>() / list.len() as f32;
    assert!(
        middle.distance(goal) < 10.0,
        "the group stands around {middle}"
    );
    let rest = units
        .iter()
        .filter(|e| sim.world.get::<Route>(**e).unwrap().arrived)
        .count();
    assert_eq!(rest, units.len());
    assert!(deepest(&mut sim) < 0.1, "{} m overlap", deepest(&mut sim));
}

#[test]
fn a_crowd_in_one_place_spreads() {
    let mut sim = flat(Vec::new());
    let mut dice = Dice(3);
    for _ in 0..400 {
        let at = vec2(250.0, 250.0) + dice.place(Vec2::splat(12.0));
        sim.world.spawn(base::unit(UnitKind::RIFLEMAN, 0, at, 0.0));
    }
    run(&mut sim, 20.0);
    let deep = deepest(&mut sim);
    assert!(deep < 0.05, "{deep} m overlap");
    assert_eq!(sim.world.resource::<Stats>().awake, 0, "still pushing");
}

#[test]
fn nobody_walks_through_a_building_that_appears() {
    let mut sim = flat(Vec::new());
    let units = block(
        &mut sim,
        UnitKind::RIFLEMAN,
        0,
        100,
        vec2(140.0, 240.0),
        1.5,
    );
    let goal = vec2(440.0, 250.0);
    sim.send(Command::Go {
        units,
        goal,
        mode: Mode::Move,
    });
    run(&mut sim, 10.0);
    let at = vec2(250.0, 250.0);
    let kind = BuildingKind::VehicleFactory;
    enrich(&mut sim);
    sim.send(Command::Build {
        kind,
        owner: 0,
        at,
        angle: 0.0,
    });
    let half = kind.def().half - 0.01;
    for tick in 0..150 * TICKS as u32 {
        sim.step();
        if tick > 2 {
            for (_, p, _) in places(&mut sim) {
                assert!(
                    !(p - at).abs().cmplt(half).all(),
                    "{p} is in the building at tick {tick}"
                );
            }
        }
    }
    for (_, p, _) in places(&mut sim) {
        assert!(p.distance(goal) < 30.0, "{p} did not arrive");
    }
}

#[test]
fn who_has_settled_leaves_ground_that_closes() {
    let mut sim = flat(Vec::new());
    block(&mut sim, UnitKind::RIFLEMAN, 0, 64, vec2(245.0, 245.0), 1.5);
    run(&mut sim, 1.0);
    for mut route in sim.world.query::<&mut Route>().iter_mut(&mut sim.world) {
        route.settled = true;
    }
    let at = vec2(250.0, 250.0);
    let shape = Frame::between(at - vec2(8.0, 0.0), at + vec2(8.0, 0.0), 6.0).shape();
    let (min, max) = shape.bounds();
    sim.world.resource_scope(|world, mut land: Mut<Land>| {
        land.fixed.push(shape);
        land.changed(&mut world.resource_mut::<Nav>(), min, max);
    });
    run(&mut sim, 20.0);
    let map = sim.world.resource::<Nav>().map.clone();
    assert!(map.blocked(at));
    for (_, p, _) in places(&mut sim) {
        assert!(!map.blocked(p), "{p} is still inside");
    }
}

#[test]
fn a_building_on_top_of_units_lets_them_out() {
    let mut sim = flat(Vec::new());
    block(&mut sim, UnitKind::RIFLEMAN, 0, 64, vec2(245.0, 245.0), 1.5);
    run(&mut sim, 1.0);
    let at = vec2(250.0, 250.0);
    enrich(&mut sim);
    sim.send(Command::Build {
        kind: BuildingKind::Bunker,
        owner: 0,
        at,
        angle: 0.0,
    });
    run(&mut sim, 20.0);
    let map = sim.world.resource::<Nav>().map.clone();
    assert!(map.blocked(at));
    for (_, p, _) in places(&mut sim) {
        assert!(!map.blocked(p), "{p} is still inside");
        assert!(p.distance(at) < 40.0, "{p} ran away");
    }
}

#[test]
fn enemies_fight_until_one_side_is_gone() {
    let mut sim = flat(Vec::new());
    let few = block(&mut sim, UnitKind::RIFLEMAN, 0, 30, vec2(150.0, 250.0), 2.0);
    let many = block(&mut sim, UnitKind::RIFLEMAN, 1, 90, vec2(330.0, 250.0), 2.0);
    sim.send(Command::Go {
        units: few,
        goal: vec2(300.0, 250.0),
        mode: Mode::Attack,
    });
    sim.send(Command::Go {
        units: many,
        goal: vec2(200.0, 250.0),
        mode: Mode::Attack,
    });
    run(&mut sim, 90.0);
    let stats = sim.world.resource::<Stats>();
    assert_eq!(stats.units[0], 0);
    assert!(stats.units[1] > 45, "{} left", stats.units[1]);
    assert_eq!(stats.lost[0], 30);
}

#[test]
fn friends_do_not_shoot_each_other() {
    let mut sim = flat(Vec::new());
    block(&mut sim, UnitKind::TANK, 2, 20, vec2(250.0, 250.0), 8.0);
    block(&mut sim, UnitKind::RIFLEMAN, 2, 50, vec2(250.0, 300.0), 2.0);
    run(&mut sim, 10.0);
    assert_eq!(sim.world.resource::<Stats>().units[2], 70);
}

#[test]
fn factories_send_what_they_make_to_the_rally_point() {
    let mut sim = flat(Vec::new());
    sim.world.resource_mut::<Rules>().unit_limit = 5;
    let barracks = (BuildingKind::Barracks, 0, vec2(200.0, 200.0));
    scenario::build(&mut sim.world, &[barracks]);
    for mut building in sim.world.query::<&mut Building>().iter_mut(&mut sim.world) {
        building.stock = [50, 0, 0];
    }
    let side = &mut sim.world.resource_mut::<economy::Economy>().side[0];
    (side.money, side.people) = (1000.0, 50.0);
    let at = vec2(320.0, 260.0);
    sim.send(Command::Rally {
        owner: 0,
        building: None,
        at,
    });
    sim.send(Command::Make {
        owner: 0,
        kind: UnitKind::RIFLEMAN,
        count: 9,
    });
    run(&mut sim, 120.0);
    let list = places(&mut sim);
    assert_eq!(list.len(), 5, "the limit counts");
    for (_, p, _) in list {
        assert!(p.distance(at) < 25.0, "{p} is not at the rally point");
    }
}

/// Everything about all units, in one number.
fn fingerprint(sim: &mut Sim) -> u64 {
    let mut units = sim.world.query::<(Entity, &Pos, &Facing, &Health)>();
    let mut sum = 0xcbf29ce484222325u64;
    for (entity, at, facing, health) in units.iter(&sim.world) {
        for part in [
            entity.index_u32(),
            at.0.x.to_bits(),
            at.0.y.to_bits(),
            facing.turret.to_bits(),
            health.0 as u32,
        ] {
            sum = (sum ^ u64::from(part)).wrapping_mul(0x100000001b3);
        }
    }
    sum
}

#[test]
fn the_same_battle_whatever_the_number_of_threads() {
    let result = |threads: usize| {
        let settings = Settings {
            threads,
            nav_threads: threads,
            repeatable: true,
            unit_limit: 0,
        };
        let mut sim = Scenario::Clash(1500).start(settings);
        run(&mut sim, 60.0);
        let lost: u32 = sim.world.resource::<Stats>().lost.iter().sum();
        (fingerprint(&mut sim), lost)
    };
    let one = result(1);
    assert!(one.1 > 50, "only {} lost, the armies did not meet", one.1);
    assert_eq!(one, result(3));
    assert_eq!(one, result(8));
}

#[test]
fn both_bases_of_the_match_can_reach_each_other() {
    let sim = Scenario::Skirmish.start(Settings {
        repeatable: true,
        ..default()
    });
    let map = &sim.world.resource::<Nav>().map;
    let front = |i: usize| scenario::BASES[i] + vec2(0.0, 40.0);
    let start = map.nearest_free(front(0), None, 50).unwrap();
    let goal = map.nearest_free(front(1), None, 50).unwrap();
    assert_eq!(map.region(start), map.region(goal));
}
