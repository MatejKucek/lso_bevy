//! How a nation of the world that the machine plays deals with the others. It answers what it is asked, looks for
//! friends against the one it fears most, takes from those who are weak, and goes to war only against somebody near whom
//! it hates and can beat. Until then it arms and digs in on the side that one would come from.

use super::super::outcome::{Character, Level};
use super::super::states::Tier;
use super::{Mind, Orders, View};
use crate::sim::Owners;
use crate::sim::nation::Job;
use crate::sim::nation::regard::{
    Ask, CLOSE, FEARED, FRIENDLY, MEMBERS, Regards, TENSE, each, fair_swap, for_sale,
};
use crate::sim::nation::relations::{Pact, Stance};
use crate::sim::orders::Command;
use crate::sim::travel::Mode;
use crate::sim::units::TICKS;

/// Ticks between two things it does by itself, at least, and those it thinks about an answer.
const EVERY: f32 = 30.0 * TICKS;
const THINKS: u32 = (3.0 * TICKS) as u32;
/// Minute before which nobody begins a war.
const WAR_FROM: f32 = 12.0;
/// How far away somebody can be whom it attacks, as a share of the width of the map.
const MARCH: f32 = 0.11;
/// Minutes after which it is tired of a war, and those after which nobody goes on.
const TIRED: f32 = 8.0;
const ENDLESS: f32 = 22.0;
/// Money it gives to somebody it wants to be friends with, and what it has to have for that.
const GIFT: i32 = 300;
const RICH: f64 = 1400.0;

/// Share of the army it can have that it keeps when there is nobody to fear.
const QUIET: f32 = 0.25;
/// How near somebody has to be for a threat, as `Regards::reaches`; great powers are heard farther away.
const HEARD: f32 = 0.85;
const HEARD_FAR: f32 = 0.45;

#[derive(Default, serde::Serialize)]
pub struct Planner {
    /// Tick from which on it does something again.
    due: u32,
    /// The one it fears or hates most of those who could come, and how much of what it earns goes into the army
    /// because of him, 0 to 1.
    pub rival: Option<u8>,
    pub heat: f32,
    /// There is a world to live in.
    world: bool,
    /// With whom it was at war when it last looked.
    pub(super) foes: Owners,
}

impl Planner {
    pub fn new(world: bool) -> Self {
        Self {
            world,
            ..Self::default()
        }
    }

    /// Units it keeps in arms, of those it may have. In quiet times the money goes elsewhere.
    pub fn quota(&self, limit: u32) -> Option<usize> {
        let share = QUIET + (1.0 - QUIET) * self.heat;
        self.world.then_some((limit as f32 * share) as usize)
    }

    /// How much of a danger the others are, if there can be peace at all.
    pub fn calm(&self) -> Option<f32> {
        self.world.then_some(self.heat)
    }
}

fn minutes(ticks: u32) -> f32 {
    ticks as f32 / TICKS / 60.0
}

impl Mind {
    /// In the world others are only enemies once somebody has declared war.
    pub fn is_at_peace(&self, view: &View) -> bool {
        view.regards.is_some() && self.senses.enemies == 0
    }

    /// Once there is peace everybody comes home, and nobody looks for anybody any more.
    pub(super) fn come_home(&mut self, orders: &mut Orders) {
        let squads = std::mem::take(&mut self.war.squads);
        let out = squads.into_iter().flat_map(|s| s.units);
        let scouts = std::mem::take(&mut self.war.scouts);
        let units: Vec<_> = out.chain(scouts.into_iter().map(|s| s.0)).collect();
        if !units.is_empty() {
            orders.push(Command::Go {
                units,
                goal: self.war.rally.unwrap_or(self.senses.home),
                mode: Mode::Move,
            });
        }
    }

    /// Everything it has to say to the others.
    pub(super) fn negotiate(&mut self, view: &View, regards: &Regards, orders: &mut Orders) {
        self.weigh(view, regards);
        let mut say = |job| orders.push(Command::Nation(job));
        self.reply(view, regards, &mut say);
        let tick = self.senses.tick;
        if tick < self.envoy.due {
            return;
        }
        self.envoy.due = tick + (EVERY * (0.8 + 0.5 * self.chance())) as u32;
        if let Some(job) = self.move_next(view, regards) {
            say(job);
        }
    }

    /// Who is the danger, and how great it is.
    fn weigh(&mut self, view: &View, regards: &Regards) {
        let me = self.owner;
        let others = each(regards.all & !(1 << me)).filter(|o| view.outcome.is_in(*o));
        let danger = |o: u8| {
            let near = regards.reaches(o, me);
            match view.relations.stance(me, o) {
                Stance::Allied => 0.0,
                Stance::War => 200.0 * near,
                Stance::Peace if near < 0.3 => 0.0,
                Stance::Peace => -regards.value(me, o) * near,
            }
        };
        let worst = others
            .map(|o| (danger(o), o))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let worst = worst.filter(|w| w.0 > 5.0);
        self.envoy.rival = worst.map(|w| w.1);
        self.envoy.heat = worst.map_or(0.0, |w| ((w.0 - 15.0) / 60.0).clamp(0.0, 1.0));
    }

