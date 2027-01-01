//! Workers and trucks. A planner gives everybody who has nothing to do the most urgent errand: building sites
//! first, then factories that run low, then full producers, and all other workers dig. It ports the ideas of
//! `SmartLogisticsSystem`, `EconJobSystem` and `MinerSystem` in one place.
//!
//! What is promised to whom is not kept anywhere: each plan adds it up from the errands people are on. So it
//! cannot be wrong for long, whoever dies on the way.

use crate::same;
use super::buildings::{BuildingKind, Site};
use super::convoy::{self, Convoys, Held, Load, Rides, Why};
use super::economy::{Crew, Economy};
use super::nation::{powers::Powers, science};
use super::pit::{Pit, Pits};
use super::travel::{Mode, Order, Route};
use super::units::{Chassis, Good, Goods, TICKS, UnitKind};
use super::works::{level::Levels, market::Market, mend};
use super::{Building, Health, Height, OWNERS, Pos, Sea, Unit, air};
use crate::nav::{Nav, NavMap};
use bevy::math::Vec2;
use bevy::prelude::*;
use rayon::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub enum Task {
    /// Waits for an errand.
    Idle,
    /// Stays where the player has sent it.
    Held,
    /// Goes to `from` and loads.
    Fetch,
    /// Goes to `to` and unloads.
    Bring,
    /// Goes to its pit and digs.
    Dig,
    /// Takes the ore to the mill `to`.
    Smelt,
    /// Repairs the building `to`.
    Mend,
    /// Levels the area with the number `pit`.
    Grade,
    /// A truck of the market, which nobody else gives orders to.
    Trade,
}

#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Work {
    pub task: Task,
    pub good: Good,
    asked: i32,
    pub load: i32,
    pub ore: f32,
    from: Entity,
    to: Entity,
    pit: u16,
    /// The player has chosen the pit; it always comes back.
    loyal: bool,
    /// Ticks until it is done loading or digging.
    wait: u16,
    /// Ticks until it gives up on the trip.
    left: u16,
}

/// Goods on their way between two places, and how many carry them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Trip {
    pub owner: u8,
    /// Number of the good, or 3 for ore.
    pub good: u8,
    pub count: u16,
    pub from: Vec2,
    pub to: Vec2,
}

/// What all carriers are doing, one entry for each way and good.
pub fn trips(world: &mut World, list: &mut Vec<Trip>) {
    let pits = world.resource::<Pits>().0.clone();
    let mut units = world.query::<(&Unit, &Work)>();
    let mut all: Vec<(u8, u8, Entity, Entity, u16)> = Vec::new();
    for run in &world.resource::<Convoys>().runs {
        all.push((run.owner, run.good as u8, run.from, run.to, 0));
    }
    for (unit, work) in units.iter(world) {
        let good = work.good as u8;
        match work.task {
            Task::Fetch | Task::Bring => all.push((unit.owner, good, work.from, work.to, 0)),
            Task::Smelt => all.push((unit.owner, 3, work.to, work.to, work.pit)),
            _ => {}
        }
    }
    all.sort_unstable();
    for same in all.chunk_by(|a, b| a == b) {
        let (owner, good, from, to, pit) = same[0];
        let place = |id: Entity| world.get::<Building>(id).map(|b| b.at);
        let from = match good {
            3 => pits.get(usize::from(pit)).map(|p| p.at),
            _ => place(from),
        };
        if let (Some(from), Some(to)) = (from, place(to)) {
            list.push(Trip {
                owner,
                good,
                count: same.len() as u16,
                from,
                to,
            });
        }
    }
}

impl Default for Work {
    fn default() -> Self {
        Self {
            task: Task::Idle,
            good: Good::Steel,
            asked: 0,
            load: 0,
            ore: 0.0,
            from: Entity::PLACEHOLDER,
            to: Entity::PLACEHOLDER,
            pit: 0,
            loyal: false,
            wait: 0,
            left: 0,
        }
    }
}

impl Work {
    /// The player sends it somewhere.
    pub fn hold(&mut self) {
        if self.task == Task::Trade {
            return;
        }
        self.task = Task::Held;
        self.loyal = false;
    }

    /// Back to work, for a pit if there is one.
    pub fn resume(&mut self, pit: Option<u16>) {
        if self.task == Task::Trade {
            return;
        }
        self.task = Task::Idle;
        self.loyal = pit.is_some();
        self.pit = pit.unwrap_or(0);
    }

    pub fn trading(good: Good, load: i32) -> Self {
        Self {
            task: Task::Trade,
            good,
            load,
            ..Self::default()
        }
    }
}

/// Ticks for loading or unloading, and for digging one load.
const HANDLE: u16 = 30;
const DIG: u16 = 200;
/// Longest time at a building that is being repaired.
const MEND_TICKS: u16 = 6000;
/// Ticks between two plans.
const EVERY: u32 = 25;
/// What it means to change to another pit, in metres; how many times the way from there to the nearest mill counts, and
/// the longest way that is told from others.
const SETTLED: f32 = 400.0;
const TRIPS: f32 = 4.0;
const LONG_WAY: f32 = 2500.0;
/// Load that is worth a walk.
const LEAST: i32 = 6;
/// Workers that repair one building together.
const MENDERS: i32 = 8;

