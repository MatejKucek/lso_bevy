//! Units on their way: which direction leads to the goal, the step there, and standing in place afterwards.

use super::nation::powers::Skills;
use super::push::{self, TOUCHED_RESTING};
use super::units::DT;
use super::{Asleep, Contact, Facing, Height, Pos, Stats, Unit, Vel};
use crate::nav::NavMap;
use crate::nav::flow::{self, Side};
use crate::nav::path::Step;
use crate::nav::service::{FlowKey, NONE, Nav, Slot, State, exit_key, goal_key};
use crate::same::{self, SameAngle};
use crate::sim::fight::Gun;
use bevy::math::Vec2;
use bevy::prelude::*;
use rayon::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    /// On the way, whatever happens.
    Move,
    /// Stops to shoot at whatever comes into range.
    Attack,
    /// After one particular target, `Gun::prey`.
    Hunt,
}

/// Where the unit has been told to be. It keeps this after it has arrived.
#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Order {
    pub mode: Mode,
    pub goal: Vec2,
    /// Radius of the group that was sent to this place. Within it, a unit that cannot get to its own spot
    /// settles where it is.
    pub reach: f32,
}

#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Route {
    pub path: Slot,
    pub flow: Slot,
    /// The flow field leads through this step, or to the exact goal cell.
    flow_step: u16,
    flow_exact: bool,
    pub step: u16,
    /// Ticks without getting ahead.
    pub(super) stalled: u8,
    pub arrived: bool,
    /// Its own spot was taken: it stays where the crowd left it.
    pub(super) settled: bool,
    pub no_way: bool,
    /// Fastest it goes, because others of its group are slower. A new order lifts that.
    pub(super) pace: u16,
}

/// Steps of `Route::pace` in a metre per second.
const PACE: f32 = 256.0;

impl Route {
    pub const REST: Self = Self {
        path: NONE,
        flow: NONE,
        flow_step: 0,
        flow_exact: false,
        step: 0,
        stalled: 0,
        arrived: true,
        settled: false,
        no_way: false,
        pace: u16::MAX,
    };

    pub const NEW: Self = Self {
        arrived: false,
        ..Self::REST
    };

    pub(super) fn at_most(speed: f32) -> u16 {
        (speed * PACE) as u16
    }

    /// What is left of this speed.
    pub(super) fn slowed(&self, speed: f32) -> f32 {
        speed.min(f32::from(self.pace) / PACE)
    }

    /// Follows this flow field while it is on `step`.
    pub(super) fn leads(&mut self, flow: Slot, step: u16, exact: bool) {
        (self.flow, self.flow_step, self.flow_exact) = (flow, step, exact);
    }
}

pub enum Wish {
    Path(Vec2, Vec2),
    Flow(FlowKey, u16, bool),
}

const STALL_NEAR: u8 = 15;
const STALL_FAR: u8 = 60;

