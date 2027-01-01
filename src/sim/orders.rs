//! What a player can tell his units to do. The opponent uses the same functions.

use super::air::{self, Flight};
use super::airfield::{self, Airfields};
use super::arms::{Act, Arsenal};
use super::base::{self, Rules};
use super::buildings::{BuildingKind, Site};
use super::designs::{self, Designs};
use super::economy::Economy;
use super::ferry::{self, Ferries};
use super::fight::Gun;
use super::frame::Frame;
use super::fronts::Fronts;
use super::groups::{self, Groups};
use super::layouts::Layouts;
use super::nation::{self, Nations, powers::Powers};
use super::operations::{self, Operations};
use super::orbital::{self, Orbit};
use super::outcome::Outcome;
use super::para::Jumps;
use super::pit::{self, Pit, Pits};
use super::plans::{self, Plans};
use super::rounds::Target;
use super::ships::Helm;
use super::transport::{self, Lift};
use super::travel::{Mode, Order, Route};
use super::units::{Domain, UnitKind};
use super::weapons::SLOTS;
use super::work::Work;
use super::works::{self, Job, territory::Territory};
use super::{Building, Events, Land, Pos, Relations, Sea, Unit, claims};
use crate::nav::{Nav, NavMap};
use bevy::ecs::entity::Entities;
use bevy::ecs::system::SystemParam;
use bevy::math::Vec2;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Command {
    /// Sends the units to `goal`, in a block that faces the way they go.
    Go {
        units: Vec<Entity>,
        goal: Vec2,
        mode: Mode,
    },
    /// Sends them into a line from one place to the other, which they face as they come.
    Line {
        units: Vec<Entity>,
        from: Vec2,
        to: Vec2,
        mode: Mode,
    },
    /// The same as `Go`, but after everything they have been told before.
    Later {
        units: Vec<Entity>,
        goal: Vec2,
        mode: Mode,
    },
    /// Between where they are and this place, again and again; `add` makes the way of those who patrol longer.
    Patrol {
        units: Vec<Entity>,
        at: Vec2,
        add: bool,
    },
    /// Stays with this unit and fights whoever comes near.
    Guard {
        units: Vec<Entity>,
        whom: Entity,
    },
    Stop {
        units: Vec<Entity>,
    },
    /// Workers and trucks look for something to do again; in the pit at this place, if there is one.
    Work {
        units: Vec<Entity>,
        at: Option<Vec2>,
    },
    /// Starts a building site, if the place is free and the owner can pay.
    Build {
        kind: BuildingKind,
        owner: u8,
        at: Vec2,
        /// Which way it is turned, from +x.
        angle: f32,
    },
    /// Workers may dig here.
    Pit {
        owner: u8,
        at: Vec2,
        radius: f32,
    },
    /// Adds units to what the owner's factories are to make.
    Make {
        owner: u8,
        kind: UnitKind,
        count: u32,
    },
    /// Takes the newest order for such a unit back.
    Cancel {
        owner: u8,
        kind: UnitKind,
    },
    /// Whether everything that has been made is ordered again.
    Repeat {
        owner: u8,
        on: bool,
    },
    /// Goes after a unit or a building until it is gone.
    Attack {
        units: Vec<Entity>,
        target: Target,
    },
    /// Those who fit get into the carrier, a unit with seats.
    Board {
        units: Vec<Entity>,
        carrier: Entity,
    },
    /// Carriers go there, or to the shore next to it, and let everybody out.
    Unload {
        units: Vec<Entity>,
        at: Vec2,
    },
    /// Submarines go under water or come up.
    Dive {
        units: Vec<Entity>,
        down: bool,
    },
    /// Gives up: everything the owner has blows up.
    Surrender {
        owner: u8,
    },
    /// Where a factory sends what it makes, or all of the owner's factories and those to come.
    Rally {
        owner: u8,
        building: Option<Entity>,
        at: Vec2,
    },
    /// How the units use their weapons.
    Arms {
        units: Vec<Entity>,
        act: Act,
    },
    /// Sends an ICBM from whichever carrier has one ready.
    Launch {
        owner: u8,
        at: Vec2,
    },
    /// Metres above the ground at which aircraft are to fly.
    Altitude {
        units: Vec<Entity>,
        height: f32,
    },
    /// Aircraft go home, or to a free place near this building or carrier, and stay there.
    Home {
        units: Vec<Entity>,
        near: Option<Entity>,
    },
    /// The men in these aircraft are to jump there.
    Drop {
        units: Vec<Entity>,
        at: Vec2,
    },
    /// Everything else about building and trade.
    Works(works::Job),
    /// Several buildings at once, by their number in `LAYOUTS`; each is paid when there is money.
    Layout {
        owner: u8,
        layout: u8,
        at: Vec2,
        angle: f32,
    },
    /// Attacks of several groups at once.
    Operation(operations::Job),
    /// Somebody else takes them there.
    Ferry(ferry::Job),
    /// Units a player puts together himself.
    Design(designs::Job),
    /// This factory makes nothing else from now on, or everything again.
    Only {
        owner: u8,
        building: Entity,
        kind: Option<UnitKind>,
    },
    /// Takes back what is still to come of the last layout of this kind.
    Unlayout {
        owner: u8,
        layout: u8,
    },
    /// Holds this line from now on.
    Front {
        owner: u8,
        units: Vec<Entity>,
        line: Vec<Vec2>,
    },
    /// Who belongs to which group.
    Group(groups::Job),
    /// Research, war and peace, gifts.
    Nation(nation::Job),
    /// Launch pads and satellites.
    Orbital(orbital::Job),
    /// Whoever played this side has left, and a machine goes on with it.
    TakeOver {
        owner: u8,
    },
}

