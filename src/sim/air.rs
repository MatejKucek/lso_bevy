//! Everything that flies: planes that start and land on runways and keep moving in between, and craft that
//! hover. Ports the rules of `AircraftSystem`, `AircraftAmmoSystem` and `FlightAttitude`.
//!
//! Each tick `fly` first decides for one aircraft after the other what it does next, because runways and
//! parking places are shared, and then moves all of them at once. `pick` chooses what they attack.

use super::airfield::{ASIDE, Airfields, Deck, Home, IN, OUT, Strip};
use super::fight::{Gun, half_height};
use super::nation::powers::Skills;
use super::orders::block;
use super::para::{Jumps, SLOWLY};
use super::rounds::Target;
use super::sight::{Search, Sight};
use super::travel::{Mode, Order, Route, turn};
use super::units::{Chassis, Class, DT, Domain, TICKS, UnitDef, UnitKind};
use super::weapons::{Armor, Pass, SLOTS, Weapon, WeaponDef, layer};
use super::{Facing, Height, Land, Pos, Present, Relations, Unit, Vel, row_of};
use crate::nav::{Nav, NavMap};
use crate::same::{self, Same, SameAngle};
use bevy::ecs::entity::Entities;
use bevy::math::{IVec2, Vec2, vec2};
use bevy::prelude::*;
use rayon::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::atomic::Ordering::Relaxed;

/// Metres above the ground an aircraft can be told to fly at, and what it does if it has not been told.
pub const LOWEST: f32 = 30.0;
pub const HIGHEST: f32 = 500.0;
pub const USUAL: f32 = 140.0;

/// Planes: metres per second² in the air, and when braking on the runway.
const PUSH: f32 = 160.0;
const BRAKE: f32 = 240.0;
/// Share of the cruising speed at which a plane leaves the ground, and the slope at which it does.
const LIFT_OFF: f32 = 0.55;
const START_SLOPE: f32 = 0.16;
/// Fastest climb and fall in metres per second, and the steepest as a share of the speed.
const CLIMB: f32 = 170.0;
const FALL: f32 = 90.0;
const STEEPEST: f32 = 0.55;
/// Landing: speed over the start of the runway, where it touches down, slope of the approach, and where it
/// begins to level out.
const TOUCH_SPEED: f32 = 150.0;
const TOUCH: f32 = 24.0;
const GLIDE: f32 = 0.26;
const FLARE: f32 = 150.0;
/// Share of the cruising speed in tight turns.
const SLOW: f32 = 0.45;
const SLOW_ATTACK: f32 = 0.65;
const TAXI: f32 = 45.0;
const TAXI_TURN: f32 = 3.0;

/// Craft that hover: metres per second², climb and fall, and both close to the ground.
const HOVER_PUSH: f32 = 70.0;
const HOVER_CLIMB: f32 = 90.0;
const HOVER_FALL: f32 = 60.0;
const LIFT: f32 = 8.0;
const SINK: f32 = 12.0;
/// Height at which it begins to fly after a start, and from which it goes straight down.
const LIFTED: f32 = 10.0;
const ABOVE: f32 = 30.0;
/// Height at which a helicopter takes a load where it cannot land.
pub const WINCH: f32 = 25.0;
/// Ticks it hovers with nothing to do before it lands where it is.
const PATIENCE: u16 = 400;
/// How far from a hangar, a parking place or a factory it gets new ammunition.
const SUPPLY: f32 = 140.0;

/// How far away an aircraft on an attack looks for something to fly at, and one that waits at its place.
const COMMIT: f32 = 2200.0;
const GUARD: f32 = 700.0;
/// Strafing: height, distance at which it breaks away, and ticks it then flies straight on.
const LOW: f32 = 50.0;
const TOO_CLOSE: f32 = 130.0;
const AWAY: u16 = 26;
/// A bomb glides this many metres per metre of height.
const GLIDES: f32 = 3.5;

/// Lean of the body in radians: planes and craft that hover.
const BANK: f32 = 0.96;
const HOVER_BANK: f32 = 0.45;
/// Ticks between two looks for a target or a free place to live.
const LOOK_EVERY: u32 = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize)]
#[repr(u8)]
pub enum Phase {
    /// Stands on the ground or on a deck.
    #[default]
    Parked,
    /// Rolls to the runway, back from it, or out of the factory to its place.
    Out,
    In,
    Shift,
    /// Along the runway.
    Start,
    Fly,
    Approach,
    Brake,
    /// Straight up and down, for those that hover.
    Up,
    Down,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize)]
pub enum Duty {
    #[default]
    Rest,
    /// Carries out its `Order`.
    Go,
    /// On its way home, or there to get ammunition. Afterwards it goes on with its order, if `back`.
    Home { back: bool },
}

/// How an aircraft flies. Every unit has it, since they all lie in one table.
#[derive(Component, Clone, Copy, Debug, serde::Serialize)]
pub struct Flight {
    pub phase: Phase,
    pub duty: Duty,
    /// The weapon it attacks with; `NO_STATION` for none.
    station: u8,
    /// Next corner of its way on the ground.
    leg: u8,
    /// It may roll onto the runway.
    cleared: bool,
    /// Somebody stands in front of it.
    stopped: bool,
    /// Ticks until it turns back to its target, and of whatever else it waits for.
    away: u16,
    wait: u16,
    /// Stands where it was put until it is ordered, and looks for no home (`showcase`).
    pub on_show: bool,
    /// Where it lives. Planes keep their place, others only while they are there.
    pub home: Option<Home>,
    /// The factory it rolls out of, and the runway it uses.
    pub from: Option<Entity>,
    pub strip: Option<Entity>,
    /// Metres above the ground it flies at.
    pub altitude: f32,
    pub speed: f32,
    climb: f32,
    /// Roll to the right and pitch upwards, in radians, now and a tick ago.
    pub tilt: Vec2,
    pub last_tilt: Vec2,
    /// Height of the deck it stands on.
    pub deck: f32,
}

const NO_STATION: u8 = u8::MAX;

impl Flight {
    pub fn is_parked(&self) -> bool {
        self.phase == Phase::Parked
    }

    pub fn new(kind: UnitKind) -> Self {
        // It is built to look down from where nobody reaches it.
        let high = kind.def().vision >= 1800.0;
        Self {
            phase: Phase::Parked,
            duty: Duty::Rest,
            station: NO_STATION,
            leg: 0,
            cleared: false,
            stopped: false,
            away: 0,
            wait: 0,
            home: None,
            from: None,
            strip: None,
            altitude: if high { HIGHEST } else { USUAL },
            speed: 0.0,
            climb: 0.0,
            tilt: Vec2::ZERO,
            last_tilt: Vec2::ZERO,
            deck: 0.0,
            on_show: false,
        }
    }

    /// Fresh from the factory `from`, with a place to live. Without an errand it rolls there.
    pub fn made(kind: UnitKind, from: Entity, home: Home, errand: bool) -> Self {
        Self {
            phase: if errand { Phase::Out } else { Phase::Shift },
            duty: if errand { Duty::Go } else { Duty::Rest },
            home: Some(home),
            from: Some(from),
            ..Self::new(kind)
        }
    }

    /// Its height with that of the deck it stands on, for the picture.
    pub fn lifted(&self, mut height: Height) -> Height {
        if self.deck > 0.0 {
            height.now += self.deck;
            height.last = height.last.max(self.deck);
        }
        height
    }

    pub fn on_ground(&self) -> bool {
        use Phase::*;
        matches!(self.phase, Parked | Out | In | Shift | Brake)
    }

    /// Goes to where it lives, or to the nearest free place, and stays there.
    pub fn go_home(&mut self) {
        self.duty = Duty::Home { back: false };
    }

    /// In the air it stays where it is; on the ground it goes back to its place.
    pub fn stop(&mut self) {
        self.duty = match self.phase {
            Phase::Parked => Duty::Rest,
            Phase::Out | Phase::In | Phase::Shift | Phase::Brake => Duty::Home { back: false },
            _ => Duty::Go,
        };
    }

    /// Gets new ammunition before it goes on.
    pub fn rearms(&self) -> bool {
        self.duty == Duty::Home { back: true } && self.phase == Phase::Parked
    }
}

/// How far the weapon reaches from an aircraft at this height.
pub fn reach(def: &WeaponDef, height: f32) -> f32 {
    if def.pass == Pass::Glide {
        (height * GLIDES).clamp(220.0_f32.min(def.range), def.range)
    } else {
        def.range
    }
}

/// Rounds one weapon gets in one go.
fn portion(weapon: Weapon) -> u8 {
    use super::weapons::Flight::*;
    match weapon.def().flight {
        Instant => 10,
        Shell | DepthCharge => 2,
        _ => 1,
    }
}

/// Rounds of a weapon that an aircraft takes along.
fn full(def: &UnitDef, weapon: Weapon) -> u8 {
    weapon.rounds(def.class.stores())
}

