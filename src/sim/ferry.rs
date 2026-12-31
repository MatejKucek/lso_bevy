//! "Go there by transport" (`Ferry.cs`, `RallyFerry.cs`): free ships, trucks and helicopters of the side come for
//! those who have such an order, carry them to where they shall go and drive back. Whoever finds none waits for
//! the next one. Carriers can also stay at a factory and take what it makes to its rally point.

use super::Owners;
use super::air::Flight;
use super::airfield::Airfields;
use super::orders::{Ordered, Party};
use super::transport::{self, Lift, Passenger, needs, takes};
use super::travel::Mode;
use super::units::{TICKS, UnitKind};
use super::work::{Task, Work};
use super::{Building, Sea, Unit};
use crate::nav::{Nav, NavMap};
use bevy::ecs::entity::{Entities, EntityHashMap, EntityHashSet};
use bevy::math::{IVec2, Vec2};
use bevy::prelude::*;
use std::collections::HashMap;

/// Somebody who shall be taken somewhere.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Ride {
    pub guest: Entity,
    pub owner: u8,
    pub goal: Vec2,
    pub carrier: Option<Entity>,
    /// Comes out of this factory and is only taken by those who wait there, or else walks.
    factory: Option<Entity>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub enum Leg {
    /// Waits until everybody is in.
    Loading,
    Going,
    Back,
}

/// A carrier on its way for others.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Trip {
    pub carrier: Entity,
    pub owner: u8,
    pub goal: Vec2,
    pub leg: Leg,
    home: Vec2,
    /// Tick in which it leaves without the others.
    until: u32,
    /// The player had sent it where it was, so that it does not go back to work.
    held: bool,
    /// Where it waits for others afterwards.
    factory: Option<Entity>,
    tries: u8,
}

/// A carrier that stays at a factory.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Crew {
    pub carrier: Entity,
    pub factory: Entity,
    pub owner: u8,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Job {
    /// These go there by transport.
    Go {
        owner: u8,
        units: Vec<Entity>,
        goal: Vec2,
    },
    /// These take what the factory makes to its rally point.
    Crew {
        owner: u8,
        units: Vec<Entity>,
        factory: Entity,
    },
}

#[derive(Resource, Default, Clone, serde::Serialize)]
pub struct Ferries {
    pub rides: Vec<Ride>,
    pub trips: Vec<Trip>,
    pub crews: Vec<Crew>,
}

const EVERY: u32 = 5;
/// Units for which a carrier is looked for at once.
const AT_ONCE: usize = 1000;
/// Ticks between two searches for a carrier.
const SEARCH: u32 = 20;
/// Ticks a carrier waits for its passengers once it is there, and at a factory for more of them.
const PATIENCE: u32 = 900;
const FILL: u32 = 1200;
/// Those whose goals are this close to each other ride together.
const SAME: f32 = 90.0;
/// What a factory makes walks to a rally point that is closer than this.
const WALK: f32 = 500.0;
/// A carrier of a factory takes somebody if it is this close to its place, and otherwise drives back.
const PICK_UP: f32 = 250.0;
const SETTLED: f32 = 100.0;
/// How far from the factory they wait.
const ASIDE: f32 = 40.0;

impl Ferries {
    fn is_empty(&self) -> bool {
        self.rides.is_empty() && self.trips.is_empty() && self.crews.is_empty()
    }

    /// These have got other orders. Those who are on their way to a carrier wait for another one.
    pub fn forget(&mut self, who: &[Entity]) {
        if self.is_empty() || who.is_empty() {
            return;
        }
        let who: EntityHashSet = who.iter().copied().collect();
        self.rides.retain(|r| !who.contains(&r.guest));
        self.trips.retain(|t| !who.contains(&t.carrier));
        self.crews.retain(|c| !who.contains(&c.carrier));
        for ride in &mut self.rides {
            ride.carrier = ride.carrier.filter(|c| !who.contains(c));
        }
    }

