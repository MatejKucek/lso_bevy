//! The market (`Market.cs`, `SupplyRuns.cs`, `AutoTrade.cs`). Whoever buys or sells a good gets a truck that comes
//! in at the edge of the map, or a few kilometres away on a large one, drives to the store and back again. Whoever
//! shoots it has shot the goods. People are traded at once.

use super::super::base::{self, NewUnit};
use super::super::buildings::BuildingKind;
use super::super::convoy::{Grave, MOURNS};
use super::super::economy::{Economy, Side};
use super::super::nation::powers::Powers;
use super::super::travel::{Mode, Order, Route};
use super::super::units::{Good, UnitKind};
use super::super::work::{Work, at_door, door, go};
use super::super::{Building, Each, OWNERS, Pos, Unit};
use super::barter::Barter;
use super::mend::Standing;
use crate::nav::{Nav, NavMap};
use crate::same::SameAngle;
use bevy::math::Vec2;
use bevy::prelude::*;

/// Number of people in the list of prices, behind the three goods.
pub const PEOPLE: usize = 3;
const USUAL: [i32; 4] = [8, 9, 20, 7];
/// Ticks between two changes of the prices.
const FOLD: u32 = 25;
/// Goods a truck brings, share of the price it costs, half of it at a trade depot.
pub const LOAD: i32 = 20;
const FEE: i32 = 10;
/// Trucks one side can have under way.
pub const MOST_RUNS: usize = 16;
const MOST_PEOPLE: i32 = 500;
/// Ticks for loading, those after which a truck is given up, and how often it looks for another way.
const HANDLE: u16 = 30;
const PATIENCE: u32 = 12_000;
const TRIES: u8 = 5;
/// Ticks more for each metre there and back, less than twice what a truck needs, since no way is straight.
const SLOWLY: f32 = 5.0;
/// Trucks come from no farther away. On a large map the edge can be hours away.
const FARTHEST: f32 = 3000.0;
/// Ticks until a store that no truck got to is tried again: somebody may have built a road or a bridge.
const LOOK_AGAIN: u32 = 600;
/// This close to the edge of the map it is gone.
const GONE: f32 = 24.0;
/// Ticks between two looks at what stores want by themselves, and trucks of one side that can start each time.
const EVERY: u32 = 20;
const AT_ONCE: u8 = 8;

/// A truck on its way.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Run {
    pub owner: u8,
    pub good: Good,
    /// It brings goods, and not money.
    pub buy: bool,
    pub truck: Entity,
    pub store: Entity,
    /// It has been there.
    pub back: bool,
    /// Where it is.
    pub at: Vec2,
    gate: Vec2,
    goal: Vec2,
    price: i32,
    wait: u16,
    left: u32,
    tries: u8,
}

#[derive(Resource, Clone, serde::Serialize)]
pub struct Market {
    /// Money for one of each good, and for one person.
    pub price: [i32; 4],
    /// How much more has been bought than sold since the last change.
    volume: [i32; 4],
    pub runs: Vec<Run>,
    /// Stores no truck gets to, and the tick from which on it is worth another look.
    shut: Vec<(Entity, u32)>,
    /// Trucks of each side that were shot, and where that was lately.
    pub shot: Each<u32>,
    pub graves: Vec<Grave>,
}

impl Default for Market {
    fn default() -> Self {
        Self {
            price: USUAL,
            volume: [0; 4],
            runs: Vec::new(),
            shut: Vec::new(),
            shot: Each::default(),
            graves: Vec::new(),
        }
    }
}

impl Market {
    /// Price of one unit, with what the trucks cost.
    pub fn with_fee(&self, good: Good, buy: bool, depot: bool) -> i32 {
        let price = self.price[good as usize];
        let fee = if depot { FEE / 2 } else { FEE };
        if buy {
            (price * (100 + fee) + 99) / 100
        } else {
            (price * (100 - fee) / 100).max(1)
        }
    }

