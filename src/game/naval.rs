//! Orders for ships and for whatever carries others: J dives and comes up, O gets into the nearest carrier,
//! B lets everybody out where the mouse is; from planes they jump. A right click on an own carrier gets into that one.

use super::keys::Order;
use super::select::{Pings, Pointer, Selection};
use super::ui::{Press, Taps};
use super::{Battle, PLAYER};
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, Snapshot, UnitView};
use crate::sim::transport::takes;
use crate::sim::units::{Domain, SUBMERGED};
use bevy::prelude::*;

const BOARD: Color = Color::linear_rgb(0.4, 0.8, 4.0);
/// Metres within which O looks for a carrier.
const NEAR: f32 = 900.0;

/// Whether the ground point `p` is on the hull, which is long and narrow for ships.
pub fn covers(u: &UnitView, p: Vec2) -> bool {
    let def = u.unit.kind.def();
    let way = p - u.at;
    if !u.unit.kind.sails() {
        return way.length() < def.radius;
    }
    let along = Vec2::from_angle(u.facing.body).dot(way);
    let keel = def.radius - def.beam;
    let middle = Vec2::from_angle(u.facing.body) * along.clamp(-keel, keel);
    way.distance(middle) < def.beam + 1.0
}

fn chosen<'a>(state: &'a Snapshot, selection: &'a Selection) -> impl Iterator<Item = &'a UnitView> {
    let units = state.units.iter();
    units.filter(|u| selection.units.contains(&u.id))
}

/// The own carrier at `p` that some of the selected units can get into, and those units.
pub fn carrier_at(
    state: &Snapshot,
    selection: &Selection,
    p: Vec2,
) -> Option<(Entity, Vec<Entity>)> {
    let near = |u: &&UnitView| {
        let edge = u.at.distance(p) - u.unit.kind.def().radius;
        covers(u, p) || (!u.unit.kind.sails() && edge < 2.0)
    };
    let carrier = state
        .units
        .iter()
        .filter(|u| u.unit.owner == PLAYER && u.unit.kind.def().seats > 0)
        .filter(|u| !selection.units.contains(&u.id))
        .filter(near)
        .min_by(|a, b| a.at.distance(p).total_cmp(&b.at.distance(p)))?;
    let guests: Vec<Entity> = chosen(state, selection)
        .filter(|u| takes(carrier.unit.kind, u.unit.kind))
        .map(|u| u.id)
        .collect();
    (!guests.is_empty()).then_some((carrier.id, guests))
}

pub fn command(
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    mut pointer: ResMut<Pointer>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut pings: ResMut<Pings>,
) {
    let pressed = |order: Order| taps.has(Press::Order(order));
    if selection.units.is_empty() {
        return;
    }
    let state = &battle.snapshot;
    let ids = |list: Vec<&UnitView>| list.iter().map(|u| u.id).collect::<Vec<_>>();
    if pressed(Order::Dive) {
        let boats: Vec<&UnitView> = chosen(state, &selection)
            .filter(|u| u.unit.kind.def().domain == Domain::Deep)
            .collect();
        // Those that are up all go down; only if none is, they come up.
        let down = boats.iter().any(|u| u.height.now > SUBMERGED);
        let units = ids(boats);
        runner.send(Command::Dive { units, down });
    }
    if pressed(Order::Unload) && chosen(state, &selection).any(|u| u.aboard > 0) {
        pointer.armed = Some(Order::Unload);
    }
    if pointer.armed == Some(Order::Unload)
        && mouse.just_pressed(MouseButton::Left)
        && !pointer.on_panel
        && let Some(at) = pointer.ground
    {
        pointer.armed = None;
        let full = chosen(state, &selection).filter(|u| u.aboard > 0);
        let (planes, others): (Vec<&UnitView>, Vec<&UnitView>) =
            full.partition(|u| u.unit.kind.needs_runway());
        if !planes.is_empty() {
            let units = ids(planes);
            runner.send(Command::Drop { units, at });
        }
        if !others.is_empty() {
            let units = ids(others);
            runner.send(Command::Unload { units, at });
        }
        pings.show(at, BOARD);
    }
    if pressed(Order::Board) {
        let guests: Vec<&UnitView> = chosen(state, &selection)
            .filter(|u| u.unit.kind.walks())
            .collect();
        let middle = guests.iter().map(|u| u.at).sum::<Vec2>() / guests.len().max(1) as f32;
        let carrier = state
            .units
            .iter()
            .filter(|u| u.unit.owner == PLAYER && !selection.units.contains(&u.id))
            .filter(|u| u16::from(u.unit.kind.def().seats) > u.aboard)
            .filter(|u| guests.iter().any(|g| takes(u.unit.kind, g.unit.kind)))
            .map(|u| (u.at.distance(middle), u))
            .filter(|(far, _)| *far < NEAR)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, carrier)) = carrier {
            runner.send(Command::Board {
                units: ids(guests),
                carrier: carrier.id,
            });
            pings.show(carrier.at, BOARD);
        }
    }
}
