//! What the nations of the world think of each other. Between any two there is one number, from -100 to 100, which
//! slowly goes where their nature takes it: the blocs they belong to, old rivalries, how close they live, what they
//! trade and whom they both fight. What they do to each other moves it at once. On top of that there is the tension of
//! the whole world: the higher it is, the sooner somebody goes to war.
//!
//! Only the match of the world has these. In every other one the resource is not there, and nothing here runs.

use super::super::outcome::{Outcome, Setup};
use super::super::scenario::Dice;
use super::super::states::{self, Bloc, State, Tier};
use super::super::units::{Domain, TICKS};
use super::super::{Building, OWNERS, Owners, Relations, Unit};
use super::perks::Perk;
use super::relations::{Pact, Stance};
use super::{Nation, Nations, News};
use crate::nav::Nav;
use bevy::math::Vec2;
use bevy::prelude::*;

/// Seconds after which a grudge is a third of what it was, and minutes of the world it takes to wake up: in the
/// beginning everybody only feels a part of what is in his nature.
const SETTLES: f32 = 480.0;
const ASLEEP: f32 = 0.35;
/// Below the first they are at each other's throats, below the second they do not trade; above the others they are
/// friendly, and close enough for an alliance.
pub const HOSTILE: f32 = -55.0;
pub const TENSE: f32 = -25.0;
pub const FRIENDLY: f32 = 20.0;
pub const CLOSE: f32 = 45.0;
/// How far apart neighbours are at most, as a share of the width of the map, and how far a threat carries.
const NEIGHBOURS: f32 = 0.05;
const REACH: f32 = 0.22;
/// Ticks for which somebody is cowed, a reason for war holds, and nobody goes to war again after a peace.
const COWED: u32 = (480.0 * TICKS) as u32;
const REASON: u32 = (360.0 * TICKS) as u32;
const TRUCE: u32 = (600.0 * TICKS) as u32;
/// Ticks between two threats or demands to the same nation, those a request stands, and those an ally has to join.
pub const PATIENCE: u32 = (150.0 * TICKS) as u32;
pub const STANDS: u32 = (75.0 * TICKS) as u32;
const CALLS: u32 = (90.0 * TICKS) as u32;
/// How much stronger somebody has to be so that others give in to him.
pub const FEARED: f32 = 1.5;
/// Members an alliance of the machines has at most.
pub const MEMBERS: u32 = 4;
/// Seconds between two incidents at some border, in quiet times and in tense ones.
const INCIDENTS: [f32; 2] = [60.0, 20.0];
/// What a ship counts for in the power of a nation, compared with what is on land.
const AFLOAT: f32 = 0.3;
/// Things that have happened which are kept.
const PAGES: usize = 60;

/// Something one nation asks of another.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Ask {
    /// Money, for nothing.
    Pay { money: i32 },
    /// Both learn what the other one knows: `give` is what the one who asks knows.
    Swap { give: Perk, take: Perk },
    /// The one who asks pays for what the other one knows.
    Buy { perk: Perk, money: i32 },
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub struct Request {
    pub by: u8,
    pub to: u8,
    pub ask: Ask,
    pub tick: u32,
}

/// What the whole world hears of.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub enum Event {
    War { by: u8, on: u8 },
    /// Goes to war for an ally.
    Joined { by: u8, on: u8, ally: u8 },
    Peace { a: u8, b: u8 },
    Alliance { a: u8, b: u8 },
    Broken { by: u8, with: u8 },
    Threat { by: u8, to: u8, bows: bool },
    Tribute { by: u8, to: u8, paid: bool },
    Swap { a: u8, b: u8 },
    Incident { a: u8, b: u8 },
    Out { who: u8 },
}

