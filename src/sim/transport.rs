//! Units that carry others: ships, trucks, IFVs and whatever else has seats. Ports the core of `Transport.cs`
//! and `TransportOrders.cs`.
//!
//! Whoever is aboard has none of the parts of a unit any more, so nobody sees, pushes or hits it. It stays the
//! same entity, and with that in the player's groups.

use super::air::{Duty, Flight, Phase};
use super::airfield::Airfields;
use super::arms::Arms;
use super::base::{self, NewUnit};
use super::fight::Gun;
use super::orders::{self, Ordered};
use super::travel::{Mode, Order, Route};
use super::units::{Class, Domain, UnitKind};
use super::weapons::SLOTS;
use super::work::Work;
use super::{Facing, Health, Height, OWNERS, Pos, Stats, Unit};
use crate::nav::{Nav, NavMap};
use crate::same::{self, SameAngle};
use bevy::ecs::entity::{Entities, EntityHashSet};
use bevy::math::Vec2;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// A unit that is aboard another one, with what it brings along.
#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Passenger {
    pub carrier: Entity,
    pub(super) unit: Unit,
    pub(super) health: Health,
    gun: Gun,
    arms: Arms,
}

/// What a carrier has aboard.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Load {
    pub carrier: Entity,
    owner: u8,
    /// Seats that are taken; vehicles need several.
    pub seats: u16,
    pub heads: u16,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Lift {
    /// Who is on his way into what.
    boarding: Vec<(Entity, Entity)>,
    /// Carriers on their way to where everybody gets out, and where those want to go then.
    landing: Vec<(Entity, Vec2)>,
    pub loads: Vec<Load>,
}

/// Metres between the edges of the two at which somebody gets in, and out.
const REACH: f32 = 18.0;
/// An aircraft lets nobody in or out above this height.
const GROUNDED: f32 = 2.0;

/// Seats this unit takes up in a carrier.
pub fn needs(kind: UnitKind) -> u16 {
    match kind.def().class {
        Class::Human => 1,
        Class::LightVehicle => 10,
        Class::MediumVehicle => 12,
        _ => 15,
    }
}

/// People ride on everything with seats, vehicles only on ships.
pub fn takes(carrier: UnitKind, guest: UnitKind) -> bool {
    let on_ship = carrier.def().domain == Domain::Water;
    carrier.def().seats > 0 && guest.walks() && (guest.is_person() || on_ship)
}

impl Lift {
    /// These have got other orders.
    pub fn forget(&mut self, who: &[Entity]) {
        if self.boarding.is_empty() && self.landing.is_empty() {
            return;
        }
        let who: EntityHashSet = who.iter().copied().collect();
        self.boarding.retain(|(guest, _)| !who.contains(guest));
        self.landing.retain(|(carrier, _)| !who.contains(carrier));
    }

    pub fn load(&self, carrier: Entity) -> Option<&Load> {
        self.loads.iter().find(|l| l.carrier == carrier)
    }

    /// Everybody who is on his way into a carrier, and into which.
    pub fn expected(&self) -> &[(Entity, Entity)] {
        &self.boarding
    }

    /// It is on its way to where everybody gets out.
    pub fn lands(&self, carrier: Entity) -> bool {
        self.landing.iter().any(|l| l.0 == carrier)
    }

    fn take_in(&mut self, carrier: Entity, owner: u8, guest: UnitKind) {
        let place = self.loads.iter().position(|l| l.carrier == carrier);
        let place = place.unwrap_or_else(|| {
            self.loads.push(Load {
                carrier,
                owner,
                seats: 0,
                heads: 0,
            });
            self.loads.len() - 1
        });
        self.loads[place].seats += needs(guest);
        self.loads[place].heads += 1;
    }

    /// This one has left on its way.
    pub fn let_out(&mut self, carrier: Entity, guest: &Passenger) {
        self.loads.retain_mut(|load| {
            if load.carrier == carrier {
                load.seats -= needs(guest.unit.kind);
                load.heads -= 1;
            }
            load.heads > 0
        });
    }
}

/// Puts people into a carrier right away.
pub fn fill(world: &mut World, carrier: Entity, kind: UnitKind, count: usize) {
    let owner = world.get::<Unit>(carrier).unwrap().owner;
    for _ in 0..count {
        let new = base::unit(kind, owner, Vec2::ZERO, 0.0);
        world.spawn(Passenger {
            carrier,
            unit: new.unit,
            health: new.health,
            gun: new.gun,
            arms: new.arms,
        });
        world.resource_mut::<Lift>().take_in(carrier, owner, kind);
    }
}