    /// Returns those who can ride.
    pub fn go(
        &mut self,
        owner: u8,
        who: &[Entity],
        goal: Vec2,
        units: &Query<Ordered>,
    ) -> Vec<Entity> {
        let kind = |id: &Entity| {
            let unit = units.get(*id).ok()?.1;
            (unit.owner == owner && unit.kind.walks()).then_some(unit.kind)
        };
        // Trucks among men are there to take them along.
        let people = who.iter().filter_map(kind).any(UnitKind::is_person);
        let own = |id: &Entity| kind(id).is_some_and(|k| !(people && serves(k)));
        let guests: Vec<Entity> = who.iter().copied().filter(own).collect();
        self.rides.extend(guests.iter().map(|guest| Ride {
            guest: *guest,
            owner,
            goal,
            carrier: None,
            factory: None,
        }));
        guests
    }

    pub fn crew(&mut self, owner: u8, who: &[Entity], factory: Entity, units: &Query<Ordered>) {
        let can = |id: &&Entity| {
            units
                .get(**id)
                .is_ok_and(|u| u.1.owner == owner && serves(u.1.kind))
        };
        self.crews.extend(who.iter().filter(can).map(|id| Crew {
            carrier: *id,
            factory,
            owner,
        }));
    }

    /// A factory has made this unit and sent it to its rally point.
    pub fn born(&mut self, factory: Entity, owner: u8, guest: Entity, way: (Vec2, Vec2)) {
        if way.0.distance(way.1) > WALK && self.crews.iter().any(|c| c.factory == factory) {
            self.rides.push(Ride {
                guest,
                owner,
                goal: way.1,
                carrier: None,
                factory: Some(factory),
            });
        }
    }
}

/// Carries others and nothing else, and needs no runway.
pub fn serves(kind: UnitKind) -> bool {
    kind.def().seats > 0 && !kind.fights() && !kind.needs_runway()
}

/// A carrier that is free, or still waits for others with the same goal.
struct Free {
    id: Entity,
    kind: UnitKind,
    owner: u8,
    at: Vec2,
    region: Option<u32>,
    room: u16,
    /// Where those who are to ride with it want to go.
    goal: Option<Vec2>,
    factory: Option<Entity>,
    held: bool,
}