impl Event {
    /// The two it is about.
    pub fn who(self) -> [u8; 2] {
        match self {
            Event::War { by, on } | Event::Joined { by, on, .. } => [by, on],
            Event::Peace { a, b }
            | Event::Alliance { a, b }
            | Event::Swap { a, b }
            | Event::Incident { a, b } => [a, b],
            Event::Broken { by, with } => [by, with],
            Event::Threat { by, to, .. } | Event::Tribute { by, to, .. } => [by, to],
            Event::Out { who } => [who, who],
        }
    }

    pub fn words(self, name: impl Fn(u8) -> String) -> String {
        match self {
            Event::War { by, on } => format!("{} declares war on {}", name(by), name(on)),
            Event::Joined { by, on, ally } => {
                format!("{} joins {} against {}", name(by), name(ally), name(on))
            }
            Event::Peace { a, b } => format!("{} and {} make peace", name(a), name(b)),
            Event::Alliance { a, b } => format!("{} and {} are allies now", name(a), name(b)),
            Event::Broken { by, with } => format!("{} leaves its ally {}", name(by), name(with)),
            Event::Threat { by, to, bows: true } => {
                format!("{} threatens {}, who gives way", name(by), name(to))
            }
            Event::Threat { by, to, .. } => {
                format!("{} threatens {}, who stands firm", name(by), name(to))
            }
            Event::Tribute { by, to, paid: true } => format!("{} pays {}", name(to), name(by)),
            Event::Tribute { by, to, .. } => {
                format!("{} refuses to pay {}", name(to), name(by))
            }
            Event::Swap { a, b } => format!("{} and {} share research", name(a), name(b)),
            Event::Incident { a, b } => {
                format!("Incident between {} and {}", name(a), name(b))
            }
            Event::Out { who } => format!("{} has fallen", name(who)),
        }
    }
}

/// Something for each pair of owners.
#[derive(Clone, serde::Serialize)]
struct Table<T>(Vec<T>);

impl<T: Copy + Default> Table<T> {
    fn new() -> Self {
        Self(vec![T::default(); OWNERS * OWNERS])
    }

    fn at(&self, a: u8, b: u8) -> T {
        self.0[a as usize * OWNERS + b as usize]
    }

    fn put(&mut self, a: u8, b: u8, value: T) {
        self.0[a as usize * OWNERS + b as usize] = value;
    }

    fn both(&mut self, a: u8, b: u8, value: T) {
        self.put(a, b, value);
        self.put(b, a, value);
    }
}

/// An ally has been attacked and waits for help.
#[derive(Clone, Copy, serde::Serialize)]
struct Call {
    who: u8,
    ally: u8,
    against: u8,
    until: u32,
}

#[derive(Resource, Clone, serde::Serialize)]
pub struct Regards {
    /// Which state each owner is; `states::ALL.len()` for nobody.
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    state: [u8; OWNERS],
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    homes: [Vec2; OWNERS],
    /// Width of the map.
    wide: f32,
    /// Those that people play, and all who take part.
    people: Owners,
    pub all: Owners,
    value: Table<f32>,
    /// What the two were born with.
    nature: Table<f32>,
    /// What they have traded lately.
    trade: Table<f32>,
    /// Until when the first is cowed by the second, and has a reason for war against it.
    cowed: Table<u32>,
    reason: Table<u32>,
    /// From when on the first may threaten the second again, or ask it for money.
    cooled: Table<u32>,
    /// Gifts from the first to the second that are not forgotten yet.
    warm: Table<f32>,
    /// Since when they are at war, and until when nobody breaks the peace.
    since: Table<u32>,
    truce: Table<u32>,
    pub asks: Vec<Request>,
    calls: Vec<Call>,
    /// Worth of the army and the buildings of each, which everybody knows.
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    pub power: [f32; OWNERS],
    /// 0 to 100.
    pub tension: f32,
    /// The latest at the end, with their ticks.
    pub events: Vec<(u32, Event)>,
    dice: u64,
}

