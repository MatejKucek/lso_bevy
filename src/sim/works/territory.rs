//! Whose land it is. Every finished building claims the land around it, the strongest claim wins, and land that
//! nobody claims any more is lost slowly (`Territory.cs`, `TerritorySystem.cs`).

use super::super::buildings::BuildingKind;
use super::super::{Building, OWNERS, Relations};
use crate::nav::Nav;
use bevy::math::{IVec2, Vec2, ivec2};
use bevy::prelude::*;
use rayon::prelude::*;

pub const CELL: f32 = 48.0;
pub const NOBODY: u8 = u8::MAX;
/// Ticks between two passes.
const EVERY: u32 = 40;
/// Claims below this are none.
const LEAST: f32 = 1.5;
/// Share of a claim that is left after a pass without a building to hold it.
const KEEPS: f32 = 0.85;
/// How much stronger a claim must be than the present one to take the land.
const FLIP: f32 = 1.3;
const MOST: f32 = 50.0;

#[derive(Resource)]
pub struct Territory {
    pub size: IVec2,
    /// Owner of each cell, or `NOBODY`, and how strong the claim is.
    pub owner: Vec<u8>,
    strength: Vec<f32>,
    /// Grows whenever a cell changes hands.
    pub changes: u32,
    fresh: Vec<[f32; OWNERS]>,
}

/// Radius and weight of the claim of a building.
fn claim(kind: BuildingKind) -> (f32, f32) {
    use BuildingKind::*;
    match kind {
        // The C# version has no headquarters; it counts like the special factory.
        Headquarters | SpecialFactory => (740.0, 10.0),
        Enlistment | OilRig => (600.0, 6.0),
        Refinery | SteelMill => (640.0, 7.0),
        ChipFactory | TradeDepot => (660.0, 7.0),
        Fundraising | ResearchLab => (620.0, 6.0),
        Storage => (700.0, 8.0),
        Barracks => (700.0, 9.0),
        VehicleFactory | AerialFactory | Shipyard => (720.0, 9.0),
        Runway => (500.0, 5.0),
        Parking => (450.0, 4.0),
        Hangar => (560.0, 6.0),
        Bunker => (950.0, 16.0),
        AntiAir => (1000.0, 18.0),
        SentryGun => (850.0, 14.0),
        Radar => (820.0, 11.0),
        MissileSilo | LaunchPad => (1050.0, 18.0),
        Sonar | Jammer => (780.0, 10.0),
        Sandbags | ConcreteWall | BoomBarrier | IronGate => (0.0, 0.0),
    }
}

/// Land of somebody who is neither a friend nor at peace with `owner`.
pub fn is_hostile(land: u8, relations: &Relations, owner: u8) -> bool {
    land != NOBODY && relations.enemies(owner) >> land & 1 != 0
}

/// The number of the cell with this place, in a map of this size.
pub fn cell(size: IVec2, p: Vec2) -> usize {
    let c = (p / CELL).floor().as_ivec2().clamp(IVec2::ZERO, size - 1);
    (c.y * size.x + c.x) as usize
}

impl Territory {
    pub fn new(map: Vec2) -> Self {
        let size = (map / CELL).ceil().as_ivec2();
        let count = (size.x * size.y) as usize;
        Self {
            size,
            owner: vec![NOBODY; count],
            strength: vec![0.0; count],
            changes: 0,
            fresh: vec![[0.0; OWNERS]; count],
        }
    }

    pub fn at(&self, p: Vec2) -> u8 {
        self.owner[cell(self.size, p)]
    }

    /// One pass over the whole map.
    pub fn update<'a>(&mut self, buildings: impl Iterator<Item = &'a Building>) {
        let fresh = self.fresh.par_iter_mut().with_min_len(8192);
        fresh.for_each(|f| *f = [0.0; OWNERS]);
        for b in buildings.filter(|b| b.done) {
            let (radius, weight) = claim(b.kind);
            if weight == 0.0 {
                continue;
            }
            let lo = ((b.at - radius) / CELL).floor().as_ivec2().max(IVec2::ZERO);
            let hi = ((b.at + radius) / CELL).floor().as_ivec2();
            let hi = hi.min(self.size - 1);
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let middle = (ivec2(x, y).as_vec2() + 0.5) * CELL;
                    if middle.distance_squared(b.at) <= radius * radius {
                        self.fresh[(y * self.size.x + x) as usize][b.owner as usize] += weight;
                    }
                }
            }
        }
        let cells = (&mut self.owner, &mut self.strength, &self.fresh);
        let cells = cells.into_par_iter().with_min_len(8192);
        let changes = cells.map(|(owner, strength, fresh)| {
            let (mut best, mut most) = (NOBODY, 0.0);
            for (o, sum) in fresh.iter().enumerate() {
                if *sum > most {
                    (best, most) = (o as u8, *sum);
                }
            }
            let before = *owner;
            let old = *strength * KEEPS;
            if best == *owner {
                *strength = old.max(most);
            } else if best != NOBODY && most > old * FLIP {
                (*owner, *strength) = (best, most);
            } else {
                *strength = old;
            }
            *strength = strength.min(MOST);
            if *strength < LEAST {
                (*owner, *strength) = (NOBODY, 0.0);
            }
            u32::from(*owner != before)
        });
        self.changes += changes.sum::<u32>();
    }
}

pub fn spread(nav: Res<Nav>, mut territory: ResMut<Territory>, buildings: Query<&Building>) {
    // The first pass comes at once, so that nobody builds where he may not a moment later.
    let due = nav.tick.is_multiple_of(EVERY) || (nav.tick < EVERY && territory.changes == 0);
    if due && !(buildings.is_empty() && territory.changes == 0) {
        territory.update(buildings.iter());
    }
}
