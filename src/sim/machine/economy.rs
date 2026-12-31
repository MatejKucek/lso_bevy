//! Money, goods and what is built with them. What it builds next is what pays for itself soonest, and what its army
//! cannot do without.

use super::navy::{carrier, hears, is_sub};
use super::senses::House;
use super::{Mind, Orders, View};
use crate::sim::buildings::BuildingKind;
use crate::sim::nation::perks::Stat;
use crate::sim::orders::Command;
use crate::sim::pit::Pit;
use crate::sim::units::{Chassis, Good, Goods, TICKS, UnitKind};
use crate::sim::works::barter::{Barter, LEAST};
use crate::sim::works::{Job, market, near};
use bevy::math::Vec2;
use bevy::prelude::Entity;

/// What goods and people cost on the market in quiet times.
const USUAL: [f32; 4] = [8.0, 9.0, 20.0, 7.0];
/// Radius of a pit, and of those that come later. Where that finds no room, smaller ones are better than none.
const PIT: f32 = 90.0;
const LATER: [f32; 4] = [108.0, 90.0, 75.0, 60.0];
/// Metres from the headquarters beyond which goods are long on their way.
const REMOTE: f32 = 420.0;
/// Ground that is good enough to stay in, the radius of a pit in it, for which there is more room in the mountains, the
/// minute from which on it looks for one, and the ticks between two looks.
const SOSO: f32 = 1.4;
const RICH: f32 = 75.0;
const SETTLES: f32 = 0.5;
const LOOKS: u32 = (10.0 * TICKS) as u32;
/// Something that takes longer than this many seconds to pay for itself is not built for its own sake.
const HORIZON: f32 = 420.0;
/// Goods below which it buys some, whatever for.
const SHORT: Goods = [60, 40, 20];
/// Trucks and money for the people who go on hauling.
const TRUCKS: u32 = 3;
/// Units for each cargo ship that can wait for it before more are bought first of all, and the minute from which on
/// they are. Before, the base needs the money more.
const LOAD: u32 = 8;
const CROSSES: f32 = 6.0;
/// Money that is not idle yet.
const IDLE: f64 = 400.0;
/// Whoever has none of something that is worth so much cannot do without it.
const VITAL: f32 = 0.05;

#[derive(Default, serde::Serialize)]
pub struct Planner {
    /// Money that has gone into the base, and into units that fight.
    pub spent: [f32; 2],
    /// Money it keeps for the building it wants next.
    pub saves: i32,
    /// Places that have been tried in vain for each kind, and for a pit.
    pub tries: [u16; BuildingKind::COUNT],
    pub pit_tries: usize,
    /// The size it looks for, of those that come later.
    pit_size: usize,
    /// How many times the usual oil the last refinery was to bring.
    pub well: f32,
    /// Tick from which on it looks for better ground to dig in.
    richer: u32,
    rich_tries: usize,
    /// It has seen a truck from outside come to it.
    open: bool,
    /// Pits that have their roads.
    paved: Vec<Vec2>,
    /// Kinds for which there was no room, and the tick from which on it looks again.
    full: [u32; BuildingKind::COUNT],
}

impl Planner {
    /// It is the army's turn to get something.
    pub fn army_first(&self, share: f32) -> bool {
        let all = self.spent[0] + self.spent[1];
        self.spent[1] < share * all
    }
}

impl Mind {
    /// Minutes of the match.
    pub fn minutes(&self) -> f32 {
        self.senses.tick as f32 / TICKS / 60.0
    }

    /// Share of the money that is for the army by now.
    pub fn army_share(&self) -> f32 {
        let [early, late] = self.traits.army;
        let grown = ((self.minutes() - 2.0) / 6.0).clamp(0.0, 1.0);
        let mut share = early + (late - early) * grown;
        if let Some(heat) = self.envoy.calm() {
            // In the world there is a peace to live in as long as nobody near is a danger.
            share *= 0.35 + 0.65 * heat;
        }
        // Whoever is attacked needs guns before anything else.
        if self.war.alarmed {
            share.max(0.8)
        } else {
            share
        }
    }

