//! The doors of the aircraft factory open when an aircraft rolls out (`HangarDoorSystem.cs`).

use super::things::{Catalog, Thing};
use crate::game::Battle;
use crate::sim::Building;
use crate::sim::air::Phase;

use bevy::prelude::*;

/// Where the doors hang, as high as this and as far from the middle, and how far they swing.
const HEAD: f32 = 12.62;
const OUT: f32 = 10.16;
const SWING: f32 = 1.5;
/// Seconds they need, and how close an aircraft must be.
const TAKES: f32 = 1.6;
const NEAR: f32 = 32.0;

#[derive(Component)]
pub struct Door {
    factory: Vec2,
    /// 1 for the door in front, -1 for the one at the back.
    side: f32,
    open: f32,
}

/// Hangs both doors into a new factory.
pub fn hang(factory: &mut EntityCommands, b: &Building, catalog: &Catalog) {
    let names = ["AirFactoryDoorFront", "AirFactoryDoorBack"];
    factory.with_children(|parts| {
        for (name, side) in names.into_iter().zip([1.0, -1.0]) {
            parts.spawn((
                Door {
                    factory: b.at,
                    side,
                    open: 0.0,
                },
                Thing {
                    model: catalog.number(name),
                    owner: b.owner,
                },
                Visibility::default(),
                Transform::IDENTITY,
            ));
        }
    });
}

pub fn swing(
    time: Res<Time>,
    battle: Res<Battle>,
    mut doors: Query<(&mut Door, &mut Transform)>,
    mut rolling: Local<Vec<Vec2>>,
    mut tick: Local<u32>,
) {
    if doors.is_empty() {
        return;
    }
    if *tick != battle.snapshot.tick {
        *tick = battle.snapshot.tick;
        rolling.clear();
        let units = battle.snapshot.units.iter().filter(|u| {
            u.unit.kind.flies() && matches!(u.air.phase, Phase::Out | Phase::Shift | Phase::Up)
        });
        rolling.extend(units.map(|u| u.at));
    }
    let step = time.delta_secs() / TAKES;
    for (mut door, mut place) in &mut doors {
        let wanted = rolling.iter().any(|p| p.distance(door.factory) < NEAR);
        let open = (door.open + if wanted { step } else { -step }).clamp(0.0, 1.0);
        if open == door.open {
            continue;
        }
        door.open = open;
        let hinge = Vec3::new(0.0, HEAD, OUT * door.side);
        let turn = Quat::from_rotation_x(-door.side * open * SWING);
        *place = Transform::from_translation(hinge - turn * hinge).with_rotation(turn);
    }
}
