//! Money and people, which belong to a side as a whole, and what the producing buildings do
//! (`Economy.cs`, `ProductionSystem.cs`). Goods lie in buildings; `work` moves them.

use super::air::Flight;
use super::airfield::Airfields;
use super::base::{self, NewUnit, Rules};
use super::buildings::BuildingKind;
use super::ferry::Ferries;
use super::groups::Groups;
use super::nation::{perks::Stat, powers::Powers};
use super::travel::{Mode, Order, Route};
use super::units::{Category, DT, Goods, UnitKind};
use super::{Building, Land, OWNERS, Sea, Stats};
use crate::nav::{Nav, NavMap};
use crate::same::{self, SameAngle};
use bevy::math::Vec2;
use bevy::prelude::*;

/// Money per second of the first fundraising centre, people of the first enlistment office. Each further one
/// brings `DECAY` of the one before.
const MONEY: f64 = 1.0;
const PEOPLE: f64 = 0.5;
const DECAY: f64 = 0.8;
/// Ticks for one unit of oil and of chips; a unit of chips takes one of steel.
pub const OIL_EVERY: u32 = 40;
/// A rig out at sea brings ten times as much as a refinery, but only ships get there. How much it is in the end depends
/// on the place (`riches`).
pub const RIG_EVERY: u32 = 4;
const CHIPS_EVERY: u32 = 200;
/// Ore in a unit of steel. A load is worth 2.4 at the surface and 4.8 in 33 m. The C# version moves other
/// volumes; both come to a few units per trip.
pub const ORE: f32 = 50.0;

#[derive(Clone, Default, serde::Serialize)]
pub struct Side {
    pub money: f64,
    pub people: f64,
    /// Both per second.
    pub income: [f64; 2],
    /// Units to be made, oldest first. They are paid for when a factory takes them.
    pub queue: Vec<UnitKind>,
    /// Whatever has been made is ordered again.
    pub repeat: bool,
    /// All goods in finished buildings.
    pub stock: Goods,
    /// Goods brought forth since the start.
    pub made: Goods,
    pub crew: Crew,
}

/// What workers and trucks are doing.
#[derive(Clone, Copy, Default, Debug, serde::Serialize)]
pub struct Crew {
    pub digging: u32,
    pub hauling: u32,
    /// They repair, or level land.
    pub building: u32,
    pub idle: u32,
    /// Where the player has sent them.
    pub held: u32,
}

impl Crew {
    pub fn all(&self) -> u32 {
        self.digging + self.hauling + self.building + self.idle + self.held
    }
}

impl Side {
    pub fn can_pay(&self, money: i32, people: i32) -> bool {
        self.money >= f64::from(money) && self.people >= f64::from(people)
    }

    pub fn pay(&mut self, money: i32, people: i32) -> bool {
        let enough = self.can_pay(money, people);
        if enough {
            self.money -= f64::from(money);
            self.people -= f64::from(people);
        }
        enough
    }
}

#[derive(Resource, Clone, Default, serde::Serialize)]
pub struct Economy {
    pub side: super::Each<Side>,
}

/// Something that happens every so many ticks is due, or more often by a factor.
fn due(tick: u32, every: u32, factor: f32) -> bool {
    if factor == 1.0 {
        return tick.is_multiple_of(every);
    }
    let count = |t: u32| (f64::from(t) * f64::from(factor) / f64::from(every)) as u64;
    count(tick) > count(tick.saturating_sub(1))
}

