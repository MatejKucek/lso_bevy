//! Parade ground for everything there is (`UnitShowcase` of the C# version): every unit of the catalog in a grid
//! per category, a row for each chassis and a column for each role; every building; roads, a trench, a pit, mines
//! and houses; the ships on a sea in the east. There is no opponent, and nobody moves unless told to.

use super::air::Flight;
use super::base;
use super::buildings::BuildingKind;
use super::city::{City, House};
use super::economy::Economy;
use super::frame::Frame;
use super::mines::Mines;
use super::orders::Command;
use super::pit::{Pit, Pits};
use super::scenario::build;
use super::terrain::Terrain;
use super::units::{Category, UnitKind};
use super::vision::Vision;
use super::work::Work;
use super::{Land, Settings, Sim, works};
use crate::nav::{CHUNK, Nav};
use bevy::math::{IVec2, Vec2, vec2};
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

/// Where the land ends; east of it is the sea.
const COAST: f32 = 2500.0;
/// The west and north edge of the grid of land units, and of the buildings.
const UNITS: Vec2 = vec2(1500.0, 1500.0);
const BUILDINGS: Vec2 = vec2(600.0, 1500.0);
/// Width of the block of buildings.
const BLOCK: f32 = 700.0;
/// Where the camera begins: between the buildings and the units.
pub const VIEW: Vec2 = vec2(1420.0, 1800.0);

pub fn start(settings: Settings) -> Sim {
    let chunks = IVec2::splat(4096 / CHUNK);
    // A short slope down to the water, for what has to stand at the coast.
    let terrain = Terrain::from_heights(chunks, |p| ((COAST - p.x) * 0.3).clamp(-20.0, 9.0));
    let mut land = Land::new(Arc::new(terrain), Vec::new());
    // Houses of towns: from a hut to a tower.
    let houses = (0..8)
        .map(|i| House {
            frame: Frame {
                at: vec2(640.0 + i as f32 * 70.0, 2560.0),
                half: vec2(14.0 + (i % 3) as f32 * 5.0, 16.0),
                angle: 0.0,
            },
            height: 7.4 + (i * i) as f32 * 1.6,
            health: 600.0,
        })
        .collect();
    let city = City::new(houses, &mut land);
    let mut sim = Sim::new(land, chunks, settings);
    sim.world.insert_resource(city);
    sim.install(|world| {
        world.resource_mut::<Vision>().show_all();
        let side = &mut world.resource_mut::<Economy>().side[0];
        (side.money, side.people) = (100_000.0, 1000.0);
        buildings(world);
        catalog(world);
        world
            .resource_mut::<Pits>()
            .0
            .push(Pit::new(0, vec2(1330.0, 2420.0), 60.0));
        let mut mines = world.resource_mut::<Mines>();
        for i in 0..20 {
            mines.lay(vec2(1500.0 + i as f32 * 8.0, 2420.0), 0, 1);
        }
    });
    roads_and_trench(&mut sim);
    sim
}

/// Every building, in rows from the west; those of the coast and the sea are where they belong.
fn buildings(world: &mut World) {
    const GAP: f32 = 45.0;
    let mut list = Vec::new();
    let (mut at, mut deep) = (BUILDINGS, 0.0f32);
    for kind in BuildingKind::ALL {
        let half = kind.def().half;
        let place = match kind {
            BuildingKind::Shipyard => vec2(COAST - 14.0, 1600.0),
            BuildingKind::Sonar => vec2(COAST - 6.0, 1700.0),
            BuildingKind::OilRig => vec2(COAST + 100.0, 1600.0),
            _ => {
                if at.x + 2.0 * half.x > BUILDINGS.x + BLOCK {
                    at = vec2(BUILDINGS.x, at.y + deep + GAP);
                    deep = 0.0;
                }
                let place = vec2(at.x + half.x, at.y + half.y);
                at.x += 2.0 * half.x + GAP;
                deep = deep.max(2.0 * half.y);
                place
            }
        };
        list.push((kind, 0, place));
    }
    build(world, &list);
}