/// Share of its ammunition that an aircraft has left, if it has any that can run out.
pub fn share_left(def: &UnitDef, rounds: &[u8; SLOTS]) -> Option<f32> {
    let all = rounds.iter().zip(def.armed());
    let (left, most) = all.fold((0.0, 0.0), |(left, most), (rounds, weapon)| match weapon {
        w if w.is_manual() => (left, most),
        w => (left + f32::from(*rounds), most + f32::from(full(def, w))),
    });
    (most > 0.0).then(|| left / most)
}

/// Puts ammunition on, one weapon after the other. Tells when there is nothing left to do.
fn rearm(def: &UnitDef, gun: &mut Gun, flight: &mut Flight) -> bool {
    for (rounds, weapon) in gun.rounds.iter_mut().zip(def.armed()) {
        let most = full(def, weapon);
        if *rounds < most {
            flight.wait += 1;
            if f32::from(flight.wait) >= weapon.def().seconds * TICKS {
                flight.wait = 0;
                *rounds = (*rounds + portion(weapon)).min(most);
            }
            return false;
        }
    }
    flight.wait = 0;
    true
}

/// Has nothing left for what it is to do. Who attacks targets on the ground turns back when he has nothing left
/// for those, even if he could still fight aircraft.
fn is_spent(def: &UnitDef, gun: &Gun, mode: Mode) -> bool {
    const BELOW: u8 = layer::GROUND | layer::SURFACE | layer::SUBMERGED;
    let mut stations = [false; 2];
    let mut left = [false; 2];
    for (rounds, weapon) in gun.rounds.iter().zip(def.armed()) {
        if weapon.is_manual() {
            continue;
        }
        let below = usize::from(weapon.def().hits & BELOW != 0);
        stations[below] = true;
        left[below] |= *rounds > 0;
    }
    if stations == [false; 2] {
        return false;
    }
    if mode != Mode::Move && stations[1] {
        return !left[1];
    }
    left == [false; 2]
}

/// The first weapon that has rounds and can hurt such a target.
fn station(def: &UnitDef, gun: &Gun, layer: u8, armor: Armor, loaded: bool) -> Option<usize> {
    def.armed().enumerate().position(|(i, weapon)| {
        let w = weapon.with(gun.ammo[i]);
        let has_any = !weapon.is_manual() && (!loaded || gun.rounds[i] > 0);
        has_any && w.hits & layer != 0 && w.warhead.worth()[armor as usize] > 0.0
    })
}

/// Who is in the air, found once per tick.
#[derive(Resource, Default)]
pub struct Sky {
    /// Rows of all aircraft and of everybody on a parachute.
    pub rows: Vec<u32>,
    pub falling: Vec<u32>,
    plans: Vec<Plan>,
    moved: Vec<Moved>,
    /// Aircraft in the air sorted into cells: where each cell begins, and who is in it.
    start: Vec<u32>,
    near: Vec<Neighbour>,
    rolling: Vec<Rolling>,
}

#[derive(Clone, Copy, Default)]
struct Neighbour {
    at: Vec2,
    y: f32,
    radius: f32,
    row: u32,
}

/// What an aircraft does in this tick.
#[derive(Clone, Copy)]
enum Plan {
    /// Stands and turns on the spot.
    Stand {
        face: f32,
    },
    /// On a deck that moves with everybody on it.
    Aboard {
        at: Vec2,
        face: f32,
    },
    Taxi {
        to: Vec2,
    },
    /// Along a runway through `middle`.
    Run {
        middle: Vec2,
        way: Vec2,
        speed: f32,
        push: f32,
        climbs: bool,
    },
    /// On wings into a direction, at this share of its speed, of which `slow` is left in tight turns.
    Wing {
        way: Vec2,
        speed: f32,
        slow: f32,
        level: Level,
    },
    /// Hovers to a place that may move, and looks in a direction.
    Rotor {
        to: Vec2,
        carried: Vec2,
        speed: f32,
        face: Option<f32>,
        level: Level,
    },
    Rise,
    /// Down to the ground or a deck, onto a place that may move.
    Sink {
        to: Vec2,
        carried: Vec2,
        floor: f32,
    },
}

#[derive(Clone, Copy)]
enum Level {
    /// Above the ground, following it.
    Ground(f32),
    /// Above the sea, but at least so far above the ground.
    Sea(f32, f32),
}

struct Moved {
    at: Vec2,
    height: f32,
    body: f32,
    velocity: Vec2,
    speed: f32,
    climb: f32,
    tilt: Vec2,
}

/// One aircraft while it decides.
struct Craft<'a> {
    id: Entity,
    unit: Unit,
    def: &'static UnitDef,
    at: Vec2,
    height: &'a mut f32,
    body: f32,
    velocity: &'a mut Vec2,
    order: &'a mut Order,
    route: &'a mut Route,
    gun: &'a mut Gun,
    flight: &'a mut Flight,
}

/// Where its target is.
#[derive(Clone, Copy)]
struct Prey {
    at: Vec2,
    /// Above the sea.
    y: f32,
    velocity: Vec2,
    flies: bool,
}

/// What all of them look at while they decide.
struct Tower<'a> {
    tick: u32,
    map: &'a NavMap,
    land: &'a Land,
    fields: &'a mut Airfields,
    jumps: &'a Jumps,
    prey: Option<Prey>,
}

/// Whether the systems here have anything to do with such a unit: aircraft, ships they live on, and men on
/// parachutes.
pub fn concerns(kind: UnitKind, height: f32) -> bool {
    let def = kind.def();
    let falls = def.domain == Domain::Land && height > 0.0;
    def.domain == Domain::Air || def.class == Class::Carrier || falls
}

