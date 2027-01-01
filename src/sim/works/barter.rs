//! Trade between the nations of the world. There nobody buys from beyond the edge of the map: whoever wants something
//! gets it from somebody who has too much of it, if the two get on well enough. A truck brings it to a neighbour, a
//! helicopter to somebody farther away or behind mountains and water, and a plane across the oceans. They belong to
//! the seller, and whoever shoots them has shot the goods. The buyer pays when he agrees, the seller has the money when
//! the goods are there; if they never come, the buyer gets it back.
//!
//! Only the match of the world has the resource, and nothing here runs in any other one.

use crate::same::{Same, SameAngle};
use super::super::air::Flight;
use super::super::base::{self, NewUnit};
use super::super::buildings::BuildingKind;
use super::super::economy::Economy;
use super::super::nation::powers::Powers;
use super::super::nation::regard::{Regards, TENSE};
use super::super::nation::relations::Stance;
use super::super::nation::{Nations, News};
use super::super::outcome::Outcome;
use super::super::travel::{Mode, Order, Route};
use super::super::units::{Chassis, Good, Goods, TICKS, UnitKind};
use super::super::work::{Work, at_door, door, go, pad};
use super::super::{Building, Each, Height, OWNERS, Pos, Relations, Unit};
use super::market::{LOAD, Market};
use super::mend::Standing;
use crate::nav::Nav;
use bevy::math::Vec2;
use bevy::prelude::*;
use std::sync::OnceLock;

/// Ticks between two looks at one of the goods.
const EVERY: u32 = 40;
/// Nobody sets off for less.
pub const LEAST: i32 = 20;
/// Carriers one nation can have under way.
pub const MOST: usize = 10;
/// Ticks for which a nation wants something that nobody has said again.
const WANTS: u32 = (90.0 * TICKS) as u32;
/// The most somebody can want at once.
pub const HEAP: i32 = 400;
/// How far trucks and helicopters go.
const BY_ROAD: f32 = 7000.0;
const BY_ROTOR: f32 = 10_000.0;
/// Share of the price for each kilometre.
const FREIGHT: f32 = 0.004;
/// Ticks for loading and unloading, those after which a carrier is given up, and how often it looks for another way.
const HANDLE: u16 = 40;
const PATIENCE: u32 = 12_000;
const TRIES: u8 = 5;
/// Metres above the ground at which planes come and go.
const HIGH: f32 = 160.0;
/// The prices everything goes back to, and how far from them they can get.
const USUAL: Goods = [8, 9, 20];

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub enum Means {
    Truck,
    Helicopter,
    Plane,
}

impl Means {
    pub const ALL: [Self; 3] = [Self::Truck, Self::Helicopter, Self::Plane];

    pub fn name(self) -> &'static str {
        ["truck", "helicopter", "plane"][self as usize]
    }

    fn load(self) -> i32 {
        [40, 60, 120][self as usize]
    }

    fn kind(self) -> UnitKind {
        static WINGS: OnceLock<[UnitKind; 2]> = OnceLock::new();
        let [rotor, plane] = *WINGS.get_or_init(|| {
            [Chassis::CargoHelicopter, Chassis::CargoPlane].map(|chassis| {
                let is = |k: &UnitKind| k.def().chassis == chassis && k.def().carries > 0;
                UnitKind::all().find(is).expect("something that carries")
            })
        });
        [UnitKind::TRUCK, rotor, plane][self as usize]
    }
}

/// Goods on their way from one nation to another.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Haul {
    pub seller: u8,
    pub buyer: u8,
    pub good: Good,
    pub load: i32,
    /// What the buyer has paid for all of it; nothing if it is a gift.
    pub price: i32,
    pub means: Means,
    pub unit: Entity,
    from: Entity,
    to: Entity,
    start: Vec2,
    goal: Vec2,
    /// It has been there, or turned round.
    pub back: bool,
    wait: u16,
    left: u32,
    tries: u8,
}

/// What somebody wants to have, or to get rid of if it is less than nothing.
#[derive(Clone, Copy, Default, PartialEq, Debug, serde::Serialize)]
pub struct Wish {
    pub amount: i32,
    until: u32,
    /// The player has asked for it and wants to know what becomes of it.
    asked: bool,
}

