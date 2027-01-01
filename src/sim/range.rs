//! A small battle in which most special weapons are used at the same time, to try them and to look at them.

use super::ammo::Ammo;
use super::arms::{Act, Stance};
use super::buildings::BuildingKind;
use super::mines::Mines;
use super::orders::Command;
use super::rounds::Target;
use super::scenario::{BASES, build, playable};
use super::travel::Mode;
use super::units::{Chassis, Domain, UnitKind};
use super::{Building, Height, Settings, Sim, base};
use crate::nav::Nav;
use crate::same::SameAngle;
use bevy::math::Vec2;
use bevy::prelude::*;

/// A place `x` metres towards the enemy and `y` to the side of the middle of the map.
pub fn place(x: f32, y: f32) -> Vec2 {
    let front = (BASES[1] - BASES[0]).normalize();
    (BASES[0] + BASES[1]) * 0.5 + front * x + front.perp() * y
}

/// Puts `count` units in a row across the front, `pitch` metres apart.
fn row(
    sim: &mut Sim,
    (chassis, role): (Chassis, &str),
    owner: u8,
    count: usize,
    (x, y, pitch): (f32, f32, f32),
) -> Vec<Entity> {
    let kind = UnitKind::find(chassis, role).unwrap_or_else(|| panic!("no {chassis:?} {role}"));
    let ahead = if owner == 0 { 1.0 } else { -1.0 };
    let yaw = ((BASES[1] - BASES[0]) * ahead).same_to_angle();
    let map = sim.world.resource::<Nav>().map.clone();
    (0..count)
        .map(|i| {
            let p = place(x, y + (i as f32 - (count - 1) as f32 * 0.5) * pitch);
            let mut unit = base::unit(kind, owner, p, yaw);
            if kind.def().domain == Domain::Air {
                unit.height = Height {
                    now: 90.0,
                    last: 90.0,
                };
            } else if let Some(free) = map.nearest_free(p, None, 60) {
                unit.at.0 = free;
                unit.prev.0 = free;
                unit.order.goal = free;
            }
            sim.world.spawn(unit).id()
        })
        .collect()
}

pub fn start(settings: Settings) -> Sim {
    use BuildingKind::*;
    let mut sim = playable(800.0, settings);
    sim.install(|world| {
        build(
            world,
            &[
                (AntiAir, 0, place(-230.0, 90.0)),
                (AntiAir, 0, place(-230.0, -170.0)),
                (SentryGun, 0, place(-120.0, 30.0)),
                (SentryGun, 0, place(-120.0, -30.0)),
                (Radar, 0, place(-260.0, 0.0)),
                (Bunker, 0, place(-150.0, 90.0)),
                (AntiAir, 1, place(420.0, 60.0)),
                (Radar, 1, place(480.0, 0.0)),
                (MissileSilo, 1, place(640.0, 40.0)),
                (Storage, 1, place(560.0, -40.0)),
                (Barracks, 1, place(560.0, 60.0)),
            ],
        );
    });
    let shells = |units: &[Entity], ammo: Ammo, at: Vec2, radius: f32| {
        let units = units.to_vec();
        [
            Command::Arms {
                units: units.clone(),
                act: Act::Load(ammo),
            },
            Command::Arms {
                units,
                act: Act::Shell { at, radius },
            },
        ]
    };
    let mut orders: Vec<Command> = Vec::new();
    let guns = row(
        &mut sim,
        (Chassis::Tank, "Howitzer"),
        0,
        4,
        (-300.0, -60.0, 14.0),
    );
    orders.extend(shells(&guns, Ammo::Cluster, place(190.0, -70.0), 60.0));
    let guns = row(
        &mut sim,
        (Chassis::Tank, "Howitzer"),
        0,
        3,
        (-300.0, 50.0, 14.0),
    );
    orders.extend(shells(&guns, Ammo::Smoke, place(80.0, 165.0), 40.0));
    let guns = row(
        &mut sim,
        (Chassis::Tank, "Rockets"),
        0,
        3,
        (-330.0, 140.0, 14.0),
    );
    orders.extend(shells(&guns, Ammo::Usual, place(260.0, 90.0), 80.0));
    // They wait behind the mines until the tanks are close.
    let mut waiting = row(
        &mut sim,
        (Chassis::HeavyInfantry, "AT"),
        0,
        12,
        (-40.0, -90.0, 7.0),
    );
    waiting.extend(row(
        &mut sim,
        (Chassis::HeavyInfantry, "MG"),
        0,
        12,
        (-46.0, -90.0, 7.0),
    ));
    orders.push(Command::Arms {
        units: waiting,
        act: Act::Stance(Stance::Ambush),
    });
    row(
        &mut sim,
        (Chassis::Tank, "Tank gun"),
        0,
        8,
        (-90.0, 40.0, 14.0),
    );
    row(&mut sim, (Chassis::Ifv, "AA"), 0, 2, (-110.0, -80.0, 90.0));
    row(&mut sim, (Chassis::Tank, "ICBM"), 0, 2, (-520.0, 0.0, 20.0));
    let sappers = row(
        &mut sim,
        (Chassis::HeavyInfantry, "Mines"),
        0,
        3,
        (0.0, 40.0, 12.0),
    );
    orders.push(Command::Arms {
        units: sappers,
        act: Act::LayMines {
            from: place(20.0, 10.0),
            to: place(20.0, 160.0),
        },
    });
    sim.install(|world| {
        let mut mines = world.resource_mut::<Mines>();
        for i in 0..14 {
            for line in 0..2 {
                let across = -190.0 + i as f32 * 15.0 + line as f32 * 7.0;
                mines.lay(place(40.0 + line as f32 * 22.0, across), 0, 1);
            }
        }
    });

    let mut attack = Vec::new();
    for (kind, count, x) in [("Tank gun", 6, 215.0), ("AT", 5, 240.0)] {
        attack.extend(row(
            &mut sim,
            (Chassis::Tank, kind),
            1,
            count,
            (x, -80.0, 14.0),
        ));
    }
    attack.extend(row(
        &mut sim,
        (Chassis::Ifv, "Cannon"),
        1,
        4,
        (215.0, 40.0, 16.0),
    ));
    attack.extend(row(
        &mut sim,
        (Chassis::HeavyInfantry, "AT"),
        1,
        12,
        (170.0, 20.0, 6.0),
    ));
    orders.push(Command::Go {
        units: attack,
        goal: place(-160.0, -40.0),
        mode: Mode::Attack,
    });
    let gunships = row(
        &mut sim,
        (Chassis::Vtol, "Multi"),
        1,
        4,
        (420.0, -40.0, 40.0),
    );
    let mut buildings = sim.world.query::<(Entity, &Building)>();
    let prey = buildings
        .iter(&sim.world)
        .find(|(_, b)| b.kind == Radar && b.owner == 0);
    if let Some((prey, _)) = prey {
        orders.push(Command::Attack {
            units: gunships,
            target: Target::Building(prey),
        });
    }
    for (owner, at) in [
        (0, place(600.0, 0.0)),
        (0, place(690.0, 90.0)),
        (1, place(-640.0, 330.0)),
    ] {
        orders.push(Command::Launch { owner, at });
    }
    orders.into_iter().for_each(|o| sim.send(o));
    sim
}