/// Chooses each unit's velocity, and asks for the routes and flow fields it misses.
pub fn navigate(
    mut nav: ResMut<Nav>,
    mut stats: ResMut<Stats>,
    mut wishes: Local<Vec<(u32, Wish)>>,
    skills: Skills,
    mut units: Query<(
        &Pos,
        &Contact,
        &Unit,
        &Order,
        &Gun,
        &Height,
        &mut Route,
        &mut Vel,
    )>,
) {
    let Some((at, contact, unit, order, gun, height, mut route, mut velocity)) =
        units.contiguous_iter_mut().unwrap().next()
    else {
        return;
    };
    let route = route.bypass_change_detection();
    let velocity = velocity.bypass_change_detection();
    {
        let nav = &*nav;
        wishes.clear();
        wishes.par_extend(
            (
                at,
                contact,
                unit,
                order,
                gun,
                height,
                &mut *route,
                &mut *velocity,
            )
                .into_par_iter()
                .with_min_len(1024)
                .enumerate()
                .filter_map(|(row, columns)| {
                    let (at, contact, unit, order, gun, height, route, velocity) = columns;
                    // Ships and aircraft keep the speed they have.
                    if !unit.kind.walks() {
                        return None;
                    }
                    // Whoever hangs on a parachute has not set off yet.
                    if route.arrived || height.now > 0.0 {
                        velocity.0 = Vec2::ZERO;
                        return None;
                    }
                    let stops = match order.mode {
                        Mode::Move => false,
                        Mode::Attack => gun.target().is_some(),
                        Mode::Hunt => gun.prey.is_some_and(|p| gun.target() == Some(p.id())),
                    };
                    if stops {
                        velocity.0 = Vec2::ZERO;
                        route.stalled = 0;
                        return None;
                    }
                    let def = unit.kind.def();
                    let left = order.goal - at.0;
                    let distance = left.length();
                    // Twice as fast on a road.
                    let road = nav.map.on_road(at.0);
                    let speed = route.slowed(def.speed * skills.at(*unit, at.0).speed);
                    let step = speed * DT * if road { 2.0 } else { 1.0 };
                    let touches = contact.0 & TOUCHED_RESTING != 0;
                    if distance < 0.05
                        || (route.stalled > STALL_NEAR && touches && distance < order.reach)
                    {
                        route.settled = distance >= 0.05;
                        route.arrived = true;
                        velocity.0 = Vec2::ZERO;
                        return None;
                    }
                    if route.stalled > STALL_FAR {
                        // Pushed off its way or shut in: looks for a new one from where it is now.
                        *route = Route {
                            pace: route.pace,
                            ..Route::NEW
                        };
                    }
                    let (way, wish) = steer(nav, at.0, def.radius, order.goal, route);
                    velocity.0 = way * (step.min(distance) / DT);
                    wish.map(|w| (row as u32, w))
                }),
        );
    }
    for (row, wish) in wishes.drain(..) {
        let route = &mut route[row as usize];
        match wish {
            Wish::Path(from, to) => {
                route.path = nav.request_path(from, to);
                route.step = 0;
                route.no_way = route.path == NONE;
            }
            Wish::Flow(key, step, exact) => {
                route.leads(nav.request_flow(key), step, exact);
            }
        }
    }
    nav.settle();
    stats.moving = velocity
        .par_iter()
        .with_min_len(8192)
        .filter(|v| v.0 != Vec2::ZERO)
        .count() as u32;
}

/// Direction for this tick, and what is missing for a better one.
pub(super) fn steer(
    nav: &Nav,
    at: Vec2,
    radius: f32,
    goal: Vec2,
    route: &mut Route,
) -> (Vec2, Option<Wish>) {
    let map = &*nav.map;
    let straight = |to: Vec2| (to - at).normalize_or_zero();
    // Without a route the way is simply straight on, as long as nothing is in it.
    let ahead = || {
        let way = straight(goal);
        if map.clear(at, at + way * (radius + 2.0)) {
            way
        } else {
            Vec2::ZERO
        }
    };
    let Some((chunk, cell)) = map.locate(at) else {
        return (straight(goal), None);
    };
    if map.chunk(chunk).blocked(cell) {
        // A building has gone up around it: out of there first.
        let region = map.region(goal);
        return (
            map.nearest_free(at, region, 40)
                .or_else(|| map.nearest_free(at, None, 40))
                .map_or(Vec2::ZERO, straight),
            None,
        );
    }
    let steps = match nav.path(route.path) {
        None => return (ahead(), Some(Wish::Path(at, goal))),
        Some(State::Working) => return (ahead(), None),
        Some(State::Failed) => {
            route.no_way = true;
            return (Vec2::ZERO, None);
        }
        Some(State::Ready(steps)) => steps,
    };
    let label = map.chunk(chunk).label(cell);
    let here = |s: &Step| s.chunk == chunk && s.label == label;
    let now = route.step as usize;
    if !steps.get(now).is_some_and(here) {
        let from = now.saturating_sub(2);
        match steps[from..].iter().take(8).position(here) {
            Some(k) => route.step = (from + k) as u16,
            None => {
                *route = Route {
                    stalled: route.stalled,
                    pace: route.pace,
                    ..Route::NEW
                };
                return (ahead(), Some(Wish::Path(at, goal)));
            }
        }
    }
    let step = &steps[route.step as usize];
    let open = map.chunk(chunk).is_open();
    let (aim, exact) = if step.side == Side::Goal {
        // Members of a group share a route to the neighbourhood; the last chunk is everyone's own.
        if open || map.clear(at, goal) {
            return (straight(goal), None);
        }
        (goal, at.distance_squared(goal) < 12.0 * 12.0)
    } else {
        let aim = step.aim(at, radius);
        if open {
            return (straight(aim), None);
        }
        (aim, false)
    };
    if route.flow_step == route.step
        && (route.flow_exact || !exact)
        && let Some(State::Ready(field)) = nav.flow(route.flow)
    {
        let dir = field.dirs[cell];
        if dir != flow::NONE {
            return (flow::decode(dir), None);
        }
        // The shared field ends next to the goal.
        if step.side == Side::Goal && !route.flow_exact {
            let key = goal_key(map, chunk, label, goal, true);
            return (Vec2::ZERO, Some(Wish::Flow(key, route.step, true)));
        }
        return (straight(aim), None);
    }
    let wait = if map.clear(at, at + straight(aim) * (radius + 2.0)) {
        straight(aim)
    } else {
        Vec2::ZERO
    };
    if route.flow_step == route.step
        && (route.flow_exact || !exact)
        && matches!(nav.flow(route.flow), Some(State::Working))
    {
        return (wait, None);
    }
    let key = if step.side == Side::Goal {
        goal_key(map, chunk, label, goal, exact)
    } else {
        exit_key(map, step)
    };
    (wait, Some(Wish::Flow(key, route.step, exact)))
}