/// Everybody who fits walks to the carrier and gets in; the others only walk there. A ship that is where nobody
/// can reach it, or on its way there, comes to the shore. A helicopter that is in the air or somewhere else lands
/// beside them, and a plane goes home, where they meet it.
pub fn board(
    lift: &mut Lift,
    land: &NavMap,
    sea: &NavMap,
    entities: &Entities,
    units: &mut Query<Ordered>,
    (flights, fields): (&mut Query<&mut Flight>, &Airfields),
    who: &[Entity],
    carrier: Entity,
) {
    let Ok((at, boat, order, route, _)) = units.get(carrier) else {
        return;
    };
    let (at, boat, bound) = (at.0, *boat, (!route.arrived).then_some(order.goal));
    let lands = bound.is_some() && order.mode == Mode::Move;
    let mut guests: Vec<(f32, Entity, Vec2, UnitKind)> = who
        .iter()
        .filter(|id| **id != carrier)
        .filter_map(|id| {
            let (p, unit, ..) = units.get(*id).ok()?;
            (unit.owner == boat.owner).then_some((p.0.distance(at), *id, p.0, unit.kind))
        })
        .filter(|guest| guest.3.walks())
        .collect();
    if guests.is_empty() {
        return;
    }
    guests.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

    let def = boat.kind.def();
    let on_the_way = lift.boarding.iter().filter(|b| b.1 == carrier);
    let promised: u16 = on_the_way
        .filter_map(|b| units.get(b.0).ok())
        .map(|(_, unit, ..)| needs(unit.kind))
        .sum();
    let taken = lift.load(carrier).map_or(0, |l| l.seats) + promised;
    let mut room = u16::from(def.seats).saturating_sub(taken);
    for (_, id, _, kind) in &guests {
        if takes(boat.kind, *kind) && lift.load(*id).is_none() && needs(*kind) <= room {
            room -= needs(*kind);
            lift.boarding.push((*id, carrier));
        }
    }

    // Where they meet.
    let nearest = guests[0].2;
    let region = land.region(nearest);
    let mut meet = bound.unwrap_or(at);
    let reach = (def.radius + REACH) as i32;
    let apart = land.nearest_free(meet, region, reach).is_none();
    let middle = guests.iter().map(|g| g.2).sum::<Vec2>() / guests.len() as f32;
    let mut comes = None;
    if boat.kind.sails() && apart {
        comes = sea.nearest_free(middle, sea.region(at), 1000);
    } else if boat.kind.flies()
        && let Ok(mut flight) = flights.get_mut(carrier)
    {
        let parked = flight.phase == Phase::Parked;
        if def.hovers() {
            if apart || !(parked || lands) {
                comes = land.nearest_free(middle, region, 400);
            }
        } else if !parked || flight.duty == Duty::Go {
            flight.go_home();
            let home = flight.home.and_then(|home| fields.place_of(home.id));
            meet = home.unwrap_or(at);
            if let Ok((.., mut order, mut route, _)) = units.get_mut(carrier) {
                (order.mode, order.goal) = (Mode::Move, at);
                *route = Route::REST;
            }
        }
    }
    if let Some(place) = comes {
        meet = place;
        if let Ok((.., mut order, mut route, mut gun)) = units.get_mut(carrier) {
            (gun.prey, gun.mark) = (None, None);
            *order = Order {
                mode: Mode::Move,
                goal: place,
                reach: 10.0,
            };
            *route = Route::NEW;
        }
    }
    let meet = land.nearest_free(meet, region, 400).unwrap_or(meet);
    let rows: Vec<usize> = guests
        .iter()
        .filter_map(|g| Some(entities.get_spawned(g.1).ok()?.table_row.index()))
        .collect();
    orders::send(land, units, &rows, meet, Mode::Move);
}

/// Carriers that have somebody aboard go to `at`, or as close as they can, and let everybody out there. Who was
/// still on the way to them does not get in any more.
pub fn unload(lift: &mut Lift, who: &[Entity], at: Vec2) -> Vec<Entity> {
    let loaded: Vec<Entity> = who
        .iter()
        .copied()
        .filter(|id| lift.load(*id).is_some())
        .collect();
    lift.boarding.retain(|b| !loaded.contains(&b.1));
    lift.landing.extend(loaded.iter().map(|id| (*id, at)));
    loaded
}

/// Places around a point, each farther out than the one before.
fn spread(i: usize, pitch: f32) -> Vec2 {
    same::from_angle(i as f32 * 2.399963) * (i as f32).sqrt() * pitch * 0.62
}

/// Puts a passenger down at `at`; he goes on to `goal`.
pub fn set_down(
    commands: &mut Commands,
    id: Entity,
    guest: &Passenger,
    at: Vec2,
    goal: Vec2,
    height: Height,
) {
    let kind = guest.unit.kind;
    let mut work = Work::default();
    work.hold();
    let yaw = (goal - at).same_to_angle();
    // In two steps, so that all units stay in one table.
    commands.entity(id).remove::<Passenger>().insert(NewUnit {
        health: guest.health,
        gun: guest.gun,
        arms: guest.arms,
        height,
        work,
        order: Order {
            mode: Mode::Move,
            goal,
            reach: 12.0,
        },
        route: Route::NEW,
        ..base::unit(kind, guest.unit.owner, at, yaw)
    });
}