    /// No truck from outside gets to it, so it can neither buy nor sell.
    pub fn cut_off(&self) -> bool {
        !self.traits.trades || !self.economy.open && self.minutes() > 2.5
    }

    /// Goods that anybody can fetch: those in the stores, and what a shipyard has more than it needs. By the water most of
    /// what the factories bring forth ends up there.
    pub fn in_stores(&self) -> Goods {
        let mut sum = [0; 3];
        for b in self.senses.houses.iter().map(|h| &h.b).filter(|b| b.done) {
            for good in Good::ALL {
                let g = good as usize;
                sum[g] += match b.kind {
                    BuildingKind::Shipyard => (b.stock[g] - b.wants(good)).max(0),
                    kind if kind.stores() => b.stock[g],
                    _ => 0,
                };
            }
        }
        sum
    }

    /// What building sites are still waiting for.
    pub fn owed(&self) -> Goods {
        let mut sum = [0; 3];
        for h in self.senses.houses.iter().filter(|h| !h.b.done) {
            let cost = h.b.kind.def().cost.goods;
            (0..3).for_each(|g| sum[g] += cost[g] - h.b.stock[g]);
        }
        sum
    }

    /// Sells what there is too much of, and buys what is missing.
    pub fn trade(&mut self, view: &View, orders: &mut Orders) {
        if !self.traits.trades {
            return;
        }
        let owner = self.owner;
        let side = &view.sides.side[owner as usize];
        if let Some(barter) = &view.barter {
            self.economy.open = true;
            self.barter(barter, view.market.price, side.money as f32, orders);
            return;
        }
        let (price, runs) = (view.market.price, &view.market.runs);
        // So few at once that the price stays where it is.
        let wants = 14.0 + 10.0 * self.minutes().min(5.0);
        let spare = side.people as f32 - wants;
        let crowd = (7 * self.traits.every as i32 / 25).max(1);
        if spare >= 1.0 && price[market::PEOPLE] >= 6 && self.minutes() > 1.0 {
            orders.push(Command::Works(Job::People {
                owner,
                buy: false,
                count: (spare as i32).min(crowd),
            }));
        }
        let own = || runs.iter().filter(|r| r.owner == owner);
        self.economy.open |= own().next().is_some();
        let mut free = market::MOST_RUNS.saturating_sub(own().count());
        let mut money = side.money;
        let (stock, owed) = (self.in_stores(), self.owed());
        let mut buys: Vec<(f32, Entity, Good)> = Vec::new();
        let mut sells: Vec<(i32, Entity, Good)> = Vec::new();
        for good in Good::ALL {
            let g = good as usize;
            let bought = |r: &&market::Run| r.good as usize == g && r.buy && !r.back;
            let coming = own().filter(bought).count() as i32 * market::LOAD;
            // What a building site waits for, and with money to spare what the factories beside a store take.
            // So it does when there is hardly any left, and enough to pay for it.
            let short = stock[g] + coming < SHORT[g] && money > 400.0;
            let site = owed[g] > stock[g] + coming || short;
            let plenty = (money as f32 / 700.0).min(4.0);
            let kept = [120, 80, 40][g] + owed[g];
            // The more money there is, the less it needs to sell anything.
            let fair = price[g] as f32 >= USUAL[g] * 0.75 && money < 2500.0;
            for (h, takes) in self.stores() {
                let to_it = own().filter(bought).filter(|r| r.store == h.id).count() as i32;
                let there = (h.b.stock[g] + to_it * market::LOAD) as f32;
                let takes = takes[g] as f32 * plenty;
                let lacks = (takes - there) / takes.max(1.0);
                if site {
                    buys.push((2.0, h.id, good));
                } else if takes > 0.0 && lacks > 0.25 {
                    buys.push((lacks, h.id, good));
                } else if there > takes
                    && h.b.stock[g] >= market::LOAD * 2
                    && stock[g] > kept
                    && fair
                {
                    sells.push((-h.b.stock[g], h.id, good));
                }
            }
        }
        // What is missing the most comes first.
        buys.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        sells.sort_by_key(|s| (s.0, s.1));
        let buys = buys.into_iter().take(4).map(|b| (b.1, b.2, true));
        for (store, good, buy) in buys.chain(sells.into_iter().take(3).map(|s| (s.1, s.2, false))) {
            let cost = f64::from(view.market.with_fee(good, true, false) * market::LOAD);
            if free == 0 || (buy && money < cost * 1.2) {
                continue;
            }
            free -= 1;
            if buy {
                self.economy.spent[0] += cost as f32;
                money -= cost;
            }
            orders.push(Command::Works(Job::Trade {
                owner,
                building: Some(store),
                good,
                buy,
            }));
        }
    }

