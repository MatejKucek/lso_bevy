//! Everything around building that is not a plain building site: roads, walls and gates, trenches, bunkers with
//! people in them, level ground, whose land it is, the market, and how buildings are kept and given up.
//!
//! Each file has its own list or map and leaves early when that is empty, so a battle without any of this pays
//! nothing for it.

pub mod barter;
pub mod garrison;
pub mod gates;
pub mod level;
pub mod market;
pub mod mend;
pub mod near;
pub mod roads;
pub mod stage;
pub mod territory;
pub mod trench;
pub mod walls;

#[cfg(test)]
mod tests;

use super::base;
use super::buildings::BuildingKind;
use super::convoy::{Convoys, Rides};
use super::economy::Economy;
use super::nation::powers::Powers;
use super::orders::{self, Ordered};
use super::pit::Pits;
use super::terrain::Terrain;
use super::travel::Mode;
use super::units::Good;
use super::work::Work;
use super::{Building, Events, Land, Relations};
use crate::nav::Nav;
use bevy::ecs::entity::Entities;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::ScheduleSystem;
use bevy::math::{IVec2, Vec2};
use bevy::prelude::*;
use barter::Barter;
use garrison::Posts;
use level::Levels;
use market::Market;
use roads::Road;
use std::sync::Arc;
use territory::Territory;
use trench::Trenches;

/// How a building is run, and what has happened to it.
#[derive(Clone, Copy, Default, PartialEq, serde::Serialize)]
pub struct Care {
    /// Tick in which it was last hit.
    pub hurt: u32,
    /// Workers shall repair it.
    pub mend: bool,
    /// Whatever is brought anywhere is brought here first.
    pub first: bool,
    /// What is spent on convoys that come here, or take away what it makes.
    pub rides: Rides,
    /// The market fills it up to the first number and takes what is above the second; 0 for never.
    pub buy: [i32; 3],
    pub sell: [i32; 3],
    /// How far a gate is open, 0 to 1, and the tick in which a friend was last at it.
    pub open: f32,
    pub passed: u32,
    /// People in a bunker.
    pub guests: u8,
}

impl Building {
    /// The place of its walls that is nearest to `p`; `p` itself, if that is inside.
    pub fn nearest(&self, p: Vec2) -> Vec2 {
        self.frame().near(p)
    }

    /// Half the size of the upright box around it.
    pub fn reach(&self) -> Vec2 {
        let (min, max) = self.frame().bounds();
        (max - min) * 0.5
    }
}

/// What a player can order besides moving, fighting and plain buildings.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Job {
    /// A road through all these places.
    Road { owner: u8, through: Vec<Vec2> },
    /// A line of walls, or one gate that begins at `from`.
    Wall {
        owner: u8,
        kind: BuildingKind,
        from: Vec2,
        to: Vec2,
    },
    /// A trench that these people dig and then stay in.
    Trench {
        owner: u8,
        units: Vec<Entity>,
        from: Vec2,
        to: Vec2,
    },
    /// People line up in the trench at this place.
    Man { units: Vec<Entity>, at: Vec2 },
    /// Workers make the rectangle level, as high as it is at `from`.
    Level { owner: u8, from: Vec2, to: Vec2 },
    /// Tears a building down; `line` also takes all walls that hang together with it.
    Demolish {
        owner: u8,
        building: Entity,
        line: bool,
    },
    Mend {
        owner: u8,
        building: Entity,
        on: bool,
    },
    First {
        owner: u8,
        building: Entity,
        on: bool,
    },
    /// What is spent on convoys for this building.
    Convoys {
        owner: u8,
        building: Entity,
        rides: Rides,
    },
    /// What the market does on its own with a good in a store.
    Limits {
        owner: u8,
        building: Entity,
        good: Good,
        buy: i32,
        sell: i32,
    },
    /// One load of a good to or from a store; the best one, if none is named.
    Trade {
        owner: u8,
        building: Option<Entity>,
        good: Good,
        buy: bool,
    },
    /// Only in the world: how much of a good it wants to buy, or to sell if it is less than nothing.
    Want { owner: u8, good: Good, amount: i32 },
    /// Hires people for money, or lets them go.
    People { owner: u8, buy: bool, count: i32 },
    /// Infantry goes into a bunker, as many as there is room for.
    Enter {
        units: Vec<Entity>,
        building: Entity,
    },
    /// Everybody comes out.
    Leave { owner: u8, building: Entity },
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Jobs(pub Vec<Job>);

/// All of this, for the picture.
#[derive(Clone, Default)]
pub struct View {
    pub roads: Arc<Vec<Road>>,
    /// Owner of each piece of land, `territory::NOBODY` for none, and its number of changes.
    pub claims: Vec<u8>,
    pub claimed: IVec2,
    pub changes: u32,
    pub trenches: Vec<trench::Trench>,
    pub levels: Vec<level::Area>,
    pub market: Market,
    /// The trade between the nations, in the world.
    pub barter: Option<Barter>,
    pub convoys: Convoys,
}

