//! Buildings: placing them, and the old, simple opponent that builds up his base and sends what he has in waves.
//! The one that plays today is in `machine`.

use super::air::Flight;
use super::airfield;
use super::arms::Arms;
use super::buildings::{BuildingKind, Site};
use super::convoy::Convoys;
use super::economy::Economy;
use super::fight::Gun;
use super::frame::Frame;
use super::nation::{powers::Powers, science::Rest};
use super::orders::{self, Command, Inbox, Ordered};
use super::outcome::{Character, Level};
use super::pit::{self, Pit, Pits};
use super::ships::{self, Helm};
use super::terrain::Terrain;
use super::travel::{Mode, Order, Route};
use super::units::{Domain, TICKS, UnitKind};
use super::work::Work;
use super::works::{self, garrison::Shelter, territory::Territory};
use super::{
    Asleep, Building, Contact, Each, Facing, HEALTH_UNIT, Health, Height, Land, OWNERS, Pos, Prev,
    Radius, Relations, Sea, Seen, Unit, Vel,
};
use crate::nav::{Nav, NavMap};
use crate::same;
use bevy::math::{IVec2, Vec2};
use bevy::prelude::*;

#[derive(Resource, serde::Serialize)]
pub struct Rules {
    pub unit_limit: u32,
    /// The same of a single owner, if it is less, and how many times the usual income he has.
    pub limit: Each<u32>,
    pub wealth: Each<f32>,
    /// Owners that are played by the machine.
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    pub machine: [bool; OWNERS],
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    pub level: [Level; OWNERS],
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    pub character: [Character; OWNERS],
    /// Seconds between two waves, and units a wave needs.
    pub wave_every: f32,
    pub wave_least: usize,
    /// How many times the money of the C# version everybody gets.
    pub pace: f32,
    /// Where new factories send what they make, if not in front of their door.
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    pub rally: [Option<Vec2>; OWNERS],
    /// Where somebody may begin on this map, if there are more places than can be guessed.
    pub seats: Vec<Vec2>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            unit_limit: 2000,
            limit: Each([u32::MAX; OWNERS]),
            wealth: Each([1.0; OWNERS]),
            machine: [false; OWNERS],
            level: [Level::Medium; OWNERS],
            character: [Character::default(); OWNERS],
            wave_every: 40.0,
            wave_least: 40,
            pace: 1.0,
            rally: [None; OWNERS],
            seats: Vec::new(),
        }
    }
}

impl Rules {
    /// The simple machine of this file plays this owner, and not the one of `machine`.
    pub fn is_old(&self, owner: usize) -> bool {
        self.machine[owner] && self.character[owner] == Character::Old
    }

    /// How many times the money and people of others this owner gets: only the hardest opponent has an advantage
    /// that is not in how it plays.
    pub fn gift(&self, owner: usize) -> f32 {
        let brutal = self.machine[owner] && self.level[owner] == Level::Brutal;
        self.wealth[owner] * if brutal { 1.5 } else { 1.0 }
    }

    /// Units this owner can have.
    pub fn limit(&self, owner: usize) -> u32 {
        self.unit_limit.min(self.limit[owner])
    }
}

/// All a unit consists of.
#[derive(Bundle)]
pub struct NewUnit {
    pub unit: Unit,
    pub at: Pos,
    pub prev: Prev,
    pub height: Height,
    pub velocity: Vel,
    pub radius: Radius,
    pub asleep: Asleep,
    pub contact: Contact,
    pub facing: Facing,
    pub health: Health,
    pub order: Order,
    pub route: Route,
    pub gun: Gun,
    pub arms: Arms,
    pub seen: Seen,
    pub work: Work,
    pub shelter: Shelter,
    pub helm: Helm,
    pub flight: Flight,
    pub rest: Rest,
}

pub fn unit(kind: UnitKind, owner: u8, at: Vec2, yaw: f32) -> NewUnit {
    let def = kind.def();
    // Submarines start under water.
    let dives = def.domain == Domain::Deep;
    let depth = if dives { ships::DEPTH } else { 0.0 };
    NewUnit {
        unit: Unit { kind, owner },
        at: Pos(at),
        prev: Prev(at),
        height: Height {
            now: depth,
            last: depth,
        },
        velocity: Vel(Vec2::ZERO),
        radius: Radius(def.radius),
        asleep: Asleep(false),
        contact: Contact(0),
        facing: Facing {
            body: yaw,
            turret: yaw,
            last_body: yaw,
            last_turret: yaw,
        },
        health: Health((def.health as f32 * HEALTH_UNIT) as i32),
        order: Order {
            mode: Mode::Move,
            goal: at,
            reach: 0.0,
        },
        route: Route::REST,
        gun: Gun::new(kind),
        arms: Arms::default(),
        seen: Seen::default(),
        work: Work::default(),
        shelter: Shelter::default(),
        helm: Helm::new(dives),
        flight: Flight::new(kind),
        rest: Rest::default(),
    }
}

