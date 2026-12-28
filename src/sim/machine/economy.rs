//! Money, goods and what is built with them. What it builds next is what pays for itself soonest, and what its army
//! cannot do without.

use super::senses::House;
use super::{Mind, Orders, View};
use crate::sim::buildings::BuildingKind;
use crate::sim::nation::perks::Stat;
use crate::sim::orders::Command;
use crate::sim::units::{Chassis, Good, Goods, TICKS, UnitKind};
use crate::sim::works::{Job, market, near};
use bevy::math::Vec2;
use bevy::prelude::Entity;

/// What goods and people cost on the market in quiet times.
const USUAL: [f32; 4] = [8.0, 9.0, 20.0, 7.0];
/// Radius of a pit, and of those that come later.
const PIT: f32 = 90.0;
/// Something that takes longer than this many seconds to pay for itself is not built for its own sake.
const HORIZON: f32 = 420.0;
/// Trucks and money for the people who go on hauling.
const TRUCKS: u32 = 3;

#[derive(Default)]
pub struct Planner {
    /// Money that has gone into the base, and into units that fight.
    pub spent: [f32; 2],
    /// Money it keeps for the building it wants next.
    pub saves: i32,
    /// Places that have been tried in vain for each kind, and for a pit.
    pub tries: [u16; BuildingKind::COUNT],
    pub pit_tries: usize,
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
        let share = early + (late - early) * grown;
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

    /// Goods in the stores.
    pub fn in_stores(&self) -> Goods {
        let mut sum = [0; 3];
        let stores = self
            .senses
            .houses
            .iter()
            .filter(|h| h.b.done && h.b.kind.stores());
        stores.for_each(|h| (0..3).for_each(|g| sum[g] += h.b.stock[g]));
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
            let site = owed[g] > stock[g] + coming;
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
        (diggers + haulers).min(self.traits.workers)
    }

    fn hire(&mut self, view: &View, orders: &mut Orders) {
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
        // A ship for the rigs, and some for those who go across.
        if self.senses.have(BuildingKind::Shipyard) > 0
            && let Some(ship) = UnitKind::find(Chassis::CargoShip, "Cargo")
        {
            let grown = 1 + (self.minutes() / 2.5) as u32;
            let ships = 1 + if self.sea.across { grown.min(5) } else { 0 };
            let coming = queued(ship) + making(ship);
            if there.ships + coming < ships && coming == 0 && side.money > 200.0 {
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
        let trucks = TRUCKS + (self.senses.houses.len() as u32 / 4).min(12) + rich;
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
        let room: u32 = own.iter().map(|p| p.crew()).sum();
        let diggers = side.crew.digging + side.crew.idle;
        if diggers + 12 > room && room < self.traits.workers {
            let radius = if own.len() < 2 { PIT } else { PIT * 1.2 };
            if let Some(at) = self.pit_site(view, radius) {
                orders.push(Command::Pit { owner, at, radius });
                return true;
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
    fn raise(&mut self, view: &View, orders: &mut Orders) {
        let owner = self.owner;
        self.economy.saves = 0;
        let sites = self.senses.houses.iter().filter(|h| !h.b.done).count();
        let side = &view.sides.side[owner as usize];
        // Who has money to spare builds more at the same time.
        if sites >= self.traits.sites + (side.money as usize / 700).min(6) {
            return;
        }
        let (stock, owed) = (self.in_stores(), self.owed());
        let tick = self.senses.tick;
        let mut wishes = self.wishes(view);
        wishes.retain(|(_, kind)| self.economy.full[*kind as usize] <= tick);
        wishes.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, kind) in wishes {
            let cost = &kind.def().cost;
            let (money, people) = view.powers.price(owner, cost.money, cost.people);
            // Without the goods it would only be one more site that waits.
            if (0..3).any(|g| cost.goods[g] > (stock[g] - owed[g]).max(0)) {
                continue;
            }
            let share = self.army_share();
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
        // The market takes only so much oil before it gets cheap.
        let wells = have(Refinery);
        let sold = if self.cut_off() { 0 } else { 9 };
        let needed = 1 + have(VehicleFactory) / 3 + 2 * have(AerialFactory);
        let oil = 0.5 * power(Stat::Oil) * USUAL[1] * 0.85;
        if wells < needed.max(sold) {
            list.extend(pays(Refinery, oil * (1.0 - 0.07 * wells as f32)));
        }
        let mills = have(SteelMill);
        let diggers = side.crew.digging as i32;
        if mills == 0 {
            list.push((1.0, SteelMill));
        } else if diggers > mills * 45 {
            list.push((0.02, SteelMill));
        }
        // Chips are what everything good is made of.
        let chips = 0.1 * power(Stat::Chips) * (USUAL[2] - USUAL[0]);
        let lines = 1 + have(VehicleFactory) / 2 + have(AerialFactory) / 2;
        let scarce = if stock[2] < 20 { 3.0 } else { 1.0 };
        // Nobody sells it any.
        let more = if self.cut_off() && stock[2] < 60 {
            6
        } else {
            0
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
            if have(Shipyard) == 0 && self.sea.across && lines > 0 {
                list.push((0.02, Shipyard));
            }
            if have(Shipyard) > 0 && have(OilRig) < 1 {
                list.push((0.03, OilRig));
            }
        }
        list.extend(self.guards(view));
        let labs = [2.5, 6.0, 10.0].iter().filter(|m| minutes > **m).count() as i32;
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
            if matches!(h.b.kind, BuildingKind::ChipFactory | BuildingKind::Shipyard) {
                orders.push(Command::Works(Job::First {
                    owner: self.owner,
                    building: h.id,
                    on: true,
                }));
            }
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