    /// In the world it tells the others what it wants of each good, and what it can spare.
    fn barter(&self, barter: &Barter, price: [i32; 4], money: f32, orders: &mut Orders) {
        let (stock, owed) = (self.in_stores(), self.owed());
        let mut takes = [0; 3];
        for (_, more) in self.stores() {
            (0..3).for_each(|g| takes[g] += more[g]);
        }
        for good in Good::ALL {
            let g = good as usize;
            let there = stock[g] + barter.coming(self.owner, good);
            // The dearer it is, the less it lays in, and the more it gives away.
            let dear = price[g] as f32 / USUAL[g];
            let plenty = (money / 500.0).clamp(0.0, 3.0) / dear;
            let wants = owed[g] + (takes[g] as f32 * plenty) as i32 + [40, 40, 20][g];
            let keeps = owed[g] + takes[g] * 2 + ([160.0, 120.0, 60.0][g] / dear) as i32;
            let amount = if there < wants && money > 150.0 {
                (wants - there).max(LEAST)
            } else if stock[g] > keeps + LEAST {
                keeps - stock[g]
            } else {
                0
            };
            orders.push(Command::Works(Job::Want {
                owner: self.owner,
                good,
                amount,
            }));
        }
    }

    /// The finished stores, and what the factories beside each of them like to have at hand.
    fn stores(&self) -> impl Iterator<Item = (&House, Goods)> {
        let houses = &self.senses.houses;
        let stores = houses.iter().filter(|h| h.b.done && h.b.kind.stores());
        stores.map(|h| {
            let mut takes = [0; 3];
            for f in houses
                .iter()
                .filter(|f| f.b.done && near::touch(&f.b, &h.b))
            {
                for good in Good::ALL {
                    takes[good as usize] += f.b.kind.wants(good);
                }
            }
            (h, takes)
        })
    }

    /// Workers, pits, roads into them, and the next building.
    pub fn build(&mut self, view: &View, orders: &mut Orders) {
        if self.senses.houses.is_empty() {
            return;
        }
        self.hire(view, orders);
        if self.dig(view, orders) {
            return;
        }
        self.raise(view, orders);
    }

    /// Workers it has a use for by now.
    fn crew(&self, view: &View) -> u32 {
        let own = view.pits.0.iter().filter(|p| p.owner == self.owner);
        let diggers: u32 = own.map(|p| p.crew()).sum();
        let haulers = 8 + self.senses.houses.len() as u32 / 4;
        let most = self.most_workers(view);
        if most <= self.traits.workers {
            return (diggers + haulers).min(most);
        }
        // Those who really carry, besides trucks and ships. Before there is money to spare, soldiers need the people more.
        let there = self.senses.carriers;
        let carry = view.sides.side[self.owner as usize].crew.hauling;
        let haulers = haulers.max(carry.saturating_sub(there.trucks + there.ships));
        (diggers + haulers).min(most)
    }

    /// Workers it wants at most. Where nobody sells it any steel, more of them are what money is good for: the larger the
    /// base, the more of them carry, and the fewer are left to dig.
    pub(super) fn most_workers(&self, view: &View) -> u32 {
        let usual = self.traits.workers;
        if !self.traits.answers || !self.cut_off() {
            return usual;
        }
        let idle = view.sides.side[self.owner as usize].money - IDLE;
        usual + (idle.max(0.0) as u32 / 10).min(usual / 2)
    }