pub fn fly(
    (nav, present): (Res<Nav>, Res<Present>),
    land: Res<Land>,
    sight: Res<Sight>,
    entities: &Entities,
    jumps: Res<Jumps>,
    skills: Skills,
    mut fields: ResMut<Airfields>,
    mut sky: ResMut<Sky>,
    mut units: Query<(
        Entity,
        &Unit,
        &mut Pos,
        &mut Height,
        &mut Facing,
        &mut Vel,
        &mut Order,
        &mut Route,
        &mut Gun,
        &mut Flight,
    )>,
) {
    let sky = &mut *sky;
    sky.rows.clear();
    sky.falling.clear();
    if !present.sky {
        fields.decks.clear();
        return;
    }
    let columns = units.contiguous_iter_mut().unwrap().next();
    let Some((
        id,
        unit,
        mut at,
        mut height,
        mut facing,
        mut vel,
        mut order,
        mut route,
        mut gun,
        mut flight,
    )) = columns
    else {
        fields.decks.clear();
        return;
    };
    let ours =
        |(row, unit): (usize, &Unit)| concerns(unit.kind, height[row].now).then_some(row as u32);
    let found = unit.par_iter().with_min_len(8192).enumerate();
    sky.rows.par_extend(found.filter_map(ours));
    let fields = &mut *fields;
    let decks = std::mem::take(&mut fields.decks);
    if sky.rows.is_empty() {
        return;
    }
    sky.rows.retain(|row| {
        let r = *row as usize;
        let kind = unit[r].kind;
        if kind.def().class == Class::Carrier {
            let mut deck = Deck::new(
                id[r],
                unit[r].owner,
                kind,
                at[r].0,
                facing[r].body,
                vel[r].0,
            );
            deck.last = decks.iter().find(|d| d.id == id[r]).map_or(0, |d| d.last);
            fields.decks.push(deck);
        } else if kind.walks() {
            sky.falling.push(*row);
        }
        kind.flies()
    });

    let at = at.bypass_change_detection();
    let height = height.bypass_change_detection();
    let facing = facing.bypass_change_detection();
    let vel = vel.bypass_change_detection();
    let order = order.bypass_change_detection();
    let route = route.bypass_change_detection();
    let gun = gun.bypass_change_detection();
    let flight = flight.bypass_change_detection();

    // Who uses which runway and lives where. Whoever lived in what is gone looks for something else.
    for strip in &mut fields.strips {
        strip.count_anew();
    }
    for spot in &mut fields.spots {
        spot.taken = None;
    }
    for row in &sky.rows {
        let r = *row as usize;
        let f = &mut flight[r];
        if let Some(home) = f.home
            && !fields.claim(id[r], home)
        {
            f.home = None;
        }
        use Phase::*;
        let Some(strip) = f.strip.and_then(|s| fields.strip(s)) else {
            continue;
        };
        let what = match f.phase {
            Out if f.cleared => Some(OUT),
            Start => Some(OUT),
            Approach | Brake => Some(IN),
            In if f.leg == 0 => Some(IN),
            _ => None,
        };
        strip.users += 1;
        if let Some(what) = what {
            strip.active[what] += 1;
        }
    }
    let strips = &fields.strips;
    keep_distance(&sky.rows, strips, unit, at, flight, &mut sky.rolling);

    // One after the other: what to do next.
    let mut tower = Tower {
        tick: nav.tick,
        map: &nav.map,
        land: &land,
        fields,
        jumps: &jumps,
        prey: None,
    };
    sky.plans.clear();
    for row in &sky.rows {
        let r = *row as usize;
        let target = gun[r].prey.or(gun[r].mark);
        tower.prey = target.and_then(|target| match target {
            Target::Unit(prey) => {
                let t = row_of(entities, id, prey)?;
                let p = at[t].0;
                Some(Prey {
                    at: p,
                    y: land.terrain.top(p) + height[t].now + half_height(unit[t].kind),
                    velocity: vel[t].0,
                    flies: unit[t].kind.flies() && height[t].now > 2.0,
                })
            }
            Target::Building(id) => {
                let b = sight.standing.iter().find(|b| b.id == id)?;
                Some(Prey {
                    at: b.near(at[r].0).lerp(b.frame.at, 0.5),
                    y: land.terrain.top(b.frame.at),
                    velocity: Vec2::ZERO,
                    flies: false,
                })
            }
        });
        let deck = flight[r].deck;
        let mut craft = Craft {
            id: id[r],
            unit: unit[r],
            def: unit[r].kind.def(),
            at: at[r].0,
            height: &mut height[r].now,
            body: facing[r].body,
            velocity: &mut vel[r].0,
            order: &mut order[r],
            route: &mut route[r],
            gun: &mut gun[r],
            flight: &mut flight[r],
        };
        let mut plan = if craft.def.hovers() {
            tower.hover(&mut craft)
        } else {
            tower.plane(&mut craft)
        };
        // On the approach and on the ground everybody is as fast as usual.
        if let Plan::Wing { speed, .. } | Plan::Rotor { speed, .. } = &mut plan
            && flight[r].phase == Phase::Fly
        {
            *speed *= skills.at(unit[r], at[r].0).speed;
        }
        sky.plans.push(plan);
        if deck > 0.0 && flight[r].deck == 0.0 {
            height[r].last = deck;
        }
    }

    sort_by_cell(sky, nav.map.size(), &land, unit, at, height);

    // And all at once: the way there.
    let (rows, plans) = (&sky.rows, &sky.plans);
    let (at_now, height_now, facing_now, vel_now) = (&*at, &*height, &*facing, &*vel);
    let flight_now = &*flight;
    let (start, near) = (&sky.start[..], &sky.near[..]);
    let size = nav.map.size();
    (rows, plans)
        .into_par_iter()
        .with_min_len(64)
        .map(|(row, plan)| {
            let r = *row as usize;
            let mover = Mover {
                land: &land,
                def: unit[r].kind.def(),
                at: at_now[r].0,
                height: height_now[r].now,
                body: facing_now[r].body,
                velocity: vel_now[r].0,
                flight: &flight_now[r],
            };
            let mut moved = mover.step(plan);
            let bound = matches!(plan, Plan::Run { .. } | Plan::Sink { .. });
            if mover.height > ABOVE && !bound && mover.flight.phase != Phase::Approach {
                let me = Neighbour {
                    at: mover.at,
                    y: land.terrain.top(mover.at) + mover.height,
                    radius: mover.def.radius,
                    row: *row,
                };
                moved.at += make_room((start, near), size, &me);
            }
            moved
        })
        .collect_into_vec(&mut sky.moved);
    for (row, m) in sky.rows.iter().zip(&sky.moved) {
        let r = *row as usize;
        at[r].0 = m.at;
        height[r].now = m.height;
        facing[r].body = m.body;
        if gun[r].target().is_none() {
            facing[r].turret = m.body;
        }
        vel[r].0 = m.velocity;
        let f = &mut flight[r];
        (f.speed, f.climb) = (m.speed, m.climb);
        (f.last_tilt, f.tilt) = (f.tilt, m.tilt);
    }
}

/// One that rolls beside a runway: which of the two sides, how far it still has to go to where everybody starts,
/// and whether it may stop for others.
struct Rolling {
    row: usize,
    strip: Entity,
    side: bool,
    left: f32,
    waits: bool,
}

/// Everybody rolls in the same direction, so whoever has farther to go stops behind the others. The first one
/// never waits for anybody, and so there is always somebody who moves.
fn keep_distance(
    rows: &[u32],
    strips: &[Strip],
    unit: &[Unit],
    at: &[Pos],
    flight: &mut [Flight],
    rolling: &mut Vec<Rolling>,
) {
    rolling.clear();
    for row in rows {
        let r = *row as usize;
        let f = &mut flight[r];
        f.stopped = false;
        if !matches!(f.phase, Phase::Out | Phase::In) {
            continue;
        }
        let Some(strip) = strips.iter().find(|s| Some(s.id) == f.strip) else {
            continue;
        };
        let p = strip.frame.inner(at[r].0);
        let (along, aside) = (p.x * strip.way, p.y.abs() - ASIDE);
        rolling.push(Rolling {
            row: r,
            strip: strip.id,
            side: p.y > 0.0,
            left: match (f.phase, f.leg) {
                (Phase::Out, 3..) => aside - strip.frame.half.x,
                (Phase::In, 0) => along - aside,
                _ => along + aside.max(0.0),
            },
            // Off the runway and out of its own place everybody comes at once.
            waits: match f.phase {
                Phase::Out => f.leg > 0 && !f.cleared,
                _ => f.leg == 1,
            },
        });
    }
    for a in rolling.iter().filter(|a| a.waits) {
        let stops = |b: &Rolling| {
            let room = [a, b].map(|c| unit[c.row].kind.def().radius);
            let room = room[0] + room[1] + 5.0;
            (b.left, b.row) < (a.left, a.row)
                && b.strip == a.strip
                && b.side == a.side
                && at[b.row].0.distance_squared(at[a.row].0) < room * room
        };
        flight[a.row].stopped = rolling.iter().any(stops);
    }
}

/// Sorts everybody in the air into cells, so that each only looks at who is near.
fn sort_by_cell(
    sky: &mut Sky,
    size: Vec2,
    land: &Land,
    unit: &[Unit],
    at: &[Pos],
    height: &[Height],
) {
    sky.start.clear();
    sky.start.resize((WRAP * WRAP) as usize + 1, 0);
    let who = || {
        let rows = sky.rows.iter().map(|r| *r as usize);
        rows.filter(|r| height[*r].now > ABOVE)
    };
    for r in who() {
        sky.start[cell_of(at[r].0, size)] += 1;
    }
    let mut total = 0;
    for start in &mut sky.start {
        total += *start;
        *start = total;
    }
    sky.near.clear();
    sky.near.resize(total as usize, Neighbour::default());
    for r in who() {
        let start = &mut sky.start[cell_of(at[r].0, size)];
        *start -= 1;
        sky.near[*start as usize] = Neighbour {
            at: at[r].0,
            y: land.terrain.top(at[r].0) + height[r].now,
            radius: unit[r].kind.def().radius,
            row: r as u32,
        };
    }
}

/// Side of these cells: more than two aircraft need between them.
const CELL: f32 = 64.0;
/// Cells along each side after which they begin again, so that a large map takes no longer than a small one. Those
/// who share a cell that way are kilometres apart and do not mind each other. A power of two.
const WRAP: i32 = 128;

fn cell_of(p: Vec2, size: Vec2) -> usize {
    let cells = (size / CELL).ceil().as_ivec2();
    let c = (p / CELL).floor().as_ivec2().clamp(IVec2::ZERO, cells - 1) & (WRAP - 1);
    (c.y * WRAP + c.x) as usize
}

/// How far an aircraft slips aside in this tick, away from those that are too close.
fn make_room(sky: (&[u32], &[Neighbour]), size: Vec2, me: &Neighbour) -> Vec2 {
    /// Metres between two of them, and the height at which they no longer mind each other.
    const GAP: f32 = 10.0;
    const DEEP: f32 = 25.0;
    /// Metres per second.
    const SLIP: f32 = 15.0;
    let (start, near) = sky;
    let mut slip = Vec2::ZERO;
    for y in -1..=1 {
        for x in -1..=1 {
            let p = me.at + vec2(x as f32, y as f32) * CELL;
            if p.cmplt(Vec2::ZERO).any() || p.cmpge(size).any() {
                continue;
            }
            let c = cell_of(p, size);
            for other in &near[start[c] as usize..start[c + 1] as usize] {
                let room = me.radius + other.radius + GAP;
                let gap = me.at - other.at;
                if other.row == me.row || (me.y - other.y).abs() > DEEP {
                    continue;
                }
                let distance = gap.length();
                if distance < room {
                    // Those in the same place part in different directions.
                    let away = gap
                        .try_normalize()
                        .unwrap_or_else(|| same::from_angle(me.row as f32 * 2.4));
                    slip += away * (1.0 - distance / room);
                }
            }
        }
    }
    (slip * 3.0).clamp_length_max(1.0) * SLIP * DT
}