impl Regards {
    pub fn new(setup: &Setup) -> Self {
        let nobody = states::ALL.len() as u8;
        let mut new = Self {
            state: [nobody; OWNERS],
            homes: [Vec2::ZERO; OWNERS],
            wide: setup.map.extent().x,
            people: 0,
            all: 0,
            value: Table::new(),
            nature: Table::new(),
            trade: Table::new(),
            cowed: Table::new(),
            reason: Table::new(),
            cooled: Table::new(),
            warm: Table::new(),
            since: Table::new(),
            truce: Table::new(),
            asks: Vec::new(),
            calls: Vec::new(),
            power: [0.0; OWNERS],
            tension: 0.0,
            events: Vec::new(),
            dice: u64::from(setup.seed) * 7919 + 13,
        };
        let seats = setup.map.seats(setup.seed);
        for owner in setup.owners() {
            new.homes[owner] = seats[usize::from(setup.places[owner])];
            new.state[owner] = setup.state(owner).map_or(nobody, |s| {
                let is = |other: &State| other.name == s.name;
                states::ALL.iter().position(is).unwrap_or(0) as u8
            });
            new.all |= 1 << owner;
            if setup.seats[owner] == super::super::outcome::Seat::Player {
                new.people |= 1 << owner;
            }
        }
        // By the states and not by the owners: who plays whom changes nothing.
        let owners: Vec<u8> = (0..OWNERS as u8).filter(|o| new.all >> o & 1 != 0).collect();
        for a in &owners {
            for b in owners.iter().filter(|b| *b > a) {
                let nature = new.born(*a, *b, setup.seed);
                new.nature.both(*a, *b, nature);
                new.value.both(*a, *b, nature * ASLEEP);
            }
        }
        new
    }

    fn born(&self, a: u8, b: u8, seed: u32) -> f32 {
        let (Some(one), Some(other)) = (self.state(a), self.state(b)) else {
            return 0.0;
        };
        let (lo, hi) = {
            let (i, j) = (self.state[a as usize], self.state[b as usize]);
            (u64::from(i.min(j)), u64::from(i.max(j)))
        };
        let mut dice = Dice((lo * 64 + hi) * 104_729 + u64::from(seed) * 31);
        (0..4).for_each(|_| {
            dice.roll();
        });
        let mut nature = (dice.roll() + dice.roll() - 1.0) * 40.0;
        nature += match (one.bloc, other.bloc) {
            (Bloc::Neither, _) | (_, Bloc::Neither) => 0.0,
            (x, y) if x == y => 28.0,
            _ => -22.0,
        };
        if self.are_neighbours(a, b) {
            nature -= 12.0;
        }
        if states::are_rivals(one.name, other.name) {
            nature = nature.min(0.0) - 60.0;
        }
        nature.clamp(-95.0, 60.0)
    }

