//! Things put side by side, only for pictures of them: `lso_bevy shot signs|ruins|hangar|crossing`.

use bevy::prelude::*;
use lso_bevy::game::{Battle, PLAYER};
use lso_bevy::sim::arms::{Act, Arms, Stance};
use lso_bevy::sim::fight::Gun;
use lso_bevy::sim::orders::Command;
use lso_bevy::sim::runner::Runner;
use lso_bevy::sim::scenario::BASES;
use lso_bevy::sim::units::{Chassis, Domain, UnitKind};
use lso_bevy::sim::works::Job;
use lso_bevy::sim::{Health, Height, Sim, base};

/// One row for each sign: ranks, no fire, ambush, in repair, people aboard, no ammunition.
pub fn signs(sim: &mut Sim) {
    let front = (BASES[1] - BASES[0]).normalize();
    let put = |sim: &mut Sim, chassis: Chassis, role: &str, x: f32, y: f32| {
        let kind = UnitKind::find(chassis, role).unwrap_or_else(|| panic!("no {role}"));
        let at = BASES[0] + front * (330.0 + x) + front.perp() * y;
        let mut unit = base::unit(kind, 0, at, front.to_angle());
        if kind.def().domain == Domain::Air {
            unit.height = Height {
                now: 14.0,
                last: 14.0,
            };
        }
        sim.world.spawn(unit).id()
    };
    for (i, skill) in [10, 30, 70].into_iter().enumerate() {
        let tank = put(sim, Chassis::Tank, "Tank gun", 0.0, i as f32 * 9.0 - 24.0);
        sim.world.get_mut::<Arms>(tank).unwrap().skill = skill;
    }
    for (role, y, stance) in [("Rifle", 0.0, Stance::Hold), ("MG", 6.0, Stance::Ambush)] {
        let chassis = Chassis::LightInfantry;
        let units = (0..4).map(|i| put(sim, chassis, role, -3.0 - i as f32 * 2.0, 4.0 + y));
        let units = units.collect();
        let act = Act::Stance(stance);
        sim.send(Command::Arms { units, act });
    }
    let hurt = put(sim, Chassis::Tank, "Tank gun", 0.0, 17.0);
    sim.world.get_mut::<Health>(hurt).unwrap().0 /= 12;
    put(sim, Chassis::LightInfantry, "Engineer", -4.0, 14.0);
    let carrier = put(sim, Chassis::Ifv, "Cannon", -14.0, -16.0);
    let units = (0..5).map(|i| put(sim, Chassis::LightInfantry, "Rifle", -16.0, i as f32 - 22.0));
    let units = units.collect();
    sim.send(Command::Board { units, carrier });
    let empty = put(sim, Chassis::Vtol, "Multi", 4.0, 28.0);
    sim.world.get_mut::<Gun>(empty).unwrap().rounds = [0; 6];
}

/// The aerial factory makes some planes.
pub fn hangar(sim: &mut Sim) {
    sim.send(Command::Make {
        owner: PLAYER,
        kind: UnitKind::find(Chassis::LightAttack, "AG").expect("a plane"),
        count: 8,
    });
}

/// Roads that cross, end at each other, bend, and meet at an angle.
pub fn crossing(sim: &mut Sim) {
    let at = |x: f32, y: f32| BASES[0] + CROSSING + Vec2::new(x, y);
    let ways = [
        vec![at(-150.0, 0.0), at(150.0, 0.0)],
        vec![at(0.0, 110.0), at(0.0, -110.0)],
        vec![at(70.0, 0.0), at(110.0, -90.0)],
        vec![at(-80.0, 0.0), at(-80.0, 60.0), at(-130.0, 100.0)],
    ];
    for through in ways {
        let owner = PLAYER;
        sim.send(Command::Works(Job::Road { owner, through }));
        sim.step();
    }
}

/// Where they lie, seen from the base.
pub const CROSSING: Vec2 = Vec2::new(360.0, 40.0);

/// Every other building of the player is torn down.
pub fn ruins(battle: Res<Battle>, runner: Res<Runner>, mut done: Local<bool>) {
    let state = &battle.snapshot;
    if *done || state.tick < 5 {
        return;
    }
    *done = true;
    let own = state.buildings.iter().filter(|b| b.1.owner == PLAYER);
    for (building, _, _) in own.step_by(2) {
        runner.send(Command::Works(Job::Demolish {
            owner: PLAYER,
            building: *building,
            line: false,
        }));
    }
}
