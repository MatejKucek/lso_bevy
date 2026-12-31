//! People in bunkers (`Garrison.cs`). They stand on its roof behind the parapet, shoot as always, and nobody can
//! hit them there; but when the bunker falls, they die with it. Any other order brings them out again.

use super::super::orders::Ordered;
use super::super::travel::{Mode, Order, Route};
use super::super::{Building, Health, Height, Pos, Radius, Unit};
use crate::nav::{Nav, NavMap};
use bevy::math::Vec2;
use bevy::prelude::*;

/// What protects a unit.
#[derive(Component, Clone, Copy, Default, serde::Serialize)]
pub struct Shelter {
    /// In a bunker, where nobody can hit or push it.
    pub inside: bool,
    /// Up to this tick it is in a trench.
    pub covered: u32,
}

impl Shelter {
    /// What is left of a hit.
    pub fn soften(&self, damage: i32, tick: u32) -> i32 {
        if self.covered >= tick && damage > 0 {
            (damage + 1) / 2
        } else {
            damage
        }
    }
}

pub const ROOM: usize = 8;

#[derive(serde::Serialize)]
struct Guest {
    unit: Entity,
    post: Entity,
    slot: u8,
    /// Where it has been told to be. Anything else is a new order.
    goal: Vec2,
    inside: bool,
    leaves: bool,
}

/// Everybody who is in a bunker or on his way into one.
#[derive(Resource, Default, serde::Serialize)]
pub struct Posts(Vec<Guest>);

fn place(b: &Building, slot: u8) -> Vec2 {
    // All around the dome, where it is as high as the roof in the table of buildings.
    const RING: f32 = 5.0;
    const PLACES: [(f32, f32); ROOM] = [
        (-1.0, -1.0),
        (0.0, -1.0),
        (1.0, -1.0),
        (-1.0, 1.0),
        (0.0, 1.0),
        (1.0, 1.0),
        (-1.0, 0.0),
        (1.0, 0.0),
    ];
    let (x, y) = PLACES[slot as usize];
    b.at + Vec2::new(x, y).normalize() * RING
}

fn door(map: &NavMap, b: &Building, from: Vec2, region: Option<u32>) -> Vec2 {
    let wall = b.nearest(from);
    let out = wall + (from - b.at).normalize_or(Vec2::Y) * 1.2;
    map.nearest_free(out, region, 30).unwrap_or(from)
}

impl Posts {
    /// Sends the nearest of them in, as many as there is room for, and returns the others.
    pub fn send(
        &mut self,
        map: &NavMap,
        units: &mut Query<Ordered>,
        who: &[Entity],
        post: Entity,
        b: &Building,
    ) -> Vec<Entity> {
        self.0.retain(|g| !who.contains(&g.unit) || g.inside);
        let mut left: Vec<Entity> = Vec::new();
        let mut near: Vec<(f32, Entity)> = Vec::new();
        for id in who {
            match units.get(*id) {
                // Those who are in already stay there.
                Ok(_) if self.0.iter().any(|g| g.unit == *id && g.post == post) => {}
                Ok((at, unit, ..))
                    if unit.kind.is_person()
                        && unit.kind.fights()
                        && b.done
                        && b.kind.is_post()
                        && unit.owner == b.owner =>
                {
                    near.push((at.0.distance_squared(b.at), *id));
                }
                _ => left.push(*id),
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (_, id) in near {
            let taken = |slot: u8| self.0.iter().any(|g| g.post == post && g.slot == slot);
            let Some(slot) = (0..ROOM as u8).find(|s| !taken(*s)) else {
                left.push(id);
                continue;
            };
            let Ok((at, _, mut order, mut route, mut gun)) = units.get_mut(id) else {
                continue;
            };
            let goal = door(map, b, at.0, map.region(at.0));
            *order = Order {
                mode: Mode::Move,
                goal,
                reach: 6.0,
            };
            *route = Route::NEW;
            gun.prey = None;
            self.0.push(Guest {
                unit: id,
                post,
                slot,
                goal,
                inside: false,
                leaves: false,
            });
        }
        left
    }

    /// Everybody comes out of this one.
    pub fn empty(&mut self, post: Entity) {
        for guest in self.0.iter_mut().filter(|g| g.post == post) {
            guest.leaves = true;
        }
    }
}

type Body = (
    &'static mut Pos,
    &'static mut Height,
    &'static mut Radius,
    &'static mut Order,
    &'static mut Route,
    &'static mut Shelter,
    &'static mut Health,
    &'static Unit,
);

/// Lets people in at the door, and out again.
pub fn settle(
    nav: Res<Nav>,
    mut posts: ResMut<Posts>,
    mut units: Query<Body, Without<Building>>,
    mut buildings: Query<&mut Building>,
) {
    if posts.0.is_empty() {
        return;
    }
    posts.0.retain_mut(|guest| {
        let Ok((
            mut at,
            mut height,
            mut radius,
            mut order,
            mut route,
            mut shelter,
            mut health,
            unit,
        )) = units.get_mut(guest.unit)
        else {
            return false;
        };
        let post = buildings.get(guest.post).ok();
        if post.is_none() && guest.inside && !guest.leaves {
            health.0 = 0;
            return false;
        }
        let def = unit.kind.def();
        let elsewhere = order.goal != guest.goal;
        if !guest.inside {
            let Some(b) = post else { return false };
            if elsewhere || guest.leaves {
                return false;
            }
            if b.nearest(at.0).distance(at.0) > def.radius + 3.0 {
                // The crowd at the door has stopped it: once more, or not at all.
                if route.arrived {
                    if route.no_way {
                        return false;
                    }
                    *route = Route::NEW;
                }
                return true;
            }
            guest.inside = true;
            guest.goal = place(b, guest.slot);
            order.goal = guest.goal;
            *route = Route::REST;
            at.0 = guest.goal;
            height.now = b.kind.def().roof;
            radius.0 = 0.0;
            shelter.inside = true;
            return true;
        }
        if !elsewhere && !guest.leaves {
            return true;
        }
        let towards = if elsewhere { order.goal } else { at.0 };
        let out = match post {
            Some(b) => door(&nav.map, b, towards, None),
            None => nav.map.nearest_free(at.0, None, 40).unwrap_or(at.0),
        };
        at.0 = out;
        height.now = 0.0;
        radius.0 = def.radius;
        shelter.inside = false;
        if !elsewhere {
            order.goal = out;
            *route = Route::REST;
        }
        false
    });
    for mut b in buildings.iter_mut().filter(|b| b.kind.is_post()) {
        b.care.guests = 0;
    }
    for guest in posts.0.iter().filter(|g| g.inside) {
        if let Ok(mut b) = buildings.get_mut(guest.post) {
            b.care.guests += 1;
        }
    }
}