#[derive(Resource, Clone, Default, serde::Serialize)]
pub struct Barter {
    pub wishes: Each<[Wish; 3]>,
    pub hauls: Vec<Haul>,
    /// Goods that have arrived, by what brought them, and those that never did.
    pub brought: [u32; 3],
    pub lost: u32,
}

/// Somebody who buys or sells, and the store that needs or has it.
#[derive(Clone, Copy)]
struct Side {
    owner: u8,
    store: Entity,
    at: Vec2,
    amount: i32,
}

impl Barter {
    /// From now on this nation wants so much more of a good, or less than nothing if it wants to sell.
    pub fn ask(&mut self, tick: u32, owner: u8, good: Good, more: i32) {
        let wish = &mut self.wishes[owner as usize][good as usize];
        // Whoever has just sold and now buys means the one and not the other.
        let old = if wish.amount.signum() == more.signum() {
            wish.amount
        } else {
            0
        };
        *wish = Wish {
            amount: (old + more).clamp(-HEAP, HEAP),
            until: tick + WANTS,
            asked: true,
        };
    }

    /// The same for the machine, which says every time all it wants.
    pub fn want(&mut self, tick: u32, owner: u8, good: Good, amount: i32) {
        self.wishes[owner as usize][good as usize] = Wish {
            amount: amount.clamp(-HEAP, HEAP),
            until: tick + WANTS,
            asked: false,
        };
    }

    pub fn coming(&self, owner: u8, good: Good) -> i32 {
        let hauls = self.hauls.iter();
        let own = hauls.filter(|h| h.buyer == owner && h.good == good && !h.back);
        own.map(|h| h.load).sum()
    }

    fn under_way(&self, seller: u8) -> usize {
        self.hauls.iter().filter(|h| h.seller == seller).count()
    }

    fn coming_to(&self, store: Entity, g: usize) -> i32 {
        let hauls = self.hauls.iter();
        let own = hauls.filter(|h| h.to == store && h.good as usize == g && !h.back);
        own.map(|h| h.load).sum()
    }

    /// Everybody who wants to buy this good, and everybody who wants to sell it.
    fn sides(&self, buildings: &Standing, good: Good) -> [Vec<Side>; 2] {
        let g = good as usize;
        let mut best: [[Option<Side>; OWNERS]; 2] = [[None; OWNERS]; 2];
        for (id, b, _) in buildings {
            if !b.done || !b.kind.stores() {
                continue;
            }
            let wish = self.wishes[b.owner as usize][g].amount;
            let has = b.stock[g];
            let there = has + self.coming_to(id, g);
            let room = b.kind.def().room[g] - there;
            let care = &b.care;
            let buys = (care.buy[g] - there).max(wish).min(room);
            // It keeps what it would buy again.
            let kept = care.sell[g].max(care.buy[g]);
            let over = if care.sell[g] > 0 { has - kept } else { 0 };
            let sells = over.max(-wish).min(has);
            for (list, amount) in best.iter_mut().zip([buys, sells]) {
                let place = &mut list[b.owner as usize];
                let more = |old: Side| {
                    let depot = b.kind == BuildingKind::TradeDepot;
                    amount > old.amount || (amount == old.amount && depot)
                };
                if amount >= LEAST && place.is_none_or(more) {
                    *place = Some(Side {
                        owner: b.owner,
                        store: id,
                        at: b.at,
                        amount,
                    });
                }
            }
        }
        best.map(|list| list.into_iter().flatten().collect())
    }

    /// What brings something from one store to another.
    fn means(nav: &Nav, from: &Building, to: &Building) -> Means {
        let far = from.at.distance(to.at);
        if far > BY_ROTOR {
            return Means::Plane;
        }
        let map = &nav.map;
        let region = |b: &Building| {
            let out = b.at + Vec2::new(0.0, b.reach().y + 5.0);
            map.region(map.nearest_free(out, None, 40)?)
        };
        if far < BY_ROAD && region(from).is_some_and(|r| region(to) == Some(r)) {
            Means::Truck
        } else {
            Means::Helicopter
        }
    }