/// Buildings stand on whole metres, so that their walls end where the blocked cells do.
pub fn snap(at: Vec2) -> Vec2 {
    at.round()
}

/// The ground under the building and a way around it are free, and it is the ground this building needs.
pub fn fits(map: &NavMap, sea: &NavMap, pits: &[Pit], kind: BuildingKind, at: Vec2) -> bool {
    const GAP: f32 = 2.0;
    let around = |free: &dyn Fn(IVec2) -> bool| {
        let half = (kind.def().half + GAP).as_ivec2();
        let middle = snap(at).as_ivec2();
        (-half.y..half.y).all(|y| (-half.x..half.x).all(|x| free(middle + IVec2::new(x, y))))
    };
    match kind.def().site {
        Site::Land => fits_with(map, pits, kind, at, GAP),
        Site::Water => around(&|cell| !sea.blocked_cell(cell)),
        // Its middle is on land and part of it may stand in the water.
        Site::Coast => {
            !map.blocked(snap(at))
                && water_beside(sea, kind, at).is_some()
                && pit::leaves_room(pits, kind, at)
                && around(&|cell| !map.blocked_cell(cell) || !sea.blocked_cell(cell))
        }
    }
}

/// Direction from the building to most of the water around it, if there is any.
pub fn water_beside(sea: &NavMap, kind: BuildingKind, at: Vec2) -> Option<Vec2> {
    if sea.is_closed() {
        return None;
    }
    let half = kind.def().half;
    // Outside its walls on every side: what is under its corners is no water any more once it stands there.
    let wall = |way: Vec2| (half / way.abs().max(Vec2::splat(1e-6))).min_element();
    let wet = (0..24)
        .map(|i| same::from_angle(i as f32 * std::f32::consts::TAU / 24.0))
        .filter(|way| !sea.blocked(at + way * (wall(*way) + 3.0)));
    let (sum, any) = wet.fold((Vec2::ZERO, None), |(sum, any), way| {
        (sum + way, any.or(Some(way)))
    });
    any.map(|first| sum.try_normalize().unwrap_or(first))
}

fn fits_with(map: &NavMap, pits: &[Pit], kind: BuildingKind, at: Vec2, gap: f32) -> bool {
    if !pit::leaves_room(pits, kind, at) {
        return false;
    }
    let half = (kind.def().half + gap).as_ivec2();
    let middle = snap(at).as_ivec2();
    (-half.y..half.y).all(|y| (-half.x..half.x).all(|x| !map.used_cell(middle + IVec2::new(x, y))))
}

/// The same for a building that may be turned. `paved` is ground on which nothing may be built although one can
/// walk there: runways, parking places, taxiways. What belongs to the water turns by itself.
pub fn fits_turned(
    (map, sea): (&NavMap, &NavMap),
    terrain: &Terrain,
    pits: &[Pit],
    mut paved: impl Iterator<Item = Frame>,
    kind: BuildingKind,
    frame: Frame,
) -> bool {
    if pits.iter().any(|p| p.is_near(&frame)) || paved.any(|p| p.overlaps(&frame)) {
        return false;
    }
    if kind.def().site != Site::Land {
        return fits(map, sea, pits, kind, frame.at);
    }
    let wide = frame.grown(2.0);
    let (min, max) = wide.bounds();
    let (lo, hi) = (min.floor().as_ivec2(), max.ceil().as_ivec2());
    let free = (lo.y..hi.y).all(|y| {
        (lo.x..hi.x).all(|x| {
            let middle = IVec2::new(x, y).as_vec2() + 0.5;
            wide.inner(middle).abs().cmpgt(wide.half).any() || !map.used_cell(IVec2::new(x, y))
        })
    });
    free && (!airfield::belongs(kind) || airfield::levels(terrain, &frame))
}

/// Where a building stands that is put up here.
pub fn site(kind: BuildingKind, at: Vec2, angle: f32) -> Frame {
    Frame {
        at: snap(at),
        half: kind.def().half,
        angle,
    }
}