    /// Cargo ships it wants: one for the rigs, and some for those who go across. They cost little next to the army that
    /// waits for them.
    fn boats_wanted(&self, view: &View) -> u32 {
        // Convoys go to the rigs by themselves.
        let rigs = u32::from(!view.convoys.on[self.owner as usize]);
        if !self.sea.across {
            return rigs;
        }
        let grown = 1 + (self.minutes() / 2.5) as u32;
        let wait = self.free().len() as u32 / 20;
        let rich = view.sides.side[self.owner as usize].money as u32 / 400;
        rigs + grown.min(5).max(wait.min(8)) + rich.min(6)
    }

    /// Money that is kept for the next cargo ship as long as more wait at the shore than there is room for. Where the enemy
    /// rules the sea, warships have to come first.
    pub(super) fn fare(&self, view: &View) -> f32 {
        let ships = self.senses.carriers.ships;
        let Some(ship) = UnitKind::find(Chassis::CargoShip, "Cargo") else {
            return 0.0;
        };
        let begun = |h: &House| h.b.making == Some(ship);
        let waits = self.sea.across
            && self.minutes() > CROSSES
            && self.sea.odds >= 1.0
            && !self.is_blocked()
            && self.senses.done(BuildingKind::Shipyard) > 0
            && self.free().len() as u32 > LOAD * ships
            && ships < self.boats_wanted(view)
            && !self.senses.houses.iter().any(begun);
        if waits {
            ship.def().cost.money as f32
        } else {
            0.0
        }
    }

    pub(super) fn hire(&mut self, view: &View, orders: &mut Orders) {
        let owner = self.owner;
        let side = &view.sides.side[owner as usize];
        let there = self.senses.carriers;
        let queued = |kind| side.queue.iter().filter(|k| **k == kind).count() as u32;
        let making = |kind| {
            let all = self.senses.houses.iter();
            all.filter(|h| h.b.making == Some(kind)).count() as u32
        };
        let worker = UnitKind::WORKER;
        let coming = queued(worker) + making(worker);
        let wanted = self.crew(view).saturating_sub(there.workers + coming);
        // The first buildings bring more than another pair of hands.
        let price = |kind: UnitKind| kind.def().cost.money as f32;
        let room = side.money > f64::from(self.economy.saves.min(40) as f32 + price(worker));
        if wanted > 0 && queued(worker) < 2 && room {
            orders.push(Command::Make {
                owner,
                kind: worker,
                count: wanted.min(2),
            });
            self.economy.spent[0] += price(worker) * wanted.min(2) as f32;
        }
        // Ships that would only be sunk do not take the steel from those that help.
        let mut ships = side
            .queue
            .iter()
            .filter(|k| k.sails() && !is_sub(**k) && !hears(**k));
        if let Some(kind) = ships.next().copied().filter(|_| self.is_blocked()) {
            orders.push(Command::Cancel { owner, kind });
        }
        // A ship for the rigs, and some for those who go across.
        if self.senses.have(BuildingKind::Shipyard) > 0
            && !self.is_blocked()
            && let Some(ship) = UnitKind::find(Chassis::CargoShip, "Cargo")
        {
            let ships = self.boats_wanted(view);
            let least = if self.fare(view) > 0.0 {
                price(ship)
            } else {
                200.0
            };
            let coming = queued(ship) + making(ship);
            if there.ships + coming < ships && coming == 0 && side.money > f64::from(least) {
                orders.push(Command::Make {
                    owner,
                    kind: ship,
                    count: 1,
                });
                self.economy.spent[0] += price(ship);
            }
        }
        let truck = UnitKind::TRUCK;
        // Money does not carry anything, but it buys who does.
        let rich = (side.money as u32 / 300).min(16);
        let more = if self.is_besieged() {
            0
        } else {
            (self.senses.houses.len() as u32 / 4).min(12) + rich
        };
        let trucks = if view.convoys.on[owner as usize] {
            0
        } else {
            TRUCKS + more
        };
        let coming = queued(truck) + making(truck);
        if there.trucks + coming < trucks && coming == 0 && self.minutes() > 1.5 {
            orders.push(Command::Make {
                owner,
                kind: truck,
                count: 1,
            });
            self.economy.spent[0] += price(truck);
        }
    }