    /// Loads the goods and sends them off.
    fn send(
        &mut self,
        nav: &Nav,
        commands: &mut Commands,
        buildings: &mut Standing,
        powers: &Powers,
        (from, to): (Entity, Entity),
        (good, amount, price): (Good, i32, i32),
        means: Means,
    ) -> bool {
        let map = &nav.map;
        let (Ok((_, a, _)), Ok((_, b, _))) = (buildings.get(from), buildings.get(to)) else {
            return false;
        };
        let (seller, buyer) = (a.owner, b.owner);
        let kind = means.kind();
        let radius = kind.def().radius;
        let seed = self.hauls.len() as u32;
        let ends = match means {
            Means::Truck => {
                let out = a.at + Vec2::new(0.0, a.reach().y + radius + 1.0);
                let start = map.nearest_free(out, None, 40);
                start.and_then(|s| Some((s, door(map, b, s, radius, seed)?)))
            }
            Means::Helicopter => Some((pad(map, a, radius, seed), pad(map, b, radius, seed))),
            Means::Plane => Some((a.at, b.at)),
        };
        let Some((start, goal)) = ends else {
            return false;
        };
        let height = if means == Means::Plane { HIGH } else { 0.0 };
        let unit = commands
            .spawn(NewUnit {
                health: powers.full(kind, seller),
                height: Height {
                    now: height,
                    last: height,
                },
                order: Order {
                    mode: Mode::Move,
                    goal,
                    reach: 6.0,
                },
                route: Route::NEW,
                work: Work::trading(good, amount),
                ..base::unit(kind, seller, start, (goal - start).same_to_angle())
            })
            .id();
        if let Ok((_, mut a, _)) = buildings.get_mut(from) {
            a.stock[good as usize] -= amount;
        }
        self.hauls.push(Haul {
            seller,
            buyer,
            good,
            load: amount,
            price,
            means,
            unit,
            from,
            to,
            start,
            goal,
            back: false,
            wait: HANDLE,
            // There and back, and no way is straight.
            left: PATIENCE + (start.distance(goal) * 10.0 * TICKS / kind.def().speed) as u32,
            tries: 0,
        });
        true
    }

    /// A load of something for nothing.
    pub fn give(
        &mut self,
        nav: &Nav,
        commands: &mut Commands,
        buildings: &mut Standing,
        powers: &Powers,
        (owner, to, good): (u8, u8, Good),
    ) -> bool {
        let g = good as usize;
        if self.under_way(owner) >= MOST {
            return false;
        }
        let stores = |whose: u8| {
            let all = buildings.iter();
            all.filter(move |(_, b, _)| b.owner == whose && b.done && b.kind.stores())
        };
        let full = stores(owner).filter(|(_, b, _)| b.stock[g] >= LEAST);
        let from = full.max_by_key(|(id, b, _)| (b.stock[g], *id));
        let room = |b: &Building| b.kind.def().room[g] - b.stock[g];
        let empty = stores(to).max_by_key(|(id, b, _)| (room(b), *id));
        let (Some((from, a, _)), Some((store, b, _))) = (from, empty) else {
            return false;
        };
        let means = Self::means(nav, a, b);
        let amount = a.stock[g].min(means.load()).min(room(b));
        amount >= LEAST
            && self.send(
                nav,
                commands,
                buildings,
                powers,
                (from, store),
                (good, amount, 0),
                means,
            )
    }
}

/// What the two make of the price: friends give it for less.
pub fn price_between(usual: i32, value: f32, far: f32) -> f32 {
    usual as f32 * (1.0 - value / 400.0) * (1.0 + far / 1000.0 * FREIGHT)
}

