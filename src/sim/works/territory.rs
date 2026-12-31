//! Whose land it is. Every finished building claims the land around it, the strongest claim wins, and land that
//! nobody claims any more is lost slowly (`Territory.cs`, `TerritorySystem.cs`).

use super::super::buildings::BuildingKind;
use super::super::{Building, Relations};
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

#[derive(Resource, serde::Serialize)]
pub struct Territory {
    pub size: IVec2,
    /// Owner of each cell, or `NOBODY`, and how strong the claim is.
    #[serde(serialize_with = "crate::sim::sums::many")]
    pub owner: Vec<u8>,
    #[serde(serialize_with = "crate::sim::sums::many")]
    strength: Vec<f32>,
    /// Grows whenever a cell changes hands.
    pub changes: u32,
    /// Tiles in which land belongs to somebody.
    held: Vec<bool>,
}

/// Cells along the side of a tile. Those without a building nearby cost nothing.
const TILE: i32 = 16;

/// What a building claims.
struct Claim {
    at: Vec2,
    radius: f32,
    weight: f32,
    owner: u8,
}

/// What a thread needs while it adds up the claims in a tile: the sums of each owner who has any.
#[derive(Default)]
struct Scratch {
    owners: Vec<u8>,
    sums: Vec<[f32; (TILE * TILE) as usize]>,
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
            held: vec![false; ((size + TILE - 1) / TILE).element_product() as usize],
        }
    }

    pub fn at(&self, p: Vec2) -> u8 {
        self.owner[cell(self.size, p)]
    }

    /// One pass over the whole map.
    pub fn update<'a>(&mut self, buildings: impl Iterator<Item = &'a Building>) {
        let tiles = (self.size + TILE - 1) / TILE;
        // The claims that reach into each tile.
        let mut near: Vec<(u32, u32)> = Vec::new();
        let mut claims = Vec::new();
        for b in buildings.filter(|b| b.done) {
            let (radius, weight) = claim(b.kind);
            if weight == 0.0 {
                continue;
            }
            let side = CELL * TILE as f32;
            let lo = ((b.at - radius) / side).floor().as_ivec2();
            let hi = ((b.at + radius) / side).floor().as_ivec2();
            let (lo, hi) = (lo.max(IVec2::ZERO), hi.min(tiles - 1));
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    near.push(((y * tiles.x + x) as u32, claims.len() as u32));
                }
            }
            claims.push(Claim {
                at: b.at,
                radius,
                weight,
                owner: b.owner,
            });
        }
        near.par_sort_unstable();
        let size = self.size;
        let band = (size.x * TILE) as usize;
        let bands = (
            self.owner.par_chunks_mut(band),
            self.strength.par_chunks_mut(band),
            self.held.par_chunks_mut(tiles.x as usize),
        );
        let changes = bands.into_par_iter().enumerate().map_init(
            Scratch::default,
            |scratch, (ty, (owner, strength, held))| {
                let mut changes = 0;
                let first = ty as u32 * tiles.x as u32;
                let mut near = &near[near.partition_point(|n| n.0 < first)..];
                for (tx, held) in held.iter_mut().enumerate() {
                    let count = near.partition_point(|n| n.0 == first + tx as u32);
                    let (here, rest) = near.split_at(count);
                    near = rest;
                    if here.is_empty() && !*held {
                        continue;
                    }
                    let corner = ivec2(tx as i32, ty as i32) * TILE;
                    let here = here.iter().map(|n| &claims[n.1 as usize]);
                    scratch.add_up(corner, size, here);
                    *held = false;
                    let end = (corner + TILE).min(size);
                    for y in corner.y..end.y {
                        for x in corner.x..end.x {
                            let (best, most) = scratch.best(ivec2(x, y) - corner);
                            let i = ((y - corner.y) * size.x + x) as usize;
                            changes += take(&mut owner[i], &mut strength[i], best, most);
                            *held |= owner[i] != NOBODY;
                        }
                    }
                }
                changes
            },
        );
        self.changes += changes.sum::<u32>();
    }
}

impl Scratch {
    fn add_up<'a>(&mut self, corner: IVec2, size: IVec2, claims: impl Iterator<Item = &'a Claim>) {
        self.owners.clear();
        self.sums.clear();
        for c in claims {
            let own = self.owners.iter().position(|o| *o == c.owner);
            let own = own.unwrap_or_else(|| {
                self.owners.push(c.owner);
                self.sums.push([0.0; _]);
                self.owners.len() - 1
            });
            let end = (corner + TILE).min(size);
            let lo = ((c.at - c.radius) / CELL).floor().as_ivec2().max(corner);
            let hi = ((c.at + c.radius) / CELL).floor().as_ivec2().min(end - 1);
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let middle = (ivec2(x, y).as_vec2() + 0.5) * CELL;
                    if middle.distance_squared(c.at) <= c.radius * c.radius {
                        let d = ivec2(x, y) - corner;
                        self.sums[own][(d.y * TILE + d.x) as usize] += c.weight;
                    }
                }
            }
        }
    }

    /// The strongest claim on a cell; of two that are the same, that of the lower number.
    fn best(&self, at: IVec2) -> (u8, f32) {
        let i = (at.y * TILE + at.x) as usize;
        let all = self.owners.iter().zip(&self.sums);
        all.fold((NOBODY, 0.0), |(best, most), (owner, sums)| {
            let sum = sums[i];
            if sum > most || sum == most && sum > 0.0 && *owner < best {
                (*owner, sum)
            } else {
                (best, most)
            }
        })
    }
}

/// Gives a cell to whoever has the strongest claim, if that is strong enough. 1 if it changes hands.
fn take(owner: &mut u8, strength: &mut f32, best: u8, most: f32) -> u32 {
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
}

pub fn spread(nav: Res<Nav>, mut territory: ResMut<Territory>, buildings: Query<&Building>) {
    // The first pass comes at once, so that nobody builds where he may not a moment later.
    let due = nav.tick.is_multiple_of(EVERY) || (nav.tick < EVERY && territory.changes == 0);
    if due && !(buildings.is_empty() && territory.changes == 0) {
        territory.update(buildings.iter());
    }
}