    /// A new pit when the workers do not all find room, and roads through those there are.
    fn dig(&mut self, view: &View, orders: &mut Orders) -> bool {
        let owner = self.owner;
        let side = &view.sides.side[owner as usize];
        let own: Vec<_> = view
            .pits
            .0
            .iter()
            .filter(|p| p.owner == owner && !p.is_empty())
            .copied()
            .collect();
        let diggers = side.crew.digging + side.crew.idle;
        let terrain = &*view.land.terrain;
        let even = terrain.riches.is_even();
        let tick = self.senses.tick;
        let room: u32 = own.iter().map(|p| p.crew()).sum();
        // The ground at home is nothing special, so everybody goes to a better one as soon as there is a mill for it.
        let good: u32 = own
            .iter()
            .filter(|p| p.rich >= SOSO)
            .map(|p| p.crew())
            .sum();
        let seeks = !even && good < diggers && self.minutes() > SETTLES;
        if seeks && tick >= self.economy.richer && !self.lacks_mill(view) && !self.war.alarmed {
            let tries = std::mem::replace(&mut self.economy.pit_tries, self.economy.rich_tries);
            let at = self.pit_site(view, RICH);
            self.economy.rich_tries = std::mem::replace(&mut self.economy.pit_tries, tries);
            // The best comes first, so nothing after a poor one is any better.
            let rich = at.filter(|p| terrain.pit_ore(*p, RICH) >= SOSO);
            let again = at.is_none() && self.economy.rich_tries > 0;
            self.economy.richer = tick + if again { LOOKS / 10 } else { 3 * LOOKS };
            if let Some(at) = rich {
                orders.push(Command::Pit {
                    owner,
                    at,
                    radius: RICH,
                });
                return true;
            }
        }
        if diggers + 12 > room && room < self.most_workers(view) {
            let size = self.economy.pit_size;
            let radius = if size == 0 && own.len() < 2 {
                PIT
            } else {
                LATER[size]
            };
            if let Some(at) = self.pit_site(view, radius) {
                self.economy.pit_size = 0;
                orders.push(Command::Pit { owner, at, radius });
                return true;
            }
            // It has looked everywhere. The base only grows, so the place that is left is taken now.
            if self.economy.pit_tries == 0 {
                self.economy.pit_size = (size + 1) % LATER.len();
            }
        }
        for pit in &own {
            if self.economy.paved.contains(&pit.at) || side.money < 40.0 {
                continue;
            }
            let mills = self.senses.own(BuildingKind::SteelMill);
            let near = mills
                .map(|h| h.b)
                .filter(|b| b.at.distance(pit.at) < pit.radius + 70.0);
            let Some(mill) = near.min_by(|a, b| {
                let far = |p: Vec2| p.distance(pit.at);
                far(a.at).total_cmp(&far(b.at))
            }) else {
                continue;
            };
            // From the wall of the mill through the middle to the other side. Everybody is twice as fast there.
            let way = (pit.at - mill.at).normalize_or(Vec2::X);
            let door = mill.frame().near(pit.at) + way * 12.0;
            orders.push(Command::Works(Job::Road {
                owner,
                through: vec![door, pit.at + way * pit.radius * 0.8],
            }));
            self.economy.paved.push(pit.at);
            return true;
        }
        false
    }