type Riding = (
    Entity,
    &'static Pos,
    &'static Unit,
    &'static Health,
    &'static Height,
    &'static Facing,
    &'static mut Order,
    &'static mut Route,
    &'static mut Gun,
    &'static Arms,
);

/// Lets people in and out, and takes those with it whose carrier is gone.
pub fn lift(
    mut commands: Commands,
    nav: Res<Nav>,
    mut lift: ResMut<Lift>,
    mut stats: ResMut<Stats>,
    mut units: Query<Riding>,
    passengers: Query<(Entity, &Passenger)>,
) {
    let lift = &mut *lift;
    if lift.boarding.is_empty() && lift.landing.is_empty() && lift.loads.is_empty() {
        return;
    }
    let map = &*nav.map;
    lift.loads.retain(|load| {
        let there = units.contains(load.carrier);
        if !there {
            for (id, guest) in &passengers {
                if guest.carrier == load.carrier {
                    commands.entity(id).despawn();
                }
            }
            stats.lost[load.owner as usize] += u32::from(load.heads);
        }
        there
    });

    let mut entered = Vec::new();
    lift.boarding.retain(|&(id, carrier)| {
        let Ok((_, at, boat, _, height, ..)) = units.get(carrier) else {
            return false;
        };
        let (at, boat, high) = (at.0, *boat, height.now > GROUNDED);
        let Ok((_, p, unit, health, _, _, mut order, mut route, gun, arms)) = units.get_mut(id)
        else {
            return false;
        };
        let far = p.0.distance(at) - boat.kind.def().radius - unit.kind.def().radius;
        if far > REACH || high {
            // It waits at a place from where the carrier has gone away.
            if route.arrived && !high && (nav.tick + id.index_u32()).is_multiple_of(20) {
                let place = map.nearest_free(at, map.region(p.0), 100);
                if let Some(goal) = place.filter(|goal| goal.distance(p.0) > 4.0) {
                    order.goal = goal;
                    *route = Route::NEW;
                }
            }
            return true;
        }
        let mut guest = Passenger {
            carrier,
            unit: *unit,
            health: *health,
            gun: *gun,
            arms: *arms,
        };
        (guest.gun.prey, guest.gun.targets) = (None, [None; SLOTS]);
        commands.entity(id).remove::<NewUnit>().insert(guest);
        entered.push((carrier, boat.owner, unit.kind));
        false
    });
    for (carrier, owner, kind) in entered {
        lift.take_in(carrier, owner, kind);
    }

    let mut landed: HashMap<Entity, (Vec2, Vec2)> = HashMap::default();
    lift.landing.retain(|&(carrier, at)| {
        let Ok((_, p, boat, _, height, _, _, route, ..)) = units.get(carrier) else {
            return false;
        };
        if !(route.arrived || route.no_way) || height.now > GROUNDED {
            return true;
        }
        let def = boat.kind.def();
        // A car lets them out in front of its bumper, a ship on the nearest land.
        let edge = if boat.kind.sails() {
            p.0
        } else {
            p.0 + (at - p.0).normalize_or(Vec2::X) * (def.radius + 1.0)
        };
        let region = map.region(p.0);
        if let Some(door) = map.nearest_free(edge, region, (def.radius + REACH) as i32) {
            landed.insert(carrier, (door, at));
        }
        false
    });
    if !landed.is_empty() {
        let mut out: HashMap<Entity, (u16, u16)> = HashMap::default();
        for (id, guest) in &passengers {
            let Some((door, at)) = landed.get(&guest.carrier) else {
                continue;
            };
            let (heads, seats) = out.entry(guest.carrier).or_default();
            let i = usize::from(*heads);
            let region = map.region(*door);
            let pitch = 2.0 * guest.unit.kind.def().radius + 1.2;
            let place = |middle: Vec2| map.nearest_free(middle + spread(i, pitch), region, 40);
            let spot = place(*door).unwrap_or(*door);
            // Whoever cannot get to where the player pointed stays on the shore.
            let goal = (map.region(*at) == region).then(|| place(*at)).flatten();
            let height = Height::default();
            set_down(&mut commands, id, guest, spot, goal.unwrap_or(spot), height);
            *heads += 1;
            *seats += needs(guest.unit.kind);
        }
        // Whoever has got in only just now is still there.
        lift.loads.retain_mut(|load| {
            let (heads, seats) = out.get(&load.carrier).copied().unwrap_or_default();
            load.heads -= heads;
            load.seats -= seats;
            load.heads > 0
        });
    }

    // Whoever is aboard still counts as one of the side's units.
    let mut aboard = [0; OWNERS];
    for load in &lift.loads {
        aboard[load.owner as usize] += u32::from(load.heads);
    }
    for (units, aboard) in stats.units.iter_mut().zip(aboard) {
        *units += aboard;
    }
}