/// Close enough to the building to load and unload.
pub(super) fn at_door(b: &Building, p: Vec2, radius: f32) -> bool {
    b.frame().near(p).distance(p) < radius + 3.0
}

/// A place at the wall that faces `from`, or at another one if there is no room.
pub(super) fn door(map: &NavMap, b: &Building, from: Vec2, radius: f32, seed: u32) -> Option<Vec2> {
    let frame = b.frame();
    let half = frame.half;
    let region = map.region(from)?;
    let way = frame.inner(from);
    let aside = (seed % 8) as f32 / 8.0 - 0.44;
    let mut sides = [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y].map(|n| {
        let out = n * (half * n.abs()).element_sum() + n * (radius + 1.0);
        let along = n.perp().abs();
        let wall = (half * along).element_sum();
        let place = (way.dot(along) + aside * wall).clamp(-wall, wall);
        frame.outer(out + along * place)
    });
    sides.sort_by(|a, b| {
        a.distance_squared(from)
            .total_cmp(&b.distance_squared(from))
    });
    sides.iter().find_map(|p| {
        map.nearest_free(*p, Some(region), 3)
            .filter(|p| at_door(b, *p, radius))
    })
}

/// A place for a ship beside the building, the one nearest to `from`.
pub(super) fn dock(
    sea: &NavMap,
    b: &Building,
    from: Option<Vec2>,
    radius: f32,
    beam: f32,
) -> Option<Vec2> {
    if sea.is_closed() {
        return None;
    }
    let half = b.kind.def().half;
    let own = from.map(|from| sea.region(from));
    let mut best: Option<(f32, Vec2)> = None;
    for i in 0..16 {
        let way = same::from_angle(i as f32 * std::f32::consts::TAU / 16.0);
        let wall = (half / way.abs().max(Vec2::splat(1e-6))).min_element();
        // Off the wall by the length of the ship, or alongside where the water ends sooner.
        for off in [radius + 1.0, (radius + beam) * 0.5, beam + 2.0] {
            let p = b.at + way * (wall + off);
            let region = sea.region(p);
            if region.is_none() || own.is_some_and(|own| own != region) || !at_door(b, p, radius) {
                continue;
            }
            let far = p.distance_squared(from.unwrap_or(p));
            if best.is_none_or(|(least, _)| far < least) {
                best = Some((far, p));
            }
            break;
        }
    }
    best.map(|b| b.1)
}

/// A helicopter takes loads this far from the building, if there is no room to land closer.
const HOOK: f32 = 60.0;

/// Where a helicopter lands beside the building, each in another direction. If nothing is free there, it goes over
/// the building.
pub(super) fn pad(land: &NavMap, b: &Building, radius: f32, seed: u32) -> Vec2 {
    let frame = b.frame();
    let way = same::from_angle(seed as f32 * 2.399_963);
    let wall = (frame.half / way.abs().max(Vec2::splat(1e-6))).min_element();
    let beside = frame.outer(way * (wall + radius + 2.0));
    land.nearest_free(beside, None, 20).unwrap_or(b.at)
}

/// The land and the sea; whoever carries something goes over one of them, or flies.
#[derive(Clone, Copy)]
struct Ways<'a>([&'a NavMap; 2]);

/// The third way, and the only area it has.
const AIR: usize = 2;
const EVERYWHERE: Option<u32> = Some(0);

impl Ways<'_> {
    fn of(kind: UnitKind) -> usize {
        if kind.flies() {
            AIR
        } else {
            usize::from(kind.sails())
        }
    }

    fn region(&self, kind: UnitKind, p: Vec2) -> Option<u32> {
        match Self::of(kind) {
            AIR => EVERYWHERE,
            way => self.0[way].region(p),
        }
    }

    fn door(&self, kind: UnitKind, b: &Building, from: Vec2, seed: u32) -> Option<Vec2> {
        let [land, sea] = self.0;
        let def = kind.def();
        if kind.sails() {
            dock(sea, b, Some(from), def.radius, def.beam)
        } else if kind.flies() {
            Some(pad(land, b, def.radius, seed))
        } else {
            door(land, b, from, def.radius, seed)
        }
    }

    /// Areas of land and of water from which the building can be reached. Aircraft come everywhere.
    fn regions(&self, b: &Building) -> [Option<u32>; 3] {
        let [land, sea] = self.0;
        let def = b.kind.def();
        let out = b.at + Vec2::new(0.0, def.half.y + 1.5);
        // Out at sea there is no way for trucks, even if land is not far.
        let ashore = def.site != Site::Water;
        let ship = Chassis::CargoShip.def();
        [
            land.nearest_free(out, None, 40)
                .filter(|_| ashore)
                .and_then(|p| land.region(p)),
            dock(sea, b, None, ship.radius, ship.beam).and_then(|p| sea.region(p)),
            EVERYWHERE,
        ]
    }
}