pub fn run(
    mut ferries: ResMut<Ferries>,
    party: Party,
    (nav, sea, fields, entities): (Res<Nav>, Res<Sea>, Res<Airfields>, &Entities),
    mut lift: ResMut<Lift>,
    mut units: Query<Ordered>,
    mut works: Query<&mut Work>,
    mut flights: Query<&mut Flight>,
    passengers: Query<&Passenger>,
    everybody: Query<(Entity, &Unit)>,
    buildings: Query<&Building>,
) {
    let tick = party.tick();
    if ferries.is_empty() || !tick.is_multiple_of(EVERY) {
        return;
    }
    let Ferries {
        rides,
        trips,
        crews,
    } = &mut *ferries;
    let (land, water) = (&*nav.map, &*sea.0.map);

    rides.retain_mut(|ride| {
        if let Ok(inside) = passengers.get(ride.guest) {
            // Its carrier has been sent somewhere else with it.
            return ride.carrier == Some(inside.carrier);
        }
        units.contains(ride.guest)
    });
    crews.retain(|c| {
        let stands = |b: &Building| b.owner == c.owner && b.kind.is_factory();
        units.contains(c.carrier) && buildings.get(c.factory).is_ok_and(stands)
    });

    let mut riders = by_carrier(rides);
    let expected: EntityHashMap<Entity> = lift.expected().iter().copied().collect();

    // Those who are on their way.
    let mut done = Vec::new();
    let mut delivered = Vec::new();
    for trip in trips.iter_mut() {
        let Ok((at, unit, _, route, _)) = units.get(trip.carrier) else {
            done.push(trip.carrier);
            continue;
        };
        let (at, kind, arrived) = (at.0, unit.kind, route.arrived || route.no_way);
        let loaded = lift.load(trip.carrier).map_or(0, |l| l.seats);
        let mut waits = 0;
        match trip.leg {
            Leg::Loading => {
                let own = riders.get(&trip.carrier).map_or(&[][..], |own| own);
                for i in own {
                    let ride = &mut rides[*i];
                    if passengers.contains(ride.guest) {
                        continue;
                    }
                    if expected.get(&ride.guest) == Some(&trip.carrier) {
                        waits += 1;
                    } else {
                        ride.carrier = None;
                    }
                }
                let late = tick >= trip.until;
                if loaded == 0 && (waits == 0 || late) {
                    // Whoever is still on foot waits for another trip, and does not get into a carrier that has none.
                    for i in own {
                        let ride = &mut rides[*i];
                        if ride.carrier.take().is_some() {
                            lift.forget(&[ride.guest]);
                        }
                    }
                    trip.leg = Leg::Back;
                } else if late || (waits == 0 && (trip.factory.is_none() || loaded >= full(kind))) {
                    for i in own {
                        let ride = &mut rides[*i];
                        if ride.carrier.is_some() && !passengers.contains(ride.guest) {
                            lift.forget(&[ride.guest]);
                            ride.carrier = None;
                        }
                    }
                    trip.leg = Leg::Going;
                    bring(&mut lift, &party, &mut units, trip, kind, land);
                }
            }
            Leg::Going if loaded == 0 => {
                delivered.push(trip.carrier);
                trip.leg = Leg::Back;
            }
            Leg::Going => {
                // Nobody could get out there.
                if arrived && !lift.lands(trip.carrier) {
                    trip.tries += 1;
                    if trip.tries > 3 {
                        delivered.push(trip.carrier);
                        done.push(trip.carrier);
                    } else {
                        bring(&mut lift, &party, &mut units, trip, kind, land);
                    }
                }
            }
            Leg::Back => {}
        }
        if trip.leg == Leg::Back && loaded == 0 {
            done.push(trip.carrier);
            let crewed = crews.iter().any(|c| c.carrier == trip.carrier);
            if !crewed && !trip.held {
                // Somebody at home will have something to carry for it.
                if let Ok(mut work) = works.get_mut(trip.carrier) {
                    work.resume(None);
                }
            }
            if !crewed && at.distance(trip.home) > SETTLED {
                party.go(&mut units, &[trip.carrier], trip.home, Mode::Move);
            }
        }
    }
    trips.retain(|t| !done.contains(&t.carrier));
    if !delivered.is_empty() {
        rides.retain(|r| r.carrier.is_none_or(|c| !delivered.contains(&c)));
        // The others have moved up.
        riders = by_carrier(rides);
    }

    // The crews of factories drive back to their places.
    if tick.is_multiple_of(SEARCH) {
        for crew in crews.iter() {
            let Ok(factory) = buildings.get(crew.factory) else {
                continue;
            };
            let Ok((at, _, order, route, _)) = units.get(crew.carrier) else {
                continue;
            };
            let place = post(factory);
            let bound = if route.arrived { at.0 } else { order.goal };
            let busy = trips.iter().any(|t| t.carrier == crew.carrier);
            if !busy && lift.load(crew.carrier).is_none() && bound.distance(place) > SETTLED {
                let there = land.nearest_free(place, None, 60).unwrap_or(place);
                party.go(&mut units, &[crew.carrier], there, Mode::Move);
            }
        }
    }

    // Those who wait for a carrier; whoever comes out of a factory does not wait long.
    let mut waiting: Vec<usize> = (0..rides.len())
        .filter(|i| rides[*i].carrier.is_none())
        .filter(|i| rides[*i].factory.is_some() || tick.is_multiple_of(SEARCH))
        .collect();
    if waiting.is_empty() {
        return;
    }
    // The others come later; those who have been looked at go to the end of the list.
    waiting.truncate(AT_ONCE);
    let sides = waiting
        .iter()
        .fold(0 as Owners, |all, i| all | 1 << rides[*i].owner);
    let guests: EntityHashSet = rides.iter().map(|r| r.guest).collect();
    let mut free: Vec<Free> = Vec::new();
    // Kinds of carriers each side has at all.
    let mut fleet: Vec<(u8, UnitKind)> = Vec::new();
    for (id, unit) in &everybody {
        if sides >> unit.owner & 1 == 0 || !serves(unit.kind) {
            continue;
        }
        if !fleet.contains(&(unit.owner, unit.kind)) {
            fleet.push((unit.owner, unit.kind));
        }
        if guests.contains(&id) {
            continue;
        }
        let (Ok((at, _, _, route, _)), Ok(work)) = (units.get(id), works.get(id)) else {
            continue;
        };
        let trip = trips.iter().find(|t| t.carrier == id);
        let crew = crews.iter().find(|c| c.carrier == id);
        let held = work.task == Task::Held;
        let seats = u16::from(unit.kind.def().seats);
        let near = |c: &Crew| {
            let place = buildings.get(c.factory).map(post);
            place.is_ok_and(|p| p.distance(at.0) < PICK_UP)
        };
        let (room, goal) = match trip {
            Some(t) if t.leg == Leg::Loading => {
                let mine = riders.get(&id).map_or(&[][..], |own| own).iter();
                let mine = mine.map(|i| &rides[*i]).filter(|r| r.carrier == Some(id));
                let taken = mine.map(|r| match units.get(r.guest) {
                    Ok(guest) => needs(guest.1.kind),
                    Err(_) => 0,
                });
                let inside = lift.load(id).map_or(0, |l| l.seats);
                (
                    seats.saturating_sub(inside + taken.sum::<u16>()),
                    Some(t.goal),
                )
            }
            Some(_) => continue,
            None if lift.load(id).is_some() => continue,
            // A carrier that hauls goods goes on with it, and so does one that the player has sent somewhere.
            None if crew.is_none() && (!(held || work.task == Task::Idle) || !route.arrived) => {
                continue;
            }
            None if crew.is_some_and(|c| !near(c)) => continue,
            None => (seats, None),
        };
        free.push(Free {
            id,
            kind: unit.kind,
            owner: unit.owner,
            at: at.0,
            region: if unit.kind.sails() { water } else { land }.region(at.0),
            room,
            goal,
            factory: crew.map(|c| c.factory),
            held,
        });
    }

    // Whoever is found by several goes with the one that has him there first.
    let mut taken: EntityHashMap<Vec<Entity>> = EntityHashMap::default();
    let mut order: Vec<Entity> = Vec::new();
    let mut shores: Shores = HashMap::new();
    let mut walkers: Vec<(Vec2, Vec<Entity>)> = Vec::new();
    let mut looked = vec![false; rides.len()];
    for i in waiting.drain(..) {
        looked[i] = true;
        let ride = rides[i];
        let Ok((at, guest, ..)) = units.get(ride.guest) else {
            continue;
        };
        let (at, kind) = (at.0, guest.kind);
        let region = land.region(at);
        let walks = region.is_some() && region == land.region(ride.goal);
        let mut seconds = |f: &Free| {
            let fits = f.owner == ride.owner
                && f.factory == ride.factory
                && takes(f.kind, kind)
                && f.room >= needs(kind)
                && f.goal.is_none_or(|g| g.distance(ride.goal) < SAME);
            let mut gets_there = || {
                if f.kind.flies() {
                    true
                } else if f.kind.sails() {
                    let mut near = |p| near_water(&mut shores, water, p, f.region);
                    near(at) && near(ride.goal)
                } else {
                    walks && f.region == region
                }
            };
            let far = f.at.distance(at) + at.distance(ride.goal);
            (fits && gets_there()).then(|| far / f.kind.def().speed)
        };
        let best = (0..free.len())
            .filter_map(|n| Some((seconds(&free[n])?, n)))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(free[a.1].id.cmp(&free[b.1].id)));
        let Some((_, n)) = best else {
            if walks && ride.factory.is_some() {
                // It is on its way already.
                rides[i].guest = Entity::PLACEHOLDER;
            } else {
                // From now on anybody may come for it.
                rides[i].factory = None;
                let ever = |c: &(u8, UnitKind)| c.0 == ride.owner && takes(c.1, kind);
                if walks && !fleet.iter().any(ever) {
                    match walkers.iter_mut().find(|w| w.0 == ride.goal) {
                        Some(others) => others.1.push(ride.guest),
                        None => walkers.push((ride.goal, vec![ride.guest])),
                    }
                    rides[i].guest = Entity::PLACEHOLDER;
                }
            }
            continue;
        };
        let carrier = &mut free[n];
        carrier.room -= needs(kind);
        rides[i].carrier = Some(carrier.id);
        if carrier.goal.is_none() {
            carrier.goal = Some(ride.goal);
            let drive = carrier.at.distance(at) / carrier.kind.def().speed * TICKS * 1.5;
            let patience = if ride.factory.is_some() {
                FILL
            } else {
                PATIENCE
            };
            trips.push(Trip {
                carrier: carrier.id,
                owner: ride.owner,
                goal: ride.goal,
                leg: Leg::Loading,
                home: carrier.at,
                until: tick + patience + drive as u32,
                held: carrier.held,
                factory: ride.factory,
                tries: 0,
            });
            if let Ok(mut work) = works.get_mut(carrier.id) {
                work.hold();
            }
        }
        if !taken.contains_key(&carrier.id) {
            order.push(carrier.id);
        }
        taken.entry(carrier.id).or_default().push(ride.guest);
        if carrier.room == 0 {
            free.swap_remove(n);
        }
    }
    for (goal, who) in walkers {
        party.go(&mut units, &who, goal, Mode::Move);
    }
    let mut looked = looked.into_iter();
    let (last, first): (Vec<Ride>, Vec<Ride>) = rides
        .drain(..)
        .partition(|r| looked.next() == Some(true) && r.carrier.is_none());
    rides.extend(first.into_iter().chain(last));
    rides.retain(|r| r.guest != Entity::PLACEHOLDER);
    for carrier in order {
        let ways = (&mut flights, &*fields);
        let who = &taken[&carrier];
        transport::board(
            &mut lift, land, water, entities, &mut units, ways, who, carrier,
        );
    }
}