    pub fn state(&self, owner: u8) -> Option<&'static State> {
        states::ALL.get(usize::from(self.state[owner as usize]))
    }

    pub fn name(&self, owner: u8) -> &'static str {
        self.state(owner).map_or("Nobody", |s| s.name)
    }

    pub fn home(&self, owner: u8) -> Vec2 {
        self.homes[owner as usize]
    }

    pub fn is_person(&self, owner: u8) -> bool {
        self.people >> owner & 1 != 0
    }

    /// The person who played it is gone, and a machine goes on. If he has been called to help an ally, it does so, as
    /// every machine does at once.
    pub(in crate::sim) fn is_left(
        &mut self,
        relations: &mut Relations,
        nations: &mut Nations,
        tick: u32,
        owner: u8,
    ) {
        self.people &= !(1 << owner);
        let (own, rest) = std::mem::take(&mut self.calls)
            .into_iter()
            .partition(|c| c.who == owner);
        self.calls = rest;
        for call in own {
            let Call { ally, against, .. } = call;
            let helps = relations.stance(owner, ally) == Stance::Allied
                && relations.stance(ally, against) == Stance::War
                && relations.stance(owner, against) == Stance::Peace;
            if helps {
                self.join(relations, nations, tick, owner, ally, against);
            }
        }
    }

    /// Goes to war beside an ally who has been attacked.
    fn join(
        &mut self,
        relations: &mut Relations,
        nations: &mut Nations,
        tick: u32,
        by: u8,
        ally: u8,
        on: u8,
    ) {
        self.start(relations, nations, tick, by, on);
        nations.tell(on, News::War { by });
        self.happened(tick, Event::Joined { by, on, ally });
        self.move_by(by, ally, 15.0);
    }

    pub fn value(&self, a: u8, b: u8) -> f32 {
        self.value.at(a, b)
    }

    /// Where it will go if nobody does anything about it.
    pub fn nature(&self, a: u8, b: u8) -> f32 {
        self.nature.at(a, b)
    }

    pub fn word(value: f32) -> &'static str {
        match value {
            v if v < HOSTILE => "hostile",
            v if v < TENSE => "tense",
            v if v < FRIENDLY => "neutral",
            v if v < CLOSE => "friendly",
            _ => "close",
        }
    }

    /// Width of the map.
    pub fn wide(&self) -> f32 {
        self.wide
    }

    pub fn distance(&self, a: u8, b: u8) -> f32 {
        self.home(a).distance(self.home(b))
    }

    pub fn are_neighbours(&self, a: u8, b: u8) -> bool {
        self.distance(a, b) < self.wide * NEIGHBOURS
    }

    pub fn is_cowed(&self, who: u8, by: u8, tick: u32) -> bool {
        self.cowed.at(who, by) > tick
    }

    /// It may go to war against the other, and nobody else minds.
    pub fn has_reason(&self, who: u8, on: u8, tick: u32) -> bool {
        self.reason.at(who, on) > tick || self.value(who, on) < HOSTILE - 15.0
    }

    /// Ticks until it may threaten the other again, or ask it for money.
    pub fn waits(&self, by: u8, to: u8, tick: u32) -> u32 {
        self.cooled.at(by, to).saturating_sub(tick)
    }

    /// Ticks for which they have been at war.
    pub fn war_of(&self, a: u8, b: u8, tick: u32) -> u32 {
        tick - self.since.at(a, b).min(tick)
    }

    pub fn has_truce(&self, a: u8, b: u8, tick: u32) -> bool {
        self.truce.at(a, b) > tick
    }

    /// Below this the machines think of war.
    pub fn war_at(&self) -> f32 {
        -98.0 + 0.55 * self.tension
    }

    /// How far the power of somebody carries to somebody else, from 0 to 1.
    pub fn reaches(&self, by: u8, to: u8) -> f32 {
        let far = self.distance(by, to) / (self.wide * REACH);
        (1.35 - far).clamp(0.15, 1.0)
    }

    /// The power of somebody with what his allies would send.
    pub fn backed(&self, relations: &Relations, who: u8) -> f32 {
        let friends = relations.friends[who as usize] & self.all & !(1 << who);
        let allies = each(friends).map(|o| self.power[o as usize] * 0.6 * self.reaches(o, who));
        self.power[who as usize] + allies.sum::<f32>()
    }

    /// How many times stronger somebody is than the other thinks he could stand.
    pub fn fear(&self, relations: &Relations, by: u8, to: u8) -> f32 {
        let other = self.backed(relations, to).max(1.0);
        self.power[by as usize] * self.reaches(by, to) / other
    }

    /// What one can ask of somebody.
    pub fn tribute(&self, of: u8) -> i32 {
        match self.state(of).map_or(Tier::Small, |s| s.tier) {
            Tier::Great => 1000,
            Tier::Middle => 600,
            Tier::Small => 350,
        }
    }

    pub fn asked(&self, by: u8, to: u8) -> Option<Ask> {
        let mut asks = self.asks.iter();
        asks.find(|r| (r.by, r.to) == (by, to)).map(|r| r.ask)
    }

    /// The ally of this one who waits for help against the other.
    pub fn called(&self, who: u8, against: u8) -> Option<u8> {
        let mut calls = self.calls.iter();
        calls
            .find(|c| (c.who, c.against) == (who, against))
            .map(|c| c.ally)
    }

    pub fn move_by(&mut self, a: u8, b: u8, much: f32) {
        let value = (self.value(a, b) + much).clamp(-100.0, 100.0);
        self.value.both(a, b, value);
    }

    /// They have traded so much.
    pub fn traded(&mut self, a: u8, b: u8, amount: i32) {
        let more = (self.trade.at(a, b) + amount as f32 * 0.04).min(20.0);
        self.trade.both(a, b, more);
    }

    pub(super) fn happened(&mut self, tick: u32, event: Event) {
        if self.events.len() == PAGES {
            self.events.remove(0);
        }
        self.events.push((tick, event));
    }

    pub fn heat(&mut self, much: f32) {
        self.tension = (self.tension + much).clamp(0.0, 100.0);
    }

    /// What a gift worth so much money brings, and it is given. The next one soon after brings less.
    pub fn give(&mut self, by: u8, to: u8, worth: f32) -> f32 {
        let warm = self.warm.at(by, to);
        let brings = (11.0 * (worth / 300.0).sqrt()).min(28.0) / (1.0 + warm);
        self.warm.put(by, to, warm + (worth / 600.0).min(1.5));
        self.move_by(by, to, brings);
        brings
    }

    /// Threatens somebody, who gives way or stands firm. Nothing happens as long as the last threat still hangs in
    /// the air.
    pub(super) fn threaten(
        &mut self,
        relations: &Relations,
        tick: u32,
        by: u8,
        to: u8,
    ) -> Option<bool> {
        if relations.stance(by, to) != Stance::Peace || self.waits(by, to, tick) > 0 {
            return None;
        }
        self.cooled.put(by, to, tick + PATIENCE);
        self.heat(0.3);
        // People decide for themselves.
        let bows = !self.is_person(to) && self.fear(relations, by, to) > FEARED;
        if bows {
            self.cowed.put(to, by, tick + COWED);
            self.move_by(by, to, -10.0);
        } else {
            self.reason.put(to, by, tick + REASON);
            self.move_by(by, to, -22.0);
        }
        self.happened(tick, Event::Threat { by, to, bows });
        Some(bows)
    }

    /// Puts a request before somebody.
    pub(super) fn ask(
        &mut self,
        relations: &Relations,
        tick: u32,
        by: u8,
        to: u8,
        ask: Ask,
    ) -> bool {
        let stance = relations.stance(by, to);
        let demand = matches!(ask, Ask::Pay { .. });
        let bad = by == to
            || stance == Stance::War
            || self.asked(by, to).is_some()
            || demand && (stance == Stance::Allied || self.waits(by, to, tick) > 0);
        if bad {
            return false;
        }
        if demand {
            self.cooled.put(by, to, tick + PATIENCE);
        }
        self.asks.push(Request { by, to, ask, tick });
        true
    }

    pub(super) fn take_ask(&mut self, by: u8, to: u8) -> Option<Ask> {
        let at = self.asks.iter().position(|r| (r.by, r.to) == (by, to))?;
        Some(self.asks.remove(at).ask)
    }

    /// Whether the money that was asked for has been paid.
    pub(super) fn tribute_answered(&mut self, tick: u32, by: u8, to: u8, paid: bool) {
        if paid {
            self.move_by(by, to, -12.0);
        } else {
            self.reason.put(by, to, tick + REASON);
            self.move_by(by, to, -14.0);
            self.heat(0.4);
        }
        self.happened(tick, Event::Tribute { by, to, paid });
    }

    /// What it makes of the world when somebody goes to war, and who joins in: those the machine plays at once, people
    /// are called. Whoever is an ally of both stays out of it and leaves the one who began.
    pub(super) fn wage(
        &mut self,
        relations: &mut Relations,
        nations: &mut Nations,
        outcome: &Outcome,
        tick: u32,
        by: u8,
        on: u8,
    ) {
        let reason = self.has_reason(by, on, tick);
        let broke = relations.stance(by, on) == Stance::Allied;
        let great = [by, on].map(|o| self.state(o).is_some_and(|s| s.tier == Tier::Great));
        self.start(relations, nations, tick, by, on);
        self.happened(tick, Event::War { by, on });
        self.heat(1.5 + great.iter().filter(|g| **g).count() as f32);
        let is_in = |o: &u8| outcome.is_in(*o);
        let rest = self.all & !(1 << by | 1 << on);
        for o in each(rest).filter(is_in) {
            let likes = self.value(o, on) / 100.0;
            let shock = if reason && !broke { 2.0 } else { 9.0 };
            // The friends of the one who is attacked mind the most, and his enemies are glad.
            self.move_by(by, o, -shock - 14.0 * likes);
        }
        let allies = relations.friends[on as usize] & rest;
        for o in each(allies).filter(is_in) {
            match relations.stance(o, by) {
                Stance::War => {}
                Stance::Allied => {
                    relations.set(o, by, Stance::Peace);
                    nations.settle(o, by);
                    nations.tell(by, News::Left { by: o });
                    self.happened(tick, Event::Broken { by: o, with: by });
                }
                Stance::Peace if self.is_person(o) => {
                    self.calls.push(Call {
                        who: o,
                        ally: on,
                        against: by,
                        until: tick + CALLS,
                    });
                    nations.tell(o, News::Called { by: on, on: by });
                }
                Stance::Peace => self.join(relations, nations, tick, o, on, by),
            }
        }
    }

    fn start(
        &mut self,
        relations: &mut Relations,
        nations: &mut Nations,
        tick: u32,
        a: u8,
        b: u8,
    ) {
        relations.set(a, b, Stance::War);
        nations.settle(a, b);
        self.asks
            .retain(|r| (r.by, r.to) != (a, b) && (r.by, r.to) != (b, a));
        self.value.both(a, b, -100.0);
        self.since.both(a, b, tick);
        self.cowed.both(a, b, 0);
        self.truce.both(a, b, 0);
    }

    /// They have agreed on something.
    pub(super) fn agreed(&mut self, tick: u32, a: u8, b: u8, pact: Pact) {
        match pact {
            Pact::Peace => {
                self.value.both(a, b, -35.0);
                self.truce.both(a, b, tick + TRUCE);
                self.reason.both(a, b, 0);
                self.heat(-1.5);
                self.happened(tick, Event::Peace { a, b });
            }
            Pact::Alliance => {
                self.move_by(a, b, 20.0);
                self.happened(tick, Event::Alliance { a, b });
            }
        }
    }

    /// Somebody leaves an alliance.
    pub(super) fn left(&mut self, tick: u32, by: u8, with: u8) {
        self.move_by(by, with, -30.0);
        self.happened(tick, Event::Broken { by, with });
    }

    /// One second of the world.
    fn pass(&mut self, relations: &Relations, outcome: &Outcome, tick: u32) {
        let there: Vec<u8> = each(self.all).filter(|o| outcome.is_in(*o)).collect();
        let mut wars = 0;
        for (i, a) in there.iter().enumerate() {
            let foes = relations.enemies(*a) & self.all;
            for b in &there[i + 1..] {
                let (a, b) = (*a, *b);
                let trade = self.trade.at(a, b);
                if trade > 0.0 {
                    self.trade.both(a, b, (trade - 1.0 / 60.0).max(0.0));
                }
                for (x, y) in [(a, b), (b, a)] {
                    let warm = self.warm.at(x, y);
                    if warm > 0.0 {
                        self.warm.put(x, y, (warm - 1.0 / 240.0).max(0.0));
                    }
                }
                let stance = relations.stance(a, b);
                wars += u32::from(stance == Stance::War);
                let shared = relations.enemies(b) & foes & !(1 << a | 1 << b);
                let shared = each(shared).filter(|o| outcome.is_in(*o)).count() as f32;
                let goes = match stance {
                    Stance::War => -100.0,
                    Stance::Allied => self.nature.at(a, b).max(0.0) + 45.0,
                    Stance::Peace => self.nature.at(a, b),
                } + trade
                    + (shared * 14.0).min(30.0);
                let value = self.value(a, b);
                self.move_by(a, b, (goes - value) / SETTLES);
            }
        }
        // It rises by itself, faster with every war, and what has been lets it fall again: without anything else to
        // 20 in times of peace, and to 45 with twenty wars.
        let rises = 1.0 / 60.0 + (wars as f32).min(20.0) / 960.0;
        self.heat(rises - self.tension / 1200.0);
        let mut dice = Dice(self.dice);
        let [calm, hot] = INCIDENTS;
        let every = calm + (hot - calm) * self.tension / 100.0;
        if tick as f32 > 90.0 * TICKS && dice.roll() * every < 1.0 {
            self.incident(relations, &there, tick, &mut dice);
        }
        self.dice = dice.0;
    }

    /// Something happens between two who live beside each other and are no friends.
    fn incident(&mut self, relations: &Relations, there: &[u8], tick: u32, dice: &mut Dice) {
        let pairs = there.iter().enumerate().flat_map(|(i, a)| {
            let others = there[i + 1..].iter();
            others.map(move |b| (*a, *b))
        });
        let apt = |(a, b): &(u8, u8)| {
            let value = self.value(*a, *b);
            relations.stance(*a, *b) == Stance::Peace
                && value < 12.0
                && !self.has_truce(*a, *b, tick)
                && (self.are_neighbours(*a, *b) || self.nature(*a, *b) < HOSTILE)
        };
        let pairs: Vec<(u8, u8)> = pairs.filter(apt).collect();
        if pairs.is_empty() {
            return;
        }
        let at = (dice.roll() * pairs.len() as f32) as usize;
        let (a, b) = pairs[at.min(pairs.len() - 1)];
        self.move_by(a, b, -8.0 - 14.0 * dice.roll());
        self.heat(0.3);
        self.happened(tick, Event::Incident { a, b });
    }
}