/// Every unit of the catalog.
fn catalog(world: &mut World) {
    let mut land = UNITS;
    let mut sea = vec2(COAST + 180.0, 1750.0);
    for category in Category::ALL {
        let all = || UnitKind::all().filter(|k| k.def().category == category);
        let widest = all().map(|k| k.def().radius).fold(0.0, f32::max);
        let across = (2.0 * widest + 6.0).max(18.0);
        let naval = category == Category::Naval;
        for (row, chassis) in category.rows().iter().enumerate() {
            let kinds: Vec<UnitKind> = (0..category.columns().len())
                .filter_map(|column| category.cell(row, column))
                .collect();
            let pitch = (2.0 * chassis.def().radius + 6.0).max(16.0);
            let from = if naval { &mut sea } else { &mut land };
            for (column, kind) in kinds.into_iter().enumerate() {
                let at = *from + vec2(column as f32 * across, pitch * 0.5);
                put(world, kind, at, if naval { 0.0 } else { FRAC_PI_2 });
            }
            from.y += pitch;
        }
        land.y += if naval { 0.0 } else { 16.0 };
    }
}

/// Units of the players' own kind, as the first row of the production panel offers them: they stand east of the
/// catalog, the ships east of the other ships.
pub fn presets(sim: &mut Sim, lists: &[&[UnitKind]]) {
    let mut land = vec2(2150.0, UNITS.y);
    let mut sea = vec2(COAST + 1100.0, 1750.0);
    sim.install(|world| {
        for kinds in lists {
            let naval = kinds.first().is_some_and(|k| k.sails());
            let widest = kinds.iter().map(|k| k.def().radius).fold(0.0, f32::max);
            let pitch = (2.0 * widest + 6.0).max(18.0);
            let from = if naval { &mut sea } else { &mut land };
            let columns = if naval { 3 } else { 5 };
            for (i, kind) in kinds.iter().enumerate() {
                let off = vec2((i % columns) as f32, (i / columns) as f32) * pitch;
                put(
                    world,
                    *kind,
                    *from + off,
                    if naval { 0.0 } else { FRAC_PI_2 },
                );
            }
            from.y += kinds.len().div_ceil(columns) as f32 * pitch + 16.0;
        }
    });
}

/// A unit that stays where it is: workers and trucks do not look for work.
fn put(world: &mut World, kind: UnitKind, at: Vec2, yaw: f32) {
    let map = world.resource::<Nav>().map.clone();
    let at = if kind.walks() {
        map.nearest_free(at, None, 40).unwrap_or(at)
    } else {
        at
    };
    let id = world.spawn(base::unit(kind, 0, at, yaw)).id();
    // Planes stay in the grid, and do not go looking for a hangar or the deck of a carrier.
    if let Some(mut flight) = world.get_mut::<Flight>(id) {
        flight.on_show = true;
    }
    if kind.hauls()
        && let Some(mut work) = world.get_mut::<Work>(id)
    {
        work.hold();
    }
}

fn roads_and_trench(sim: &mut Sim) {
    let diggers: Vec<Entity> = (0..24)
        .map(|i| {
            let at = vec2(1800.0 + (i % 8) as f32 * 2.0, 2420.0 + (i / 8) as f32 * 2.0);
            sim.world
                .spawn(base::unit(UnitKind::RIFLEMAN, 0, at, 0.0))
                .id()
        })
        .collect();
    let road = |through: Vec<Vec2>| works::Job::Road { owner: 0, through };
    let jobs = [
        road(vec![vec2(560.0, 2500.0), vec2(1240.0, 2500.0)]),
        road(vec![vec2(1420.0, 1450.0), vec2(1420.0, 2500.0)]),
        works::Job::Trench {
            owner: 0,
            units: diggers,
            from: vec2(1790.0, 2440.0),
            to: vec2(1880.0, 2440.0),
        },
    ];
    for job in jobs {
        sim.send(Command::Works(job));
        sim.step();
    }
}
