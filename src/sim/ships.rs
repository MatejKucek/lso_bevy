//! Ships and submarines. They go bow first and turn slowly, keep out of each other's way, and never lie across
//! one another. Ports the core of `ShipHeadingSystem`, `ShipAvoidanceSystem` and `ShipCollisionSystem`.
//!
//! There are few of them, so they are taken out of the table of all units into a list of their own, and the
//! results are written back at the end.

use super::fight::Gun;
use super::nation::powers::Skills;
use super::push::slide;
use super::travel::{self, Mode, Order, Route, Wish, turn};
use super::units::{DT, Domain, SUBMERGED};
use super::{Facing, Height, Pos, Present, Sea, Unit, Vel};
use crate::nav::NavMap;
use crate::nav::service::NONE;
use crate::same::{self, SameAngle};
use bevy::math::Vec2;
use bevy::prelude::*;
use rayon::prelude::*;

/// What only ships need to remember.
#[derive(Component, Clone, Copy, Default, serde::Serialize)]
pub struct Helm {
    /// A submarine that is to be under water.
    pub dives: bool,
    /// The side it has dodged to, -1 or 1, so that it does not waver.
    side: i8,
    /// It has run into a ship that lies still.
    blocked: bool,
}

impl Helm {
    pub fn new(dives: bool) -> Self {
        Self {
            dives,
            ..Self::default()
        }
    }
}

/// Metres a submarine is below the surface, and metres per second it goes down and up.
pub const DEPTH: f32 = -4.0;
const DIVE: f32 = 2.0;
/// Metres per second for the last bit to its place, which it may do sideways.
const CREEP: f32 = 2.0;
const STALL_NEAR: u8 = 40;
const STALL_FAR: u8 = 200;

struct Ship {
    row: usize,
    at: Vec2,
    from: Vec2,
    yaw: f32,
    /// Unit vector to where the bow points.
    ahead: Vec2,
    velocity: Vec2,
    /// Half the length of the line in the middle of the hull that everything keeps `beam` away from.
    keel: f32,
    beam: f32,
    radius: f32,
    /// Metres per second, radians per second and metres per second squared.
    top: f32,
    turn: f32,
    gain: f32,
    deep: bool,
    goal: Vec2,
    route: Route,
    wish: Option<Wish>,
    /// Where it wants to go; zero when it stays.
    way: Vec2,
    pace: f32,
    side: i8,
    blocked: bool,
}

#[derive(Resource, Default)]
pub struct Fleet {
    rows: Vec<u32>,
    ships: Vec<Ship>,
    /// Ships from west to east.
    sorted: Vec<u32>,
    dodges: Vec<Dodge>,
    pairs: Vec<(u32, u32)>,
}

/// Where to go so that nobody is in the way.
#[derive(Clone, Copy)]
struct Dodge {
    way: Vec2,
    pace: f32,
    side: i8,
}

/// Metres per second a ship of this half length gets faster in a second.
fn gain(radius: f32) -> f32 {
    (480.0 / radius.max(1.0)).clamp(6.0, 200.0)
}

/// The points of two lines, given by middle and half, that are nearest to each other.
fn nearest(a: Vec2, half_a: Vec2, b: Vec2, half_b: Vec2) -> (Vec2, Vec2) {
    let (p, q) = (a - half_a, b - half_b);
    let (u, v, r) = (2.0 * half_a, 2.0 * half_b, p - q);
    let (uu, vv, uv) = (u.length_squared(), v.length_squared(), u.dot(v));
    let (ur, vr) = (u.dot(r), v.dot(r));
    let across = uu * vv - uv * uv;
    let mut s = if across > 1e-6 {
        ((uv * vr - ur * vv) / across).clamp(0.0, 1.0)
    } else {
        0.5
    };
    let t = ((uv * s + vr) / vv.max(1e-6)).clamp(0.0, 1.0);
    s = ((uv * t - ur) / uu.max(1e-6)).clamp(0.0, 1.0);
    (p + u * s, q + v * t)
}