/// Where a plane comes down: on a runway or on a deck.
struct Field {
    /// The place it touches first, and the direction in which it lands.
    touch: Vec2,
    ahead: Vec2,
    /// Height above the sea.
    y: f32,
    /// Speed when it touches down.
    speed: f32,
}

impl Craft<'_> {
    fn ahead(&self) -> Vec2 {
        same::from_angle(self.body)
    }

    /// Speed on the approach, and the radius of a tight turn with it.
    fn approach_speed(&self) -> f32 {
        (self.def.speed * 0.6).clamp(TOUCH_SPEED * 0.6, 260.0)
    }

    fn stand(&self) -> Plan {
        Plan::Stand { face: self.body }
    }

    /// Circles around a place, on a circle it can follow easily.
    fn circle(&self, around: Vec2, radius: f32, speed: f32) -> Plan {
        let to = around - self.at;
        let distance = to.length().max(1.0);
        let ahead = self.ahead();
        // The place stays on the side on which it is now.
        let side = if ahead.perp_dot(to) < 0.0 { -1.0 } else { 1.0 };
        let aside = if distance > radius {
            (radius / distance).same_asin()
        } else {
            FRAC_PI_2 + (1.0 - distance / radius) * 0.9
        };
        Plan::Wing {
            way: same::from_angle(-side * aside).rotate(to / distance),
            speed,
            slow: SLOW,
            level: Level::Ground(self.flight.altitude),
        }
    }

    fn radius(&self, speed: f32) -> f32 {
        (0.62 * speed / self.def.turn).max(150.0)
    }

    /// Leaves the ground traffic.
    fn take_off(&mut self) {
        let f = &mut *self.flight;
        (f.phase, f.strip, f.from) = (Phase::Fly, None, None);
        (f.cleared, f.away, f.wait) = (false, 0, 0);
    }

    fn park(&mut self) {
        let f = &mut *self.flight;
        (f.phase, f.strip, f.from) = (Phase::Parked, None, None);
        (f.cleared, f.leg, f.wait) = (false, 0, 0);
        *self.height = 0.0;
    }
}

