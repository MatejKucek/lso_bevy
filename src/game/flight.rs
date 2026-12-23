//! What the player can tell aircraft beyond going and attacking: H home, L how high to fly. And what he gets to
//! know of them.

use super::keys::Order;
use super::select::{Pointer, Selection};
use super::ui::{Press, Taps};
use super::{Battle, PLAYER};
use crate::sim::air::{Duty, HIGHEST, LOWEST, Phase, share_left};
use crate::sim::airfield::{self, Link};
use crate::sim::base;
use crate::sim::buildings::BuildingKind;
use crate::sim::frame::Frame;
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, UnitView};
use crate::sim::units::Class;
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::math::{Isometry3d, vec3};
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

/// Heights that L goes through.
const HEIGHTS: [f32; 4] = [LOWEST, 140.0, 265.0, HIGHEST];
/// For more than this many no lines to the ground are drawn.
const MOST_LINES: usize = 150;
const LINE: Color = Color::linear_rgba(0.5, 1.4, 1.8, 0.5);

fn chosen<'a>(battle: &'a Battle, selection: &'a Selection) -> impl Iterator<Item = &'a UnitView> {
    let units = battle.snapshot.units.iter();
    units.filter(|u| u.unit.kind.flies() && selection.units.contains(&u.id))
}

/// The place under the mouse where aircraft of the player can live: something of an airfield, or a carrier.
pub fn home_at(battle: &Battle, pointer: &Pointer) -> Option<Entity> {
    let state = &battle.snapshot;
    if let Some(id) = pointer.over {
        let b = state.building(id)?;
        let lives = b.done && b.owner == PLAYER && airfield::belongs(b.kind);
        return lives.then_some(id);
    }
    let at = pointer.ground?;
    let ship = |u: &&UnitView| {
        let def = u.unit.kind.def();
        def.class == Class::Carrier && u.unit.owner == PLAYER && u.at.distance(at) < def.radius
    };
    state.units.iter().find(ship).map(|u| u.id)
}

/// How a building placed here would be joined to a runway.
pub fn link(battle: &Battle, kind: BuildingKind, frame: &Frame) -> Option<Link> {
    if !airfield::belongs(kind) || kind == BuildingKind::Runway {
        return None;
    }
    let state = &battle.snapshot;
    let own = || state.buildings.iter().filter(|b| b.1.owner == PLAYER);
    let all = |kind| own().filter(move |b| b.1.kind == kind);
    let runways = all(BuildingKind::Runway).map(|b| (b.0, b.1.frame()));
    let parking: Vec<Frame> = all(BuildingKind::Parking).map(|b| b.1.frame()).collect();
    airfield::link(state.map.as_deref()?, runways, &parking, kind, frame)
}

/// What is missing at the place where something is about to be built.
pub fn hint(battle: &Battle, pointer: &Pointer) -> &'static str {
    let Some((kind, at, angle)) = pointer.placed() else {
        return "";
    };
    let alone = airfield::belongs(kind) && kind != BuildingKind::Runway;
    if alone && link(battle, kind, &base::site(kind, at, angle)).is_none() {
        return "   no runway within reach: only for what hovers";
    }
    ""
}

pub fn command(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    scroll: Res<AccumulatedMouseScroll>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    mut pointer: ResMut<Pointer>,
) {
    const STEPS: i32 = 24;
    if pointer.building.is_some()
        && scroll.delta.y != 0.0
        && keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
    {
        let step = 2.0 * PI / STEPS as f32;
        let now = (pointer.angle / step).round() as i32 + scroll.delta.y.signum() as i32;
        pointer.angle = now.rem_euclid(STEPS) as f32 * step;
    }
    let units = || {
        chosen(&battle, &selection)
            .map(|u| u.id)
            .collect::<Vec<_>>()
    };
    if selection.units.is_empty() {
        return;
    }
    if taps.has(Press::Order(Order::Home)) {
        runner.send(Command::Home {
            units: units(),
            near: None,
        });
    }
    if taps.has(Press::Order(Order::Altitude))
        && let Some(first) = chosen(&battle, &selection).next()
    {
        let now = f32::from(first.air.altitude);
        let next = HEIGHTS.into_iter().find(|h| *h > now + 1.0);
        runner.send(Command::Altitude {
            units: units(),
            height: next.unwrap_or(HEIGHTS[0]),
        });
    }
}

/// Lines from the chosen aircraft to the ground below them, or nobody could tell where they are.
pub fn show(battle: Res<Battle>, selection: Res<Selection>, mut gizmos: Gizmos) {
    if selection.units.is_empty() || selection.units.len() > MOST_LINES {
        return;
    }
    let share = battle.share;
    for unit in chosen(&battle, &selection).filter(|u| u.height.now > 3.0) {
        let p = unit.last.lerp(unit.at, share);
        let up = unit.height.last + (unit.height.now - unit.height.last) * share;
        let foot = vec3(p.x, battle.terrain.top(p) + 0.4, p.y);
        gizmos.line(foot, foot + Vec3::Y * up, LINE);
        let turn = Quat::from_rotation_x(FRAC_PI_2);
        gizmos.circle(Isometry3d::new(foot, turn), 3.0, LINE);
    }
}

fn doing(unit: &UnitView) -> &'static str {
    match (unit.air.phase, unit.air.duty) {
        (Phase::Parked, Duty::Home { back: true }) => "gets ammunition",
        (Phase::Parked, _) => "stands",
        (Phase::Out | Phase::Start | Phase::Up, _) => "starts",
        (Phase::In | Phase::Shift, _) => "rolls to its place",
        (Phase::Approach | Phase::Brake | Phase::Down, _) => "lands",
        (Phase::Fly, Duty::Home { .. }) => "flies home",
        (Phase::Fly, _) => "flies",
    }
}

/// What the chosen aircraft are doing and what they have left.
pub fn about(battle: &Battle, selection: &Selection) -> String {
    let all: Vec<&UnitView> = chosen(battle, selection).collect();
    match all[..] {
        [] => String::new(),
        [unit] => {
            let mut line = format!("   {}   altitude {} m", doing(unit), unit.air.altitude);
            for (weapon, rounds) in unit.unit.kind.def().armed().zip(unit.air.rounds) {
                line += &format!("   {} {rounds}", weapon.def().name);
            }
            line
        }
        _ => {
            let count = |what: &dyn Fn(&UnitView) -> bool| all.iter().filter(|u| what(u)).count();
            let flying = count(&|u| u.height.now > 3.0);
            let empty = count(&|u| share_left(u.unit.kind.def(), &u.air.rounds) == Some(0.0));
            format!("   {flying} in the air, {empty} without ammunition")
        }
    }
}