impl Command {
    /// Those who get something else to do than before.
    fn who(&self) -> &[Entity] {
        match self {
            Command::Go { units, .. }
            | Command::Line { units, .. }
            | Command::Patrol {
                units, add: false, ..
            }
            | Command::Guard { units, .. }
            | Command::Stop { units }
            | Command::Work { units, .. }
            | Command::Board { units, .. }
            | Command::Unload { units, .. }
            | Command::Home { units, .. }
            | Command::Drop { units, .. }
            | Command::Front { units, .. }
            | Command::Operation(operations::Job::Draw { units, .. })
            | Command::Ferry(ferry::Job::Go { units, .. } | ferry::Job::Crew { units, .. })
            | Command::Attack { units, .. }
            | Command::Works(
                Job::Enter { units, .. } | Job::Man { units, .. } | Job::Trench { units, .. },
            ) => units,
            _ => &[],
        }
    }
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Inbox(pub Vec<Command>);

/// What it takes to send units somewhere.
#[derive(SystemParam)]
pub struct Party<'w> {
    nav: Res<'w, Nav>,
    sea: Res<'w, Sea>,
    entities: &'w Entities,
}

impl Party<'_> {
    pub fn tick(&self) -> u32 {
        self.nav.tick
    }

    pub fn go(&self, units: &mut Query<Ordered>, who: &[Entity], goal: Vec2, mode: Mode) {
        let maps = Maps {
            land: &self.nav.map,
            sea: &self.sea.0.map,
            entities: self.entities,
        };
        go(maps, units, who, goal, None, mode);
    }

    /// Sends each of them to a place of its own. Not for aircraft.
    pub fn station(
        &self,
        units: &mut Query<Ordered>,
        posts: &[(Entity, Vec2)],
        mode: Mode,
        reach: f32,
    ) {
        for (id, place) in posts {
            let Ok((at, unit, mut order, mut route, mut gun)) = units.get_mut(*id) else {
                continue;
            };
            let map = if unit.kind.sails() {
                &self.sea.0.map
            } else {
                &self.nav.map
            };
            let region = map.region(at.0);
            let goal = map
                .nearest_free(*place, region, 12)
                .or_else(|| map.nearest_free(*place, region, 400))
                .unwrap_or(*place);
            *order = Order { mode, goal, reach };
            *route = Route::NEW;
            gun.prey = None;
        }
    }
}