impl Tower<'_> {
    /// Notices new orders, and aircraft that have been put into the air.
    fn begin(&self, c: &mut Craft) {
        let hunts = c.order.mode == Mode::Hunt && c.gun.prey.is_some();
        let f = &mut *c.flight;
        if f.phase == Phase::Parked && *c.height > 2.0 {
            f.phase = Phase::Fly;
            if f.duty == Duty::Rest {
                f.duty = Duty::Go;
            }
            if !c.def.hovers() {
                f.speed = c.def.speed;
                *c.velocity = same::from_angle(c.body) * f.speed;
            }
        }
        let free = matches!(f.duty, Duty::Rest | Duty::Home { back: false });
        if free && (hunts || !c.route.arrived) {
            f.duty = Duty::Go;
        }
    }

    /// Where it lives. If that is nowhere, it looks around from time to time.
    fn home(&mut self, c: &mut Craft) -> Option<Home> {
        let stays = c.flight.on_show && c.flight.duty == Duty::Rest;
        let look = !stays && (self.tick + c.id.index_u32()).is_multiple_of(LOOK_EVERY);
        if c.flight.home.is_none() && look {
            let near = c.at;
            c.flight.home = self.fields.book(c.id, c.unit.kind, c.unit.owner, near);
        }
        c.flight.home
    }

    fn goal(&self, c: &Craft) -> Vec2 {
        let goal = match self.prey {
            Some(prey) if c.order.mode == Mode::Hunt && c.gun.prey.is_some() => prey.at,
            _ => c.order.goal,
        };
        goal.clamp(Vec2::splat(20.0), self.map.size() - 20.0)
    }

    fn plane(&mut self, c: &mut Craft) -> Plan {
        self.begin(c);
        match c.flight.phase {
            Phase::Parked => self.parked(c),
            Phase::Out | Phase::In | Phase::Shift => self.taxi(c),
            Phase::Start => self.start(c),
            Phase::Fly | Phase::Up | Phase::Down => self.cruise(c),
            Phase::Approach => self.approach(c),
            Phase::Brake => self.brake(c),
        }
    }

    /// Puts ammunition on, and tells whether it is to set off now.
    fn is_ready(&self, c: &mut Craft) -> bool {
        let loaded = rearm(c.def, c.gun, c.flight);
        match c.flight.duty {
            Duty::Rest => return false,
            Duty::Home { back: false } => {
                c.flight.duty = Duty::Rest;
                return false;
            }
            Duty::Home { back: true } if loaded => c.flight.duty = Duty::Go,
            Duty::Go if is_spent(c.def, c.gun, c.order.mode) => {
                c.flight.duty = Duty::Home { back: true };
            }
            _ => {}
        }
        c.flight.duty == Duty::Go
    }

    fn parked(&mut self, c: &mut Craft) -> Plan {
        let Some(home) = self.home(c) else {
            return c.stand();
        };
        let tick = self.tick;
        if c.flight.deck > 0.0 && self.fields.deck(home.id).is_none() {
            // It is to live on land from now on.
            return self.catapult(c);
        }
        if let Some(from) = c.flight.from {
            // It is to live at another runway: there it goes by air.
            let link = self.fields.way_out(from);
            if let Some(strip) = link.and_then(|l| self.fields.strip(l.strip)) {
                strip.users += 1;
                c.flight.strip = Some(strip.id);
                (c.flight.phase, c.flight.leg) = (Phase::Out, 0);
                return self.taxi(c);
            }
            c.flight.from = None;
        }
        let ready = self.is_ready(c);
        if let Some(deck) = self.fields.decks.iter_mut().find(|d| d.id == home.id) {
            let (at, face) = (deck.place(home.slot), deck.angle);
            c.flight.deck = deck.height;
            if ready && deck.clear(tick) {
                return self.catapult(c);
            }
            return Plan::Aboard { at, face };
        }
        let Some(spot) = self.fields.spot(home.id) else {
            return c.stand();
        };
        let (face, link) = (spot.exit(), spot.link);
        let away = c.at.distance(spot.frame.at) > 3.0;
        let Some(link) = link.filter(|_| ready || away) else {
            return Plan::Stand { face };
        };
        let Some(strip) = self.fields.strip(link.strip) else {
            return Plan::Stand { face };
        };
        // From the end that is nearer.
        let along = strip.frame.inner(link.foot).x;
        strip.join(if along > 0.0 { -1.0 } else { 1.0 });
        c.flight.strip = Some(link.strip);
        // Whoever stands somewhere else goes to its place first.
        (c.flight.phase, c.flight.leg) = if away {
            (Phase::In, 1)
        } else {
            (Phase::Out, 0)
        };
        self.taxi(c)
    }

    fn catapult(&mut self, c: &mut Craft) -> Plan {
        *c.height = std::mem::take(&mut c.flight.deck);
        c.flight.speed = 0.62 * c.def.speed;
        c.take_off();
        self.cruise(c)
    }

    /// The corners of its way on the ground.
    fn trail(&self, f: &Flight, c: &Craft) -> Option<([Vec2; 7], usize)> {
        let spot = f.home.and_then(|h| self.fields.spot(h.id));
        let own = spot.and_then(|s| s.link);
        let first = f.from.map_or(own, |from| self.fields.way_out(from))?;
        let strip = self.fields.strips.iter().find(|s| Some(s.id) == f.strip)?;
        let mut trail = [c.at; 7];
        let mut fill = |list: &[Vec2]| {
            trail[..list.len()].copy_from_slice(list);
            list.len()
        };
        let count = if f.phase == Phase::Out {
            let corner = strip.corner(true, first.side);
            fill(&[first.gate, first.foot, corner, strip.threshold()])
        } else {
            let (own, at) = (own?, spot?.frame.at);
            if f.phase == Phase::In {
                fill(&[strip.corner(false, own.side), own.foot, own.gate, at])
            } else if own.side == first.side {
                let foot = first.foot;
                fill(&[first.gate, foot, foot, foot, own.foot, own.gate, at])
            } else {
                // Around the end of the runway to the other side.
                let [a, b] = [first.side, own.side].map(|side| strip.corner(true, side));
                fill(&[first.gate, first.foot, a, b, own.foot, own.gate, at])
            }
        };
        Some((trail, count))
    }

    fn taxi(&mut self, c: &mut Craft) -> Plan {
        let rests = c.flight.duty != Duty::Go;
        let f = &mut *c.flight;
        if f.from.is_some() && f.strip.is_none() {
            // Just made.
            let link = f.from.and_then(|from| self.fields.way_out(from));
            if let Some(strip) = link.and_then(|l| self.fields.strip(l.strip)) {
                let along = strip.frame.inner(link.unwrap().foot).x;
                strip.join(if along > 0.0 { -1.0 } else { 1.0 });
                f.strip = Some(strip.id);
            }
        }
        let home = f.home.and_then(|h| self.fields.way_out(h.id));
        let stays = home.is_some_and(|l| Some(l.strip) == f.strip);
        if f.phase == Phase::Out && rests && stays && !f.cleared {
            // Called back.
            (f.phase, f.leg) = match (f.from, f.leg) {
                (Some(_), leg @ 0..2) => (Phase::Shift, leg),
                (Some(_), _) => (Phase::Shift, 4),
                (None, 0) => (Phase::In, 3),
                (None, 1) => (Phase::In, 2),
                (None, _) => (Phase::In, 1),
            };
        } else if f.phase == Phase::In && f.leg == 1 && !rests {
            // A new order, and it is on the line already.
            if !is_spent(c.def, c.gun, c.order.mode) {
                (f.phase, f.leg) = (Phase::Out, 2);
            }
        }
        let Some((trail, count)) = self.trail(c.flight, c) else {
            c.park();
            return c.stand();
        };
        let f = &mut *c.flight;
        while (f.leg as usize) < count && c.at.distance(trail[f.leg as usize]) < 0.5 {
            f.leg += 1;
        }
        if f.leg as usize == count {
            if f.phase == Phase::Out {
                f.phase = Phase::Start;
                return self.start(c);
            }
            c.park();
            return self.parked(c);
        }
        let to = trail[f.leg as usize];
        if f.phase == Phase::Out && f.leg == 3 && !f.cleared {
            let tick = self.tick;
            let strip = f.strip.and_then(|s| self.fields.strip(s));
            f.cleared = strip.is_some_and(|s| s.clear_for(OUT, tick, 0));
            if !f.cleared {
                return Plan::Stand {
                    face: (to - c.at).same_to_angle(),
                };
            }
        }
        if f.phase == Phase::Out
            && f.cleared
            && let Some(strip) = f.strip.and_then(|s| self.fields.strip(s))
        {
            strip.hold(self.tick);
        }
        if f.stopped {
            return c.stand();
        }
        Plan::Taxi { to }
    }

    fn start(&mut self, c: &mut Craft) -> Plan {
        let strip = c.flight.strip.and_then(|s| self.fields.strip(s));
        let Some(strip) = strip else {
            // The runway is gone.
            if c.flight.speed > c.def.speed * 0.4 {
                c.take_off();
                return self.cruise(c);
            }
            c.park();
            return c.stand();
        };
        let (way, frame) = (strip.ahead(), strip.frame);
        let along = (c.at - frame.at).dot(way);
        if along < 60.0 - frame.half.x {
            strip.hold(self.tick);
        }
        if *c.height > ABOVE || along > frame.half.x + 300.0 {
            c.take_off();
            return self.cruise(c);
        }
        let face = way.same_to_angle();
        if c.flight.speed < 5.0 && c.ahead().dot(way) < 0.998 {
            return Plan::Stand { face };
        }
        let lift = c.def.speed * LIFT_OFF;
        Plan::Run {
            middle: frame.at,
            way,
            speed: c.def.speed,
            // The fastest need the whole runway.
            push: PUSH.max(lift * lift / (4.0 * frame.half.x - 60.0)),
            climbs: c.flight.speed >= lift || along > frame.half.x - 8.0,
        }
    }

    fn cruise(&mut self, c: &mut Craft) -> Plan {
        let waits = c.order.mode != Mode::Move || c.route.arrived;
        if c.flight.duty == Duty::Go
            && waits
            && is_spent(c.def, c.gun, c.order.mode)
            && self.home(c).is_some()
        {
            c.flight.duty = Duty::Home { back: true };
        }
        if c.flight.duty != Duty::Go {
            return self.return_home(c);
        }
        c.flight.strip = None;
        if c.def.seats > 0
            && let Some((place, jumping)) = self.jumps.place(c.id)
        {
            return drop_over(c, place, jumping);
        }
        if let Some(prey) = self.prey
            && c.flight.station != NO_STATION
        {
            return attack(c, &prey);
        }
        c.flight.away = 0;
        let goal = self.goal(c);
        let radius = c.radius(c.def.speed);
        if c.at.distance(goal) < radius * 1.6 {
            c.route.arrived = true;
        }
        c.circle(goal, radius, c.def.speed)
    }

    /// Where a plane lands that lives there.
    fn field(&self, home: Home, c: &Craft) -> Option<Field> {
        if let Some(deck) = self.fields.deck(home.id) {
            return Some(Field {
                touch: deck.place(home.slot),
                ahead: same::from_angle(deck.angle),
                y: deck.height,
                speed: 45.0 + deck.velocity.length(),
            });
        }
        let link = self.fields.spot(home.id)?.link?;
        let strip = self.fields.strips.iter().find(|s| s.id == link.strip)?;
        let ahead = strip.ahead();
        Some(Field {
            touch: strip.frame.at - ahead * (strip.frame.half.x - TOUCH),
            ahead,
            y: self.land.terrain.top(strip.frame.at),
            speed: TOUCH_SPEED.min(c.approach_speed()),
        })
    }

    /// Flies to a place behind the runway from which it can go straight down, and waits there for its turn.
    fn return_home(&mut self, c: &mut Craft) -> Plan {
        let speed = c.approach_speed();
        // Room to turn onto the line of the runway and to go down from the usual height.
        let far = (380.0 + 1.6 * speed / c.def.turn).min(1500.0);
        let home = self.home(c);
        let link = home
            .and_then(|h| self.fields.spot(h.id))
            .and_then(|s| s.link);
        if let Some(link) = link
            && c.flight.strip != Some(link.strip)
            && let Some(strip) = self.fields.strip(link.strip)
        {
            let along = same::from_angle(strip.frame.angle) * (strip.frame.half.x + far);
            let ends = [1.0, -1.0].map(|way| c.at.distance(strip.frame.at - along * way));
            strip.join(if ends[0] <= ends[1] { 1.0 } else { -1.0 });
            c.flight.strip = Some(link.strip);
        }
        let Some((home, field)) = home.and_then(|h| Some((h, self.field(h, c)?))) else {
            // No place for it: it waits over its runway, or where it was sent last.
            c.flight.home = None;
            let own = self.fields.strips.iter();
            let own = own.filter(|s| s.owner == c.unit.owner).map(|s| s.frame.at);
            let near = own.min_by(|a, b| {
                let far = |p: &Vec2| p.distance_squared(c.at);
                far(a).total_cmp(&far(b))
            });
            let around = near.unwrap_or(c.order.goal);
            return c.circle(around, c.radius(c.def.speed), c.def.speed);
        };
        let fix = field.touch - field.ahead * far;
        let radius = c.radius(speed);
        let distance = c.at.distance(fix);
        let back = -(c.at - field.touch).dot(field.ahead);
        let aside = (c.at - field.touch).perp_dot(field.ahead).abs();
        let behind = back > far - 100.0 && back < far * 2.5 && aside < 200.0;
        if distance < radius * 1.7 || behind {
            let tick = self.tick;
            let straight = c.ahead().dot(field.ahead) > 0.3;
            let strip = link.and_then(|l| self.fields.strip(l.strip));
            let clear = if let Some(strip) = strip {
                if straight {
                    let left = c.at.distance(field.touch) / speed * TICKS;
                    strip.clear_for(IN, tick, left as u32)
                } else {
                    strip.asks[IN] += 1;
                    false
                }
            } else {
                let deck = self.fields.decks.iter_mut().find(|d| d.id == home.id);
                straight && deck.is_some_and(|d| d.clear(tick))
            };
            if clear {
                (c.flight.phase, c.flight.cleared) = (Phase::Approach, true);
                return self.approach(c);
            }
        }
        let pace = if distance > 1500.0 {
            c.def.speed
        } else {
            speed
        };
        c.circle(fix, radius, pace)
    }

    fn approach(&mut self, c: &mut Craft) -> Plan {
        let field = c.flight.home.and_then(|h| Some((h, self.field(h, c)?)));
        let called = c.flight.duty == Duty::Go && !is_spent(c.def, c.gun, c.order.mode);
        let Some((home, field)) = field.filter(|_| !called) else {
            c.take_off();
            return self.cruise(c);
        };
        let from = c.at - field.touch;
        let left = -from.dot(field.ahead);
        let aside = field.ahead.perp_dot(from);
        let y = self.land.terrain.top(c.at) + *c.height;
        let off = aside.abs() > 25.0 || c.ahead().dot(field.ahead) < 0.9;
        if (left < 100.0 && off) || left < -40.0 {
            // Missed: once more from the start.
            (c.flight.phase, c.flight.cleared) = (Phase::Fly, false);
            return self.cruise(c);
        }
        let touches = left < 5.0 && y - field.y < 0.8;
        if touches {
            *c.height = 0.0;
            if self.fields.deck(home.id).is_some() {
                c.park();
                return self.parked(c);
            }
            c.flight.phase = Phase::Brake;
            return self.brake(c);
        }
        // Onto the line of the runway the more directly the farther it is beside it.
        let inward = (aside / 160.0).same_atan().clamp(-BANK, BANK);
        let run = left.max(0.0);
        let glide = if run < FLARE {
            GLIDE * run * run * (2.0 * FLARE - run) / (FLARE * FLARE)
        } else {
            GLIDE * run
        };
        let fast = c.approach_speed();
        Plan::Wing {
            way: same::from_angle(-inward).rotate(field.ahead),
            speed: field.speed.lerp(fast, (run / 700.0).min(1.0)),
            slow: SLOW,
            level: Level::Sea(
                (field.y + glide).min(y.max(field.y + 60.0)),
                (glide * 0.5).min(12.0),
            ),
        }
    }

    fn brake(&mut self, c: &mut Craft) -> Plan {
        let strip = c.flight.strip.and_then(|s| self.fields.strip(s));
        let Some(strip) = strip else {
            c.park();
            return c.stand();
        };
        let (way, middle) = (strip.ahead(), strip.frame.at);
        let left = strip.frame.half.x - super::airfield::END - (c.at - middle).dot(way);
        if left < 1.0 {
            let f = &mut *c.flight;
            (f.phase, f.leg, f.cleared) = (Phase::In, 0, false);
            return self.taxi(c);
        }
        Plan::Run {
            middle,
            way,
            speed: TAXI.min(8.0 + left),
            push: BRAKE,
            climbs: false,
        }
    }

    fn hover(&mut self, c: &mut Craft) -> Plan {
        self.begin(c);
        match c.flight.phase {
            Phase::Parked => self.landed(c),
            Phase::Up => {
                if *c.height >= LIFTED {
                    c.flight.phase = Phase::Fly;
                    return self.hover_on(c);
                }
                Plan::Rise
            }
            Phase::Down => self.descend(c),
            _ => self.hover_on(c),
        }
    }

    fn landed(&mut self, c: &mut Craft) -> Plan {
        let place = c.flight.home.and_then(|h| {
            let deck = self.fields.deck(h.id)?;
            Some((deck.place(h.slot), deck.angle, deck.height))
        });
        let supply = self.fields.supply(c.unit.owner, c.at);
        let supplied =
            place.is_some() || supply.is_some_and(|s| s.near(c.at).distance(c.at) < SUPPLY);
        if supplied {
            let loaded = rearm(c.def, c.gun, c.flight);
            match c.flight.duty {
                Duty::Home { back: false } => c.flight.duty = Duty::Rest,
                Duty::Home { back: true } if loaded => c.flight.duty = Duty::Go,
                Duty::Go if is_spent(c.def, c.gun, c.order.mode) => {
                    c.flight.duty = Duty::Home { back: true };
                }
                _ => {}
            }
        }
        let leaves = match c.flight.duty {
            Duty::Rest => false,
            Duty::Home { .. } if supplied => false,
            Duty::Home { back } => {
                let somewhere = supply.is_some() || self.home(c).is_some();
                if !somewhere {
                    c.flight.duty = if back { Duty::Go } else { Duty::Rest };
                }
                somewhere
            }
            Duty::Go => {
                let there = c.route.arrived || c.at.distance(c.order.goal) < 2.0;
                c.route.arrived |= there;
                if there && c.order.mode == Mode::Move && !self.has_been_away(c) {
                    c.flight.duty = Duty::Rest;
                }
                !there || self.prey.is_some() || self.has_been_away(c)
            }
        };
        // Somebody has built on the place where it stands: it lands again beside that.
        let look = (self.tick + c.id.index_u32()).is_multiple_of(LOOK_EVERY);
        let rests = c.flight.duty == Duty::Rest && c.flight.home.is_none();
        let buried = look && rests && self.map.blocked(c.at);
        if buried {
            (c.order.goal, c.route.arrived, c.flight.duty) = (c.at, true, Duty::Go);
        }
        if leaves || buried {
            *c.height = std::mem::take(&mut c.flight.deck);
            (c.flight.phase, c.flight.wait, c.flight.home) = (Phase::Up, 0, None);
            return Plan::Rise;
        }
        match place {
            Some((at, face, height)) => {
                c.flight.deck = height;
                Plan::Aboard { at, face }
            }
            None => c.stand(),
        }
    }

    /// It was somewhere else to get ammunition and has to return to its place.
    fn has_been_away(&self, c: &Craft) -> bool {
        // The nearest dry ground may be as far as this from its goal.
        c.route.arrived && c.at.distance(c.order.goal) > 60.0 + c.order.reach
    }

    /// Where it can set down for ammunition: a place, whether that moves, and how high it is.
    fn pad(&mut self, c: &mut Craft) -> Option<(Vec2, Vec2, f32)> {
        if let Some(home) = self.home(c) {
            if let Some(deck) = self.fields.deck(home.id) {
                return Some((deck.place(home.slot), deck.velocity, deck.height));
            }
            return Some((self.fields.spot(home.id)?.frame.at, Vec2::ZERO, 0.0));
        }
        // All taken: beside one of them, each in another direction.
        let frame = self.fields.supply(c.unit.owner, c.at)?;
        let angle = c.id.index_u32() as f32 * 2.399_963;
        let far = frame.half.length() + c.def.radius + 8.0;
        let beside = frame.at + same::from_angle(angle) * far;
        let free = self.map.nearest_free(beside, None, 40)?;
        Some((free, Vec2::ZERO, 0.0))
    }

    /// Dry ground at the place it was sent to.
    fn ground(&self, c: &Craft) -> Option<Vec2> {
        let goal = self.goal(c);
        self.map.nearest_free(goal, None, 40)
    }

    fn hover_on(&mut self, c: &mut Craft) -> Plan {
        c.flight.phase = Phase::Fly;
        let waits = c.order.mode != Mode::Move || c.route.arrived;
        if c.flight.duty == Duty::Go
            && waits
            && is_spent(c.def, c.gun, c.order.mode)
            && (self.fields.supply(c.unit.owner, c.at).is_some() || self.home(c).is_some())
        {
            c.flight.duty = Duty::Home { back: true };
        }
        let altitude = c.flight.altitude;
        // It comes down on a slope towards the place where it lands.
        let at = c.at;
        let slope = |to: Vec2| Level::Ground(altitude.min(ABOVE + 0.2 * at.distance(to)));
        let still = c.velocity.length();
        if c.flight.duty != Duty::Go {
            let Some((to, carried, _)) = self.pad(c) else {
                c.flight.duty = Duty::Go;
                return hold(c);
            };
            let level = slope(to);
            if c.at.distance(to) < 3.0 && (still - carried.length()).abs() < 5.0 {
                c.flight.phase = Phase::Down;
            }
            return Plan::Rotor {
                to,
                carried,
                speed: c.def.speed,
                face: None,
                level,
            };
        }
        c.flight.home = None;
        if let Some(prey) = self.prey
            && c.flight.station != NO_STATION
        {
            c.flight.wait = 0;
            return hover_attack(c, &prey);
        }
        let goal = self.goal(c);
        let mut level = Level::Ground(altitude);
        let mut to = goal;
        if c.at.distance(goal) < 200.0 + 5.0 * altitude {
            let lands = c.order.mode == Mode::Move || c.flight.wait > PATIENCE;
            let ground = self.ground(c).filter(|_| lands);
            if let Some(place) = ground {
                (to, level) = (place, slope(place));
            } else if lands && c.unit.kind.hauls() {
                // It cannot land on a rig, but take its load with a winch.
                level = Level::Ground(altitude.min(WINCH + 0.2 * c.at.distance(goal)));
            }
            if c.at.distance(to) < 2.0 && still < 3.0 {
                c.route.arrived = true;
                c.flight.wait = c.flight.wait.saturating_add(1);
                if ground.is_some() {
                    c.flight.phase = Phase::Down;
                }
            }
        }
        Plan::Rotor {
            to,
            carried: Vec2::ZERO,
            speed: c.def.speed,
            face: None,
            level,
        }
    }

    fn descend(&mut self, c: &mut Craft) -> Plan {
        let goes = c.flight.duty == Duty::Go;
        if goes && (!c.route.arrived || (self.prey.is_some() && c.flight.station != NO_STATION)) {
            return self.hover_on(c);
        }
        let place = if goes {
            self.ground(c).map(|p| (p, Vec2::ZERO, 0.0))
        } else {
            self.pad(c)
        };
        let Some((to, carried, floor)) = place else {
            return self.hover_on(c);
        };
        if c.at.distance(to) > 12.0 {
            return self.hover_on(c);
        }
        if *c.height <= floor + 0.05 {
            c.park();
            c.flight.deck = floor;
            if goes && c.order.mode == Mode::Move {
                c.flight.duty = Duty::Rest;
            }
            return self.landed(c);
        }
        Plan::Sink { to, carried, floor }
    }
}

