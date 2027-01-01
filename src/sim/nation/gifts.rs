//! Goods for an ally (`AllyGift`): a truck drives from the nearest own store that has a full load to one of his. If
//! the alliance ends on the way, or his store falls, it turns round and brings the load back.

use super::super::base::{self, NewUnit};
use super::super::buildings::BuildingKind;
use super::super::travel::{Mode, Order, Route};
use super::super::units::{Good, UnitKind};
use super::super::work::{Work, at_door, door, go};
use super::super::works::market::LOAD;
use super::super::works::mend::Standing;
use super::super::{Building, Health, Pos, Relations, Unit};
use super::relations::Stance;
use super::{Nations, News};
use crate::nav::{Nav, NavMap};
use crate::same::SameAngle;
use bevy::math::Vec2;
use bevy::prelude::*;

/// Trucks one side can have under way.
pub const MOST: usize = 8;
/// Ticks for unloading, those after which a truck is given up, and how often it looks for another way.
const HANDLE: u16 = 30;
const PATIENCE: u32 = 12_000;
const TRIES: u8 = 5;
/// Ticks more for each metre.
const SLOWLY: f32 = 5.0;

#[derive(serde::Serialize)]
pub struct Convoy {
    owner: u8,
    to: u8,
    good: Good,
    load: i32,
    pub truck: Entity,
    from: Entity,
    store: Entity,
    back: bool,
    goal: Vec2,
    wait: u16,
    left: u32,
    tries: u8,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Convoys(pub Vec<Convoy>);

impl Convoys {
    /// Sends a truck, if there is a full load, room for it and a way.
    pub fn send(
        &mut self,
        map: &NavMap,
        commands: &mut Commands,
        buildings: &mut Standing,
        (owner, to, good): (u8, u8, Good),
        health: Health,
    ) -> bool {
        let g = good as usize;
        if self.0.iter().filter(|c| c.owner == owner).count() >= MOST {
            return false;
        }
        let stores = |whose: u8| {
            let all = buildings.iter();
            all.filter(move |(_, b, _)| b.owner == whose && b.done && b.kind.stores())
        };
        let full = stores(owner).filter(|(_, b, _)| b.stock[g] >= LOAD);
        let Some((from, b, _)) = full.max_by_key(|(id, b, _)| (b.stock[g], *id)) else {
            return false;
        };
        let room = |b: &Building| b.kind.def().room[g] - b.stock[g] >= LOAD;
        let target = stores(to).filter(|(_, b, _)| room(b)).min_by(|x, y| {
            // A trade depot first.
            let far = |b: &Building| b.at.distance(at_of(from, buildings));
            let depot = |b: &Building| b.kind != BuildingKind::TradeDepot;
            depot(x.1)
                .cmp(&depot(y.1))
                .then(far(x.1).total_cmp(&far(y.1)))
        });
        let Some((store, target, _)) = target else {
            return false;
        };
        let radius = UnitKind::TRUCK.def().radius;
        let out = b.at + Vec2::new(0.0, b.reach().y + radius + 1.0);
        let Some(start) = map.nearest_free(out, None, 40) else {
            return false;
        };
        let Some(goal) = door(map, target, start, radius, self.0.len() as u32) else {
            return false;
        };
        let truck = commands
            .spawn(NewUnit {
                health,
                order: Order {
                    mode: Mode::Move,
                    goal,
                    reach: 6.0,
                },
                route: Route::NEW,
                work: Work::trading(good, LOAD),
                ..base::unit(
                    UnitKind::TRUCK,
                    owner,
                    start,
                    (goal - start).same_to_angle(),
                )
            })
            .id();
        if let Ok((_, mut b, _)) = buildings.get_mut(from) {
            b.stock[g] -= LOAD;
        }
        self.0.push(Convoy {
            owner,
            to,
            good,
            load: LOAD,
            truck,
            from,
            store,
            back: false,
            goal,
            wait: HANDLE,
            // There and back, and no way is straight.
            left: PATIENCE + (start.distance(goal) * 2.0 * SLOWLY) as u32,
            tries: 0,
        });
        true
    }
}

fn at_of(id: Entity, buildings: &Standing) -> Vec2 {
    buildings.get(id).map_or(Vec2::ZERO, |b| b.1.at)
}

/// Moves the trucks on.
pub fn drive(
    nav: Res<Nav>,
    mut commands: Commands,
    relations: Res<Relations>,
    mut convoys: ResMut<Convoys>,
    mut nations: ResMut<Nations>,
    mut buildings: Query<&mut Building>,
    mut units: Query<(&Pos, &Unit, &mut Order, &mut Route, &mut Work)>,
) {
    convoys.0.retain_mut(|c| {
        // Shot: everything on it is lost.
        let Ok((at, unit, mut order, mut route, mut work)) = units.get_mut(c.truck) else {
            return false;
        };
        let (p, radius) = (at.0, unit.kind.def().radius);
        c.left -= 1;
        let welcome = relations.stance(c.owner, c.to) == Stance::Allied;
        if !c.back && (!welcome || !buildings.contains(c.store)) {
            (c.back, c.tries, c.wait) = (true, 0, HANDLE);
        }
        let target = if c.back { c.from } else { c.store };
        let store = buildings.get_mut(target).ok();
        let Some(mut b) = store.filter(|_| c.left > 0 && c.tries <= TRIES) else {
            commands.entity(c.truck).despawn();
            return false;
        };
        let goal = if at_door(&b, p, radius) {
            if !route.arrived {
                order.goal = p;
                *route = Route::REST;
            }
            c.goal = order.goal;
            c.wait -= 1;
            if c.wait > 0 {
                return true;
            }
            let g = c.good as usize;
            // What there is no room for is lost.
            let taken = c.load.min(b.kind.def().room[g] - b.stock[g]).max(0);
            b.stock[g] += taken;
            if c.back {
                commands.entity(c.truck).despawn();
                return false;
            }
            let (by, good) = (c.owner, c.good);
            nations.tell(
                c.to,
                News::Goods {
                    by,
                    good,
                    amount: taken,
                },
            );
            (c.load, work.load) = (0, 0);
            (c.back, c.tries, c.wait) = (true, 0, 1);
            let home = buildings.get(c.from).ok();
            home.and_then(|b| door(&nav.map, b, p, radius, c.left))
        } else if route.arrived || order.goal != c.goal {
            c.tries += u8::from(route.arrived);
            door(&nav.map, &b, p, radius, c.left)
        } else {
            return true;
        };
        c.goal = goal.unwrap_or(p);
        go(&mut order, &mut route, goal);
        true
    });
}