/// Adds what is brought and returns how much was taken. A site becomes healthier with each load, up to `full`.
pub(super) fn deliver(
    b: &mut Building,
    health: &mut Health,
    full: i32,
    good: Good,
    load: i32,
) -> i32 {
    let def = b.kind.def();
    let (g, limit) = (
        good as usize,
        if b.done { def.room } else { def.cost.goods },
    );
    let taken = load.min(limit[g] - b.stock[g]).max(0);
    b.stock[g] += taken;
    if !b.done {
        let all: i32 = def.cost.goods.iter().sum();
        let more = (full as f32 * taken as f32 / all as f32).ceil() as i32;
        health.0 = (health.0 + more).min(full);
        if b.stock == def.cost.goods {
            b.done = true;
            b.stock = [0; 3];
        }
    }
    taken
}

/// Sets off for `goal`, if there is a way.
pub(super) fn go(order: &mut Order, route: &mut Route, goal: Option<Vec2>) -> bool {
    if let Some(goal) = goal {
        *order = Order {
            mode: Mode::Move,
            goal,
            reach: 6.0,
        };
        *route = Route::NEW;
    }
    goal.is_some()
}

/// Takes everybody on an errand one step further.
pub fn carry(
    nav: Res<Nav>,
    sea: Res<Sea>,
    mut pits: ResMut<Pits>,
    mut levels: ResMut<Levels>,
    mut economy: ResMut<Economy>,
    powers: Res<Powers>,
    mut busy: Local<Vec<u32>>,
    mut buildings: Query<(Entity, &mut Building, &mut Health), Without<Unit>>,
    mut units: Query<(
        Entity,
        &Pos,
        &Height,
        &Unit,
        &mut Order,
        &mut Route,
        &mut Work,
    )>,
) {
    if buildings.is_empty() {
        return;
    }
    let map = &*nav.map;
    let ways = Ways([map, &sea.0.map]);
    let Some((id, at, height, unit, mut order, mut route, mut work)) =
        units.contiguous_iter_mut().unwrap().next()
    else {
        return;
    };
    let order = order.bypass_change_detection();
    let route = route.bypass_change_detection();
    let work = work.bypass_change_detection();
    // Most are still on their way to a building, and have nothing to do but to go on.
    let standing = buildings.as_readonly();
    busy.clear();
    busy.par_extend(
        (at, unit, &*route, &mut *work)
            .into_par_iter()
            .with_min_len(1024)
            .enumerate()
            .filter_map(|(row, (at, unit, route, w))| {
                let idle = matches!(w.task, Task::Idle | Task::Held | Task::Trade);
                if idle || !unit.kind.hauls() {
                    return None;
                }
                w.left = w.left.saturating_sub(1);
                if w.left == 0 {
                    w.task = Task::Idle;
                    return None;
                }
                let target = match w.task {
                    Task::Dig | Task::Grade => None,
                    Task::Fetch => Some(w.from),
                    _ => Some(w.to),
                };
                let goes_on = !route.arrived
                    && target.and_then(|t| standing.get(t).ok()).is_some_and(|(_, b, _)| {
                        unit.kind.flies() || !at_door(b, at.0, unit.kind.def().radius)
                    });
                (!goes_on).then_some(row as u32)
            }),
    );
    for row in busy.iter().map(|row| *row as usize) {
        let kind = unit[row].kind;
        let w = &mut work[row];
        let (p, def) = (at[row].0, kind.def());
        let seed = id[row].index_u32() ^ (nav.tick / 64);
        let (order, route) = (&mut order[row], &mut route[row]);

        if w.task == Task::Dig {
            let pit = &mut pits.0[w.pit as usize];
            if pit.is_empty() {
                (w.task, w.loyal) = (Task::Idle, false);
                continue;
            }
            let there = p.distance(order.goal) < 2.0 || route.arrived;
            if !there {
                continue;
            }
            if p.distance(pit.at) > pit.radius {
                let spot = map.nearest_free(pit.spot(seed), map.region(p), 8);
                go(order, route, spot);
                continue;
            }
            w.wait -= 1;
            if w.wait > 0 {
                continue;
            }
            w.ore = pit.dig();
            // The next mill, or one a little farther that has less to do.
            let mill = buildings
                .iter()
                .filter(|(_, b, _)| {
                    b.done && b.owner == unit[row].owner && b.kind == BuildingKind::SteelMill
                })
                .min_by(|a, b| {
                    let far = |b: &Building| b.at.distance(p) + b.ore * 0.05;
                    far(a.1).total_cmp(&far(b.1))
                });
            if let Some((mill, b, _)) = mill {
                (w.task, w.to) = (Task::Smelt, mill);
                w.start(p, b.at, def.speed, HANDLE);
                go(order, route, ways.door(kind, b, p, seed));
            } else {
                w.task = Task::Idle;
            }
            continue;
        }

        if w.task == Task::Grade {
            let there = p.distance(order.goal) < 2.0 || route.arrived;
            w.wait -= u16::from(there);
            if w.wait == 0 {
                // One stroke is one load; then it goes on to another place.
                w.task = Task::Idle;
                let number = seed.wrapping_mul(7).wrapping_add(nav.tick);
                if levels.strike(w.pit)
                    && let Some(spot) = levels.spot(w.pit, number)
                    && go(order, route, map.nearest_free(spot, map.region(p), 8))
                {
                    w.task = Task::Grade;
                    w.start(p, spot, def.speed, DIG);
                }
            }
            continue;
        }

        let target = if w.task == Task::Fetch { w.from } else { w.to };
        let Ok((_, mut b, mut health)) = buildings.get_mut(target) else {
            w.task = Task::Idle;
            continue;
        };
        // An aircraft may come past on its way, and has to land first, if it can.
        let flies = kind.flies();
        let low = || {
            if map.blocked(p) {
                air::WINCH + 3.0
            } else {
                1.0
            }
        };
        let near = if flies {
            route.arrived && at_door(&b, p, def.radius + HOOK)
        } else {
            at_door(&b, p, def.radius)
        };
        if near && flies && height[row].now > low() {
            continue;
        }
        if !near {
            // Stopped by the crowd in front of the door: another place at the wall.
            if route.arrived && !go(order, route, ways.door(kind, &b, p, seed)) {
                w.task = Task::Idle;
            }
            continue;
        }
        if !route.arrived {
            order.goal = p;
            *route = Route::REST;
        }
        if w.task == Task::Mend {
            let side = &mut economy.side[unit[row].owner as usize];
            let full = powers.walls(b.kind, b.owner);
            if !b.care.mend || !mend::strike(&mut b, &mut health, full, side) {
                w.task = Task::Idle;
            }
            continue;
        }
        w.wait = w.wait.saturating_sub(1);
        if w.wait > 0 {
            continue;
        }
        match w.task {
            Task::Fetch => {
                let g = w.good as usize;
                let got = if b.done {
                    w.asked.min(b.stock[g]).max(0)
                } else {
                    0
                };
                b.stock[g] -= got;
                w.load = got;
                w.task = Task::Idle;
                if got > 0
                    && let Ok((_, to, _)) = buildings.get(w.to)
                {
                    w.task = Task::Bring;
                    w.start(p, to.at, def.speed, HANDLE);
                    go(order, route, ways.door(kind, to, p, seed));
                }
            }
            Task::Bring => {
                let full = powers.walls(b.kind, b.owner);
                w.load -= deliver(&mut b, &mut health, full, w.good, w.load);
                w.task = Task::Idle;
            }
            _ => {
                b.ore += w.ore;
                w.ore = 0.0;
                w.task = Task::Idle;
            }
        }
    }
}