/// Brings those who want to buy together with those who want to sell, one good at a time.
pub fn deal(
    nav: Res<Nav>,
    mut commands: Commands,
    barter: Option<ResMut<Barter>>,
    regards: Option<Res<Regards>>,
    mut market: ResMut<Market>,
    mut economy: ResMut<Economy>,
    mut nations: ResMut<Nations>,
    (relations, outcome, powers): (Res<Relations>, Res<Outcome>, Res<Powers>),
    mut buildings: Standing,
) {
    let (Some(mut barter), Some(regards)) = (barter, regards) else {
        return;
    };
    let tick = nav.tick;
    if !tick.is_multiple_of(EVERY) {
        return;
    }
    let turn = tick / EVERY;
    let good = Good::ALL[turn as usize % 3];
    let g = good as usize;
    for owner in 0..OWNERS {
        let wish = &mut barter.wishes[owner][g];
        if wish.amount != 0 && tick >= wish.until {
            if wish.asked {
                let buy = wish.amount > 0;
                nations.tell(owner as u8, News::NoTrade { good, buy });
            }
            *wish = Wish::default();
        }
    }
    let [mut buyers, mut sellers] = barter.sides(&buildings, good);
    let open = |s: &Side| outcome.is_in(s.owner);
    buyers.retain(open);
    sellers.retain(open);
    let all = |list: &[Side]| list.iter().map(|s| s.amount.min(HEAP)).sum::<i32>();
    let (wanted, offered) = (all(&buyers), all(&sellers));
    // Nobody is always the first.
    if !buyers.is_empty() {
        let first = turn as usize / 3 % buyers.len();
        buyers.rotate_left(first);
    }
    for buyer in buyers {
        let me = buyer.owner;
        let asks = |s: &Side| {
            let value = regards.value(me, s.owner);
            price_between(market.price[g], value, buyer.at.distance(s.at))
        };
        let deals = |s: &&mut Side| {
            s.owner != me
                && s.amount >= LEAST
                && relations.stance(me, s.owner) != Stance::War
                && regards.value(me, s.owner) > TENSE
                && barter.under_way(s.owner) < MOST
        };
        let best = sellers.iter_mut().filter(deals);
        let Some(seller) = best.min_by(|a, b| asks(a).total_cmp(&asks(b))) else {
            continue;
        };
        let (Ok((_, a, _)), Ok((_, b, _))) =
            (buildings.get(seller.store), buildings.get(buyer.store))
        else {
            continue;
        };
        let means = Barter::means(&nav, a, b);
        let each = asks(seller).max(1.0);
        let side = &mut economy.side[me as usize];
        let pays = (side.money as f32 / each) as i32;
        let amount = buyer.amount.min(seller.amount).min(means.load()).min(pays);
        let price = (each * amount as f32).round() as i32;
        if amount < LEAST {
            continue;
        }
        let ends = (seller.store, buyer.store);
        let sent = barter.send(
            &nav,
            &mut commands,
            &mut buildings,
            &powers,
            ends,
            (good, amount, price),
            means,
        );
        if !sent {
            continue;
        }
        side.pay(price, 0);
        seller.amount = 0;
        for (owner, less) in [(me, amount), (seller.owner, -amount)] {
            let wish = &mut barter.wishes[owner as usize][g];
            // Only what goes the same way is less now.
            if wish.amount.signum() == less.signum() {
                let left = wish.amount - less;
                wish.amount = if left.abs() < LEAST || left.signum() != less.signum() {
                    0
                } else {
                    left
                };
            }
        }
    }
    // What many want and few have gets dearer.
    let usual = USUAL[g];
    let gap = (wanted - offered) as f32 / (wanted + offered).max(200) as f32;
    let aim = usual as f32 * 2.2f32.same_powf(gap);
    let price = market.price[g] as f32;
    let step = (aim - price).clamp(-1.0, 1.0).round() as i32;
    if turn.is_multiple_of(4) {
        market.price[g] = (market.price[g] + step).clamp((usual / 3).max(2), usual * 3);
    }
}