    fn members(view: &View, who: u8) -> u32 {
        view.relations.friends[who as usize].count_ones()
    }

    fn reply(&self, view: &View, regards: &Regards, say: &mut impl FnMut(Job)) {
        let (me, tick) = (self.owner, self.senses.tick);
        let relations = &*view.relations;
        for offer in view.nations.offers.iter().filter(|o| o.to == me) {
            let by = offer.by;
            let yes = match offer.pact {
                Pact::Peace => self.wants_peace(view, regards, by),
                Pact::Alliance => self.wants_ally(view, regards, by),
            };
            say(Job::Answer { owner: me, by, yes });
        }
        let nation = &view.nations.side[me as usize];
        let money = view.sides.side[me as usize].money;
        let asked = regards.asks.iter().filter(|r| r.to == me);
        for r in asked.filter(|r| tick >= r.tick + THINKS) {
            let (by, value) = (r.by, regards.value(me, r.by));
            let other = &view.nations.side[by as usize];
            let yes = match r.ask {
                Ask::Pay { money: sum } => {
                    let weak = regards.is_cowed(me, by, tick)
                        || regards.fear(relations, by, me) > FEARED * 1.3;
                    weak && money >= f64::from(sum) * 0.5
                }
                Ask::Swap { give, take } => {
                    let price = |p: crate::sim::nation::perks::Perk| p.def().price;
                    let fair = price(give) >= 0.6 * price(take);
                    fair && value > TENSE * 0.5 && nation.may_learn(give)
                }
                Ask::Buy { perk, money } => {
                    let usual = for_sale(other, nation, value).map_or(0, |s| s.1);
                    let dear = perk.def().price * 4.0;
                    value > TENSE * 0.5 && (money >= usual * 9 / 10 || money as f32 >= dear)
                }
            };
            say(Job::Reply { owner: me, by, yes });
        }
    }

    /// It has had enough of this war, or nothing to gain from it.
    fn wants_peace(&self, view: &View, regards: &Regards, by: u8) -> bool {
        let me = self.owner;
        let lasted = minutes(regards.war_of(me, by, self.senses.tick));
        let [own, other] = [me, by].map(|o| regards.backed(&view.relations, o));
        let far = regards.distance(me, by) > regards.wide() * MARCH;
        let losing = own < 0.75 * other;
        let winning = own > 1.7 * other && !far;
        match () {
            () if lasted > ENDLESS => true,
            () if winning => false,
            () => losing || lasted > TIRED || (far && lasted > 3.0),
        }
    }

    fn wants_ally(&self, view: &View, regards: &Regards, by: u8) -> bool {
        let me = self.owner;
        let value = regards.value(me, by);
        // Whoever has a common enemy does not have to like the other that much.
        let shared = self.envoy.rival.is_some_and(|r| {
            let hates = regards.value(by, r) < TENSE;
            r != by && hates && self.envoy.heat > 0.4
        });
        let enough = if shared { FRIENDLY + 5.0 } else { CLOSE - 5.0 };
        // Nobody marries into a war against his own friends.
        let friends = view.relations.friends[me as usize] & !(1 << me);
        let clash = view.relations.enemies(by) & friends & regards.all != 0;
        let full = Self::members(view, me) >= MEMBERS || Self::members(view, by) >= MEMBERS;
        value > enough && !clash && !full
    }

