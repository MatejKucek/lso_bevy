//! Levelling land (`Terraforming.cs`, `LevelRect.cs`): workers take a rectangle to one height, where the ground is
//! too high and where it is too low, and buildings get level ground under them at once. The C# version also carries
//! the earth away and has ramps and graded roads; here only the work counts.

use super::super::pit::Pit;
use super::super::terrain::{FORD, STEP, Terrain};
use super::super::{Building, Events, Land};
use crate::nav::Nav;
use bevy::math::{IVec2, Vec2, ivec2};
use bevy::prelude::*;
use std::sync::Arc;

/// Steps around the rectangle over which the ground goes back to what it was.
const APRON: i32 = 3;
const SMALLEST: f32 = 16.0;
const LARGEST: f32 = 400.0;
/// Volume one worker moves each time, in m³.
const LOAD: f32 = 200.0;
/// Ticks between two changes of the land.
const EVERY: u32 = 40;
/// Steepest slope around a building, so that everybody gets to its door.
const RAMP: f32 = 0.5;

/// A rectangle that is made level, for the picture.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub struct Area {
    pub owner: u8,
    pub min: Vec2,
    pub max: Vec2,
    /// Share of the work that is done.
    pub share: f32,
}

#[derive(serde::Serialize)]
pub struct Level {
    /// Workers know it by this.
    pub id: u16,
    area: Area,
    height: f32,
    lo: IVec2,
    hi: IVec2,
    /// Heights in the beginning, row by row.
    start: Vec<f32>,
    /// Volume to be moved, and what workers have loosened since the land was last changed.
    volume: f32,
    moved: f32,
    loose: f32,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Levels(pub Vec<Level>, u16);

pub fn area(owner: u8, from: Vec2, to: Vec2) -> Area {
    Area {
        owner,
        min: from.min(to),
        max: from.max(to),
        share: 0.0,
    }
}

/// Whether the rectangle can be levelled, and why not.
pub fn fits<'a>(
    terrain: &Terrain,
    pits: &[Pit],
    mut others: impl Iterator<Item = Area>,
    mut standing: impl Iterator<Item = &'a Building>,
    area: &Area,
) -> Result<(), &'static str> {
    let size = area.max - area.min;
    let edge = ((APRON + 1) * STEP) as f32;
    let map = terrain.size();
    let apart =
        |min: Vec2, max: Vec2| min.cmpgt(area.max + edge).any() || max.cmplt(area.min - edge).any();
    if size.min_element() < SMALLEST {
        Err("too small")
    } else if size.max_element() > LARGEST {
        Err("too large")
    } else if area.min.min_element() < edge || (map - area.max).min_element() < edge {
        Err("off the map")
    } else if !standing.all(|b| apart(b.at - b.reach(), b.at + b.reach())) {
        Err("a building is in the way")
    } else if !pits.iter().all(|p| apart(p.at - p.radius, p.at + p.radius)) {
        Err("a pit is in the way")
    } else if !others.all(|a| apart(a.min, a.max)) {
        Err("is being levelled already")
    } else {
        Ok(())
    }
}

impl Levels {
    pub fn add(&mut self, terrain: &Terrain, area: Area, from: Vec2) {
        // Below the water there is nothing to build on.
        let height = terrain.height(from).max(1.0);
        let step = STEP as f32;
        let lo = (area.min / step).ceil().as_ivec2() - APRON;
        let hi = (area.max / step).floor().as_ivec2() + APRON;
        let mut start = Vec::new();
        for y in lo.y..=hi.y {
            start.extend((lo.x..=hi.x).map(|x| terrain.at_step(x, y)));
        }
        self.1 = self.1.wrapping_add(1);
        let mut level = Level {
            id: self.1,
            area,
            height,
            lo,
            hi,
            start,
            volume: 0.0,
            moved: 0.0,
            loose: 0.0,
        };
        let all = (lo.y..=hi.y).flat_map(|y| (lo.x..=hi.x).map(move |x| ivec2(x, y)));
        level.volume = all
            .map(|at| (level.goal(at) - level.start[level.index(at)]).abs())
            .sum::<f32>()
            * step
            * step;
        // Nothing to do is done with the first stroke.
        level.volume = level.volume.max(1.0);
        self.0.push(level);
    }