impl Work {
    fn start(&mut self, from: Vec2, to: Vec2, speed: f32, wait: u16) {
        self.wait = wait;
        // Three times the straight way and half a minute.
        let seconds = from.distance(to) / speed * 3.0 + 30.0;
        self.left = wait.saturating_add((seconds * TICKS).min(60_000.0) as u16);
    }
}

/// A building as the planner sees it.
struct Place {
    id: Entity,
    b: Building,
    /// Areas of land, of water and of the air it can be reached from.
    region: [Option<u32>; 3],
    /// Stock nobody has been sent for yet, and what is on its way here.
    free: Goods,
    coming: Goods,
    /// Workers who repair it.
    menders: i32,
}

impl Place {
    /// What can be taken from here to `to`. A shipyard gives what it does not need itself, and for something
    /// that is built in the water all it has, because trucks bring nothing there. Labs only get chips of which
    /// there are enough.
    fn has_to_give(&self, good: Good, to: &Place) -> i32 {
        let (kind, free) = (self.b.kind, self.free[good as usize]);
        if !self.b.done {
            0
        } else if kind.stores() || kind.gives() == Some(good) {
            let kept = if to.b.done {
                science::kept(to.b.kind, good)
            } else {
                0
            };
            free - kept
        } else if kind == BuildingKind::Shipyard {
            let at_sea = to.b.kind.def().site == Site::Water;
            free - if at_sea { 0 } else { self.b.wants(good) }
        } else {
            0
        }
    }

    /// Everybody can bring here what there is too much of.
    fn keeps(&self) -> bool {
        self.b.done && (self.b.kind.stores() || self.b.kind == BuildingKind::Shipyard)
    }

    /// One can go from one to the other this way: 0 over land, 1 over the water, 2 through the air.
    fn joins(&self, other: &Place, way: usize) -> bool {
        self.region[way].is_some() && self.region[way] == other.region[way]
    }

    fn lacks(&self, good: Good) -> i32 {
        let g = good as usize;
        let goal = if self.b.done {
            self.b.wants(good)
        } else {
            self.b.kind.def().cost.goods[g]
        };
        goal - self.b.stock[g] - self.coming[g]
    }

    fn room(&self, good: Good) -> i32 {
        let g = good as usize;
        self.b.kind.def().room[g] - self.b.stock[g] - self.coming[g]
    }
}

struct Errand {
    good: Good,
    to: usize,
    /// Only from here.
    from: Option<usize>,
    amount: i32,
    rank: u8,
    /// How well it is supplied already.
    fill: f32,
}