    /// Puts up what is worth the most of all it can afford.
    pub(super) fn raise(&mut self, view: &View, orders: &mut Orders) {
        let owner = self.owner;
        self.economy.saves = 0;
        // The one far out takes long, and nothing else is to wait for it.
        let sites = self.senses.houses.iter().filter(|h| !h.b.done);
        let sites = sites.filter(|h| !self.is_remote(view, h)).count();
        let side = &view.sides.side[owner as usize];
        // Who has money to spare builds more at the same time.
        if sites >= self.traits.sites + (side.money as usize / 700).min(6) {
            return;
        }
        let (stock, mut owed) = (self.in_stores(), self.owed());
        let tick = self.senses.tick;
        let ransom = self.ransom(view);
        let mut wishes = self.wishes(view);
        wishes.retain(|(_, kind)| self.economy.full[*kind as usize] <= tick);
        wishes.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (worth, kind) in wishes {
            let cost = &kind.def().cost;
            let (money, people) = view.powers.price(owner, cost.money, cost.people);
            // So is a mill for a pit where nobody can dig without one.
            let first = self.senses.have(kind) == 0 || kind == BuildingKind::SteelMill;
            let missing = worth >= VITAL && first;
            // Without the goods it would only be one more site that waits.
            if (0..3).any(|g| cost.goods[g] > (stock[g] - owed[g]).max(0)) {
                // Nothing that matters less takes away what the first factory waits for.
                if missing {
                    (0..3).for_each(|g| owed[g] += cost.goods[g]);
                }
                continue;
            }
            let share = self.army_share();
            if !missing && side.money - f64::from(money) < f64::from(ransom) {
                return;
            }
            if !side.can_pay(money, people) {
                if !self.economy.army_first(share) {
                    self.economy.saves = money;
                }
                return;
            }
            let Some(at) = self.site(view, kind) else {
                if self.economy.tries[kind as usize] == 0 {
                    self.economy.full[kind as usize] = tick + 1200;
                }
                continue;
            };
            orders.push(Command::Build {
                kind,
                owner,
                at,
                angle: 0.0,
            });
            self.economy.spent[0] += money as f32;
            return;
        }
    }

    /// A building so far out that without convoys it takes minutes until its goods are there.
    fn is_remote(&self, view: &View, house: &House) -> bool {
        let carried = !view.convoys.on[self.owner as usize];
        carried && house.b.at.distance(self.senses.home) > REMOTE
    }

    /// It has staked a good pit far from all mills, where nobody digs as long as that is so.
    fn lacks_mill(&self, view: &View) -> bool {
        let own = view.pits.0.iter().filter(|p| p.owner == self.owner);
        let mills = || self.senses.own(BuildingKind::SteelMill).map(|h| h.b.at);
        let alone = |p: &Pit| mills().all(|m| m.distance(p.at) > p.radius + 70.0);
        own.filter(|p| !p.is_empty() && p.rich >= SOSO).any(alone)
    }