pub fn prepare(world: &mut World) {
    let size = world.resource::<Nav>().map.size();
    world.insert_resource(Territory::new(size));
    world.init_resource::<Jobs>();
    world.init_resource::<Trenches>();
    world.init_resource::<Levels>();
    world.init_resource::<Market>();
    world.init_resource::<Posts>();
}

/// Systems that look for units nearby. They have to run while the rows in `Sight` are still those of the units.
pub fn around() -> ScheduleConfigs<ScheduleSystem> {
    (gates::work, trench::dig, mend::recover).chain()
}

pub fn systems() -> ScheduleConfigs<ScheduleSystem> {
    (
        garrison::settle,
        level::shift,
        near::exchange,
        market::prices,
        market::trade_by_itself,
        market::drive,
        barter::deal,
        barter::drive,
        territory::spread,
    )
        .chain()
}

pub fn show(world: &World, view: &mut View) {
    view.roads.clone_from(&world.resource::<Land>().roads);
    let territory = world.resource::<Territory>();
    if view.changes != territory.changes || view.claims.is_empty() {
        view.claims.clone_from(&territory.owner);
        view.changes = territory.changes;
    }
    view.claimed = territory.size;
    view.trenches.clone_from(&world.resource::<Trenches>().0);
    view.levels.clear();
    let levels = &world.resource::<Levels>().0;
    view.levels.extend(levels.iter().map(level::Level::area));
    view.market.clone_from(world.resource::<Market>());
    view.barter = world.get_resource::<Barter>().cloned();
    view.convoys.clone_from(world.resource::<Convoys>());
}

/// The land is not an enemy's, and level enough for the building. The C# version only asks for the slope.
pub fn may_build(
    terrain: &Terrain,
    territory: &Territory,
    relations: &Relations,
    kind: BuildingKind,
    owner: u8,
    at: Vec2,
) -> bool {
    level_enough(terrain, at, kind.def().half)
        && terrain.has_oil_for(kind, at)
        && !territory::is_hostile(territory.at(at), relations, owner)
}

/// Ground steeper than 30° cannot be levelled for a building.
pub fn level_enough(terrain: &Terrain, at: Vec2, half: Vec2) -> bool {
    const UPRIGHT: f32 = 0.866;
    [
        (0.0, 0.0),
        (1.0, 1.0),
        (-1.0, 1.0),
        (1.0, -1.0),
        (-1.0, -1.0),
    ]
    .into_iter()
    .all(|(x, y)| terrain.normal(at + half * Vec2::new(x, y)).y >= UPRIGHT)
}

/// Rows of these units, of those that still live.
fn rows(entities: &Entities, who: &[Entity]) -> Vec<usize> {
    who.iter()
        .filter_map(|e| Some(entities.get_spawned(*e).ok()?.table_row.index()))
        .collect()
}