pub type Ordered = (
    &'static Pos,
    &'static Unit,
    &'static mut Order,
    &'static mut Route,
    &'static mut Gun,
);

pub fn obey(
    mut inbox: ResMut<Inbox>,
    mut commands: Commands,
    (mut nav, mut sea, mut land): (ResMut<Nav>, ResMut<Sea>, ResMut<Land>),
    entities: &Entities,
    mut economy: ResMut<Economy>,
    mut pits: ResMut<Pits>,
    (mut events, mut outcome): (ResMut<Events>, ResMut<Outcome>),
    (mut rules, nations, powers): (ResMut<Rules>, Res<Nations>, Res<Powers>),
    (mut plans, mut fronts, mut ferries, mut lift, mut jobs, mut affairs, mut orbit): (
        ResMut<Plans>,
        ResMut<Fronts>,
        ResMut<Ferries>,
        ResMut<Lift>,
        ResMut<works::Jobs>,
        ResMut<nation::Jobs>,
        ResMut<Orbit>,
    ),
    (territory, relations, mut groups, mut layouts, mut own, mut operations): (
        Res<Territory>,
        Res<Relations>,
        ResMut<Groups>,
        ResMut<Layouts>,
        ResMut<Designs>,
        ResMut<Operations>,
    ),
    mut units: Query<Ordered>,
    mut workers: Query<&mut Work>,
    mut helms: Query<&mut Helm>,
    mut buildings: Query<(Entity, &mut Building)>,
    mut flights: Query<&mut Flight>,
    (mut fields, mut jumps, mut arsenal): (ResMut<Airfields>, ResMut<Jumps>, Arsenal),
) {
    for command in inbox.0.drain(..) {
        plans.forget(command.who());
        fronts.forget(command.who());
        ferries.forget(command.who());
        lift.forget(command.who());
        jumps.forget(command.who());
        groups.forget(command.who());
        operations.forget(command.who(), &groups);
        arsenal.forget(command.who());
        let maps = Maps {
            land: &nav.map,
            sea: &sea.0.map,
            entities,
        };
        match command {
            Command::Go {
                units: who,
                goal,
                mode,
            } => {
                go(maps, &mut units, &who, goal, None, mode);
                hold(&mut workers, &who);
            }
            Command::Line {
                units: who,
                from,
                to,
                mode,
            } => {
                go(
                    maps,
                    &mut units,
                    &who,
                    (from + to) * 0.5,
                    Some(to - from),
                    mode,
                );
                hold(&mut workers, &who);
            }
            Command::Later {
                units: who,
                goal,
                mode,
            } => {
                let on_the_way = who.iter().find_map(|id| {
                    let (.., order, route, _) = units.get(*id).ok()?;
                    (!route.arrived).then_some(order.mode)
                });
                let now = on_the_way.and_then(|mode| {
                    let goals = who
                        .iter()
                        .filter_map(|id| Some(units.get(*id).ok()?.2.goal));
                    let (sum, count) = goals.fold((Vec2::ZERO, 0), |(s, n), g| (s + g, n + 1));
                    let at = sum / count.max(1) as f32;
                    (count > 0).then_some(plans::Stop { at, mode })
                });
                if plans.append(&who, plans::Stop { at: goal, mode }, now) {
                    go(maps, &mut units, &who, goal, None, mode);
                }
                hold(&mut workers, &who);
            }
            Command::Patrol {
                units: who,
                at,
                add,
            } => {
                let stop = |at| plans::Stop {
                    at,
                    mode: Mode::Attack,
                };
                if add && plans.is_walking(&who) {
                    plans.append(&who, stop(at), None);
                } else if let Some(here) = plans::middle(&units, &who) {
                    plans.patrol(&who, vec![stop(at), stop(here)]);
                    go(maps, &mut units, &who, at, None, Mode::Attack);
                }
                hold(&mut workers, &who);
            }
            Command::Guard { units: who, whom } => {
                let who: Vec<Entity> = who.into_iter().filter(|id| *id != whom).collect();
                if let Ok(at) = units.get(whom).map(|u| u.0.0) {
                    go(maps, &mut units, &who, at, None, Mode::Attack);
                    plans.guard(who, whom, at);
                }
            }
            Command::Board {
                units: who,
                carrier,
            } => {
                let (land, sea) = (&nav.map, &sea.0.map);
                transport::board(
                    &mut lift,
                    land,
                    sea,
                    entities,
                    &mut units,
                    (&mut flights, &fields),
                    &who,
                    carrier,
                );
                hold(&mut workers, &who);
                hold(&mut workers, &[carrier]);
            }
            Command::Unload { units: who, at } => {
                let loaded = transport::unload(&mut lift, &who, at);
                hold(&mut workers, &loaded);
                let flies = |id: &Entity| units.get(*id).is_ok_and(|u| u.1.kind.flies());
                let (flying, others): (Vec<_>, Vec<_>) = loaded.into_iter().partition(flies);
                go(maps, &mut units, &others, at, None, Mode::Move);
                // A helicopter only lets them out where there is land.
                let ground = nav.map.nearest_free(at, None, 1000).unwrap_or(at);
                go(maps, &mut units, &flying, ground, None, Mode::Move);
            }
            Command::Dive { units: who, down } => {
                for entity in who {
                    let deep = |u: &Unit| u.kind.def().domain == Domain::Deep;
                    if units.get(entity).is_ok_and(|u| deep(u.1))
                        && let Ok(mut helm) = helms.get_mut(entity)
                    {
                        helm.dives = down;
                    }
                }
            }
            Command::Attack { units: who, target } => {
                for entity in who {
                    let Ok((at, unit, mut order, mut route, mut gun)) = units.get_mut(entity)
                    else {
                        continue;
                    };
                    if !unit.kind.fights() {
                        continue;
                    }
                    gun.prey = Some(target);
                    *order = Order {
                        mode: Mode::Hunt,
                        goal: at.0,
                        reach: 20.0,
                    };
                    *route = Route::REST;
                }
            }
            Command::Work { units: who, at } => {
                let pit = at.and_then(|at| {
                    let inside = |p: &Pit| p.at.distance(at) < p.radius;
                    pits.0.iter().position(inside)
                });
                for entity in who {
                    if let Ok(mut work) = workers.get_mut(entity) {
                        work.resume(pit.map(|i| i as u16));
                    }
                }
            }
            Command::Stop { units: who } => {
                for entity in who {
                    if let Ok(mut work) = workers.get_mut(entity) {
                        work.hold();
                    }
                    if let Ok((at, _, mut order, mut route, mut gun)) = units.get_mut(entity) {
                        gun.prey = None;
                        *order = Order {
                            mode: Mode::Move,
                            goal: at.0,
                            reach: 0.0,
                        };
                        *route = Route::REST;
                    }
                    if let Ok(mut flight) = flights.get_mut(entity) {
                        flight.stop();
                    }
                }
            }
            Command::Build {
                kind,
                owner,
                at,
                angle,
            } => {
                let cost = &kind.def().cost;
                let (money, people) = powers.price(owner, cost.money, cost.people);
                let side = &mut economy.side[owner as usize];
                let frame = base::site(kind, at, angle);
                let flat = land.flat.iter().map(|f| f.1);
                let paved = flat.chain(fields.ways.iter().copied());
                let (ground, terrain) = ((&*nav.map, &*sea.0.map), &land.terrain);
                if nations.lacks_to_build(owner, kind).is_none()
                    && works::may_build(terrain, &territory, &relations, kind, owner, at)
                    && base::fits_turned(ground, terrain, &pits.0, paved, kind, frame)
                    && side.pay(money, people)
                {
                    let graded = if airfield::belongs(kind) {
                        airfield::level(&mut land, kind, frame)
                    } else {
                        let (min, max) = frame.bounds();
                        works::level::pad(&mut land, frame.at, (max - min) * 0.5)
                    };
                    let id =
                        base::put_up_turned(&mut commands, &mut land, kind, owner, frame, false);
                    let ashore = rules.rally[owner as usize];
                    // Ships gather on the water in front of the yard.
                    let afloat = base::water_beside(&sea.0.map, kind, at)
                        .filter(|_| kind.def().site == Site::Coast)
                        .map(|way| at + way * (kind.def().half.max_element() + 90.0));
                    if let Some(rally) = afloat.or(ashore) {
                        commands
                            .entity(id)
                            .entry::<Building>()
                            .and_modify(move |mut b| b.rally = rally);
                    }
                    let (min, max) = graded.unwrap_or(frame.bounds());
                    if !kind.is_flat() || graded.is_some() {
                        land.changed(&mut nav, min, max);
                    }
                    events.dug.extend(graded);
                    if !kind.is_flat() {
                        clear_site(&nav.map, &mut units, &frame, false);
                    }
                    if kind.def().site != Site::Land {
                        land.sea_changed(&mut sea, min, max);
                        clear_site(&sea.0.map, &mut units, &frame, true);
                    }
                }
            }
            Command::Pit { owner, at, radius } => {
                let radius = radius.clamp(pit::SMALLEST, pit::LARGEST);
                let standing = buildings.iter().map(|(_, b)| b.frame());
                if pit::fits(&nav.map, &land.terrain, &pits.0, standing, at, radius) {
                    pits.0.push(Pit::staked(owner, at, radius, &land.terrain));
                }
            }
            Command::Make { owner, kind, count } => {
                if nations.lacks_for(owner, kind).is_some() {
                    continue;
                }
                let queue = &mut economy.side[owner as usize].queue;
                let room = MOST_QUEUED.saturating_sub(queue.len());
                queue.extend(std::iter::repeat_n(kind, room.min(count as usize)));
            }
            Command::Cancel { owner, kind } => {
                let queue = &mut economy.side[owner as usize].queue;
                if let Some(i) = queue.iter().rposition(|k| *k == kind) {
                    queue.remove(i);
                }
            }
            Command::Arms { units: who, act } => {
                let busy = arsenal.carry_out(&who, act, &mut units);
                plans.forget(&busy);
                fronts.forget(&busy);
                ferries.forget(&busy);
                lift.forget(&busy);
                groups.forget(&busy);
                operations.forget(&busy, &groups);
                hold(&mut workers, &busy);
            }
            Command::Launch { owner, at } => arsenal.launch(owner, at),
            Command::Surrender { owner } => outcome.surrender(owner),
            Command::Repeat { owner, on } => economy.side[owner as usize].repeat = on,
            Command::Rally {
                owner,
                building,
                at,
            } => {
                for (id, mut b) in &mut buildings {
                    if b.owner == owner && building.is_none_or(|only| only == id) {
                        b.rally = at;
                    }
                }
                groups.starve(owner, building);
                if building.is_none() {
                    rules.rally[owner as usize] = Some(at);
                }
            }
            Command::Altitude { units: who, height } => {
                for entity in who {
                    if let Ok(mut flight) = flights.get_mut(entity) {
                        flight.altitude = height.clamp(air::LOWEST, air::HIGHEST);
                    }
                }
            }
            Command::Home { units: who, near } => {
                hold(&mut workers, &who);
                for entity in who {
                    let Ok((at, unit, mut order, mut route, mut gun)) = units.get_mut(entity)
                    else {
                        continue;
                    };
                    if !unit.kind.flies() {
                        continue;
                    }
                    let Ok(mut flight) = flights.get_mut(entity) else {
                        continue;
                    };
                    // It forgets what it was about.
                    (gun.prey, gun.mark) = (None, None);
                    (order.mode, order.goal) = (Mode::Move, at.0);
                    *route = Route::REST;
                    flight.go_home();
                    if let Some(place) = near.and_then(|id| fields.place_of(id)) {
                        fields.settle(entity, unit, &mut flight, place);
                    }
                }
            }
            Command::Drop { units: who, at } => {
                let full = who.into_iter().filter(|id| lift.load(*id).is_some());
                let planes: Vec<Entity> = full.collect();
                planes.iter().for_each(|id| jumps.order(*id, at));
                hold(&mut workers, &planes);
                go(maps, &mut units, &planes, at, None, Mode::Move);
            }
            Command::Works(job) => jobs.0.push(job),
            Command::Group(job) => groups.carry_out(job),
            Command::Layout {
                owner,
                layout,
                at,
                angle,
            } => layouts.order(owner, layout, at, angle),
            Command::Ferry(ferry::Job::Go {
                owner,
                units: who,
                goal,
            }) => {
                let riders = ferries.go(owner, &who, goal, &units);
                hold(&mut workers, &riders);
                for id in riders {
                    if let Ok((at, _, mut order, mut route, mut gun)) = units.get_mut(id) {
                        (gun.prey, order.goal, order.mode) = (None, at.0, Mode::Move);
                        *route = Route::REST;
                    }
                }
            }
            Command::Ferry(ferry::Job::Crew {
                owner,
                units: who,
                factory,
            }) => {
                ferries.crew(owner, &who, factory, &units);
                hold(&mut workers, &who);
            }
            Command::Operation(job) => {
                hold(&mut workers, job.who());
                operations.order(job);
            }
            Command::Design(job) => own.carry_out(job),
            Command::Only {
                owner,
                building,
                kind,
            } => {
                if let Ok((_, mut b)) = buildings.get_mut(building)
                    && b.owner == owner
                    && b.kind.is_factory()
                    && kind.is_none_or(|k| b.kind.can_make(k))
                {
                    b.only = kind;
                }
            }
            Command::Unlayout { owner, layout } => layouts.cancel(owner, layout),
            Command::Front {
                owner,
                units: who,
                line,
            } => {
                let group = groups.whole(owner, &who).map(|g| g.number);
                fronts.draw(owner, group, line, &who, &units);
                hold(&mut workers, &who);
            }
            Command::Nation(job) => affairs.0.push(job),
            Command::Orbital(job) => orbit.jobs.push(job),
            Command::TakeOver { owner } => {
                commands.queue(move |world: &mut World| claims::take_over(world, owner));
            }
        }
    }
}