/// The owners with these bits.
pub fn each(bits: Owners) -> impl Iterator<Item = u8> {
    (0..OWNERS as u8).filter(move |o| bits >> o & 1 != 0)
}

impl Nation {
    /// Somebody else can teach it this now.
    pub fn may_learn(&self, perk: Perk) -> bool {
        let rival = perk.def().rival;
        !self.has(perk)
            && rival.is_none_or(|r| !self.has(r))
            && perk.before().into_iter().all(|p| self.has(p))
    }

    /// It will know this in the next tick, whatever it is working on.
    pub(super) fn learn(&mut self, perk: Perk) {
        if self.active == Some(perk) {
            self.science += perk.def().price;
            (self.active, self.worked) = (None, 0.0);
        }
        self.queue.retain(|p| *p != perk);
        if let Some(rival) = perk.def().rival {
            self.forget(rival);
        }
        self.learned.push(perk);
    }
}

/// Something the first knows for something the second knows, about equally dear: the dearest such pair.
pub fn fair_swap(one: &Nation, other: &Nation) -> Option<(Perk, Perk)> {
    let news = |from: &Nation, to: &Nation| -> Vec<Perk> {
        Perk::all()
            .filter(|p| from.has(*p) && to.may_learn(*p))
            .collect()
    };
    let (gives, takes) = (news(one, other), news(other, one));
    let price = |p: &Perk| p.def().price;
    let pairs = gives
        .iter()
        .flat_map(|g| takes.iter().map(move |t| (*g, *t)));
    let fair = pairs.filter(|(g, t)| {
        let (g, t) = (price(g), price(t));
        g.min(t) >= 0.5 * g.max(t)
    });
    fair.max_by(|x, y| {
        let worth = |p: &(Perk, Perk)| price(&p.0) + price(&p.1);
        worth(x).total_cmp(&worth(y)).then(y.0.0.cmp(&x.0.0))
    })
}