/// Spawns the building, or a site if it is not `done`, and adds its footprint; navigation is up to the caller.
pub fn put_up(
    commands: &mut Commands,
    land: &mut Land,
    kind: BuildingKind,
    owner: u8,
    at: Vec2,
    done: bool,
) -> Entity {
    put_up_turned(commands, land, kind, owner, site(kind, at, 0.0), done)
}

/// The same for what may stand in any direction.
pub fn put_up_turned(
    commands: &mut Commands,
    land: &mut Land,
    kind: BuildingKind,
    owner: u8,
    frame: Frame,
    done: bool,
) -> Entity {
    let def = kind.def();
    let done = done || def.cost.goods == [0; 3];
    let health = if done { def.health as f32 } else { 1.0 };
    let entity = commands
        .spawn((
            Building {
                kind,
                owner,
                at: frame.at,
                angle: frame.angle,
                rally: frame.outer(Vec2::new(0.0, def.half.y + 30.0)),
                done,
                stock: [0; 3],
                ore: 0.0,
                making: None,
                progress: 0.0,
                made: 0,
                dearest: [0; 3],
                only: None,
                noticed: 1 << owner,
                care: works::Care::default(),
                roofed: false,
                owes: [0; 3],
            },
            Gun::default(),
            Health((health * HEALTH_UNIT) as i32),
        ))
        .id();
    if kind.is_gate() {
        land.gates.push((entity, frame.shape(), owner));
    } else if kind.is_flat() {
        land.flat.push((entity, frame));
    } else {
        land.built.push((entity, frame.shape()));
    }
    entity
}

/// What the opponent wants to have, the most important first.
const WISHES: [BuildingKind; 25] = {
    use BuildingKind::*;
    [
        SteelMill,
        Fundraising,
        Barracks,
        Enlistment,
        Refinery,
        ChipFactory,
        VehicleFactory,
        Fundraising,
        Fundraising,
        Storage,
        Barracks,
        Enlistment,
        VehicleFactory,
        Bunker,
        ResearchLab,
        Fundraising,
        SteelMill,
        ChipFactory,
        Fundraising,
        Barracks,
        Refinery,
        VehicleFactory,
        Enlistment,
        Bunker,
        Storage,
    ]
};
const WORKERS: u32 = 90;
const TRUCKS: usize = 4;
const PIT: f32 = 90.0;
/// Ships the opponent waits for before they set off.
const FLEET: usize = 6;

/// The opponent's economy: every two seconds he looks what is missing and gives the same commands as a player.
pub fn think(
    nav: Res<Nav>,
    rules: Res<Rules>,
    land: Res<Land>,
    pits: Res<Pits>,
    (economy, convoys): (Res<Economy>, Res<Convoys>),
    territory: Res<Territory>,
    (relations, powers): (Res<Relations>, Res<Powers>),
    mut inbox: ResMut<Inbox>,
    buildings: Query<&Building>,
    units: Query<&Unit>,
) {
    for owner in 0..OWNERS as u8 {
        let turn = nav.tick + u32::from(owner) * 5;
        // A weaker opponent looks after his base less often.
        let every = match rules.level[owner as usize] {
            Level::Easy => 160,
            Level::Medium => 40,
            Level::Hard => 30,
            Level::Brutal => 20,
        };
        if !rules.is_old(owner as usize) || !turn.is_multiple_of(every) {
            continue;
        }
        let own = || buildings.iter().filter(|b| b.owner == owner);
        let Some(home) = own()
            .find(|b| b.kind == BuildingKind::Headquarters)
            .or_else(|| own().next())
            .map(|b| b.at)
        else {
            continue;
        };
        let side = &economy.side[owner as usize];
        let queued = |kinds: &[UnitKind]| side.queue.iter().filter(|k| kinds.contains(k)).count();
        let making = |kind| own().filter(|b| b.making == Some(kind)).count();
        let mut make = |kind| {
            inbox.0.push(Command::Make {
                owner,
                kind,
                count: 1,
            });
        };
        if side.crew.all() < WORKERS && queued(&[UnitKind::WORKER]) == 0 {
            make(UnitKind::WORKER);
        }
        let trucks = units
            .iter()
            .filter(|u| u.owner == owner && u.kind == UnitKind::TRUCK)
            .count();
        if !convoys.on[owner as usize]
            && trucks + making(UnitKind::TRUCK) < TRUCKS
            && queued(&[UnitKind::TRUCK]) == 0
        {
            make(UnitKind::TRUCK);
        }
        if queued(&[UnitKind::RIFLEMAN]) < 2 {
            make(UnitKind::RIFLEMAN);
        }
        let armored = [UnitKind::TANK, UnitKind::IFV, UnitKind::CAR];
        if queued(&armored) == 0 {
            make(armored[(nav.tick / 40 % 3) as usize]);
        }

        if pits.0.iter().all(|p| p.owner != owner || p.is_empty()) {
            let mill = own().find(|b| b.kind == BuildingKind::SteelMill);
            let near = mill.map_or(home, |b| b.at);
            let place = around(near).skip(100).find(|at| {
                pit::fits(
                    &nav.map,
                    &land.terrain,
                    &pits.0,
                    buildings.iter().map(Building::frame),
                    *at,
                    PIT,
                ) && nav.map.region(*at) == nav.map.region(door(&nav.map, near))
            });
            if let Some(at) = place {
                inbox.0.push(Command::Pit {
                    owner,
                    at,
                    radius: PIT,
                });
            }
        }

        if own().filter(|b| !b.done).count() >= 2 {
            continue;
        }
        let mut have = [0u8; BuildingKind::COUNT];
        own().for_each(|b| have[b.kind as usize] += 1);
        let missing = WISHES.into_iter().find(|k| {
            let there = have[*k as usize] > 0;
            have[*k as usize] = have[*k as usize].saturating_sub(1);
            !there
        });
        if let Some(kind) = missing
            && let cost = &kind.def().cost
            && let (money, people) = powers.price(owner, cost.money, cost.people)
            && side.can_pay(money, people)
        {
            let place = around(home).skip(12).find(|at| {
                fits_with(&nav.map, &pits.0, kind, *at, 9.0)
                    && works::may_build(&land.terrain, &territory, &relations, kind, owner, *at)
                    && nav.map.region(*at) == nav.map.region(door(&nav.map, home))
            });
            if let Some(at) = place {
                inbox.0.push(Command::Build {
                    kind,
                    owner,
                    at,
                    angle: 0.0,
                });
            }
        }
    }
}