/// Straight over the place where men are to jump, and slowly while they do.
fn drop_over(c: &Craft, place: Vec2, jumping: bool) -> Plan {
    let to = place - c.at;
    let distance = to.length().max(1.0);
    let ahead = c.ahead();
    // What is close beside it, it only reaches after it has flown away from it.
    let beside = distance < 2.2 * c.radius(c.def.speed) && ahead.dot(to) < 0.9 * distance;
    let slowly = distance < 900.0 && !beside;
    Plan::Wing {
        way: if jumping || beside {
            ahead
        } else {
            to / distance
        },
        speed: c.def.speed * if slowly { SLOWLY } else { 1.0 },
        slow: SLOW,
        level: Level::Ground(c.flight.altitude),
    }
}

fn hold(c: &Craft) -> Plan {
    Plan::Rotor {
        to: c.at,
        carried: Vec2::ZERO,
        speed: c.def.speed,
        face: None,
        level: Level::Ground(c.flight.altitude),
    }
}

/// Stops where its weapon reaches the target and looks at it.
fn hover_attack(c: &Craft, prey: &Prey) -> Plan {
    let weapon = c.def.weapons[c.flight.station as usize];
    let def = weapon.with(c.gun.ammo[c.flight.station as usize]);
    let range = reach(def, c.flight.altitude.min(*c.height + 1.0));
    let to = prey.at - c.at;
    let distance = to.length().max(1.0);
    let place = if distance > range * 0.8 {
        prey.at - to / distance * range * 0.75
    } else {
        c.at
    };
    Plan::Rotor {
        to: place,
        carried: Vec2::ZERO,
        speed: c.def.speed,
        face: (distance < range * 1.3).then(|| to.same_to_angle()),
        level: Level::Ground(c.flight.altitude),
    }
}