/// Income, smelting, oil and chips.
pub fn bring_forth(
    (nav, land): (Res<Nav>, Res<Land>),
    rules: Res<Rules>,
    powers: Res<Powers>,
    mut economy: ResMut<Economy>,
    mut buildings: Query<&mut Building>,
) {
    let mut count = [[0i32; 2]; OWNERS];
    let mut stock = [[0; 3]; OWNERS];
    for mut b in &mut buildings {
        if !b.done {
            continue;
        }
        let owner = b.owner as usize;
        let room = b.kind.def().room;
        match b.kind {
            BuildingKind::Fundraising => count[owner][0] += 1,
            BuildingKind::Enlistment => count[owner][1] += 1,
            BuildingKind::SteelMill => {
                let ore = ORE / powers.of(b.owner, Stat::Steel);
                if b.ore >= ore && b.stock[0] < room[0] {
                    b.ore -= ore;
                    b.stock[0] += 1;
                    economy.side[owner].made[0] += 1;
                }
            }
            BuildingKind::Refinery | BuildingKind::OilRig => {
                let every = if b.kind == BuildingKind::OilRig {
                    RIG_EVERY
                } else {
                    OIL_EVERY
                };
                let oil = powers.of(b.owner, Stat::Oil) * land.terrain.yields(b.kind, b.at);
                if due(nav.tick, every, oil) && b.stock[1] < room[1] {
                    b.stock[1] += 1;
                    economy.side[owner].made[1] += 1;
                }
            }
            BuildingKind::ChipFactory
                if due(nav.tick, CHIPS_EVERY, powers.of(b.owner, Stat::Chips))
                    && b.stock[0] > 0
                    && b.stock[2] < room[2] =>
            {
                b.stock[0] -= 1;
                b.stock[2] += 1;
                economy.side[owner].made[2] += 1;
            }
            _ => {}
        }
        for (sum, part) in stock[owner].iter_mut().zip(b.stock) {
            *sum += part;
        }
    }
    let sides = economy.side.iter_mut().zip(0..);
    for (((side, owner), count), stock) in sides.zip(count).zip(stock) {
        let series = |n: i32| (1.0 - DECAY.powi(n)) / (1.0 - DECAY);
        let gift = rules.gift(owner as usize);
        side.income = [
            MONEY * series(count[0]) * f64::from(gift * rules.pace * powers.of(owner, Stat::Money)),
            PEOPLE * series(count[1]) * f64::from(gift * powers.of(owner, Stat::People)),
        ];
        side.money += side.income[0] * f64::from(DT);
        side.people += side.income[1] * f64::from(DT);
        side.stock = stock;
    }
}

/// Factories take from their side's queue what they can make and pay for, and send it to their rally point.
pub fn produce(
    mut commands: Commands,
    nav: Res<Nav>,
    sea: Res<Sea>,
    rules: Res<Rules>,
    powers: Res<Powers>,
    mut stats: ResMut<Stats>,
    mut economy: ResMut<Economy>,
    mut fields: ResMut<Airfields>,
    (mut groups, mut ferries): (ResMut<Groups>, ResMut<Ferries>),
    mut buildings: Query<(Entity, &mut Building)>,
) {
    for (id, mut b) in &mut buildings {
        let owner = b.owner as usize;
        if !b.done || !b.kind.is_factory() {
            continue;
        }
        let Some(kind) = b.making else {
            if stats.units[owner] < rules.limit(owner) && !economy.side[owner].queue.is_empty() {
                let launches = b.kind.def().makes.contains(&Category::Naval)
                    && base::water_beside(&sea.0.map, b.kind, b.at).is_some();
                // A plane is only begun if there is a place for it to live.
                let room = |kind: UnitKind| {
                    if kind.sails() {
                        launches
                    } else {
                        !kind.needs_runway() || fields.home_at(id, kind.def().class).is_some()
                    }
                };
                let price = |kind: UnitKind| {
                    let cost = &kind.def().cost;
                    powers.price(owner as u8, cost.money, cost.people)
                };
                let b = &mut *b;
                b.making = take(&mut economy.side[owner], b, room, price);
                b.progress = 0.0;
            }
            continue;
        };
        b.progress += DT;
        if b.progress < kind.def().build * powers.of(b.owner, Stat::Time) {
            continue;
        }
        let health = powers.full(kind, b.owner);
        if kind.sails() {
            if let Some((door, goal, yaw)) = slip(&sea.0.map, &b, kind) {
                b.making = None;
                b.made += 1;
                let ship = commands.spawn(NewUnit {
                    order: Order {
                        mode: Mode::Move,
                        goal,
                        reach: 60.0,
                    },
                    route: Route::NEW,
                    health,
                    ..base::unit(kind, b.owner, door, yaw)
                });
                if !kind.hauls() {
                    groups.born(id, ship.id());
                }
                stats.units[owner] += 1;
            }
            continue;
        }
        let half = b.kind.def().half;
        if kind.needs_runway() {
            // It rolls out of the factory and lives at the place it gets. Others may have taken that meanwhile.
            let Some(home) = fields.home_at(id, kind.def().class) else {
                continue;
            };
            let errand = b.frame().near(b.rally).distance(b.rally) > 60.0;
            let link = fields.way_out(id);
            let yaw = link.map_or(0.0, |l| (l.gate - b.at).same_to_angle());
            let plane = commands.spawn(NewUnit {
                order: Order {
                    mode: Mode::Move,
                    goal: if errand { b.rally } else { b.at },
                    reach: 0.0,
                },
                route: if errand { Route::NEW } else { Route::REST },
                flight: Flight::made(kind, id, home, errand),
                health,
                ..base::unit(kind, b.owner, b.at, yaw)
            });
            fields.claim(plane.id(), home);
            groups.born(id, plane.id());
            (b.making, b.made) = (None, b.made + 1);
            stats.units[owner] += 1;
            continue;
        }
        let down = Vec2::new(0.0, half.y + kind.def().radius + 1.0);
        let Some(door) = nav.map.nearest_free(b.frame().outer(down), None, 30) else {
            continue;
        };
        let down = door - b.at;
        b.making = None;
        b.made += 1;
        // They line up around the rally point in a spiral, each farther out than the one before. Workers stay at
        // the door, where they get something to do.
        let i = (b.made % 220) as f32;
        let ring = (i * 0.32).sqrt() * (2.0 * kind.def().radius + 1.2);
        let middle = if kind.is_soldier() {
            b.rally
        } else {
            b.at + down * 1.6
        };
        let spot = middle + same::from_angle(i * 2.399963) * ring;
        let region = nav.map.region(door);
        let goal = nav.map.nearest_free(spot, region, 30).unwrap_or(door);
        let new = commands.spawn(NewUnit {
            order: Order {
                mode: Mode::Move,
                goal,
                reach: 12.0,
            },
            route: Route::NEW,
            health,
            ..base::unit(kind, b.owner, door, std::f32::consts::FRAC_PI_2)
        });
        if !kind.hauls() {
            groups.born(id, new.id());
        }
        if kind.fights() {
            ferries.born(id, b.owner, new.id(), (door, b.rally));
        }
        stats.units[owner] += 1;
    }
}