/// Workers with an order of their own do not look for work.
fn hold(workers: &mut Query<&mut Work>, who: &[Entity]) {
    for id in who {
        if let Ok(mut work) = workers.get_mut(*id) {
            work.hold();
        }
    }
}

/// Units waiting to be made, for one side.
const MOST_QUEUED: usize = 200;

/// Whoever rests where a building goes up, or is on his way there, gets a place beside it: the one across the
/// nearest wall, as in a mirror, so that everybody gets his own. `sails` says whether the ships are meant, on their map, or all others.
fn clear_site(map: &NavMap, units: &mut Query<Ordered>, frame: &Frame, sails: bool) {
    let inside = |p: Vec2| frame.inner(p).abs().cmple(frame.half).all() && map.blocked(p);
    let beside = |p: Vec2| {
        let way = frame.inner(p);
        let gap = frame.half - way.abs();
        let out = (2.0 * gap + 0.5) * way.signum();
        let to = way
            + if gap.x < gap.y {
                Vec2::new(out.x, 0.0)
            } else {
                Vec2::new(0.0, out.y)
            };
        frame.outer(to)
    };
    for (place, unit, mut order, mut route, _) in units.iter_mut() {
        if unit.kind.sails() != sails || unit.kind.flies() {
            continue;
        }
        let rests = route.arrived && inside(place.0);
        if rests || inside(order.goal) {
            let from = if rests { place.0 } else { order.goal };
            let region = map.region(place.0);
            if let Some(free) = map.nearest_free(beside(from), region, 40) {
                order.goal = free;
                *route = if route.arrived {
                    Route::REST
                } else {
                    Route::NEW
                };
            }
        }
    }
}