/// One pass after the other: towards the target, away before it gets too close, and back again.
fn attack(c: &mut Craft, prey: &Prey) -> Plan {
    let slot = c.flight.station as usize;
    let weapon = c.def.weapons[slot];
    let to = prey.at - c.at;
    let distance = to.length().max(1.0);
    let ahead = c.ahead();
    let turning = c.def.speed * SLOW_ATTACK / c.def.turn;
    let range = reach(weapon.with(c.gun.ammo[slot]), *c.height);
    let strafes = weapon.def().pass == Pass::Strafe && !prey.flies;
    let closest = if strafes || range < 400.0 {
        TOO_CLOSE
    } else if prey.flies {
        200.0
    } else {
        (range * 0.4).clamp(TOO_CLOSE, 600.0)
    };
    let altitude = c.flight.altitude;
    if c.flight.away == 0 {
        // A target beside it that it cannot turn to: it has to get away first.
        let beside = ahead.dot(to) < 0.5 * distance && distance < 2.2 * turning;
        let fired = c.gun.reload[slot] > 40 && distance < range * 0.7;
        if distance < closest || beside || fired {
            c.flight.away = if strafes { AWAY } else { 2 * AWAY };
        }
    }
    if c.flight.away > 0 {
        c.flight.away -= 1;
        let turns = !strafes && distance > turning && ahead.dot(to) > 0.0;
        return Plan::Wing {
            way: if turns { -to / distance } else { ahead },
            speed: c.def.speed,
            slow: SLOW_ATTACK,
            level: Level::Ground(altitude),
        };
    }
    let lead = prey.at + prey.velocity * (distance / c.def.speed).min(2.0) - c.at;
    Plan::Wing {
        way: lead.try_normalize().unwrap_or(ahead),
        speed: c.def.speed,
        slow: SLOW_ATTACK,
        level: if prey.flies {
            Level::Sea(prey.y, LOW)
        } else if strafes && distance < 1500.0 {
            Level::Ground(altitude.min(LOW))
        } else {
            Level::Ground(altitude)
        },
    }
}

/// One aircraft while it moves.
struct Mover<'a> {
    land: &'a Land,
    def: &'static UnitDef,
    at: Vec2,
    height: f32,
    body: f32,
    velocity: Vec2,
    flight: &'a Flight,
}

impl Mover<'_> {
    fn step(&self, plan: &Plan) -> Moved {
        let top = |p: Vec2| self.land.terrain.top(p);
        let ahead = same::from_angle(self.body);
        let hovers = self.def.hovers();
        let y = top(self.at) + self.height;
        let mut m = Moved {
            at: self.at,
            height: 0.0,
            body: self.body,
            velocity: Vec2::ZERO,
            speed: 0.0,
            climb: 0.0,
            tilt: self.flight.tilt,
        };
        let mut lean = Vec2::ZERO;
        match *plan {
            Plan::Stand { face } => m.body = turn(self.body, face, 0.5 * TAXI_TURN * DT),
            Plan::Aboard { at, face } => {
                (m.at, m.body) = (at, turn(self.body, face, TAXI_TURN * DT));
            }
            Plan::Taxi { to } => {
                let way = to - self.at;
                let distance = way.length().max(1e-3);
                m.body = turn(self.body, way.same_to_angle(), TAXI_TURN * DT);
                // Slowly around corners.
                let straight = (ahead.dot(way) / distance).max(0.0).powi(3);
                let wish = (TAXI * straight).min(4.0 + 1.5 * distance).max(1.0);
                m.speed = wish.min(self.flight.speed + 30.0 * DT);
                let step = way / distance * (m.speed * DT).min(distance);
                (m.at, m.velocity) = (self.at + step, step / DT);
            }
            Plan::Run {
                middle,
                way,
                speed,
                push,
                climbs,
            } => {
                let change = speed - self.flight.speed;
                m.speed = self.flight.speed + change.clamp(-push * DT, push * DT);
                m.velocity = way * m.speed;
                let across = way.perp() * (self.at - middle).dot(way.perp());
                m.at = self.at + m.velocity * DT - across * 0.15;
                m.body = turn(self.body, way.same_to_angle(), DT);
                if climbs {
                    m.climb = (self.flight.climb + 40.0 * DT).min(m.speed * START_SLOPE);
                    m.height = (y + m.climb * DT - top(m.at)).max(0.0);
                    lean.y = 0.20;
                }
            }
            Plan::Wing {
                way,
                speed,
                slow,
                level,
            } => {
                let straight = ahead.dot(way).max(0.0);
                let wish = speed * (slow + (1.0 - slow) * straight);
                let change = wish - self.flight.speed;
                m.speed = self.flight.speed + change.clamp(-PUSH * DT, PUSH * DT);
                m.body = turn(self.body, way.same_to_angle(), self.def.turn * DT);
                let turned = turn(0.0, m.body - self.body, PI) / (self.def.turn * DT);
                m.velocity = same::from_angle(m.body) * m.speed;
                m.at = self.at + m.velocity * DT;
                let fastest = [FALL.min(m.speed * 0.5), CLIMB.min(m.speed * STEEPEST)];
                (m.height, m.climb) = self.follow(&m, level, y, fastest);
                lean = vec2(
                    turned.clamp(-1.0, 1.0) * BANK,
                    m.climb.same_atan2(m.speed.max(60.0)).clamp(-0.55, 0.55),
                );
            }
            Plan::Rotor {
                to,
                carried,
                speed,
                face,
                level,
            } => {
                let pushed = self.hover(&mut m, to, carried, speed, face);
                (m.height, m.climb) = self.follow(&m, level, y, [HOVER_FALL, HOVER_CLIMB]);
                lean = self.hang(m.velocity, pushed);
            }
            Plan::Rise => {
                m.climb = (self.flight.climb + 30.0 * DT).clamp(0.0, LIFT);
                m.height = self.height + m.climb * DT;
            }
            Plan::Sink { to, carried, floor } => {
                let pushed = self.hover(&mut m, to, carried, SINK, None);
                let above = y - top(m.at) - floor;
                m.climb = -(2.0 + above * 0.6).clamp(2.0, SINK);
                m.height = floor + (above + m.climb * DT).max(0.0);
                lean = self.hang(m.velocity, pushed);
            }
        }
        let fast = if hovers { [1.2, 0.9] } else { [2.2, 1.5] };
        let fast = Vec2::from(fast) * DT;
        m.tilt += (lean - m.tilt).clamp(-fast, fast);
        // Out over the edge of the map only as far as a turn takes.
        let size = self.land.terrain.size();
        let edge = if hovers { 0.0 } else { 2000.0 };
        m.at = m.at.clamp(Vec2::splat(-edge), size + edge);
        m
    }

    /// Height above the ground at the new place, and how fast it changes.
    fn follow(&self, m: &Moved, level: Level, y: f32, fastest: [f32; 2]) -> (f32, f32) {
        /// Seconds between two looks ahead, and the slope at which it can get over what it sees there.
        const LOOK: f32 = 0.6;
        const SLOPE: f32 = 0.3;
        let top = |p: Vec2| self.land.terrain.top(p);
        let here = top(m.at);
        match level {
            Level::Ground(height) => {
                let mut highest = here;
                if !self.land.terrain.is_level() {
                    let far = m.velocity.length() * LOOK;
                    for i in 1..=8 {
                        let ground = top(m.at + m.velocity * LOOK * i as f32);
                        highest = highest.max(ground - far * i as f32 * SLOPE);
                    }
                }
                let wish = (highest + height - y) / LOOK;
                let wish = wish.clamp(-fastest[0], fastest[1]);
                let climb = self.flight.climb + (wish - self.flight.climb) * 0.15;
                ((y + climb * DT - here).max(self.height.min(8.0)), climb)
            }
            Level::Sea(wish, least) => {
                let wish = wish.max(here + least);
                let step = (wish - y).clamp(-fastest[0] * DT, fastest[1] * DT);
                ((y + step - here).max(0.0), step / DT)
            }
        }
    }

    /// Flies to a place so that it stops exactly there. Returns how hard it pushed.
    fn hover(&self, m: &mut Moved, to: Vec2, carried: Vec2, speed: f32, face: Option<f32>) -> Vec2 {
        let way = to - self.at;
        let distance = way.length();
        let ahead = way.normalize_or_zero();
        let brake = 0.85 * HOVER_PUSH;
        let ease = 0.5 * brake;
        let stop = (2.0 * brake * distance + ease * ease).sqrt() - ease;
        let mut wish = speed.min(stop).min(distance / DT);
        if face.is_none() && distance > 60.0 {
            // Nose first.
            wish *= 0.2 + 0.8 * same::from_angle(self.body).dot(ahead).max(0.0);
        }
        let push = ahead * wish + carried - self.velocity;
        let push = push.clamp_length_max(HOVER_PUSH * DT);
        m.velocity = self.velocity + push;
        m.at = self.at + m.velocity * DT;
        m.speed = m.velocity.length();
        let face = face.or((distance > 15.0).then(|| way.same_to_angle()));
        let nimble = 1.0 - 0.6 * (m.speed / self.def.speed).min(1.0);
        m.body = turn(
            self.body,
            face.unwrap_or(self.body),
            self.def.turn * nimble * DT,
        );
        push / DT
    }

    /// How a craft that hovers leans: forward when it is fast, and to where it pushes.
    fn hang(&self, velocity: Vec2, push: Vec2) -> Vec2 {
        let turned = |v: Vec2| same::from_angle(-self.body).rotate(v);
        let (velocity, push) = (turned(velocity) / self.def.speed, turned(push) / HOVER_PUSH);
        vec2(
            (push.y * HOVER_BANK).clamp(-HOVER_BANK, HOVER_BANK),
            (-0.14 * velocity.x - 0.16 * push.x).clamp(-0.35, 0.35),
        )
    }
}