pub fn plan(
    nav: Res<Nav>,
    sea: Res<Sea>,
    pits: Res<Pits>,
    levels: Res<Levels>,
    powers: Res<Powers>,
    mut economy: ResMut<Economy>,
    mut commands: Commands,
    mut convoys: ResMut<Convoys>,
    market: Res<Market>,
    mut buildings: Query<(Entity, &mut Building), Without<Unit>>,
    mut units: Query<(Entity, &Pos, &Unit, &mut Order, &mut Route, &mut Work)>,
) {
    if buildings.is_empty() {
        return;
    }
    let map = &*nav.map;
    let ways = Ways([map, &sea.0.map]);
    convoys.tidy(nav.tick);
    for owner in 0..OWNERS as u8 {
        if !(nav.tick + u32::from(owner) * 3).is_multiple_of(EVERY) {
            continue;
        }
        let mut places: Vec<Place> = buildings
            .iter()
            .filter(|(_, b)| b.owner == owner)
            .filter(|(_, b)| !b.done || !b.kind.is_wall() || b.care.mend)
            .map(|(id, b)| Place {
                id,
                b: *b,
                region: ways.regions(b),
                free: if b.done { b.stock } else { [0; 3] },
                coming: [0; 3],
                menders: 0,
            })
            .collect();
        if places.is_empty() {
            continue;
        }
        let Some((id, at, unit, mut order, mut route, mut work)) =
            units.contiguous_iter_mut().unwrap().next()
        else {
            return;
        };
        let order = order.bypass_change_detection();
        let route = route.bypass_change_detection();
        let work = work.bypass_change_detection();

        let mut crew = Crew::default();
        let mut diggers = vec![0u32; pits.0.len()];
        let mut graders = vec![0u32; levels.0.len()];
        let mut idle: Vec<usize> = Vec::new();
        let convoyed = convoys.on[owner as usize];
        for run in convoys.runs.iter().filter(|r| r.owner == owner) {
            if let Some(to) = places.iter_mut().find(|p| p.id == run.to) {
                to.coming[run.good as usize] += run.load;
            }
        }
        for row in 0..unit.len() {
            if unit[row].owner != owner || !unit[row].kind.hauls() {
                continue;
            }
            // With convoys, vehicles and ships are only there for people.
            if convoyed && !unit[row].kind.is_person() {
                continue;
            }
            let w = &work[row];
            match w.task {
                Task::Idle => idle.push(row),
                Task::Held => crew.held += 1,
                Task::Dig | Task::Smelt => {
                    crew.digging += 1;
                    diggers[w.pit as usize] += 1;
                }
                Task::Fetch | Task::Bring => crew.hauling += 1,
                Task::Mend => {
                    crew.building += 1;
                    if let Some(place) = places.iter_mut().find(|p| p.id == w.to) {
                        place.menders += 1;
                    }
                }
                Task::Grade => {
                    crew.building += 1;
                    if let Some(i) = levels.0.iter().position(|l| l.id == w.pit) {
                        graders[i] += 1;
                    }
                }
                Task::Trade => {}
            }
            let g = w.good as usize;
            for place in &mut places {
                if w.task == Task::Fetch && place.id == w.from {
                    place.free[g] -= w.asked;
                }
                if w.task == Task::Fetch && place.id == w.to {
                    place.coming[g] += w.asked;
                }
                if w.task == Task::Bring && place.id == w.to {
                    place.coming[g] += w.load;
                }
            }
        }
        let mut send = |row: usize, to: &Building, w: &mut Work| {
            let (p, kind) = (at[row].0, unit[row].kind);
            let Some(goal) = ways.door(kind, to, p, id[row].index_u32()) else {
                w.task = Task::Idle;
                return;
            };
            w.start(p, to.at, kind.def().speed, HANDLE);
            go(&mut order[row], &mut route[row], Some(goal));
        };

        // Whoever still carries something gets rid of it first.
        idle.retain(|&row| {
            let (p, w) = (at[row].0, &mut work[row]);
            let way = Ways::of(unit[row].kind);
            let own = ways.region(unit[row].kind, p);
            if w.load == 0 && w.ore == 0.0 {
                return own.is_some();
            }
            let good = w.good;
            let near = |rank: &dyn Fn(&Place) -> bool| {
                (0..places.len())
                    .filter(|i| own.is_some() && places[*i].region[way] == own)
                    .filter(|i| rank(&places[*i]))
                    .min_by(|a, b| {
                        let far = |i: usize| places[i].b.at.distance_squared(p);
                        far(*a).total_cmp(&far(*b))
                    })
            };
            let to = if w.ore > 0.0 {
                near(&|p| p.b.done && p.b.kind == BuildingKind::SteelMill)
            } else {
                near(&|p| !p.b.done && p.lacks(good) > 0)
                    .or_else(|| near(&|p| p.b.done && p.lacks(good) > 0))
                    .or_else(|| near(&|p| p.keeps() && p.room(good) > 0))
            };
            if let Some(to) = to {
                w.task = if w.ore > 0.0 {
                    crew.digging += 1;
                    Task::Smelt
                } else {
                    crew.hauling += 1;
                    places[to].coming[good as usize] += w.load;
                    Task::Bring
                };
                w.to = places[to].id;
                send(row, &places[to].b, w);
            } else {
                crew.idle += 1;
            }
            false
        });

        // The nearest workers repair what the player has pointed out, if there is money.
        let can_pay = economy.side[owner as usize].can_pay(1, 0);
        for place in places.iter().filter(|p| p.b.care.mend && can_pay) {
            for _ in place.menders..MENDERS {
                let near = |row: &usize| {
                    let p = at[*row].0;
                    let can = unit[*row].kind.is_person()
                        && map.region(p).is_some()
                        && map.region(p) == place.region[0];
                    can.then(|| p.distance_squared(place.b.at))
                };
                let next = (0..idle.len())
                    .filter_map(|i| Some((near(&idle[i])?, i)))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let Some((_, i)) = next else { break };
                let row = idle.swap_remove(i);
                let w = &mut work[row];
                (w.task, w.to) = (Task::Mend, place.id);
                send(row, &place.b, w);
                w.left = w.left.saturating_add(MEND_TICKS);
                crew.building += 1;
            }
        }

        let flown = idle.iter().any(|row| unit[*row].kind.flies());
        let mut held: Vec<Held> = Vec::new();
        // Somebody more urgent waits for the money.
        let mut saves = false;
        for mut errand in errands(&places, flown) {
            // Whose money it is about: that of the one who needs it, or who wants to get rid of it.
            let asks = places[errand.from.unwrap_or(errand.to)].id;
            let mut since = convoys.since(asks, errand.good);
            let mut why = None;
            while convoyed && errand.amount > 0 {
                let side = &mut economy.side[owner as usize];
                let hold = |kind| science::hold(&powers, Unit { kind, owner });
                let age = since.map_or(0, |s| nav.tick - s);
                let near = [convoys.near, convoys.sites];
                let ride = match ride(&places, &errand, near, hold, age) {
                    Way::Workers => break,
                    Way::None => {
                        why = Some(Why::Nobody);
                        break;
                    }
                    Way::Ride(ride) => ride,
                };
                let (a, b) = (&places[ride.from], &places[errand.to]);
                let fee = convoys.fee(a.b.at.distance(b.b.at), ride.by_sea);
                let worth = ride.amount * market.price[errand.good as usize];
                why = if ride.amount < ride.least {
                    Some(Why::Few)
                } else if let Some(why) = convoys.waits(owner, a.id, b.id, nav.tick) {
                    Some(why)
                } else if ride.counts && worth < fee * convoy::WORTH {
                    Some(Why::Dear)
                } else if saves || !side.can_pay(fee, 0) {
                    convoys.tally[owner as usize].unpaid += 1;
                    saves = true;
                    Some(Why::Money)
                } else {
                    None
                };
                if why.is_some() {
                    break;
                }
                let load = Load {
                    owner,
                    from: (a.id, &a.b),
                    to: (b.id, &b.b),
                    good: errand.good,
                    amount: ride.amount,
                    by_sea: ride.by_sea,
                };
                if !convoys.send(&mut commands, (&nav, &sea.0.map), &powers, load) {
                    why = convoys.waits(owner, a.id, b.id, nav.tick);
                    break;
                }
                since = None;
                side.pay(fee, 0);
                let g = errand.good as usize;
                if let Ok((_, mut b)) = buildings.get_mut(a.id) {
                    b.stock[g] -= ride.amount;
                }
                places[ride.from].free[g] -= ride.amount;
                places[ride.from].b.stock[g] -= ride.amount;
                places[errand.to].coming[g] += ride.amount;
                errand.amount -= ride.amount;
            }
            if let Some(why) = why {
                held.push(Held {
                    owner,
                    at: asks,
                    good: errand.good,
                    why,
                    since: since.unwrap_or(nav.tick),
                });
                continue;
            }
            while errand.amount > 0 && !idle.is_empty() {
                let who = |row: usize| (at[row].0, unit[row]);
                let holds = |unit: Unit| science::hold(&powers, unit);
                // Aircraft are the fastest, and only made for this.
                let job = [AIR, 0, 1]
                    .into_iter()
                    .find_map(|way| give(&places, &idle, &errand, (who, holds), ways, way));
                let Some(job) = job else {
                    break;
                };
                let (i, from, amount) = job;
                let row = idle.swap_remove(i);
                let g = errand.good as usize;
                places[from].free[g] -= amount;
                places[errand.to].coming[g] += amount;
                errand.amount -= amount;
                let w = &mut work[row];
                w.task = Task::Fetch;
                w.good = errand.good;
                w.asked = amount;
                (w.from, w.to) = (places[from].id, places[errand.to].id);
                send(row, &places[from].b, w);
                crew.hauling += 1;
            }
        }

        if convoyed {
            convoys.held.retain(|h| h.owner != owner);
            convoys.held.append(&mut held);
        }

        // Everybody else digs, if somebody can use the ore.
        let mills = places.iter().map(|p| &p.b);
        let mills = mills.filter(|b| b.done && b.kind == BuildingKind::SteelMill);
        let mills: Vec<Vec2> = mills.map(|b| b.at).collect();
        let smelts = !mills.is_empty();
        for row in idle {
            let (p, w) = (at[row].0, &mut work[row]);
            // Land to be levelled comes first, unless the player has sent it to a pit.
            let area = (0..levels.0.len()).find(|i| {
                let level = &levels.0[*i];
                level.owner() == owner && graders[*i] < level.crew()
            });
            if let Some(i) = area.filter(|_| unit[row].kind.is_person() && !w.loyal)
                && let level = levels.0[i].id
                && let Some(spot) = levels.spot(level, id[row].index_u32() + nav.tick / EVERY)
                && go(
                    &mut order[row],
                    &mut route[row],
                    map.nearest_free(spot, map.region(p), 8),
                )
            {
                graders[i] += 1;
                crew.building += 1;
                (w.task, w.pit) = (Task::Grade, level);
                w.start(p, spot, unit[row].kind.def().speed, DIG);
                continue;
            }
            let chosen = |i: usize, pit: &Pit| {
                pit.owner == owner
                    && !pit.is_empty()
                    && if w.loyal {
                        w.pit as usize == i
                    } else {
                        diggers[i] < pit.crew()
                    }
            };
            // The walk there is long only once, that to a mill every time, and rich ground is worth both.
            let effort = |pit: &Pit| {
                let far = mills.iter().map(|m| (m.distance(pit.at) - pit.radius).max(0.0));
                let far = far.fold(f32::MAX, f32::min).min(LONG_WAY);
                (pit.at.distance(p) + SETTLED + far * TRIPS) / pit.rich.max(0.1)
            };
            let reached = |pit: &Pit| map.nearest_free(pit.at, map.region(p), 8).is_some();
            let pit = pits
                .0
                .iter()
                .enumerate()
                .filter(|(i, pit)| chosen(*i, pit) && (w.loyal || reached(pit)))
                .min_by(|a, b| effort(a.1).total_cmp(&effort(b.1)));
            let digs = smelts && unit[row].kind.is_person();
            let goal = pit.filter(|_| digs).and_then(|(i, pit)| {
                let spot = pit.spot(id[row].index_u32().wrapping_add(nav.tick / EVERY));
                Some((i, pit, map.nearest_free(spot, map.region(p), 8)?))
            });
            let Some((i, pit, goal)) = goal else {
                crew.idle += 1;
                continue;
            };
            diggers[i] += 1;
            crew.digging += 1;
            w.task = Task::Dig;
            w.pit = i as u16;
            w.start(p, pit.at, unit[row].kind.def().speed, DIG);
            go(&mut order[row], &mut route[row], Some(goal));
        }
        economy.side[owner as usize].crew = crew;
    }
}