/// The ways over land and over water, and who is where in the table of units.
#[derive(Clone, Copy)]
pub struct Maps<'a> {
    pub land: &'a NavMap,
    pub sea: &'a NavMap,
    pub entities: &'a Entities,
}

/// Sends the units there, ships over the water and all others over land; along a `line` through the goal, if there
/// is one.
fn go(
    maps: Maps,
    units: &mut Query<Ordered>,
    who: &[Entity],
    goal: Vec2,
    line: Option<Vec2>,
    mode: Mode,
) {
    let (mut ashore, mut afloat) = (Vec::new(), Vec::new());
    for id in who {
        if let Ok((_, unit, ..)) = units.get(*id)
            && let Ok(place) = maps.entities.get_spawned(*id)
        {
            let list = if unit.kind.sails() {
                &mut afloat
            } else {
                &mut ashore
            };
            list.push(place.table_row.index());
        }
    }
    arrange(maps.land, units, &ashore, goal, line, mode);
    arrange(maps.sea, units, &afloat, goal, line, mode);
}

/// Metres between people in a formation, and between the edges of bigger bodies and of ships.
const SPACING: f32 = 2.25;
const CLEARANCE: f32 = 0.5;
const SEA_ROOM: f32 = 10.0;
/// Bodies above this radius go in front, and ships above that one.
const BIG: f32 = 0.75;
const BIG_SHIP: f32 = 20.0;

