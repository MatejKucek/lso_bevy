//! Placing layouts of several buildings: where each of them would stand, and those that are still to come.

use super::select::Pointer;
use super::{Battle, PLAYER, works};
use crate::sim::base;
use crate::sim::frame::Frame;
use crate::sim::layouts::LAYOUTS;
use crate::sim::orders::Command;
use crate::sim::runner::Runner;
use crate::sim::works::level_enough;
use bevy::math::vec3;
use bevy::prelude::*;

const FITS: Color = Color::linear_rgb(0.2, 3.0, 0.5);
const BLOCKED: Color = Color::linear_rgb(4.0, 0.4, 0.2);
const ORDERED: Color = Color::linear_rgb(0.5, 0.9, 1.6);

/// A click places the layout, a drag turns it.
pub fn place(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    runner: Res<Runner>,
    mut pointer: ResMut<Pointer>,
) {
    let Some(layout) = pointer.layout else { return };
    let free = !pointer.on_panel && !pointer.on_map;
    if free && buttons.just_pressed(MouseButton::Right) {
        pointer.disarm();
        return;
    }
    if free && buttons.just_pressed(MouseButton::Left) {
        pointer.begin();
    }
    if buttons.just_released(MouseButton::Left)
        && let Some((at, angle)) = pointer.end()
    {
        runner.send(Command::Layout {
            owner: PLAYER,
            layout,
            at,
            angle,
        });
        if !keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            pointer.layout = None;
        }
    }
}

pub fn show(battle: Res<Battle>, pointer: Res<Pointer>, mut gizmos: Gizmos) {
    let (state, terrain) = (&battle.snapshot, &battle.terrain);
    let mut frame = |shape: Frame, color: Color| {
        let c = shape.corners();
        for lift in [0.5, 3.5] {
            let line = (0..=16).map(|i| {
                let p = c[i / 4 % 4].lerp(c[(i / 4 + 1) % 4], (i % 4) as f32 / 4.0);
                vec3(p.x, terrain.top(p) + lift, p.y)
            });
            gizmos.linestrip(line, color);
        }
    };
    for order in state.layouts.open.iter().filter(|o| o.owner == PLAYER) {
        for part in &order.left {
            frame(base::site(part.kind, part.at, order.angle), ORDERED);
        }
    }
    let (Some(layout), Some((at, angle))) = (pointer.layout, pointer.turned()) else {
        return;
    };
    let (Some(map), Some(sea)) = (state.map.as_deref(), &state.sea) else {
        return;
    };
    for (kind, at) in LAYOUTS[layout as usize].places(at, angle) {
        let shape = base::site(kind, at, angle);
        let fits = base::fits_turned((map, sea), terrain, &state.pits, state.paved(), kind, shape)
            && !works::is_foreign(state, at)
            && level_enough(terrain, at, kind.def().half)
            && terrain.has_oil_for(kind, at);
        frame(shape, if fits { FITS } else { BLOCKED });
    }
}