    /// Sends a truck, if there is money or stock for a full load. What is bought is paid now, what is sold leaves
    /// the store now and is paid when the truck is back at the edge of the map.
    pub fn order(
        &mut self,
        nav: &Nav,
        commands: &mut Commands,
        buildings: &mut Standing,
        side: &mut Side,
        powers: &Powers,
        (owner, store, good, buy): (u8, Option<Entity>, Good, bool),
    ) -> bool {
        let g = good as usize;
        if self.runs.iter().filter(|r| r.owner == owner).count() >= MOST_RUNS {
            return false;
        }
        let worth = |b: &Building| {
            let amount = if buy {
                b.kind.def().room[g] - b.stock[g]
            } else {
                b.stock[g]
            };
            (amount.min(LOAD), b.kind == BuildingKind::TradeDepot, amount)
        };
        let best = buildings
            .iter()
            .filter(|(id, b, _)| {
                b.owner == owner && b.done && b.kind.stores() && store.is_none_or(|s| s == *id)
            })
            .max_by_key(|(id, b, _)| (worth(b), *id))
            .map(|(id, b, _)| (id, *b));
        let Some((store, b)) = best.filter(|(_, b)| worth(b).0 >= if buy { 1 } else { LOAD })
        else {
            return false;
        };
        let radius = UnitKind::TRUCK.def().radius;
        let map = &nav.map;
        // To find out that there is no way takes long, and those the machine plays ask all the time.
        self.shut.retain(|s| s.1 > nav.tick);
        if self.shut.iter().any(|s| s.0 == store) {
            return false;
        }
        let Some(gate) = gate(map, &b) else {
            self.shut.push((store, nav.tick + LOOK_AGAIN));
            return false;
        };
        let Some(goal) = door(map, &b, gate, radius, self.runs.len() as u32) else {
            return false;
        };
        let price = self.with_fee(good, buy, b.kind == BuildingKind::TradeDepot);
        if buy {
            if !side.pay(price * LOAD, 0) {
                return false;
            }
            self.volume[g] += LOAD;
        } else {
            if let Ok((_, mut b, _)) = buildings.get_mut(store) {
                b.stock[g] -= LOAD;
            }
            self.volume[g] -= LOAD;
        }
        let yaw = (goal - gate).same_to_angle();
        let truck = commands
            .spawn(NewUnit {
                order: Order {
                    mode: Mode::Move,
                    goal,
                    reach: 6.0,
                },
                route: Route::NEW,
                work: Work::trading(good, if buy { LOAD } else { 0 }),
                health: powers.full(UnitKind::TRUCK, owner),
                ..base::unit(UnitKind::TRUCK, owner, gate, yaw)
            })
            .id();
        self.runs.push(Run {
            owner,
            good,
            buy,
            truck,
            store,
            back: false,
            at: gate,
            gate,
            goal,
            price,
            wait: HANDLE,
            left: PATIENCE + (gate.distance(goal) * 2.0 * SLOWLY) as u32,
            tries: 0,
        });
        true
    }

    /// Hires people, as many as there is money for, or lets them go.
    pub fn people(&mut self, side: &mut Side, buy: bool, count: i32) {
        let price = self.price[PEOPLE];
        let most = if buy {
            side.money / f64::from(price)
        } else {
            side.people
        };
        let count = count.clamp(0, MOST_PEOPLE).min(most as i32);
        let sign = if buy { 1 } else { -1 };
        side.money -= f64::from(count * price * sign);
        side.people += f64::from(count * sign);
        self.volume[PEOPLE] += count * sign;
    }
}

/// The place at the edge of the map that is nearest to the store and from which one gets there; one on the way to the
/// edge, if that is too far.
fn gate(map: &NavMap, b: &Building) -> Option<Vec2> {
    const INSIDE: f32 = 10.0;
    const STEP: f32 = 64.0;
    const FAR: i32 = 32;
    let size = map.size();
    let out = b.at + Vec2::new(0.0, b.reach().y + 5.0);
    let region = map.region(map.nearest_free(out, None, 40)?)?;
    let lo = (b.at - FARTHEST).max(Vec2::splat(INSIDE));
    let hi = (b.at + FARTHEST).min(size - INSIDE);
    let mut sides = [
        (b.at.x, Vec2::new(lo.x, b.at.y), Vec2::Y),
        (size.x - b.at.x, Vec2::new(hi.x, b.at.y), Vec2::Y),
        (b.at.y, Vec2::new(b.at.x, lo.y), Vec2::X),
        (size.y - b.at.y, Vec2::new(b.at.x, hi.y), Vec2::X),
    ];
    sides.sort_by(|a, b| a.0.total_cmp(&b.0));
    sides.iter().find_map(|(_, p, along)| {
        (0..FAR * 2).find_map(|i| {
            let aside = (i + 1) / 2 * if i % 2 == 0 { 1 } else { -1 };
            let p = *p + *along * aside as f32 * STEP;
            let on_map = p.min(size - p).min_element() >= INSIDE;
            on_map
                .then(|| map.nearest_free(p, Some(region), 12))
                .flatten()
        })
    })
}

/// Prices follow what is bought and sold, and slowly come back to the usual ones.
pub fn prices(nav: Res<Nav>, mut market: ResMut<Market>, barter: Option<Res<Barter>>) {
    if !nav.tick.is_multiple_of(FOLD) || barter.is_some() {
        return;
    }
    for (g, usual) in USUAL.into_iter().enumerate() {
        let volume = std::mem::take(&mut market.volume[g]);
        if volume == 0 && market.price[g] == usual {
            continue;
        }
        let price = market.price[g] + volume / 8;
        let gap = usual - price;
        let back = (gap / 8).abs().max(1).min(gap.abs()) * gap.signum();
        market.price[g] = (price + back).clamp((usual / 4).max(1), usual * 4);
    }
}