/// How many of them stand side by side: twice as many as behind each other, or as many as fit into the line.
fn columns(count: usize, pitch: f32, width: Option<f32>) -> usize {
    let columns = match width {
        Some(width) => (width / pitch).floor() as usize + 1,
        None => (2.0 * count as f32).sqrt().round() as usize,
    };
    columns.clamp(1, count.max(1))
}

/// Places for `count` units around `middle`, twice as wide as deep, front row first.
pub(super) fn block(
    middle: Vec2,
    front: Vec2,
    count: usize,
    pitch: f32,
    width: Option<f32>,
) -> (Vec<Vec2>, usize) {
    let right = front.perp();
    let columns = columns(count, pitch, width);
    let rows = count.div_ceil(columns);
    let places = (0..count)
        .map(|i| {
            let (r, c) = (i / columns, i % columns);
            let across = c as f32 - (columns - 1) as f32 * 0.5;
            let along = (rows - 1) as f32 * 0.5 - r as f32;
            middle + (right * across + front * along) * pitch
        })
        .collect();
    (places, columns)
}

/// Gives every unit its place at `goal`: vehicles in front, people behind them, and each the place on its own
/// side of the formation, so that they do not walk through each other. All of them are ships, if `map` is the
/// sea, or none.
pub fn send(map: &NavMap, units: &mut Query<Ordered>, rows: &[usize], goal: Vec2, mode: Mode) {
    arrange(map, units, rows, goal, None, mode);
}