/// Where a new ship comes into the water, where it goes, and its bearing: on the side of the rally point if
/// there is water, or else of the open sea.
fn slip(sea: &NavMap, b: &Building, kind: UnitKind) -> Option<(Vec2, Vec2, f32)> {
    /// Degrees off that side, in the order they are tried.
    const FAN: [f32; 14] = [
        0.0, 25.0, -25.0, 50.0, -50.0, 75.0, -75.0, 100.0, -100.0, 130.0, -130.0, 160.0, -160.0,
        180.0,
    ];
    let half = b.kind.def().half;
    let radius = kind.def().radius;
    let open = base::water_beside(sea, b.kind, b.at)?;
    let afloat = !sea.blocked(b.rally);
    let first = if afloat {
        (b.rally - b.at).normalize_or(open)
    } else {
        open
    };
    let fan = FAN.iter().map(|angle| {
        let way = same::from_angle(angle.to_radians()).rotate(first);
        // From the middle to the wall, and then the length of the ship.
        let wall = (half / way.abs().max(Vec2::splat(1e-6))).min_element();
        (b.at + way * (wall + radius + 1.0), way)
    });
    let (door, way) = fan
        .into_iter()
        .find(|(p, way)| {
            let ends = [-0.8, 0.0, 0.8].map(|k| *p + *way * radius * k);
            ends.iter().all(|p| !sea.blocked(*p))
        })
        .or_else(|| {
            Some((
                sea.nearest_free(b.at + open * (half.max_element() + 5.0), None, 60)?,
                open,
            ))
        })?;
    let region = sea.region(door);
    let middle = if afloat && sea.region(b.rally) == region {
        b.rally
    } else {
        b.at + open * (half.max_element() + 90.0)
    };
    let i = (b.made % 60) as f32;
    let spot = middle + same::from_angle(i * 2.399963) * (i * 0.32).sqrt() * (2.0 * radius + 10.0);
    let goal = sea.nearest_free(spot, region, 60).unwrap_or(door);
    Some((door, goal, way.same_to_angle()))
}

/// The oldest order this building can carry out. One that lacks goods lets others pass, one that lacks money
/// or people does not, or it would never get its turn.
fn take(
    side: &mut Side,
    factory: &mut Building,
    room: impl Fn(UnitKind) -> bool,
    price: impl Fn(UnitKind) -> (i32, i32),
) -> Option<UnitKind> {
    for i in 0..side.queue.len() {
        let kind = side.queue[i];
        let cost = &kind.def().cost;
        if !factory.kind.can_make(kind) || factory.only.is_some_and(|k| k != kind) {
            continue;
        }
        let stock = &mut factory.stock;
        if (0..3).any(|g| stock[g] < cost.goods[g]) || !room(kind) {
            // So that enough of everything is brought, also for the dearest designs.
            for (most, need) in factory.dearest.iter_mut().zip(cost.goods) {
                *most = need.max(*most);
            }
            continue;
        }
        let (money, people) = price(kind);
        if !side.pay(money, people) {
            return None;
        }
        for (have, need) in stock.iter_mut().zip(cost.goods) {
            *have -= need;
        }
        side.queue.remove(i);
        if side.repeat {
            side.queue.push(kind);
        }
        return Some(kind);
    }
    None
}