/// Everything that should be carried somewhere, the most urgent first. `flown` says whether there is an aircraft
/// that can go where nobody else can.
fn errands(places: &[Place], flown: bool) -> Vec<Errand> {
    let mut list: Vec<Errand> = Vec::new();
    for (i, place) in places.iter().enumerate() {
        // The player wants this one supplied before all others.
        let first = place.b.care.first;
        for good in Good::ALL {
            let lacks = place.lacks(good);
            // The pieces of a wall take one steel each. Whoever brings a full load walks along the line with it.
            if !place.b.done && place.b.kind.is_wall() {
                let line = list.iter_mut().find(|e| {
                    let to = &places[e.to];
                    let site = e.good == good && !to.b.done && to.b.kind.is_wall();
                    site && to.region == place.region
                });
                if let Some(line) = line {
                    line.amount += lacks;
                    if lacks > 0 && places[line.to].lacks(good) <= 0 {
                        line.to = i;
                    }
                    continue;
                }
            }
            if !place.b.done {
                list.push(Errand {
                    good,
                    to: i,
                    from: None,
                    amount: lacks,
                    rank: 0,
                    fill: if first { -1.0 } else { 0.0 },
                });
                continue;
            }
            let wants = place.b.wants(good);
            let eager = first || place.b.owes[good as usize] > 0;
            if wants > 0 && (lacks * 4 >= wants || eager && lacks > 0) {
                list.push(Errand {
                    good,
                    to: i,
                    from: None,
                    amount: lacks,
                    rank: u8::from(!first),
                    fill: if first {
                        -1.0
                    } else {
                        1.0 - lacks as f32 / wants as f32
                    },
                });
            }
            // A producer that fills up stands still, and stores are where everybody finds things.
            if place.b.kind.gives() == Some(good) && place.free[good as usize] >= LEAST {
                let apart = |s: usize| !(places[s].joins(place, 0) || places[s].joins(place, 1));
                let store = (0..places.len())
                    .filter(|s| {
                        let there = &places[*s];
                        there.keeps() && (flown || !apart(*s)) && there.room(good) >= LEAST
                    })
                    .min_by(|a, b| {
                        let far = |s: usize| {
                            let far = places[s].b.at.distance_squared(place.b.at);
                            if places[s].b.care.first { -1.0 } else { far }
                        };
                        let by_air = apart(*a).cmp(&apart(*b));
                        by_air.then(far(*a).total_cmp(&far(*b)))
                    });
                if let Some(to) = store {
                    list.push(Errand {
                        good,
                        to,
                        from: Some(i),
                        amount: place.free[good as usize].min(places[to].room(good)),
                        rank: 2,
                        fill: 0.0,
                    });
                }
            }
        }
    }
    list.retain(|e| e.amount > 0);
    list.sort_by(|a, b| a.rank.cmp(&b.rank).then(a.fill.total_cmp(&b.fill)));
    list
}