    /// Everything that would be good to have, with what it brings each second for the money it takes.
    fn wishes(&self, view: &View) -> Vec<(f32, BuildingKind)> {
        use BuildingKind::*;
        let mut list = Vec::new();
        let senses = &self.senses;
        let owner = self.owner;
        let side = &view.sides.side[owner as usize];
        let have = |kind| senses.have(kind) as i32;
        let minutes = self.minutes();
        let stock = self.in_stores();
        // Goods count for less while there are plenty of them.
        let plenty = [150.0, 100.0, 40.0];
        let dear: Vec<f32> = (0..3)
            .map(|g| USUAL[g] * (1.0 - 0.7 * (stock[g] as f32 / plenty[g]).min(1.0)))
            .collect();
        let price = |kind: BuildingKind| {
            let cost = &kind.def().cost;
            let goods: f32 = (0..3).map(|g| cost.goods[g] as f32 * dear[g]).sum();
            cost.money as f32 + cost.people as f32 * USUAL[3] + goods + 1.0
        };
        let pays = |kind: BuildingKind, brings: f32| {
            let value = brings / price(kind);
            (value > 1.0 / HORIZON).then_some((value, kind))
        };
        let power = |stat| view.powers.of(owner, stat);
        let gift = view.rules.gift(owner as usize);
        let next = |first: f32, n: i32| first * 0.8f32.powi(n);
        list.extend(pays(
            Fundraising,
            next(
                gift * view.rules.pace * power(Stat::Money),
                have(Fundraising),
            ),
        ));
        let head = if side.people < 12.0 { 12.0 } else { USUAL[3] };
        list.extend(pays(
            Enlistment,
            next(0.5 * gift * power(Stat::People), have(Enlistment)) * head,
        ));
        // In the world everybody makes more of what his state is known for, and nothing that nobody wants to have.
        let trade = view.regards.as_ref().map(|r| {
            let sells = r.state(owner).map(|s| s.sells());
            [0, 1, 2].map(|g| {
                let known = sells == Some(Good::ALL[g]);
                (known, view.market.price[g] as f32 / USUAL[g])
            })
        });
        // The market takes only so much oil before it gets cheap.
        let terrain = &*view.land.terrain;
        let wells: f32 = senses.own(Refinery).map(|h| terrain.oil(h.b.at)).sum();
        let well = if self.economy.well > 0.0 {
            self.economy.well
        } else {
            1.0
        };
        let sold = match trade {
            _ if self.cut_off() => 0,
            Some([_, (true, ratio), _]) if ratio > 0.8 => 9,
            Some([_, (_, ratio), _]) if ratio < 1.3 => 0,
            _ => 9,
        };
        let needed = 1 + have(VehicleFactory) / 3 + 2 * have(AerialFactory);
        let ratio = trade.map_or(1.0, |t| t[1].1);
        let oil = 0.5 * power(Stat::Oil) * USUAL[1] * 0.85 * ratio;
        // One after the other where people have to carry everything there.
        let waits = senses
            .own(Refinery)
            .any(|h| !h.b.done && self.is_remote(view, h));
        if wells < needed.max(sold) as f32 && !waits {
            list.extend(pays(Refinery, oil * well * (1.0 - 0.07 * wells)));
        }
        let mills = have(SteelMill);
        let diggers = side.crew.digging as i32;
        if mills == 0 {
            list.push((1.0, SteelMill));
        } else if diggers > mills * 45 {
            list.push((0.02, SteelMill));
        } else if self.lacks_mill(view) {
            list.push((0.07, SteelMill));
        }
        // Chips are what everything good is made of.
        let gain = match trade {
            Some([steel, _, chips]) => {
                (USUAL[2] * chips.1 - USUAL[0] * steel.1).max(USUAL[2] - USUAL[0])
            }
            None => USUAL[2] - USUAL[0],
        };
        let chips = 0.1 * power(Stat::Chips) * gain;
        let lines = 1 + have(VehicleFactory) / 2 + have(AerialFactory) / 2;
        let scarce = if stock[2] < 20 { 3.0 } else { 1.0 };
        // Nobody sells it any, or others wait for them.
        let more = match trade {
            _ if self.cut_off() && stock[2] < 60 => 6,
            Some([.., (true, ratio)]) if ratio > 0.8 => 6,
            Some([.., (_, ratio)]) if ratio > 1.5 => 3,
            _ => 0,
        };
        if have(ChipFactory) < lines.min(6) + more {
            list.extend(pays(ChipFactory, chips * 2.5 * scarce));
        }
        let room: i32 = senses.houses.iter().filter(|h| h.b.kind.stores()).count() as i32 * 480;
        let fullest = stock.iter().max().copied().unwrap_or(0);
        // Around each store there is room for so many who live on it.
        let hands = [
            VehicleFactory,
            AerialFactory,
            Barracks,
            Refinery,
            ChipFactory,
        ];
        let hands: i32 = hands.into_iter().map(have).sum();
        if room == 0 {
            list.push((2.0, Storage));
        } else if fullest * 4 > room * 3 || hands > have(Storage) * 4 + 3 {
            list.push((0.03, Storage));
        }
        let rich = (side.money as i32 / 1000).min(5);
        if have(Barracks) == 0 {
            list.push((0.05, Barracks));
        } else if self.sea.across && have(Barracks) < 1 + rich {
            list.push((0.012, Barracks));
        }
        // Another line when the ones there are cannot spend what the army may have.
        let lines = have(VehicleFactory);
        let stand = senses.own(VehicleFactory).filter(|h| h.b.making.is_none());
        let busy = stand.count() as i32 <= lines / 4;
        let worth = side.income[0] as f32 * self.army_share() / 6.0;
        if lines == 0 {
            list.push((0.06, VehicleFactory));
        } else if busy && (lines as f32) < worth.max(2.0) + side.money as f32 / 150.0 && lines < 14
        {
            list.push((0.015, VehicleFactory));
        }
        // Aircraft, once the army on the ground has begun.
        if self.air_share(view) > 0.0 && lines >= 2 {
            let hangars = have(AerialFactory);
            let grown = side.income[0] as f32 * self.air_share(view) / 5.0;
            if hangars == 0 {
                list.push((0.02, AerialFactory));
            } else if hangars < 4 && (hangars as f32) < grown + side.money as f32 / 1500.0 {
                list.push((0.012, AerialFactory));
            }
            if hangars > 0 && have(Runway) == 0 {
                list.push((0.05, Runway));
            } else if have(Runway) > 0 && have(Parking) < 8 {
                list.push((0.04, Parking));
            } else if have(Runway) > 0 && have(Parking) < 8 + self.fighters_wanted().min(4) as i32 {
                list.push((0.015, Parking));
            } else if have(Runway) > 0
                && self.has_bombers()
                && (have(Hangar) as f32) < (2.0 * self.traits.wings).clamp(1.0, 4.0)
            {
                // Only there heavy bombers can live.
                list.push((0.018, Hangar));
            }
        }
        // By the water: a rig brings as much as ten refineries, if a ship fetches it.
        if !view.sea.0.map.is_closed() {
            // Without one nobody gets to the enemy.
            if have(Shipyard) == 0 && self.sea.across && lines > 0 {
                list.push((0.055, Shipyard));
            }
            // Another one when that is not enough.
            let more = i32::from(stock[1] < 100 && minutes > 3.0 && !terrain.riches.is_even());
            if have(Shipyard) > 0 && have(OilRig) < 1 + 2 * more {
                list.push((0.03, OilRig));
            }
        }
        list.extend(self.guards(view));
        let mut labs = [2.5, 6.0, 10.0].iter().filter(|m| minutes > **m).count() as i32;
        if view.regards.is_some() {
            // There is time to learn something.
            labs += [8.0, 15.0].iter().filter(|m| minutes > **m).count() as i32;
        }
        if have(ResearchLab) < labs {
            list.push((0.012, ResearchLab));
        }
        if minutes > 4.0 && have(TradeDepot) == 0 && self.traits.trades {
            list.push((0.01, TradeDepot));
        }
        if minutes > 1.5 && have(Radar) == 0 {
            list.push((0.01, Radar));
        }
        list
    }