/// Carries out what has been ordered since the last tick.
pub fn carry_out(
    mut jobs: ResMut<Jobs>,
    mut commands: Commands,
    mut nav: ResMut<Nav>,
    mut land: ResMut<Land>,
    mut economy: ResMut<Economy>,
    mut events: ResMut<Events>,
    pits: Res<Pits>,
    (territory, relations, powers, entities): (
        Res<Territory>,
        Res<Relations>,
        Res<Powers>,
        &Entities,
    ),
    mut lists: (
        ResMut<Trenches>,
        ResMut<Levels>,
        ResMut<Market>,
        ResMut<Posts>,
        Option<ResMut<Barter>>,
    ),
    mut buildings: mend::Standing,
    mut units: Query<Ordered>,
    mut workers: Query<&mut Work>,
) {
    if jobs.0.is_empty() {
        return;
    }
    let (trenches, levels, market, posts, barter) = &mut lists;
    // New walls are only known to the queries in the next tick, so all of them wait for their map together.
    for job in jobs.0.drain(..) {
        match job {
            Job::Road { owner, through } => {
                let side = &mut economy.side[owner as usize];
                let built = roads::build(&mut land, &nav.map, side, &through);
                if let Some((min, max)) = built {
                    land.changed(&mut nav, min, max);
                    events.dug.push((min, max));
                }
            }
            Job::Wall {
                owner,
                kind,
                from,
                to,
            } => {
                let standing = || buildings.iter().map(|b| b.1);
                let plan = walls::plan(
                    &nav.map,
                    &land.terrain,
                    &land.roads,
                    standing,
                    (kind, owner),
                    from,
                    to,
                );
                let Ok(plan) = plan else { continue };
                let foreign = |at| territory::is_hostile(territory.at(at), &relations, owner);
                let (money, people) = walls::price(&plan);
                let (money, people) = powers.price(owner, money, people);
                if plan.iter().any(|t| foreign(t.at))
                    || !economy.side[owner as usize].pay(money, people)
                {
                    continue;
                }
                for tile in &plan {
                    base::put_up_turned(
                        &mut commands,
                        &mut land,
                        tile.kind,
                        owner,
                        tile.frame(),
                        false,
                    );
                }
                let (min, max) = walls::bounds(&plan);
                land.changed(&mut nav, min, max);
                walls::clear(&nav.map, &mut units, &plan);
            }
            Job::Trench {
                owner,
                units: who,
                from,
                to,
            } => {
                let line = trench::Trench::new(owner, from, to);
                if trench::fits(&nav.map, &trenches.0, &line).is_ok() {
                    trenches.0.push(line);
                    trench::line_up(&nav.map, &mut units, &mut workers, &who, &line);
                }
            }
            Job::Man { units: who, at } => {
                let line = trenches.0.iter().find(|t| t.distance(at) < trench::WIDE);
                let left = match line {
                    Some(line) => trench::line_up(&nav.map, &mut units, &mut workers, &who, line),
                    None => who,
                };
                // Vehicles go there, too, but stay above it.
                let rows = rows(entities, &left);
                orders::send(&nav.map, &mut units, &rows, at, Mode::Move);
            }
            Job::Level { owner, from, to } => {
                let standing = buildings.iter().map(|b| b.1);
                let area = level::area(owner, from, to);
                let others = levels.0.iter().map(level::Level::area);
                if level::fits(&land.terrain, &pits.0, others, standing, &area).is_ok() {
                    levels.add(&land.terrain, area, from);
                }
            }
            Job::Demolish {
                owner,
                building,
                line,
            } => {
                let gone = mend::to_tear_down(&buildings, owner, building, line);
                for id in gone {
                    posts.empty(id);
                    mend::tear_down(
                        id,
                        &mut commands,
                        &mut land,
                        &mut nav,
                        &mut economy,
                        &mut events,
                        &mut buildings,
                        &powers,
                    );
                }
            }
            Job::Mend {
                owner,
                building,
                on,
            } => {
                if let Ok((_, mut b, _)) = buildings.get_mut(building)
                    && b.owner == owner
                {
                    b.care.mend = on && b.done;
                }
            }
            Job::First {
                owner,
                building,
                on,
            } => {
                if let Ok((_, mut b, _)) = buildings.get_mut(building)
                    && b.owner == owner
                {
                    b.care.first = on;
                }
            }
            Job::Convoys {
                owner,
                building,
                rides,
            } => {
                if let Ok((_, mut b, _)) = buildings.get_mut(building)
                    && b.owner == owner
                {
                    b.care.rides = rides;
                }
            }
            Job::Limits {
                owner,
                building,
                good,
                buy,
                sell,
            } => {
                if let Ok((_, mut b, _)) = buildings.get_mut(building)
                    && b.owner == owner
                    && b.kind.stores()
                {
                    let most = b.kind.def().room[good as usize];
                    b.care.buy[good as usize] = buy.clamp(0, most);
                    b.care.sell[good as usize] = sell.clamp(0, most);
                }
            }
            Job::Trade {
                owner,
                building,
                good,
                buy,
            } => {
                if let Some(barter) = barter {
                    let more = if buy { barter::ORDER } else { -barter::ORDER };
                    barter.ask(nav.tick, owner, good, more);
                    continue;
                }
                let side = &mut economy.side[owner as usize];
                market.order(
                    &nav,
                    &mut commands,
                    &mut buildings,
                    side,
                    &powers,
                    (owner, building, good, buy),
                );
            }
            Job::Want {
                owner,
                good,
                amount,
            } => {
                if let Some(barter) = barter {
                    barter.want(nav.tick, owner, good, amount);
                }
            }
            Job::People { owner, buy, count } => {
                // Nobody comes from beyond the edge of the world.
                if barter.is_none() {
                    market.people(&mut economy.side[owner as usize], buy, count);
                }
            }
            Job::Enter {
                units: who,
                building,
            } => {
                let Ok((_, b, _)) = buildings.get(building) else {
                    continue;
                };
                let left = posts.send(&nav.map, &mut units, &who, building, b);
                // Those without a place go there and stay outside.
                let rows = rows(entities, &left);
                orders::send(&nav.map, &mut units, &rows, b.at, Mode::Move);
            }
            Job::Leave { owner, building } => {
                if buildings.get(building).is_ok_and(|b| b.1.owner == owner) {
                    posts.empty(building);
                }
            }
        }
    }
}
