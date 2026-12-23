//! "Go there by transport": Ctrl+T and a click on the place, or on an own factory to stay there and take what it
//! makes to its rally point.

use super::keys::Order;
use super::lines::drape;
use super::select::{Pings, Pointer, Selection};
use super::ui::{Press, Taps};
use super::{Battle, PLAYER};
use crate::sim::ferry::{Job, Leg, serves};
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, UnitView};
use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;

const RIDE: Color = Color::linear_rgb(0.4, 0.8, 4.0);
const WAIT: Color = Color::linear_rgb(2.4, 1.6, 0.2);

pub fn command(
    mouse: Res<ButtonInput<MouseButton>>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    mut pointer: ResMut<Pointer>,
    mut pings: ResMut<Pings>,
) {
    if taps.has(Press::Order(Order::Ferry)) && !selection.units.is_empty() {
        pointer.disarm();
        pointer.armed = Some(Order::Ferry);
        return;
    }
    let click = mouse.just_pressed(MouseButton::Left) && !pointer.on_panel;
    let (Some(Order::Ferry), Some(goal), true) = (pointer.armed, pointer.ground, click) else {
        return;
    };
    pointer.armed = None;
    let state = &battle.snapshot;
    let units = state.units.iter();
    let chosen = units.filter(|u| u.unit.owner == PLAYER && selection.units.contains(&u.id));
    let carries = |u: &&UnitView| serves(u.unit.kind) && !u.unit.kind.sails();
    let (carriers, others): (Vec<&UnitView>, Vec<&UnitView>) = chosen.partition(carries);
    let ids = |list: &[&UnitView]| list.iter().map(|u| u.id).collect::<Vec<_>>();
    let mut buildings = state.buildings.iter();
    let factory = buildings.find(|b| {
        Some(b.0) == pointer.over && b.1.owner == PLAYER && b.1.kind.is_factory() && b.1.done
    });
    let job = match factory {
        Some((factory, ..)) if !carriers.is_empty() => Job::Crew {
            owner: PLAYER,
            units: ids(&carriers),
            factory: *factory,
        },
        _ => Job::Go {
            owner: PLAYER,
            units: ids(&[others, carriers].concat()),
            goal,
        },
    };
    runner.send(Command::Ferry(job));
    pings.show(goal, RIDE);
}

/// Ways of the carriers, and of those who go to them; a yellow ring around whoever still waits for one.
pub fn show(battle: Res<Battle>, mut gizmos: Gizmos) {
    let (state, terrain) = (&battle.snapshot, &battle.terrain);
    let ferries = &state.ferries;
    let rides = ferries.rides.iter().filter(|r| r.owner == PLAYER);
    let trips = ferries.trips.iter().filter(|t| t.owner == PLAYER);
    if ferries.rides.is_empty() && ferries.trips.is_empty() {
        return;
    }
    let places: EntityHashMap<Vec2> = state.units.iter().map(|u| (u.id, u.at)).collect();
    for ride in rides {
        let Some(at) = places.get(&ride.guest) else {
            continue;
        };
        match ride.carrier.and_then(|c| places.get(&c)) {
            Some(carrier) => drape(&mut gizmos, terrain, &[*at, *carrier], WAIT),
            None => {
                let turn = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
                let place = Vec3::new(at.x, terrain.top(*at) + 0.6, at.y);
                gizmos.circle(Isometry3d::new(place, turn), 2.0, WAIT);
            }
        }
    }
    for trip in trips.filter(|t| t.leg != Leg::Back) {
        if let Some(at) = places.get(&trip.carrier) {
            drape(&mut gizmos, terrain, &[*at, trip.goal], RIDE);
        }
    }
}