/// Where the goods for this errand come from, if they go this way.
fn source(places: &[Place], errand: &Errand, way: usize) -> Option<usize> {
    let to = &places[errand.to];
    let least = if errand.rank == 2 { LEAST } else { 1 };
    (0..places.len())
        .filter(|i| *i != errand.to && errand.from.is_none_or(|f| f == *i))
        .filter(|i| places[*i].joins(to, way) && places[*i].has_to_give(errand.good, to) >= least)
        .min_by(|a, b| {
            // A detour for a full load is worth it.
            let far = |i: usize| {
                let short = LEAST.min(errand.amount) - places[i].has_to_give(errand.good, to);
                places[i].b.at.distance(to.b.at) + short.max(0) as f32 * 60.0
            };
            far(*a).total_cmp(&far(*b))
        })
}

/// What a convoy could bring.
struct Ride {
    from: usize,
    amount: i32,
    /// It does not set off for less.
    least: i32,
    /// Only if the goods are worth the fee.
    counts: bool,
    by_sea: bool,
}

/// Who carries what an errand is about.
enum Way {
    Ride(Ride),
    Workers,
    /// Nobody has it, or gets there.
    None,
}

/// The convoy for this errand, if it is not one for workers: over land, or else over the water. `age` says for how many
/// ticks the goods have been waiting.
fn ride(
    places: &[Place],
    errand: &Errand,
    [near, sites]: [f32; 2],
    hold: impl Fn(UnitKind) -> i32,
    age: u32,
) -> Way {
    /// A ship does not leave a producer for less.
    const SHIPLOAD: i32 = 100;
    let to = &places[errand.to];
    // Walls are built by hand.
    if to.b.care.rides == Rides::Never || !to.b.done && to.b.kind.is_wall() {
        return Way::Workers;
    }
    let near = if to.b.done { near } else { near.max(sites) };
    let mut none = Way::None;
    for by_sea in [false, true] {
        let Some(from) = source(places, errand, usize::from(by_sea)) else {
            continue;
        };
        let a = &places[from];
        if a.b.care.rides == Rides::Never || !by_sea && a.b.at.distance(to.b.at) <= near {
            none = Way::Workers;
            continue;
        }
        let hold = hold(convoy::vehicle(by_sea));
        let amount = errand.amount.min(a.has_to_give(errand.good, to)).min(hold);
        let full = if by_sea { SHIPLOAD.min(hold) } else { hold };
        // A producer says what is spent to empty it, everybody else what is spent to supply it.
        let gives = errand.rank == 2;
        let rides = if gives {
            a.b.care.rides
        } else {
            to.b.care.rides
        };
        let (least, late) = match (rides, gives) {
            (Rides::Swift, true) => (convoy::LOAD, false),
            (Rides::Swift, false) => (LEAST, false),
            // Nobody waits for these.
            (_, true) => (full, false),
            (Rides::Full, false) => (full, age >= convoy::LONG),
            (_, false) => (convoy::LOAD, age >= convoy::PATIENCE),
        };
        // A site takes what it still needs, and a factory never has room for more than it wants.
        let most = match to.b.done {
            _ if gives => i32::MAX,
            true => to.b.wants(errand.good),
            false => errand.amount,
        };
        return Way::Ride(Ride {
            from,
            amount,
            least: if late {
                LEAST.min(errand.amount)
            } else {
                least.min(most)
            },
            counts: !late && rides != Rides::Swift,
            by_sea,
        });
    }
    none
}