    /// One thing it does by itself, the most urgent first.
    fn move_next(&mut self, view: &View, regards: &Regards) -> Option<Job> {
        let (me, tick) = (self.owner, self.senses.tick);
        let relations = &*view.relations;
        let is_in = |o: &u8| view.outcome.is_in(*o);
        let others: Vec<u8> = each(regards.all & !(1 << me)).filter(is_in).collect();
        let stance = |o: u8| relations.stance(me, o);
        let foes: Vec<u8> = others
            .iter()
            .copied()
            .filter(|o| stance(*o) == Stance::War)
            .collect();
        for foe in &foes {
            if self.wants_peace(view, regards, *foe) && self.chance() < 0.5 {
                return Some(Job::Offer {
                    owner: me,
                    to: *foe,
                    pact: Pact::Peace,
                });
            }
        }
        if let Some(on) = self.prey(view, regards, &others, foes.len()) {
            return Some(Job::War { owner: me, on });
        }
        let calm: Vec<u8> = others
            .iter()
            .copied()
            .filter(|o| stance(*o) == Stance::Peace)
            .collect();
        let best = |list: &mut dyn Iterator<Item = (f32, u8)>| {
            list.max_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.1)
        };
        // Friends for bad times.
        if self.envoy.heat > 0.35 && self.chance() < 0.6 {
            let apt = |o: &&u8| {
                let new = view.nations.offered(me, **o).is_none();
                new && self.wants_ally(view, regards, **o) && regards.reaches(**o, me) > 0.25
            };
            let worth = |o: &u8| (regards.power[*o as usize] * regards.reaches(*o, me), *o);
            if let Some(to) = best(&mut calm.iter().filter(apt).map(worth)) {
                return Some(Job::Offer {
                    owner: me,
                    to,
                    pact: Pact::Alliance,
                });
            }
        }
        // An alliance that has gone cold.
        let cold = |o: &&u8| stance(**o) == Stance::Allied && regards.value(me, **o) < 5.0;
        if let Some(ally) = others.iter().find(cold) {
            return Some(Job::Leave {
                owner: me,
                ally: *ally,
            });
        }
        let bold = match self.traits.character {
            Character::Raider => 0.6,
            Character::Warden => 0.2,
            _ => 0.35,
        };
        let great = regards.state(me).is_some_and(|s| s.tier == Tier::Great);
        let heard = if great { HEARD_FAR } else { HEARD };
        if self.minutes() > 4.0 && self.chance() < bold * 0.5 {
            let weak = |o: &&u8| {
                regards.value(me, **o) < TENSE
                    && regards.waits(me, **o, tick) == 0
                    && regards.asked(me, **o).is_none()
                    && !regards.is_cowed(me, **o, tick)
                    && regards.reaches(me, **o) > heard
                    && regards.fear(relations, me, **o) > 0.9
            };
            let hate = |o: &u8| (-regards.value(me, *o), *o);
            if let Some(to) = best(&mut calm.iter().filter(weak).map(hate)) {
                let yields = regards.is_cowed(to, me, tick)
                    || regards.fear(relations, me, to) > FEARED * 1.3;
                return Some(if yields && self.chance() < 0.7 {
                    let money = regards.tribute(to);
                    let ask = Ask::Pay { money };
                    Job::Ask { owner: me, to, ask }
                } else {
                    Job::Threaten { owner: me, to }
                });
            }
        }
        // Something to calm down somebody who is stronger, or for an ally who fights.
        let money = view.sides.side[me as usize].money;
        if money > RICH && self.chance() < 0.35 {
            let needs = |o: &&u8| {
                let value = regards.value(me, **o);
                let fears = regards.fear(relations, **o, me) > 1.1;
                let soothes = stance(**o) == Stance::Peace && (-50.0..15.0).contains(&value);
                let helps = stance(**o) == Stance::Allied
                    && relations.enemies(**o) & regards.all & !(1 << **o) != 0;
                (soothes && fears) || helps
            };
            let near = |o: &u8| (regards.reaches(*o, me), *o);
            if let Some(to) = best(&mut others.iter().filter(needs).map(near)) {
                return Some(Job::Give {
                    owner: me,
                    to,
                    money: GIFT,
                    people: 0,
                });
            }
        }
        self.learn_from(view, regards, &others)
    }

    /// Whom it attacks now, if anybody.
    fn prey(&mut self, view: &View, regards: &Regards, others: &[u8], wars: usize) -> Option<u8> {
        let (me, tick) = (self.owner, self.senses.tick);
        // One war is enough.
        if self.minutes() < WAR_FROM || wars > 0 || self.war.alarmed || self.traits.level == Level::Easy
        {
            return None;
        }
        let relations = &*view.relations;
        let (nerve, hate) = match self.traits.character {
            Character::Raider => (1.0, 8.0),
            Character::Warden => (1.5, -4.0),
            _ => (1.2, 0.0),
        };
        let own = regards.backed(relations, me);
        let apt = |o: &&u8| {
            let o = **o;
            relations.stance(me, o) == Stance::Peace
                && regards.value(me, o) < regards.war_at() + hate
                && !regards.has_truce(me, o, tick)
                && !regards.is_cowed(me, o, tick)
                && regards.distance(me, o) < regards.wide() * MARCH
                && own > nerve * regards.backed(relations, o)
        };
        let worst = |o: &&u8| regards.value(me, **o);
        let on = others.iter().filter(apt).min_by(|a, b| {
            let (a, b) = (worst(a), worst(b));
            a.total_cmp(&b)
        });
        // Not everybody at the same moment.
        on.copied().filter(|_| self.chance() < 0.5)
    }

    /// Research from somebody it gets on with: for something it knows, or for money.
    fn learn_from(&mut self, view: &View, regards: &Regards, others: &[u8]) -> Option<Job> {
        if self.chance() > 0.5 {
            return None;
        }
        let me = self.owner;
        let own = &view.nations.side[me as usize];
        let good: Vec<u8> = others
            .iter()
            .copied()
            .filter(|o| {
                view.relations.stance(me, *o) != Stance::War
                    && regards.value(me, *o) > 0.0
                    && regards.asked(me, *o).is_none()
            })
            .collect();
        if good.is_empty() {
            return None;
        }
        let from = (self.chance() * good.len() as f32) as usize;
        let to = good[from.min(good.len() - 1)];
        let other = &view.nations.side[to as usize];
        let ask = if let Some((give, take)) = fair_swap(own, other) {
            Ask::Swap { give, take }
        } else {
            let money = view.sides.side[me as usize].money;
            let sale = for_sale(own, other, regards.value(me, to));
            let (perk, price) = sale.filter(|s| money > f64::from(s.1) * 2.0)?;
            Ask::Buy { perk, money: price }
        };
        Some(Job::Ask { owner: me, to, ask })
    }
}
