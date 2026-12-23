//! Orders that take longer than one way, and the end of a match.

use super::base;
use super::buildings::BuildingKind;
use super::orders::Command;
use super::outcome::{Level, Outcome, Seat, Setup};
use super::plans::Plans;
use super::terrain::Terrain;
use super::travel::Mode;
use super::units::{TICKS, UnitKind};
use super::*;
use bevy::math::vec2;

const CHUNKS: IVec2 = IVec2::splat(6);

fn flat() -> Sim {
    let land = Land::new(Arc::new(Terrain::flat(CHUNKS)), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 0,
    };
    Sim::new(land, CHUNKS, settings)
}

fn squad(sim: &mut Sim, kind: UnitKind, owner: u8, count: usize, at: Vec2) -> Vec<Entity> {
    let place = |i: usize| at + vec2((i % 5) as f32, (i / 5) as f32) * 4.0;
    (0..count)
        .map(|i| sim.world.spawn(base::unit(kind, owner, place(i), 0.0)).id())
        .collect()
}

fn middle(sim: &Sim, who: &[Entity]) -> Vec2 {
    let sum: Vec2 = who
        .iter()
        .map(|e| sim.world.get::<Pos>(*e).unwrap().0)
        .sum();
    sum / who.len() as f32
}

/// Steps until the units are near this place.
fn until(sim: &mut Sim, who: &[Entity], at: Vec2, near: f32, seconds: f32) -> f32 {
    for tick in 0..(seconds * TICKS) as u32 {
        if middle(sim, who).distance(at) < near {
            return tick as f32 / TICKS;
        }
        sim.step();
    }
    panic!("they are at {} and not at {at}", middle(sim, who));
}

#[test]
fn places_are_visited_one_after_the_other() {
    let mut sim = flat();
    let who = squad(&mut sim, UnitKind::CAR, 0, 10, vec2(100.0, 100.0));
    let stops = [vec2(400.0, 100.0), vec2(400.0, 400.0), vec2(100.0, 400.0)];
    for (i, goal) in stops.into_iter().enumerate() {
        let units = who.clone();
        let mode = Mode::Move;
        sim.send(if i == 0 {
            Command::Go { units, goal, mode }
        } else {
            Command::Later { units, goal, mode }
        });
    }
    for stop in stops {
        until(&mut sim, &who, stop, 25.0, 60.0);
    }
    (0..400).for_each(|_| sim.step());
    assert!(middle(&sim, &who).distance(stops[2]) < 6.0);
    assert!(sim.world.resource::<Plans>().all.is_empty());
}

#[test]
fn a_new_order_ends_the_plan() {
    let mut sim = flat();
    let who = squad(&mut sim, UnitKind::CAR, 0, 6, vec2(100.0, 100.0));
    for goal in [vec2(300.0, 100.0), vec2(500.0, 100.0)] {
        sim.send(Command::Later {
            units: who.clone(),
            goal,
            mode: Mode::Move,
        });
    }
    (0..40).for_each(|_| sim.step());
    assert_eq!(sim.world.resource::<Plans>().all.len(), 1);
    // One of them is called away, and later all are stopped.
    sim.send(Command::Go {
        units: vec![who[0]],
        goal: vec2(100.0, 300.0),
        mode: Mode::Move,
    });
    sim.step();
    assert_eq!(sim.world.resource::<Plans>().all[0].units.len(), 5);
    sim.send(Command::Stop {
        units: who[1..].to_vec(),
    });
    sim.step();
    assert!(sim.world.resource::<Plans>().all.is_empty());
    let before = middle(&sim, &who[1..]);
    (0..200).for_each(|_| sim.step());
    assert!(middle(&sim, &who[1..]).distance(before) < 3.0);
}