fn door(map: &NavMap, at: Vec2) -> Vec2 {
    map.nearest_free(at, None, 60).unwrap_or(at)
}

/// Places in a growing spiral, about 9 metres apart, up to half a kilometre away.
fn around(middle: Vec2) -> impl Iterator<Item = Vec2> {
    (0..8000).map(move |i| middle + same::from_angle(i as f32 * 2.399963) * (i as f32).sqrt() * 5.6)
}

/// From time to time everybody of the opponent's who can fight and stands around goes for the nearest enemy building, or for
/// the enemy's units when there is none left.
pub fn attack(
    nav: Res<Nav>,
    sea: Res<Sea>,
    rules: Res<Rules>,
    relations: Res<Relations>,
    buildings: Query<&Building>,
    mut units: Query<Ordered>,
) {
    let every = (rules.wave_every * TICKS) as u32;
    // The army and the fleet, who each have their own way.
    let sides = (0..OWNERS as u8).flat_map(|owner| [(owner, false), (owner, true)]);
    for (owner, sails) in sides {
        let turn = nav.tick + u32::from(owner) * 37;
        if !rules.is_old(owner as usize) || !turn.is_multiple_of(every) {
            continue;
        }
        let Some((at, unit, _, route, gun)) = units.contiguous_iter_mut().unwrap().next() else {
            return;
        };
        let idle: Vec<usize> = (0..at.len())
            .filter(|r| {
                unit[*r].owner == owner
                    && unit[*r].kind.fights()
                    && unit[*r].kind.sails() == sails
                    && route[*r].arrived
                    && gun[*r].target().is_none()
            })
            .collect();
        let least = if sails { FLEET } else { rules.wave_least };
        if idle.len() < least {
            continue;
        }
        let middle = idle.iter().map(|r| at[*r].0).sum::<Vec2>() / idle.len() as f32;
        let nearest = |places: &mut dyn Iterator<Item = Vec2>| {
            places.min_by(|a, b| {
                a.distance_squared(middle)
                    .total_cmp(&b.distance_squared(middle))
            })
        };
        let enemies = relations.enemies(owner);
        let foe = |other: u8| enemies >> other & 1 != 0;
        let worth = |b: &&Building| foe(b.owner) && !b.kind.is_wall();
        let goal = nearest(&mut buildings.iter().filter(worth).map(|b| b.at)).or_else(|| {
            nearest(
                &mut (0..at.len())
                    .filter(|r| foe(unit[*r].owner))
                    .map(|r| at[r].0),
            )
        });
        if let Some(goal) = goal {
            let map = if sails { &sea.0.map } else { &nav.map };
            orders::send(map, &mut units, &idle, goal, Mode::Attack);
        }
    }
}
