//! The houses of the towns, and the rubble of those that have fallen. The models of the C# version are stretched until
//! they fill the ground on which a house stands and are as high as it.

use super::mass::{Copy, Tint};
use super::things::{Catalog, Group, Place, Placed, Scenery};
use crate::game::Battle;
use crate::sim::city::House;
use crate::sim::scenario::Dice;
use crate::sim::terrain::Terrain;
use bevy::math::{vec2, vec3};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI};

/// Side of a piece in metres.
const SIDE: f32 = 256.0;

#[derive(Resource, Default)]
pub struct Town {
    /// How many houses of each piece have fallen.
    pieces: HashMap<IVec2, u32>,
    fallen: Option<u32>,
}

/// Puts up the houses, and again those of a piece in which one has fallen.
pub fn build(
    battle: Res<Battle>,
    catalog: Res<Catalog>,
    mut town: ResMut<Town>,
    mut scenery: ResMut<Scenery>,
) {
    let state = &battle.snapshot;
    if state.houses.is_empty() || town.fallen == Some(state.fallen) {
        return;
    }
    town.fallen = Some(state.fallen);
    let mut pieces: HashMap<IVec2, Vec<usize>> = HashMap::default();
    for (i, house) in state.houses.iter().enumerate() {
        let at = (house.frame.at / SIDE).floor().as_ivec2();
        pieces.entry(at).or_default().push(i);
    }
    for (at, houses) in pieces {
        let ruins = houses
            .iter()
            .filter(|i| state.houses[**i].health <= 0.0)
            .count() as u32;
        if town.pieces.insert(at, ruins) == Some(ruins) {
            continue;
        }
        let mut list = Vec::new();
        for i in houses {
            add(&mut list, &catalog, &battle.terrain, &state.houses[i], i);
        }
        scenery.0.insert(Place::House(at), Group::new(list));
    }
}

/// How a model is used: its names, the height of its roof without what stands on it, and the ground it is made for.
struct Style {
    names: [&'static str; 2],
    high: f32,
    ground: Vec2,
}

fn style(height: f32) -> Style {
    let (names, high, ground) = match height {
        h if h < 14.0 => (["Rowhouse", "RowhouseB"], 11.28, vec2(30.0, 11.0)),
        h if h < 27.0 => (["Apartment", "ApartmentB"], 17.98, vec2(32.0, 14.0)),
        h if h < 45.0 => (["ApartmentT", "ApartmentT"], 17.98, vec2(32.0, 14.0)),
        _ => (["Tower", "Tower"], 67.4, vec2(24.0, 24.0)),
    };
    Style {
        names,
        high,
        ground,
    }
}

fn add(list: &mut Vec<Placed>, catalog: &Catalog, terrain: &Terrain, house: &House, number: usize) {
    let mut dice = Dice(number as u64 * 7919 + 3);
    dice.roll();
    let frame = &house.frame;
    let corners = frame.corners().map(|c| terrain.height(c));
    let low = corners.into_iter().fold(f32::MAX, f32::min);
    // Seen along the longer side.
    let long = frame.half.x >= frame.half.y;
    let (half, turn) = if long {
        (frame.half, 0.0)
    } else {
        (frame.half.yx(), FRAC_PI_2)
    };
    let fallen = house.health <= 0.0;
    let style = if fallen {
        Style {
            names: ["Rubble"; 2],
            high: 1.0,
            ground: vec2(17.0, 15.0),
        }
    } else {
        style(house.height)
    };
    let tiles = (half * 2.0 / style.ground).round().max(Vec2::ONE);
    let size = half * 2.0 / tiles;
    let walls = [
        vec3(0.42, 0.37, 0.29),
        vec3(0.30, 0.30, 0.29),
        vec3(0.26, 0.13, 0.09),
        vec3(0.48, 0.45, 0.40),
        vec3(0.24, 0.27, 0.30),
    ];
    let wall = walls[(dice.roll() * 4.99) as usize] * (0.75 + 0.4 * dice.roll());
    let tint = Tint::new(wall, 0.0);
    let name = style.names[(dice.roll() * 1.99) as usize];
    let model = catalog.number(name);
    let shape = &catalog.shapes[model];
    let ground = if fallen { Vec2::ONE } else { style.ground };
    for i in 0..tiles.x as i32 {
        for j in 0..tiles.y as i32 {
            let local = (vec2(i as f32, j as f32) + 0.5) * size - half;
            let local = if long { local } else { vec2(-local.y, local.x) };
            let p = frame.outer(local);
            let high = if fallen {
                4.0 + 4.0 * dice.roll()
            } else {
                house.height / style.high
            };
            // The front is at -z, so what is behind looks the other way.
            let back = j > 0 && j as f32 >= tiles.y * 0.5;
            let back = if back { PI } else { 0.0 };
            let scale = vec3(size.x / ground.x, high, size.y / ground.y);
            let at = vec3(p.x, low, p.y);
            let top = shape.hi.y * high;
            list.push(Placed {
                model,
                copy: Copy::new(at, frame.angle + turn + back, 1.0, tint).sized(scale),
                middle: at + Vec3::Y * top * 0.5,
                radius: vec3(size.x, top, size.y).length() * 0.5,
            });
        }
    }
}