/// Moves the carriers on.
pub fn drive(
    nav: Res<Nav>,
    mut commands: Commands,
    barter: Option<ResMut<Barter>>,
    regards: Option<ResMut<Regards>>,
    relations: Res<Relations>,
    mut economy: ResMut<Economy>,
    mut nations: ResMut<Nations>,
    mut buildings: Query<&mut Building>,
    mut units: Query<(
        &Pos,
        &Unit,
        &Flight,
        &mut Order,
        &mut Route,
        &mut Work,
    )>,
) {
    let (Some(mut barter), Some(mut regards)) = (barter, regards) else {
        return;
    };
    let Barter {
        hauls,
        brought,
        lost,
        ..
    } = &mut *barter;
    hauls.retain_mut(|h| {
        let repay = |h: &mut Haul, economy: &mut Economy| {
            economy.side[h.buyer as usize].money += f64::from(h.price);
            h.price = 0;
        };
        // Shot: everything on it is lost.
        let Ok((at, unit, flight, mut order, mut route, mut work)) = units.get_mut(h.unit) else {
            if !h.back {
                *lost += h.load as u32;
                repay(h, &mut economy);
            }
            return false;
        };
        let (p, radius) = (at.0, unit.kind.def().radius);
        h.left = h.left.saturating_sub(1);
        let at_war = relations.stance(h.seller, h.buyer) == Stance::War;
        if !h.back && (at_war || !buildings.contains(h.to)) {
            repay(h, &mut economy);
            (h.back, h.tries, h.wait) = (true, 0, HANDLE);
        }
        let target = if h.back { h.from } else { h.to };
        let store = buildings.get_mut(target).ok();
        let Some(mut b) = store.filter(|_| h.left > 0 && h.tries <= TRIES) else {
            if !h.back {
                repay(h, &mut economy);
            }
            commands.entity(h.unit).despawn();
            return false;
        };
        let there = match h.means {
            Means::Truck => at_door(&b, p, radius),
            Means::Helicopter => {
                p.distance(order.goal) < 25.0 && order.goal == h.goal && flight.is_parked()
            }
            // It never flies right over a place but circles around it, as widely as it has to.
            Means::Plane => route.arrived && order.goal == h.goal,
        };
        if !there {
            let lost_way = match h.means {
                Means::Truck => route.arrived || order.goal != h.goal,
                // It lands by itself; somebody may have sent it elsewhere, or it has not set off yet.
                Means::Helicopter => {
                    order.goal != h.goal || (flight.is_parked() && route.arrived)
                }
                Means::Plane => order.goal != h.goal,
            };
            if !lost_way {
                return true;
            }
            h.tries += u8::from(route.arrived && h.means != Means::Plane);
            let goal = match h.means {
                Means::Truck => door(&nav.map, &b, p, radius, h.left),
                Means::Helicopter => Some(pad(&nav.map, &b, radius, h.unit.index_u32())),
                Means::Plane => Some(b.at),
            };
            h.goal = goal.unwrap_or(p);
            go(&mut order, &mut route, goal);
            return true;
        }
        if h.means == Means::Truck && !route.arrived {
            order.goal = p;
            *route = Route::REST;
        }
        if h.means != Means::Plane {
            h.goal = order.goal;
            h.wait = h.wait.saturating_sub(1);
            if h.wait > 0 {
                return true;
            }
        }
        let g = h.good as usize;
        // What there is no room for is lost.
        let taken = h.load.min(b.kind.def().room[g] - b.stock[g]).max(0);
        b.stock[g] += taken;
        if h.back {
            commands.entity(h.unit).despawn();
            return false;
        }
        economy.side[h.seller as usize].money += f64::from(h.price);
        brought[h.means as usize] += h.load as u32;
        if h.price > 0 {
            regards.traded(h.seller, h.buyer, h.load);
        } else {
            let worth = h.load * USUAL[g];
            regards.give(h.seller, h.buyer, worth as f32);
        }
        let (by, good, amount) = (h.seller, h.good, h.load);
        nations.tell(h.buyer, News::Goods { by, good, amount });
        (h.load, work.load, h.price) = (0, 0, 0);
        (h.back, h.tries, h.wait) = (true, 0, 1);
        let goal = match h.means {
            Means::Truck => {
                let home = buildings.get(h.from).ok();
                home.and_then(|b| door(&nav.map, b, p, radius, h.left))
            }
            Means::Helicopter => Some(h.start),
            Means::Plane => Some(h.start),
        };
        h.goal = goal.unwrap_or(p);
        go(&mut order, &mut route, goal);
        true
    });
}

/// What the player buys or sells with one click.
pub const ORDER: i32 = LOAD * 2;