/// Chooses what each aircraft flies at and with which weapon, and removes drones that have spent themselves.
pub fn pick(
    nav: Res<Nav>,
    sight: Res<Sight>,
    relations: Res<Relations>,
    entities: &Entities,
    sky: Res<Sky>,
    mut units: Query<(
        Entity,
        &Unit,
        &Pos,
        &Height,
        &Order,
        &Route,
        &mut Gun,
        &mut Flight,
    )>,
) {
    if sky.rows.is_empty() {
        return;
    }
    let Some((id, unit, at, height, order, route, mut gun, mut flight)) =
        units.contiguous_iter_mut().unwrap().next()
    else {
        return;
    };
    let gun = gun.bypass_change_detection();
    let flight = flight.bypass_change_detection();
    let look = |row: &u32| -> Option<(u32, Option<Target>, u8, bool)> {
        let r = *row as usize;
        let (gun, f, def) = (&gun[r], &flight[r], unit[r].kind.def());
        if !(nav.tick + id[r].index_u32()).is_multiple_of(LOOK_EVERY) {
            return None;
        }
        let nothing = Some((*row, None, NO_STATION, false));
        let up = matches!(f.phase, Phase::Fly | Phase::Up | Phase::Down);
        let waits = def.hovers() && f.phase == Phase::Parked;
        if f.duty != Duty::Go || !(up || waits) || !unit[r].kind.fights() {
            return nothing;
        }
        if let Some(prey) = gun.prey {
            let (layer, armor) = match prey {
                Target::Unit(prey) => {
                    let t = row_of(entities, id, prey)?;
                    let def = unit[t].kind.def();
                    (def.layer_at(height[t].now), def.armor)
                }
                Target::Building(_) => (layer::GROUND, Armor::Structure),
            };
            let slot = station(def, gun, layer, armor, true);
            let empty = slot.is_none() && station(def, gun, layer, armor, false).is_some();
            return Some((*row, None, slot.map_or(NO_STATION, |s| s as u8), empty));
        }
        let (from, far) = match order[r].mode {
            Mode::Move if !route[r].arrived || def.hovers() => return nothing,
            Mode::Move => (order[r].goal, GUARD),
            _ if def.hovers() => (at[r].0, def.range * 1.15),
            _ => (at[r].0, COMMIT),
        };
        let owner = unit[r].owner as usize;
        let enemies = relations.enemies(unit[r].owner);
        let friends = relations.friends[owner];
        let ready = || {
            let armed = def.armed().enumerate();
            armed
                .filter(|(i, w)| gun.rounds[*i] > 0 && !w.is_manual())
                .map(|(i, w)| (i, w.with(gun.ammo[i])))
        };
        for (slot, weapon) in ready() {
            let best = sight.best(&Search {
                from,
                def: weapon,
                range: far,
                enemies,
                friends,
                free: &|_| true,
            });
            if let Some(spot) = best {
                let target = Target::Unit(id[spot.row as usize]);
                return Some((*row, Some(target), slot as u8, false));
            }
        }
        let bomb = ready().find(|(_, w)| {
            w.hits & layer::GROUND != 0 && w.warhead.worth()[Armor::Structure as usize] > 0.0
        });
        if let Some((slot, _)) = bomb
            && sight.any_built(from, far, enemies)
        {
            let standing = sight.standing.iter().filter(|b| {
                enemies >> b.owner & 1 != 0 && b.seen & friends != 0 && !b.kind.is_wall()
            });
            let nearest = standing
                .map(|b| (b.near(from).distance(from), b.id))
                .filter(|b| b.0 < far)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, id)) = nearest {
                return Some((*row, Some(Target::Building(id)), slot as u8, false));
            }
        }
        nothing
    };
    let mut found: Vec<_> = Vec::new();
    found.par_extend(sky.rows.par_iter().with_min_len(16).filter_map(look));
    for (row, mark, slot, empty) in found {
        let (gun, f) = (&mut gun[row as usize], &mut flight[row as usize]);
        (gun.mark, f.station) = (mark, slot);
        if empty {
            f.duty = Duty::Home { back: true };
        }
    }
    for row in &sky.rows {
        let r = *row as usize;
        // It goes down with its ship.
        if flight[r].deck > 0.0 && flight[r].home.is_none() {
            sight.damage[r].fetch_add(i32::MAX / 2, Relaxed);
        }
        // It is a weapon itself.
        if unit[r].kind.def().chassis == Chassis::LoiterDrone && height[r].now > 2.0 {
            let def = unit[r].kind.def();
            let fired = def
                .armed()
                .zip(gun[r].rounds)
                .any(|(w, n)| n < full(def, w));
            if fired {
                sight.damage[r].fetch_add(i32::MAX / 2, Relaxed);
            }
        }
    }
}

/// A flock of aircraft goes to a place: those that hover side by side, planes on circles next to each other.
pub fn send(
    at: &[Pos],
    unit: &[Unit],
    order: &mut [Order],
    route: &mut [Route],
    gun: &mut [Gun],
    rows: &[usize],
    to: Order,
) {
    let middle = rows.iter().map(|r| at[*r].0).sum::<Vec2>() / rows.len() as f32;
    let front = (to.goal - middle).try_normalize().unwrap_or(-Vec2::Y);
    let (hover, planes): (Vec<usize>, Vec<usize>) =
        rows.iter().partition(|r| unit[**r].kind.def().hovers());
    for (mut group, gap, least) in [(hover, 3.0, 0.0), (planes, 15.0, 40.0)] {
        let widest = group.iter().map(|r| unit[*r].kind.def().radius);
        let pitch = (2.0 * widest.fold(0.0, f32::max) + gap).max(least);
        let (places, columns) = block(to.goal, front, group.len(), pitch, None);
        let along = |r: usize| -(at[r].0 - middle).dot(front);
        let across = |r: usize| (at[r].0 - middle).dot(front.perp());
        group.sort_by(|a, b| along(*a).total_cmp(&along(*b)).then(a.cmp(b)));
        for line in group.chunks_mut(columns) {
            line.sort_by(|a, b| across(*a).total_cmp(&across(*b)).then(a.cmp(b)));
        }
        for (r, goal) in group.into_iter().zip(places) {
            order[r] = Order { goal, ..to };
            route[r] = Route::NEW;
            gun[r].prey = None;
            if to.mode == Mode::Move {
                (gun[r].mark, gun[r].targets) = (None, [None; SLOTS]);
            }
        }
    }
}
