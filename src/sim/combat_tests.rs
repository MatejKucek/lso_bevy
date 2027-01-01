//! Sight, radar, missiles and shells.

use super::base;
use super::fight::Gun;
use super::orders::Command;
use super::rounds::{Rounds, Target};
use super::terrain::Terrain;
use super::units::{Chassis, TICKS, UnitKind};
use super::vision::Vision;
use super::*;
use crate::same::Same;
use bevy::math::vec2;

const CHUNKS: IVec2 = IVec2::splat(8);

fn start(terrain: Terrain) -> Sim {
    let land = Land::new(Arc::new(terrain), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 0,
    };
    Sim::new(land, CHUNKS, settings)
}

fn put(sim: &mut Sim, chassis: Chassis, role: &str, owner: u8, at: Vec2) -> Entity {
    let kind = UnitKind::find(chassis, role).unwrap_or_else(|| panic!("no {chassis:?} {role}"));
    let mut unit = base::unit(kind, owner, at, 0.0);
    if kind.def().domain == units::Domain::Air {
        unit.height = Height {
            now: 140.0,
            last: 140.0,
        };
    }
    sim.world.spawn(unit).id()
}

fn run(sim: &mut Sim, seconds: f32) {
    (0..(seconds * TICKS) as u32).for_each(|_| sim.step());
}

fn health(sim: &Sim, id: Entity) -> f32 {
    sim.world
        .get::<Health>(id)
        .map_or(0.0, |h| h.0 as f32 / HEALTH_UNIT)
}

/// A wall of rock across the middle of the map, 60 m high.
fn ridge() -> Terrain {
    Terrain::from_heights(CHUNKS, |p| {
        5.0 + 60.0 * (1.0 - (p.x - 512.0).abs() / 40.0).clamp(0.0, 1.0)
    })
}

#[test]
fn hills_hide_what_is_behind_them() {
    let mut sim = start(ridge());
    put(
        &mut sim,
        Chassis::LightInfantry,
        "Rifle",
        0,
        vec2(400.0, 512.0),
    );
    run(&mut sim, 1.0);
    let vision = sim.world.resource::<Vision>();
    assert_eq!(vision.at(vec2(300.0, 512.0)) & 1, 1, "open ground");
    assert_eq!(vision.at(vec2(620.0, 512.0)) & 1, 0, "behind the ridge");
    assert_eq!(vision.at(vec2(900.0, 900.0)) & 1, 0, "too far");
    // From above everything in reach is seen.
    put(&mut sim, Chassis::Jet, "AA", 0, vec2(400.0, 512.0));
    run(&mut sim, 1.0);
    let vision = sim.world.resource::<Vision>();
    assert_eq!(vision.at(vec2(620.0, 512.0)) & 1, 1);
}

/// A side with somebody in very many places needs several ticks to look around, and sees the same.
#[test]
fn a_large_army_sees_the_same_in_several_ticks() {
    let chunks = IVec2::splat(16);
    let hills = Terrain::from_heights(chunks, |p| {
        10.0 + 9.0 * ((p.x / 90.0).same_sin() + (p.y / 70.0).same_cos())
    });
    let land = Land::new(Arc::new(hills), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 0,
    };
    let mut sim = Sim::new(land, chunks, settings);
    let rifle = UnitKind::find(Chassis::LightInfantry, "Rifle").unwrap();
    let cell = vision::CELL;
    let men = (0..26 * 64).map(|i| {
        let at = (ivec2(i % 26, i / 26).as_vec2() + 0.5) * cell;
        base::unit(rifle, 0, at, 0.0)
    });
    let men: Vec<_> = men.collect();
    let men: Vec<Entity> = sim.world.spawn_batch(men).collect();
    // In the first tick everybody looks at once.
    sim.step();
    let once = sim.world.resource::<Vision>().visible.clone();
    let seen = once.iter().filter(|v| **v & 1 != 0).count();
    assert!(seen > 1664 && seen < 4000, "{seen} cells");
    run(&mut sim, 1.0);
    assert!(sim.world.resource::<Vision>().visible == once);
    // All gone but one: the rest is dark after the next look.
    for id in &men[1..] {
        sim.world.despawn(*id);
    }
    run(&mut sim, 1.0);
    let left = sim.world.resource::<Vision>().visible.iter();
    let left = left.filter(|v| **v & 1 != 0).count();
    assert!(left > 0 && left < 400, "{left} cells");
}