/// They look away from where they come from, along a line, if there is one.
fn arrange(
    map: &NavMap,
    units: &mut Query<Ordered>,
    rows: &[usize],
    goal: Vec2,
    line: Option<Vec2>,
    mode: Mode,
) {
    let Some((at, unit, mut order, mut route, mut gun)) =
        units.contiguous_iter_mut().unwrap().next()
    else {
        return;
    };
    let order = order.bypass_change_detection();
    let route = route.bypass_change_detection();
    let gun = gun.bypass_change_detection();
    let (flying, rows): (Vec<usize>, Vec<usize>) =
        rows.iter().partition(|r| unit[**r].kind.flies());
    if !flying.is_empty() {
        let to = Order {
            mode,
            goal,
            reach: 0.0,
        };
        air::send(at, unit, order, route, gun, &flying, to);
    }
    if rows.is_empty() {
        return;
    }
    let middle = rows.iter().map(|r| at[*r].0).sum::<Vec2>() / rows.len() as f32;
    let onward = (goal - middle).try_normalize().unwrap_or(-Vec2::Y);
    let front = match line.and_then(Vec2::try_normalize) {
        Some(along) => {
            let out = along.perp();
            if out.dot(onward) < 0.0 { -out } else { out }
        }
        None => onward,
    };
    let width = line.map(Vec2::length);

    let sails = unit[rows[0]].kind.sails();
    let (limit, clearance) = if sails {
        (BIG_SHIP, SEA_ROOM)
    } else {
        (BIG, CLEARANCE)
    };
    // How far around its place, and around the goal, a unit looks for free ground.
    let (near, far) = if sails { (40, 800) } else { (8, 400) };
    let (big, small): (Vec<usize>, Vec<usize>) = rows
        .iter()
        .partition(|r| unit[**r].kind.def().radius > limit);
    let pitch = |group: &[usize]| {
        let widest = group
            .iter()
            .map(|r| unit[*r].kind.def().radius)
            .fold(0.0, f32::max);
        SPACING.max(2.0 * widest + clearance)
    };
    let depth =
        |count: usize, pitch: f32| count.div_ceil(columns(count, pitch, width)) as f32 * pitch;
    let groups = [(&big, pitch(&big)), (&small, pitch(&small))];
    let deep = groups.map(|(g, p)| if g.is_empty() { 0.0 } else { depth(g.len(), p) });
    let reach = groups
        .iter()
        .map(|(g, p)| (g.len() as f32).sqrt() * p)
        .sum::<f32>()
        .max(3.0)
        .max(width.unwrap_or(0.0) * 0.5);
    let whole = deep[0] + deep[1];
    let centers = [
        goal + front * (whole - deep[0]) * 0.5,
        goal - front * (whole - deep[1]) * 0.5,
    ];

    // The nearest place to the goal that units from each part of the map can get to.
    let mut reachable: HashMap<u32, Option<Vec2>> = HashMap::default();
    for ((group, pitch), center) in groups.into_iter().zip(centers) {
        let (places, columns) = block(center, front, group.len(), pitch, width);
        let mut sorted = group.clone();
        sorted.sort_by(|a, b| {
            let key = |r: usize| -(at[r].0 - middle).dot(front);
            key(*a).total_cmp(&key(*b)).then(a.cmp(b))
        });
        for line in sorted.chunks_mut(columns) {
            line.sort_by(|a, b| {
                let key = |r: usize| (at[r].0 - middle).dot(front.perp());
                key(*a).total_cmp(&key(*b)).then(a.cmp(b))
            });
        }
        for (row, place) in sorted.into_iter().zip(places) {
            let own = map.region(at[row].0);
            let fallback = own.and_then(|region| {
                *reachable
                    .entry(region)
                    .or_insert_with(|| map.nearest_free(goal, Some(region), far))
            });
            let place = own
                .and_then(|region| map.nearest_free(place, Some(region), near))
                .or(fallback)
                .unwrap_or(goal);
            order[row] = Order {
                mode,
                goal: place,
                reach,
            };
            route[row] = Route::NEW;
            gun[row].prey = None;
            if mode == Mode::Move {
                gun[row].targets = [None; SLOTS];
            }
        }
    }
}
