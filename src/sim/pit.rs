//! Pits: the only source of steel. Workers loosen the ground, the pit gets deeper by just as much, and the ore
//! share rises with the depth (`Digging.cs`, `Mining.cs`).
//!
//! The C# version digs a spiral road into steep walls. Here the walls are terraces that can be walked
//! everywhere, so a growing pit never changes which ground is open and no route has to be looked for again.

use super::Land;
use super::buildings::BuildingKind;
use super::frame::Frame;
use super::terrain::{STEP, Terrain};
use crate::nav::{Nav, NavMap};
use crate::same;
use bevy::math::Vec2;
use bevy::prelude::*;
use std::f32::consts::PI;
use std::sync::Arc;

#[derive(Clone, Copy, serde::Serialize)]
pub struct Pit {
    pub owner: u8,
    pub at: Vec2,
    pub radius: f32,
    /// Depth of the floor below the natural ground.
    pub depth: f32,
    /// How many times the usual ore there is in this ground (`riches`).
    pub rich: f32,
    /// Loosened, but not yet missing in the land, in m³.
    loose: f32,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Pits(pub Vec<Pit>);

pub const SMALLEST: f32 = 40.0;
pub const LARGEST: f32 = 150.0;
/// Average slope of the walls, and the width of a terrace: a gentle half and a steep half.
const GRADE: f32 = 0.55;
const TERRACE: f32 = 16.0;
/// Volume one worker loosens and carries away, in m³.
pub const LOAD: f32 = 600.0;
/// Share of ore at the surface, and how much more there is at `RICH` metres.
const POOR: f32 = 0.2;
const MORE: f32 = 0.6;
const RICH: f32 = 100.0;
/// Ticks between two changes of the land.
const EVERY: u32 = 40;

impl Pit {
    pub fn new(owner: u8, at: Vec2, radius: f32) -> Self {
        Self {
            owner,
            at,
            radius,
            depth: 0.0,
            rich: 1.0,
            loose: 0.0,
        }
    }

    /// A pit in the ground that is really there.
    pub fn staked(owner: u8, at: Vec2, radius: f32, terrain: &Terrain) -> Self {
        Self {
            rich: terrain.pit_ore(at, radius),
            ..Self::new(owner, at, radius)
        }
    }

    /// Depth at which the terraces leave only a small floor.
    pub fn deepest(&self) -> f32 {
        self.radius * 0.75 * GRADE
    }

    pub fn is_empty(&self) -> bool {
        self.depth >= self.deepest()
    }

    fn floor(&self) -> f32 {
        self.radius - self.depth / GRADE
    }

    /// People that can dig here without being in each other's way.
    pub fn crew(&self) -> u32 {
        if self.is_empty() {
            return 0;
        }
        // Those on the way to the mill count, too.
        (self.floor() * 0.8).max(20.0) as u32
    }

    /// Volume that is still in it.
    pub fn left(&self) -> f32 {
        let (a, b) = (self.floor(), self.radius * 0.25);
        let height = (self.deepest() - self.depth).max(0.0);
        PI / 3.0 * height * (a * a + a * b + b * b) - self.loose
    }

    /// Takes one load out of the ground and returns the ore in it.
    pub fn dig(&mut self) -> f32 {
        self.loose += LOAD;
        LOAD * self.rich * (POOR + MORE * (self.depth / RICH).min(1.0))
    }

    /// The floor sinks by what has been taken from it.
    pub fn settle(&mut self) {
        let area = PI * self.floor().powi(2);
        self.depth = (self.depth + self.loose / area).min(self.deepest());
        self.loose = 0.0;
    }

    /// A place on the floor, another one for each number.
    pub fn spot(&self, number: u32) -> Vec2 {
        let far = (number as f32 * 0.618_034).fract().sqrt() * self.floor() * 0.9;
        self.at + same::from_angle((number % 4096) as f32 * 2.399_963) * far
    }

    /// How far below the natural ground it goes here by now.
    pub fn cut(&self, p: Vec2) -> f32 {
        let inward = self.radius - p.distance(self.at);
        if inward <= 0.0 {
            return 0.0;
        }
        let part = (inward / TERRACE).fract();
        let steps = (inward / TERRACE).floor() * GRADE;
        let fall = if part < 0.5 {
            0.2 * part
        } else {
            0.1 + 0.9 * (part - 0.5)
        };
        ((steps + fall) * TERRACE).min(self.depth)
    }

    fn touches(&self, at: Vec2, half: Vec2) -> bool {
        self.at.distance(self.at.clamp(at - half, at + half)) < self.radius + 4.0
    }

    pub fn is_near(&self, frame: &Frame) -> bool {
        frame.near(self.at).distance(self.at) < self.radius + 4.0
    }
}

/// No pit is in the way of a building.
pub fn leaves_room(pits: &[Pit], kind: BuildingKind, at: Vec2) -> bool {
    pits.iter().all(|p| !p.touches(at, kind.def().half))
}

/// Dry and nearly level land that can be walked on, without buildings and other pits.
pub fn fits<'a>(
    map: &NavMap,
    terrain: &Terrain,
    pits: &[Pit],
    mut buildings: impl Iterator<Item = Frame> + 'a,
    at: Vec2,
    radius: f32,
) -> bool {
    let edge = Vec2::splat(radius + 40.0);
    if at.cmplt(edge).any() || at.cmpgt(map.size() - edge).any() {
        return false;
    }
    let pit = Pit::new(0, at, radius);
    if pits
        .iter()
        .any(|p| p.at.distance(at) < p.radius + radius + 8.0)
        || buildings.any(|b| pit.is_near(&b))
    {
        return false;
    }
    let steps = (radius / 8.0).ceil() as i32;
    (-steps..=steps).all(|y| {
        (-steps..=steps).all(|x| {
            let p = at + Vec2::new(x as f32, y as f32) * 8.0;
            let height = terrain.height(p);
            let slope = [Vec2::X, Vec2::Y].map(|d| (terrain.height(p + d * 8.0) - height).abs());
            p.distance(at) > radius
                || (height > 1.0
                    && slope[0].max(slope[1]) < 2.4
                    && !map.used_cell(p.floor().as_ivec2()))
        })
    })
}

/// Lowers the land by what has been dug. Routes are only touched where ground opens or closes.
pub fn sink(
    mut pits: ResMut<Pits>,
    mut land: ResMut<Land>,
    mut nav: ResMut<Nav>,
    mut events: ResMut<super::Events>,
) {
    for (i, pit) in pits.0.iter_mut().enumerate() {
        if pit.loose <= 0.0 || !(nav.tick + i as u32 * 7).is_multiple_of(EVERY) {
            continue;
        }
        pit.settle();
        // Copies the heights while a picture still uses them, which takes about a millisecond.
        Arc::make_mut(&mut land.terrain).lower(pit);
        let reach = Vec2::splat(pit.radius + STEP as f32);
        let (min, max) = (pit.at - reach, pit.at + reach);
        land.changed(&mut nav, min, max);
        events.dug.push((min, max));
    }
}