#[test]
fn a_patrol_comes_back_again_and_again() {
    let mut sim = flat();
    let home = vec2(100.0, 100.0);
    let who = squad(&mut sim, UnitKind::CAR, 0, 5, home);
    // They go back to where the middle of them was.
    let home = middle(&sim, &who);
    let far = vec2(330.0, 100.0);
    sim.send(Command::Patrol {
        units: who.clone(),
        at: far,
        add: false,
    });
    sim.step();
    for _ in 0..2 {
        until(&mut sim, &who, far, 20.0, 60.0);
        until(&mut sim, &who, home, 20.0, 60.0);
    }
    // Another place is added while they are on their way.
    let third = vec2(330.0, 400.0);
    sim.send(Command::Patrol {
        units: who.clone(),
        at: third,
        add: true,
    });
    until(&mut sim, &who, third, 20.0, 200.0);
    until(&mut sim, &who, far, 20.0, 90.0);
}

#[test]
fn guards_stay_with_whom_they_guard() {
    let mut sim = flat();
    let truck = squad(&mut sim, UnitKind::TRUCK, 0, 1, vec2(100.0, 100.0));
    let guards = squad(&mut sim, UnitKind::CAR, 0, 4, vec2(110.0, 130.0));
    sim.send(Command::Guard {
        units: guards.clone(),
        whom: truck[0],
    });
    let goal = vec2(500.0, 400.0);
    sim.send(Command::Go {
        units: truck.clone(),
        goal,
        mode: Mode::Move,
    });
    until(&mut sim, &truck, goal, 5.0, 90.0);
    (0..300).for_each(|_| sim.step());
    let gap = middle(&sim, &guards).distance(middle(&sim, &truck));
    assert!(gap < 25.0, "{gap}");
    sim.world.despawn(truck[0]);
    (0..20).for_each(|_| sim.step());
    assert!(sim.world.resource::<Plans>().all.is_empty());
}

#[test]
fn a_drawn_line_is_what_they_form() {
    let mut sim = flat();
    let who = squad(&mut sim, UnitKind::RIFLEMAN, 0, 40, vec2(300.0, 100.0));
    let (from, to) = (vec2(200.0, 220.0), vec2(300.0, 220.0));
    sim.send(Command::Line {
        units: who.clone(),
        from,
        to,
        mode: Mode::Move,
    });
    (0..1200).for_each(|_| sim.step());
    let at: Vec<Vec2> = who
        .iter()
        .map(|e| sim.world.get::<Pos>(*e).unwrap().0)
        .collect();
    let span = |f: fn(&Vec2) -> f32| {
        let (lo, hi) = at
            .iter()
            .map(f)
            .fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
        (lo, hi)
    };
    let (left, right) = span(|p| p.x);
    let (top, bottom) = span(|p| p.y);
    assert!(
        (left - 200.0).abs() < 8.0 && (right - 300.0).abs() < 14.0,
        "{left} {right}"
    );
    assert!(bottom - top < 6.0, "{top} {bottom}");
}

#[test]
fn who_loses_his_last_building_or_gives_up_is_out() {
    let mut setup = Setup::default();
    setup.seats[2] = Seat::Machine(Level::Easy);
    setup.teams[0] = 1;
    setup.teams[2] = 1;
    assert!(setup.can_start());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        ..default()
    };
    let mut sim = Scenario::Match(setup).start(settings);
    (0..60).for_each(|_| sim.step());
    let outcome = *sim.world.resource::<Outcome>();
    assert_eq!(
        (outcome.played, outcome.out, outcome.winners),
        (0b111, 0, 0)
    );
    sim.send(Command::Surrender { owner: 1 });
    (0..200).for_each(|_| sim.step());
    let outcome = *sim.world.resource::<Outcome>();
    assert_eq!((outcome.out, outcome.winners), (0b010, 0b101));
    let mut units = sim.world.query::<&Unit>();
    assert!(units.iter(&sim.world).all(|u| u.owner != 1));
    let mut buildings = sim.world.query::<(&Building, &mut Health)>();
    let mut headquarters = 0;
    for (building, mut health) in buildings.iter_mut(&mut sim.world) {
        assert_ne!(building.owner, 1);
        if building.owner == 0 {
            headquarters += u32::from(building.kind == BuildingKind::Headquarters);
            health.0 = 0;
        }
    }
    assert_eq!(headquarters, 1);
    (0..60).for_each(|_| sim.step());
    assert!(sim.world.resource::<Outcome>().is_out(0));
}