/// The rides of each carrier, by their place in the list. The map is only asked, never gone through.
fn by_carrier(rides: &[Ride]) -> EntityHashMap<Vec<usize>> {
    let mut riders: EntityHashMap<Vec<usize>> = EntityHashMap::default();
    for (i, ride) in rides.iter().enumerate() {
        if let Some(carrier) = ride.carrier {
            riders.entry(carrier).or_default().push(i);
        }
    }
    riders
}

/// Whether a ship of this part of the sea gets near a place, for squares of the land.
type Shores = HashMap<(Option<u32>, IVec2), bool>;

/// As far as ships look for a place to take somebody in. Looks at a point every few metres, as this may be asked for
/// many who are far away from any water.
fn near_water(shores: &mut Shores, water: &NavMap, p: Vec2, region: Option<u32>) -> bool {
    const FAR: i32 = 1000;
    const SQUARE: f32 = 64.0;
    let Some(own) = region else {
        return false;
    };
    let square = (p / SQUARE).floor().as_ivec2();
    let shore = shores.entry((region, square));
    *shore.or_insert_with(|| water.is_near(p, own, FAR, 8))
}

/// Seats from which on nobody else is waited for.
fn full(kind: UnitKind) -> u16 {
    u16::from(kind.def().seats)
}

/// Where the carriers of a factory wait: at the side that faces its rally point.
fn post(factory: &Building) -> Vec2 {
    let wall = factory.nearest(factory.rally);
    wall + (factory.rally - factory.at).normalize_or(Vec2::Y) * ASIDE
}

/// Sends the carrier to the goal, where everybody gets out.
fn bring(
    lift: &mut Lift,
    party: &Party,
    units: &mut Query<Ordered>,
    trip: &Trip,
    kind: UnitKind,
    land: &NavMap,
) {
    transport::unload(lift, &[trip.carrier], trip.goal);
    // A helicopter only lets them out where there is land.
    let goal = if kind.flies() {
        land.nearest_free(trip.goal, None, 1000)
    } else {
        None
    };
    party.go(
        units,
        &[trip.carrier],
        goal.unwrap_or(trip.goal),
        Mode::Move,
    );
}