/// One tick of all ships.
pub fn sail(
    present: Res<Present>,
    mut sea: ResMut<Sea>,
    mut fleet: ResMut<Fleet>,
    skills: Skills,
    mut units: Query<(
        &Unit,
        &mut Pos,
        &mut Vel,
        &mut Facing,
        &mut Height,
        &mut Helm,
        &Order,
        &mut Route,
        &Gun,
    )>,
) {
    if sea.0.map.is_closed() {
        return;
    }
    let Some((unit, mut at, mut velocity, mut facing, mut height, mut helm, order, mut route, gun)) =
        units.contiguous_iter_mut().unwrap().next()
    else {
        return;
    };
    let at = at.bypass_change_detection();
    let velocity = velocity.bypass_change_detection();
    let facing = facing.bypass_change_detection();
    let height = height.bypass_change_detection();
    let helm = helm.bypass_change_detection();
    let route = route.bypass_change_detection();
    let Fleet {
        rows,
        ships,
        sorted,
        dodges,
        pairs,
    } = &mut *fleet;
    rows.clear();
    if !present.sea {
        return;
    }
    rows.par_extend(
        unit.par_iter()
            .with_min_len(8192)
            .enumerate()
            .filter_map(|(row, unit)| unit.kind.sails().then_some(row as u32)),
    );
    if rows.is_empty() {
        return;
    }

    // Where everybody wants to go.
    let nav = &sea.0;
    rows.par_iter()
        .with_min_len(16)
        .map(|row| {
            let row = *row as usize;
            let def = unit[row].kind.def();
            let (yaw, order, gun) = (facing[row].body, &order[row], &gun[row]);
            let mut ship = Ship {
                row,
                at: at[row].0,
                from: at[row].0,
                yaw,
                ahead: same::from_angle(yaw),
                velocity: velocity[row].0,
                keel: (def.radius - def.beam).max(0.1),
                beam: def.beam,
                radius: def.radius,
                top: route[row].slowed(def.speed * skills.at(unit[row], at[row].0).speed),
                turn: def.turn,
                gain: gain(def.radius),
                deep: height[row].now < SUBMERGED,
                goal: order.goal,
                route: route[row],
                wish: None,
                way: Vec2::ZERO,
                pace: 1.0,
                side: helm[row].side,
                blocked: helm[row].blocked,
            };
            let stops = match order.mode {
                Mode::Move => false,
                Mode::Attack => gun.target().is_some(),
                Mode::Hunt => gun.prey.is_some_and(|p| gun.target() == Some(p.id())),
            };
            if ship.route.arrived || stops {
                return ship;
            }
            let far = ship.at.distance(ship.goal);
            if far < 0.05 || (ship.route.stalled > STALL_NEAR && ship.blocked && far < order.reach)
            {
                ship.route.settled = far >= 0.05;
                ship.route.arrived = true;
                return ship;
            }
            if ship.route.stalled > STALL_FAR {
                ship.route = Route::NEW;
            }
            // Around corners it keeps some distance from the shore.
            let room = def.radius.min(40.0);
            (ship.way, ship.wish) = travel::steer(nav, ship.at, room, ship.goal, &mut ship.route);
            ship
        })
        .collect_into_vec(ships);
    for ship in ships.iter_mut() {
        match ship.wish.take() {
            Some(Wish::Path(from, to)) => {
                ship.route.path = sea.0.request_path(from, to);
                ship.route.step = 0;
                ship.route.no_way = ship.route.path == NONE;
            }
            Some(Wish::Flow(key, step, exact)) => {
                let flow = sea.0.request_flow(key);
                ship.route.leads(flow, step, exact);
            }
            None => {}
        }
    }
    sea.0.settle();
    let map = &*sea.0.map;

    // Who is near whom: neighbours in a list from west to east.
    sorted.clear();
    sorted.extend(0..ships.len() as u32);
    let x = |i: &u32| ships[*i as usize].at.x;
    sorted.sort_unstable_by(|a, b| x(a).total_cmp(&x(b)).then(a.cmp(b)));
    let widest = ships.iter().map(|s| s.radius).fold(0.0, f32::max);

    let all = &*ships;
    let order = &*sorted;
    order
        .par_iter()
        .with_min_len(8)
        .enumerate()
        .map(|(place, i)| dodge(map, all, order, place, &all[*i as usize], widest))
        .collect_into_vec(dodges);
    for (i, dodge) in sorted.iter().zip(dodges.iter()) {
        let ship = &mut ships[*i as usize];
        (ship.way, ship.pace, ship.side) = (dodge.way, dodge.pace, dodge.side);
    }
    ships
        .par_iter_mut()
        .with_min_len(16)
        .for_each(|ship| go(map, ship));

    find_pairs(ships, sorted, widest, pairs);
    // Whoever is pushed into the next one gets the chance to push him, too.
    for _ in 0..4 {
        let mut apart = true;
        for (i, j) in pairs.iter() {
            apart &= !part(map, ships, *i as usize, *j as usize);
        }
        if apart {
            break;
        }
    }

    for ship in ships.iter_mut() {
        let row = ship.row;
        let route_now = &mut ship.route;
        if ship.way != Vec2::ZERO {
            // Turning on the spot is no reason to give up, but being held is.
            let faces = ship.ahead.dot(ship.way) > 0.5;
            let gone = (ship.at - ship.from).dot(ship.way);
            route_now.stalled = if faces && gone < ship.top * DT * 0.1 {
                route_now.stalled.saturating_add(1)
            } else {
                route_now.stalled.saturating_sub(2)
            };
        } else if route_now.arrived && !route_now.settled {
            let off = ship.at.distance_squared(ship.goal) > 0.25;
            route_now.stalled = if off && ship.blocked {
                route_now.stalled.saturating_add(1)
            } else {
                0
            };
            route_now.settled = route_now.stalled > STALL_NEAR;
        }
        route[row] = *route_now;
        at[row].0 = ship.at;
        velocity[row].0 = ship.velocity;
        helm[row].side = ship.side;
        helm[row].blocked = ship.blocked;
        let facing = &mut facing[row];
        facing.body = ship.yaw;
        let def = unit[row].kind.def();
        if gun[row].target().is_none() {
            facing.turret = turn(facing.turret, facing.body, def.aim * DT);
        }
        if def.domain == Domain::Deep {
            let goal = if helm[row].dives { DEPTH } else { 0.0 };
            let now = &mut height[row].now;
            *now += (goal - *now).clamp(-DIVE * DT, DIVE * DT);
        }
    }
}