/// Moves everybody one step, and lets those who have arrived slip back to their place in the formation.
pub fn advance(
    nav: Res<Nav>,
    mut units: Query<(
        &mut Pos,
        &Contact,
        &Unit,
        &Order,
        &Vel,
        &Gun,
        &Height,
        &mut Route,
        &mut Facing,
        &mut Asleep,
    )>,
) {
    const EASE: f32 = 0.2;
    const DEAD_ZONE: f32 = 0.1;
    let map = &*nav.map;
    let Some((
        mut at,
        contact,
        unit,
        order,
        velocity,
        gun,
        height,
        mut route,
        mut facing,
        mut asleep,
    )) = units.contiguous_iter_mut().unwrap().next()
    else {
        return;
    };
    (
        at.bypass_change_detection(),
        contact,
        unit,
        order,
        velocity,
        gun,
        height,
        route.bypass_change_detection(),
        facing.bypass_change_detection(),
        asleep.bypass_change_detection(),
    )
        .into_par_iter()
        .with_min_len(1024)
        .for_each(
            |(at, contact, unit, order, velocity, gun, height, route, facing, asleep)| {
                if !unit.kind.walks() || height.now > 0.0 {
                    return;
                }
                let def = unit.kind.def();
                let v = velocity.0;
                if v != Vec2::ZERO {
                    facing.body = turn(facing.body, v.same_to_angle(), def.turn * DT);
                    let before = at.0;
                    at.0 = walk(map, before, v * DT);
                    asleep.0 = false;
                    // Pushed back as far as it walked, a unit gets nowhere although its legs move.
                    let blocked = at.0.distance_squared(before) < 1e-6;
                    let held = contact.0 & TOUCHED_RESTING != 0;
                    if blocked || held {
                        route.stalled = route.stalled.saturating_add(1);
                    } else {
                        route.stalled = route.stalled.saturating_sub(2);
                    }
                } else if route.arrived && (!route.settled || map.blocked(at.0)) {
                    // Something has gone up where it rests, or the ground there has become too steep. If others stand
                    // in its way out, it tries farther and farther off.
                    let out = map.blocked(at.0) && map.blocked(order.goal);
                    let out = out.then(|| {
                        let tries = f32::from(route.stalled);
                        let from = at.0 + same::from_angle(tries) * tries / 16.0;
                        map.nearest_free(from, None, 40)
                    });
                    let left = out.flatten().unwrap_or(order.goal) - at.0;
                    if left.length_squared() > DEAD_ZONE * DEAD_ZONE {
                        let pace = if unit.kind.is_person() { 0.6 } else { 1.0 };
                        let way = (left * EASE).clamp_length_max(def.speed * DT * pace);
                        let to = push::slide(map, at.0, way);
                        if to != at.0 {
                            at.0 = to;
                            asleep.0 = false;
                        }
                        if contact.0 != 0 {
                            route.stalled = route.stalled.saturating_add(1);
                            route.settled |= route.stalled > 30 && !map.blocked(at.0);
                        }
                    }
                }
                if gun.target().is_none() && !gun.shells {
                    facing.turret = turn(facing.turret, facing.body, def.aim * DT);
                }
            },
        );
}

/// One step, or the best part of it that is free.
fn walk(map: &NavMap, from: Vec2, way: Vec2) -> Vec2 {
    let to = push::slide(map, from, way);
    if to != from {
        return to;
    }
    for side in [way.perp(), -way.perp()] {
        if map.clear(from, from + side) {
            return from + side;
        }
    }
    from
}

pub fn turn(from: f32, to: f32, most: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (from + between(from, to).clamp(-most, most) + PI).rem_euclid(TAU) - PI
}

/// The shorter way from one bearing to the other, from -π to π.
pub fn between(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}