/// Stores buy and sell on their own what they have been told to.
pub fn trade_by_itself(
    nav: Res<Nav>,
    mut commands: Commands,
    mut market: ResMut<Market>,
    mut economy: ResMut<Economy>,
    powers: Res<Powers>,
    barter: Option<Res<Barter>>,
    mut buildings: Standing,
) {
    // In the world the nations trade with each other.
    if !nav.tick.is_multiple_of(EVERY) || barter.is_some() {
        return;
    }
    let mut wanted: Vec<(u8, Option<Entity>, Good, bool)> = Vec::new();
    let mut sent = [0; OWNERS];
    for (id, b, _) in &buildings {
        let care = &b.care;
        if !b.done || (care.buy == [0; 3] && care.sell == [0; 3]) {
            continue;
        }
        let turn = nav.tick / EVERY;
        let one = (0..3).find_map(|i| {
            // Each good comes first at some time.
            let g = (i + turn as usize) % 3;
            let coming = market
                .runs
                .iter()
                .filter(|r| r.store == id && r.buy && !r.back && r.good as usize == g)
                .count() as i32
                * LOAD;
            let has = b.stock[g];
            let buy = has + coming < care.buy[g] && has + coming + LOAD <= b.kind.def().room[g];
            let sell = care.sell[g] > 0 && has - LOAD >= care.sell[g].max(care.buy[g]);
            (buy || sell).then_some((b.owner, Some(id), Good::ALL[g], buy))
        });
        let sent = &mut sent[b.owner as usize];
        if *sent < AT_ONCE {
            *sent += u8::from(one.is_some());
            wanted.extend(one);
        }
    }
    for order in wanted {
        let side = &mut economy.side[order.0 as usize];
        market.order(&nav, &mut commands, &mut buildings, side, &powers, order);
    }
}

/// Moves the trucks on.
pub fn drive(
    nav: Res<Nav>,
    mut commands: Commands,
    mut market: ResMut<Market>,
    mut economy: ResMut<Economy>,
    mut buildings: Query<&mut Building>,
    mut units: Query<(&Pos, &Unit, &mut Order, &mut Route, &mut Work)>,
) {
    if market.runs.is_empty() {
        return;
    }
    let Market {
        runs, shot, graves, ..
    } = &mut *market;
    graves.retain(|g| g.tick + MOURNS > nav.tick);
    runs.retain_mut(|run| {
        // Shot: everything on it is lost.
        let Ok((at, unit, mut order, mut route, mut work)) = units.get_mut(run.truck) else {
            shot[run.owner as usize] += 1;
            graves.push(Grave {
                owner: run.owner,
                at: run.at,
                tick: nav.tick,
            });
            return false;
        };
        let (p, radius) = (at.0, unit.kind.def().radius);
        run.at = p;
        run.left -= 1;
        let store = buildings.get_mut(run.store).ok();
        if run.left == 0 || run.tries > TRIES || (store.is_none() && !run.back) {
            commands.entity(run.truck).despawn();
            return false;
        }
        let goal = match store {
            Some(mut b) if !run.back => {
                if at_door(&b, p, radius) {
                    if !route.arrived {
                        order.goal = p;
                        *route = Route::REST;
                    }
                    run.goal = order.goal;
                    run.wait -= 1;
                    if run.wait > 0 {
                        return true;
                    }
                    let g = run.good as usize;
                    if run.buy {
                        // What there is no room for is lost.
                        b.stock[g] = (b.stock[g] + LOAD)
                            .min(b.kind.def().room[g])
                            .max(b.stock[g]);
                        work.load = 0;
                    } else {
                        work.load = LOAD;
                    }
                    (run.back, run.tries) = (true, 0);
                    Some(run.gate)
                } else if route.arrived || order.goal != run.goal {
                    run.tries += u8::from(route.arrived);
                    door(&nav.map, &b, p, radius, run.left)
                } else {
                    return true;
                }
            }
            _ => {
                if p.distance(run.gate) < GONE {
                    if !run.buy {
                        let side = &mut economy.side[run.owner as usize];
                        side.money += f64::from(run.price * LOAD);
                    }
                    commands.entity(run.truck).despawn();
                    return false;
                }
                if !route.arrived && order.goal == run.goal {
                    return true;
                }
                run.tries += u8::from(route.arrived);
                Some(run.gate)
            }
        };
        run.goal = goal.unwrap_or(p);
        go(&mut order, &mut route, goal);
        true
    });
}