/// Goes through the ships near the one at `place` of the sorted list.
fn near(
    ships: &[Ship],
    sorted: &[u32],
    place: usize,
    reach: f32,
    mut visit: impl FnMut(usize, &Ship),
) {
    let me = &ships[sorted[place] as usize];
    let mut look = |i: &u32| {
        let ship = &ships[*i as usize];
        let close = (ship.at.x - me.at.x).abs() <= reach;
        if close && (ship.at.y - me.at.y).abs() <= reach && ship.deep == me.deep {
            visit(*i as usize, ship);
        }
        close
    };
    sorted[place + 1..].iter().all(&mut look);
    sorted[..place].iter().rev().all(&mut look);
}

/// Seconds it looks ahead.
const AHEAD: f32 = 1.2;
/// Ships that are looked at, the most dangerous first.
const MOST: usize = 4;
/// Degrees it may turn off its way, the smallest first.
const FAN: [f32; 11] = [
    0.0, 15.0, -15.0, 30.0, -30.0, 45.0, -45.0, 65.0, -65.0, 90.0, -90.0,
];

/// A ship in the way.
#[derive(Clone, Copy)]
struct Threat {
    i: usize,
    gap: f32,
    /// How much of the dodging is up to us.
    share: f32,
}

/// Tries some directions and takes the one that leads best to the goal without coming close to others.
fn dodge(
    map: &NavMap,
    ships: &[Ship],
    sorted: &[u32],
    place: usize,
    me: &Ship,
    widest: f32,
) -> Dodge {
    let free = Dodge {
        way: me.way,
        pace: 1.0,
        side: 0,
    };
    // Close to its place it only cares for not touching anybody, or a fleet would never close up.
    let (from, to) = ((6.0 * me.radius).max(72.0), (2.0 * me.radius).max(24.0));
    let care = ((me.at.distance(me.goal) - to) / (from - to)).clamp(0.0, 1.0);
    if me.way == Vec2::ZERO || care == 0.0 {
        return free;
    }
    let speed = me.velocity.length();
    let mut threats = [Threat {
        i: 0,
        gap: f32::MAX,
        share: 0.0,
    }; MOST];
    let mut count = 0;
    let reach = me.radius + widest + 2.0 * 25.0 * AHEAD + 8.0;
    near(ships, sorted, place, reach, |i, other| {
        let way = other.at - me.at;
        let range = me.radius + other.radius + (me.top + other.top) * AHEAD + 8.0;
        if way.length_squared() > range * range {
            return;
        }
        let drift = other.velocity - me.way * speed.max(me.top * 0.5);
        let soon = (-way.dot(drift) / drift.length_squared().max(1e-3)).clamp(0.0, AHEAD);
        let gap = (way + drift * soon).length() - me.radius - other.radius;
        if gap > 0.15 * range || gap >= threats[MOST - 1].gap {
            return;
        }
        let moves = other.velocity.length_squared() > 1.0;
        let mut share = if moves {
            other.radius / (other.radius + me.radius)
        } else {
            1.0
        };
        // Of two equal ships that cross, the one that has the other on its left goes on.
        let alike = (0.5..2.0).contains(&(other.radius / me.radius));
        if moves && alike && me.way.perp_dot(way.normalize_or_zero()) < -0.34 {
            share *= 0.2;
        }
        let mut k = MOST - 1;
        while k > 0 && threats[k - 1].gap > gap {
            threats[k] = threats[k - 1];
            k -= 1;
        }
        threats[k] = Threat { i, gap, share };
        count = (count + 1).min(MOST);
    });
    if count == 0 {
        return free;
    }
    let threats = &threats[..count];
    let worst = &ships[threats[0].i];
    let alike = (0.5..2.0).contains(&(worst.radius / me.radius));
    let moves = worst.velocity.length_squared() > 1.0;
    let head_on = if alike && moves {
        ((-me.way.dot(worst.ahead) - 0.5) / 0.5).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let travel = |t: f32| (speed + (speed + me.gain * t).min(me.top)) * 0.5 * t;
    let mut best = (f32::MIN, free);
    for angle in FAN {
        let way = same::from_angle(angle.to_radians()).rotate(me.way);
        let side = if angle == 0.0 {
            0
        } else {
            angle.signum() as i8
        };
        if side != 0 {
            let clear = (1..=4).all(|k| {
                let far = me.radius + (3.0 * me.radius).max(travel(AHEAD)) * k as f32 * 0.25;
                !map.blocked(me.at + way * far)
            });
            if !clear {
                continue;
            }
        }
        let (mut danger, mut most) = (0.0, 0.0f32);
        for threat in threats {
            let other = &ships[threat.i];
            let touch = me.beam + other.beam;
            let safe = 2.0 + 0.5 * touch;
            // What happens soon counts more.
            let risk = [(1.0, 1.0), (2.0, 0.7), (3.0, 0.45)]
                .into_iter()
                .map(|(part, weight)| {
                    let t = AHEAD * part / 3.0;
                    let (p, q) = nearest(
                        me.at + way * travel(t),
                        way * me.keel,
                        other.at + other.velocity * t,
                        other.ahead * other.keel,
                    );
                    let gap = p.distance(q) - touch;
                    let risk = if gap <= 0.0 { 2.0 } else { 1.0 - gap / safe };
                    risk.max(0.0) * weight
                })
                .fold(0.0, f32::max)
                * threat.share;
            danger += risk;
            most = most.max(risk);
        }
        let mut score = way.dot(me.way) - 2.0 * care * danger;
        if side != 0 {
            score += f32::from(side) * 0.4 * care * head_on;
            if side == me.side {
                score += 0.2 * care;
            }
        }
        if score > best.0 {
            let pace = 1.0 - 0.75 * most.min(1.0) * care;
            best = (score, Dodge { way, pace, side });
        }
    }
    best.1
}

/// Turns and moves one ship by one tick.
fn go(map: &NavMap, ship: &mut Ship) {
    let left = ship.goal - ship.at;
    let far = left.length();
    let speed = ship.velocity.dot(ship.ahead);
    let ramp = |to: f32| speed + (to - speed).clamp(-ship.gain * DT, ship.gain * DT);
    let brake = (2.0 * ship.gain * far).sqrt();
    if ship.way == Vec2::ZERO {
        ship.velocity = ship.ahead * ramp(0.0);
        if ship.route.arrived && !ship.route.settled && speed.abs() < CREEP && far > 0.1 {
            // Pushed off its place, it is towed back.
            ship.velocity = left / far * CREEP.min(far * 0.2 / DT).min(brake);
        }
    } else if far < 0.5 * ship.radius && map.clear(ship.at, ship.goal) {
        let way = left / far.max(1e-6);
        let along = (ship.top * ship.ahead.dot(way)).min(speed.max(CREEP));
        ship.velocity = way * along.max(CREEP).min(brake).min(far / DT);
    } else {
        ship.yaw = turn(ship.yaw, ship.way.same_to_angle(), ship.turn * DT);
        ship.ahead = same::from_angle(ship.yaw);
        // The farther it is off its course, the slower; so it can turn on the spot.
        let straight = ship.ahead.dot(ship.way).max(0.0);
        let want = (ship.top * straight * ship.pace).min(brake);
        ship.velocity = ship.ahead * ramp(want);
    }
    if ship.velocity != Vec2::ZERO {
        ship.at = slide(map, ship.at, ship.velocity * DT);
    }
    ship.blocked = false;
}

/// Everybody who is close enough to touch somebody, each pair once.
fn find_pairs(ships: &[Ship], sorted: &[u32], widest: f32, pairs: &mut Vec<(u32, u32)>) {
    pairs.clear();
    for (k, i) in sorted.iter().enumerate() {
        let me = &ships[*i as usize];
        for j in &sorted[k + 1..] {
            let other = &ships[*j as usize];
            // The list was sorted before this tick's step.
            if other.at.x - me.at.x > me.radius + widest + 4.0 {
                break;
            }
            let reach = me.radius + other.radius + 2.0;
            if me.deep == other.deep && me.at.distance_squared(other.at) < reach * reach {
                pairs.push((*i, *j));
            }
        }
    }
}

/// Moves two hulls apart that lie across each other, the lighter one farther, and turns them if they are hit at
/// bow or stern. Returns whether there was something to do.
fn part(map: &NavMap, ships: &mut [Ship], i: usize, j: usize) -> bool {
    let (a, b) = (&ships[i], &ships[j]);
    let (p, q) = nearest(a.at, a.ahead * a.keel, b.at, b.ahead * b.keel);
    let touch = a.beam + b.beam;
    let way = q - p;
    let far = way.length();
    if far >= touch {
        return false;
    }
    let normal = if far > 1e-3 {
        way / far
    } else {
        let side = a.ahead.perp();
        side * (b.at - a.at).dot(side).signum()
    };
    let deep = touch - far;
    let (heavy_a, heavy_b) = (a.radius * a.beam, b.radius * b.beam);
    let rest = [a, b].map(|s| s.way == Vec2::ZERO);
    let ends = [
        (i, p, -normal, heavy_b, rest[1]),
        (j, q, normal, heavy_a, rest[0]),
    ];
    for (k, hit, push, other, still) in ends {
        let ship = &mut ships[k];
        let share = other / (heavy_a + heavy_b);
        let lever = hit - ship.at;
        ship.at = slide(map, ship.at, push * deep * share);
        let swing = 0.05 * lever.perp_dot(push) * deep / ship.keel;
        ship.yaw = turn(ship.yaw, ship.yaw + swing.clamp(-0.06, 0.06), 1.0);
        ship.ahead = same::from_angle(ship.yaw);
        ship.blocked |= still;
    }
    true
}