/// Who gets the errand, from where, and how much: the one who brings the most per second. `way` says whether
/// it is done over land, over the water or through the air.
fn give(
    places: &[Place],
    idle: &[usize],
    errand: &Errand,
    (who, holds): (impl Fn(usize) -> (Vec2, Unit), impl Fn(Unit) -> i32),
    ways: Ways,
    way: usize,
) -> Option<(usize, usize, i32)> {
    let to = &places[errand.to];
    let fits = |row: usize| Ways::of(who(row).1.kind) == way;
    if to.region[way].is_none() || !idle.iter().any(|row| fits(*row)) {
        return None;
    }
    let from = source(places, errand, way)?;
    let amount = errand.amount.min(places[from].has_to_give(errand.good, to));
    let (start, trip) = (places[from].b.at, places[from].b.at.distance(to.b.at));
    let per_unit = |row: usize| {
        let (at, unit) = who(row);
        let def = unit.kind.def();
        let seconds = (at.distance(start) + trip) / def.speed + 2.0 * f32::from(HANDLE) / TICKS;
        seconds / holds(unit).min(amount) as f32
    };
    let (i, row) = idle
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            let (at, unit) = who(**row);
            fits(**row) && ways.region(unit.kind, at) == to.region[way]
        })
        .min_by(|a, b| per_unit(*a.1).total_cmp(&per_unit(*b.1)))?;
    let hold = holds(who(*row).1);
    // Until a ship is there, the rig has brought forth more.
    let amount = if way == 1 && errand.rank == 2 {
        to.room(errand.good)
    } else {
        amount
    };
    Some((i, from, amount.min(hold)))
}
