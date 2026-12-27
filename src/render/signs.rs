//! Little signs over own units for what one does not see in the model (`UnitStatusVisuals.cs`): rank, no ammunition,
//! holds its fire, hidden, in repair, people aboard.

use super::icons::{Heap, Icon};
use crate::game::camera::Rig;
use crate::game::{Battle, PLAYER};
use crate::sim::air::share_left;
use crate::sim::arms::Stance;
use crate::sim::runner::UnitView;
use crate::sim::works::mend::REACH;
use bevy::math::{vec2, vec3};
use bevy::prelude::*;

/// Models smaller than this many pixels from the middle to the edge have no signs.
pub const FROM_PIXELS: f32 = 8.0;
const APART: f32 = 2.0;
/// From farther away than this no sign can be seen, so nobody needs to look for engineers.
const NEAR: f32 = 2000.0;

const EMPTY: Vec3 = vec3(1.0, 0.13, 0.05);
const QUIET: Vec3 = vec3(1.0, 0.45, 0.08);
const HIDDEN: Vec3 = vec3(0.25, 0.9, 0.3);
const REPAIR: Vec3 = vec3(0.2, 0.75, 1.0);
const ABOARD: Vec3 = vec3(0.75, 0.85, 1.0);
const RANK: Vec3 = vec3(1.0, 0.6, 0.08);

/// Pictures made here: chevrons for the three ranks, then the others.
pub const PICTURES: u8 = 6;
/// They come after those of units, buildings, satellites and the rocket.
pub const FIRST: u8 = 43;

/// Whether a picture is white at this place; both numbers go from -1 to 1, the second one down.
pub fn ink(picture: u8, p: Vec2) -> bool {
    match picture {
        0..3 => {
            let count = f32::from(picture) + 1.0;
            let y = p.y - p.x.abs() * 0.5 + 0.25;
            p.x.abs() < 0.8
                && (0..=picture).any(|i| {
                    let middle = (f32::from(i) - (count - 1.0) * 0.5) * 0.48;
                    (y - middle).abs() < 0.15
                })
        }
        3 => {
            // A round, crossed out.
            let tip = vec2(p.x / 0.33, (p.y + 0.1) / 0.75).length() < 1.0;
            let body = p.x.abs() < 0.33 && (-0.1..0.85).contains(&p.y);
            let line = (p.x + p.y).abs() * std::f32::consts::FRAC_1_SQRT_2;
            let bar = line < 0.11 && p.abs().max_element() < 0.85;
            bar || line > 0.26 && (body || tip && p.y < 0.0)
        }
        4 => {
            // No entry.
            let far = p.length();
            (0.68..0.92).contains(&far) || p.x.abs() < 0.48 && p.y.abs() < 0.14
        }
        _ => {
            // A closed eye.
            let from = p - vec2(0.0, -0.8);
            let (far, side) = (from.length(), from.x.atan2(from.y));
            let lid = (far - 1.05).abs() < 0.11 && side.abs() < 0.85;
            let lash = [-0.6f32, 0.0, 0.6].iter().any(|a| (side - a).abs() < 0.09);
            lid || lash && (1.05..1.5).contains(&far)
        }
    }
}

/// Where own engineers repair everything around them.
#[derive(Resource, Default)]
pub struct Engineers {
    at: Vec<Vec2>,
    tick: u32,
}

pub fn find_engineers(battle: Res<Battle>, rig: Single<&Rig>, mut engineers: ResMut<Engineers>) {
    let state = &battle.snapshot;
    if engineers.tick == state.tick || rig.distance > NEAR {
        return;
    }
    engineers.tick = state.tick;
    let friends = state.relations.friends[PLAYER as usize];
    let units = state.units.iter();
    engineers.at.clear();
    let repairs = |u: &&UnitView| friends >> u.unit.owner & 1 != 0 && u.unit.kind.def().repairs;
    engineers.at.extend(units.filter(repairs).map(|u| u.at));
}

/// Adds the signs of one unit side by side; `spot` is the place in the picture above it.
pub fn show(unit: &UnitView, engineers: &Engineers, spot: Vec2, heap: &mut Heap) {
    let kind = unit.unit.kind;
    let mut list = [Icon::default(); 6];
    let mut count = 0;
    let mut add = |picture: u8, color: Vec3, number: u32| {
        list[count] = Icon::badge(picture, color, number);
        count += 1;
    };
    if unit.rank > 0 {
        add(FIRST + unit.rank.min(3) - 1, RANK, 0);
    }
    if share_left(kind.def(), &unit.air.rounds) == Some(0.0) {
        add(FIRST + 3, EMPTY, 0);
    }
    if unit.stance == Stance::Hold {
        add(FIRST + 4, QUIET, 0);
    }
    if unit.seen.hidden || kind.sails() && unit.height.now < -2.0 {
        add(FIRST + 5, HIDDEN, 0);
    }
    if unit.health < 255
        && !kind.is_person()
        && engineers.at.iter().any(|p| p.distance(unit.at) <= REACH)
    {
        add(0, REPAIR, 0);
    }
    if unit.aboard > 0 {
        add(1, ABOARD, unit.aboard.into());
    }
    let list = &mut list[..count];
    let wide: f32 = list.iter().map(|i| i.size + APART).sum::<f32>() - APART;
    let mut x = spot.x - wide * 0.5;
    for icon in list {
        icon.at = (vec2(x + icon.size * 0.5, spot.y)).floor() + 0.5;
        x += icon.size + APART;
        heap.icons.push(*icon);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::platform::collections::HashSet;

    #[test]
    fn every_picture_shows_something_of_its_own() {
        const SIDE: i32 = 18;
        let picture = |n: u8| -> Vec<bool> {
            let at = |i: i32| (i as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
            let texels = (0..SIDE * SIDE).map(|i| vec2(at(i % SIDE), at(i / SIDE)));
            texels.map(|p| ink(n, p)).collect()
        };
        let all: HashSet<Vec<bool>> = (0..PICTURES).map(picture).collect();
        assert_eq!(all.len(), PICTURES as usize);
        for picture in all {
            let white = picture.iter().filter(|w| **w).count() as f32 / picture.len() as f32;
            assert!((0.08..0.6).contains(&white), "{white}");
        }
    }
}