/// The dearest thing the other can teach it, and what that costs. Friends get it for less.
pub fn for_sale(buyer: &Nation, seller: &Nation, value: f32) -> Option<(Perk, i32)> {
    let known = Perk::all().filter(|p| seller.has(*p) && buyer.may_learn(*p));
    let perk = known.max_by(|a, b| a.def().price.total_cmp(&b.def().price))?;
    let share = 1.3 - 0.5 * (value / 100.0);
    let money = perk.def().price * MONEY * share;
    Some((perk, ((money / 50.0).round() * 50.0) as i32))
}

/// Money for one point of science: a bit more than the chips cost that are in it.
const MONEY: f32 = 5.0;

/// Once a second the nations think about each other, and every few seconds they count what everybody has.
pub fn pass(
    nav: Res<Nav>,
    outcome: Res<Outcome>,
    regards: Option<ResMut<Regards>>,
    mut relations: ResMut<Relations>,
    mut nations: ResMut<Nations>,
    units: Query<&Unit>,
    buildings: Query<&Building>,
) {
    let Some(mut regards) = regards else { return };
    let tick = nav.tick;
    if tick % 100 == 1 {
        let mut power = [0.0; OWNERS];
        for unit in units.iter().filter(|u| u.kind.fights()) {
            let def = unit.kind.def();
            // Ships take no land, and whoever has no coast begins without any.
            let ship = matches!(def.domain, Domain::Water | Domain::Deep);
            let counts = if ship { AFLOAT } else { 1.0 };
            power[unit.owner as usize] += def.cost.money as f32 * counts;
        }
        for b in buildings.iter().filter(|b| b.done) {
            power[b.owner as usize] += b.kind.def().cost.money as f32 * 0.2;
        }
        regards.power = power;
    }
    if !tick.is_multiple_of(TICKS as u32) {
        return;
    }
    let regards = &mut *regards;
    let fallen: Vec<u8> = each(regards.all)
        .filter(|o| outcome.is_out(*o))
        .collect();
    for who in fallen {
        regards.all &= !(1 << who);
        regards.asks.retain(|r| r.by != who && r.to != who);
        regards
            .calls
            .retain(|c| c.who != who && c.ally != who && c.against != who);
        regards.heat(3.0);
        regards.happened(tick, Event::Out { who });
    }
    regards.pass(&relations, &outcome, tick);
    let late: Vec<Request> = {
        let old = |r: &&Request| tick >= r.tick + STANDS;
        regards.asks.iter().filter(old).copied().collect()
    };
    for r in late {
        regards.take_ask(r.by, r.to);
        // Saying nothing is a no.
        if matches!(r.ask, Ask::Pay { .. }) {
            regards.tribute_answered(tick, r.by, r.to, false);
        }
        nations.tell(r.by, News::Denied { by: r.to });
    }
    let calls = std::mem::take(&mut regards.calls);
    for call in calls {
        if relations.stance(call.who, call.against) == Stance::War
            || relations.stance(call.ally, call.against) != Stance::War
        {
            if relations.stance(call.who, call.against) == Stance::War {
                regards.move_by(call.who, call.ally, 20.0);
            }
        } else if tick < call.until {
            regards.calls.push(call);
        } else if relations.stance(call.who, call.ally) == Stance::Allied {
            relations.set(call.who, call.ally, Stance::Peace);
            nations.tell(call.who, News::Left { by: call.ally });
            regards.left(tick, call.ally, call.who);
        }
    }
}