    fn get(&self, id: u16) -> Option<&Level> {
        self.0.iter().find(|l| l.id == id)
    }

    /// Where the worker with this number stands.
    pub fn spot(&self, id: u16, number: u32) -> Option<Vec2> {
        let level = self.get(id)?;
        let part = |factor: f32| (number as f32 * factor).fract();
        let share = Vec2::new(part(0.618_034), part(0.754_877_7));
        Some(level.area.min + (level.area.max - level.area.min) * share)
    }

    /// One load is loosened; false, if there is nothing left to do.
    pub fn strike(&mut self, id: u16) -> bool {
        let Some(level) = self.0.iter_mut().find(|l| l.id == id) else {
            return false;
        };
        level.loose += LOAD;
        level.moved + level.loose < level.volume
    }
}

impl Level {
    pub fn area(&self) -> Area {
        Area {
            share: (self.moved / self.volume).min(1.0),
            ..self.area
        }
    }

    pub fn owner(&self) -> u8 {
        self.area.owner
    }

    /// People that find something to do there.
    pub fn crew(&self) -> u32 {
        let left = (self.volume - self.moved - self.loose).max(0.0);
        ((left / LOAD).ceil() as u32).min(40)
    }

    fn index(&self, at: IVec2) -> usize {
        let d = at - self.lo;
        (d.y * (self.hi.x - self.lo.x + 1) + d.x) as usize
    }

    /// Height of this corner in the end.
    fn goal(&self, at: IVec2) -> f32 {
        let start = self.start[self.index(at)];
        let inward = (at - self.lo).min(self.hi - at).min_element();
        let share = (inward as f32 / APRON as f32).min(1.0);
        start + (self.height - start) * share
    }
}

/// Takes over into the land what has been loosened.
pub fn shift(
    mut levels: ResMut<Levels>,
    mut land: ResMut<Land>,
    mut nav: ResMut<Nav>,
    mut events: ResMut<Events>,
) {
    if levels.0.is_empty() || !nav.tick.is_multiple_of(EVERY) {
        return;
    }
    levels.0.retain_mut(|level| {
        if level.loose == 0.0 {
            return true;
        }
        level.moved += std::mem::take(&mut level.loose);
        let share = (level.moved / level.volume).min(1.0);
        let done = share >= 1.0;
        let level = &*level;
        Arc::make_mut(&mut land.terrain).shape(level.lo, level.hi, done, |at, _| {
            let start = level.start[level.index(at)];
            start + (level.goal(at) - start) * share
        });
        let (min, max) = (
            (level.lo * STEP).as_vec2() - STEP as f32,
            (level.hi * STEP).as_vec2() + STEP as f32,
        );
        land.changed(&mut nav, min, max);
        events.dug.push((min, max));
        !done
    });
}

/// Makes the ground under a building level, and says how far around it the land has changed.
pub fn pad(land: &mut Land, at: Vec2, half: Vec2) -> Option<(Vec2, Vec2)> {
    const FAR: f32 = 24.0;
    if land.terrain.is_level() {
        return None;
    }
    let step = STEP as f32;
    let corners = |reach: f32| {
        (
            ((at - half - reach) / step).ceil().as_ivec2(),
            ((at + half + reach) / step).floor().as_ivec2(),
        )
    };
    let (lo, hi) = corners(2.0);
    let (mut sum, mut lowest, mut highest) = (0.0, f32::MAX, f32::MIN);
    for y in lo.y..=hi.y {
        for x in lo.x..=hi.x {
            let height = land.terrain.at_step(x, y);
            sum += height;
            (lowest, highest) = (lowest.min(height), highest.max(height));
        }
    }
    if highest - lowest < 0.3 {
        return None;
    }
    let size = hi - lo + 1;
    let height = sum / (size.x * size.y) as f32;
    let (lo, hi) = corners(FAR);
    Arc::make_mut(&mut land.terrain).shape(lo, hi, true, |c, now| {
        let p = c.as_vec2() * step;
        // What is under water stays: a yard needs the sea in front of it. And no dry land goes under.
        if now <= -FORD {
            return now;
        }
        let far = (p.distance(p.clamp(at - half, at + half)) - 3.0).max(0.0);
        let level = now.clamp(height - far * RAMP, height + far * RAMP);
        level.max(now.min(0.2))
    });
    Some((at - half - FAR, at + half + FAR))
}