#[test]
fn direct_fire_needs_a_free_line_and_shells_do_not() {
    let fight = |role: &str| {
        let mut sim = start(ridge());
        put(&mut sim, Chassis::Tank, role, 0, vec2(400.0, 512.0));
        let foe = put(&mut sim, Chassis::Truck, "Cargo", 1, vec2(620.0, 512.0));
        // Somebody of the same side sees it.
        put(&mut sim, Chassis::Worker, "Worker", 0, vec2(760.0, 512.0));
        let full = health(&sim, foe);
        run(&mut sim, 25.0);
        (full, health(&sim, foe))
    };
    let (full, left) = fight("Tank gun");
    assert_eq!(full, left, "shot through the hill");
    let (full, left) = fight("Howitzer");
    assert!(left < full, "the shells never came down");
}

#[test]
fn nobody_shoots_at_what_his_side_does_not_see() {
    let mut sim = start(Terrain::flat(CHUNKS));
    put(&mut sim, Chassis::Tank, "Howitzer", 0, vec2(100.0, 512.0));
    let foe = put(&mut sim, Chassis::Truck, "Cargo", 1, vec2(900.0, 512.0));
    let full = health(&sim, foe);
    run(&mut sim, 10.0);
    assert_eq!(health(&sim, foe), full);
    // A radar is enough to aim by.
    put(&mut sim, Chassis::Car, "Radar", 0, vec2(100.0, 560.0));
    run(&mut sim, 25.0);
    assert!(health(&sim, foe) < full);
}

#[test]
fn a_jammer_hides_its_side_from_radar() {
    let mut sim = start(Terrain::flat(CHUNKS));
    put(&mut sim, Chassis::Car, "Radar", 0, vec2(60.0, 60.0));
    let truck = put(&mut sim, Chassis::Truck, "Cargo", 1, vec2(960.0, 960.0));
    run(&mut sim, 1.0);
    assert_ne!(sim.world.get::<Seen>(truck).unwrap().found & 1, 0);
    put(&mut sim, Chassis::Car, "Jammer", 1, vec2(950.0, 940.0));
    run(&mut sim, 1.0);
    assert_eq!(sim.world.get::<Seen>(truck).unwrap().found & 1, 0);
}

#[test]
fn missiles_chase_what_they_are_made_for() {
    let mut sim = start(Terrain::flat(CHUNKS));
    // More than one, because flares lead some of the missiles astray.
    let aa = [280.0, 300.0, 320.0].map(|y| put(&mut sim, Chassis::Ifv, "AA", 0, vec2(300.0, y)));
    // The jet never stays where the vehicle itself can see it.
    put(&mut sim, Chassis::Car, "Radar", 0, vec2(280.0, 300.0));
    let tank = put(&mut sim, Chassis::Tank, "Tank gun", 1, vec2(1000.0, 300.0));
    let jet = put(&mut sim, Chassis::Jet, "Multi", 1, vec2(500.0, 500.0));
    let gun = |sim: &Sim, id| sim.world.get::<Gun>(id).and_then(|g| g.target());
    let mut flew = false;
    for _ in 0..(20.0 * TICKS) as u32 {
        sim.step();
        flew |= !sim.world.resource::<Rounds>().all.is_empty();
        assert!(aa.iter().all(|id| gun(&sim, *id) != Some(tank)));
    }
    assert!(flew);
    assert!(health(&sim, jet) < 100.0, "missed: {}", health(&sim, jet));
    assert_eq!(health(&sim, tank), 250.0);
}

#[test]
fn an_ordered_attack_follows_its_prey() {
    let mut sim = start(Terrain::flat(CHUNKS));
    let tank = put(&mut sim, Chassis::Tank, "Tank gun", 0, vec2(60.0, 60.0));
    let truck = put(&mut sim, Chassis::Truck, "Cargo", 1, vec2(960.0, 900.0));
    sim.send(Command::Attack {
        units: vec![tank],
        target: Target::Unit(truck),
    });
    run(&mut sim, 90.0);
    assert_eq!(health(&sim, truck), 0.0);
    // It went only as far as it had to: it sees 380 m, though its gun reaches 700.
    let far = sim
        .world
        .get::<Pos>(tank)
        .unwrap()
        .0
        .distance(vec2(960.0, 900.0));
    assert!((300.0..400.0).contains(&far), "{far}");
}