    /// Repairs what has been damaged once the shooting is over.
    pub fn keep_up(&mut self, view: &View, orders: &mut Orders) {
        let side = &view.sides.side[self.owner as usize];
        if side.money < 60.0 {
            return;
        }
        let tick = self.senses.tick;
        // What everything else waits for is finished first.
        let sites = self.senses.houses.iter().filter(|h| !h.b.done);
        for h in sites.filter(|h| !h.b.care.first) {
            let factory = BuildingKind::VehicleFactory;
            let lost = h.b.kind == factory && self.senses.done(factory) == 0;
            let well = h.b.kind == BuildingKind::Refinery && self.is_remote(view, h);
            if lost
                || well
                || matches!(h.b.kind, BuildingKind::ChipFactory | BuildingKind::Shipyard)
            {
                orders.push(Command::Works(Job::First {
                    owner: self.owner,
                    building: h.id,
                    on: true,
                }));
            }
        }
        // A carrier takes more steel than is ever left over, so its yard comes first as long as it waits for that. So it does
        // for what breaks a siege, but not for longer: the workers need steel as well.
        let waits = side.queue.contains(&carrier()) || self.help_waits(&side.queue);
        let mut yards = self.senses.own(BuildingKind::Shipyard);
        let yard = yards.find(|h| h.b.done).filter(|h| !h.b.care.first);
        let change = match self.navy.hurries {
            None if waits => yard.map(|h| (h.id, true)),
            Some(id) if !waits => Some((id, false)),
            _ => None,
        };
        if let Some((building, on)) = change {
            self.navy.hurries = on.then_some(building);
            orders.push(Command::Works(Job::First {
                owner: self.owner,
                building,
                on,
            }));
        }
        let hurt = self.senses.houses.iter().filter(|h| {
            let quiet = tick > h.b.care.hurt + 100;
            h.b.done && h.health < 0.8 && quiet && !h.b.care.mend && !h.b.kind.is_wall()
        });
        for h in hurt.take(2) {
            orders.push(Command::Works(Job::Mend {
                owner: self.owner,
                building: h.id,
                on: true,
            }));
        }
    }
}
