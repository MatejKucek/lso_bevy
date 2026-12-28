//! Everything besides the army and the economy: research, dealings with the others, rockets, and what stands guard at
//! home.

use super::super::outcome::Character;
use super::senses::Mark;
use super::{Mind, Orders, View};
use crate::sim::OWNERS;
use crate::sim::buildings::BuildingKind;
use crate::sim::nation::relations::{Pact, Stance};
use crate::sim::nation::{Job, perks::Perk};
use crate::sim::orders::Command;
use crate::sim::units::TICKS;
use crate::sim::weapons::{NUCLEAR_RADIUS, Weapon};
use bevy::math::Vec2;
use std::sync::atomic::Ordering::Relaxed;

/// Science pays for one step after the other. What comes first is what helps at once.
const GENERAL: [Perk; 13] = [
    Perk::FREE_MARKET,
    // Forced labour: factories need a quarter less time.
    Perk(39),
    Perk::MARTIAL_LAW,
    // Shock and awe.
    Perk(54),
    Perk::ORBITAL_PROGRAM,
    Perk::MOTORIZATION,
    Perk::ARMORED_CORPS,
    Perk::WAR_ECONOMY,
    // Heavy plating, autoloaders.
    Perk(35),
    Perk(45),
    Perk::AIR_FORCE,
    Perk::HEAVY_AIRFRAMES,
    // Blitzkrieg.
    Perk(20),
];
const RAIDER: [Perk; 8] = [
    Perk(39),
    Perk::MARTIAL_LAW,
    Perk::MOTORIZATION,
    Perk(54),
    Perk::ARMORED_CORPS,
    Perk::FREE_MARKET,
    Perk::WAR_ECONOMY,
    Perk(20),
];
const WARDEN: [Perk; 9] = [
    Perk::FREE_MARKET,
    // Global trade, attrition.
    Perk(1),
    Perk(55),
    Perk::ORBITAL_PROGRAM,
    Perk::MARTIAL_LAW,
    Perk::WAR_ECONOMY,
    Perk::FORTIFICATION,
    Perk::QUALITY,
    Perk(65),
];
const AIRMAN: [Perk; 9] = [
    Perk::FREE_MARKET,
    Perk::HEAVY_AIRFRAMES,
    Perk::CHIP_FOUNDRIES,
    // Air superiority.
    Perk(58),
    Perk::STEALTH_AIRFRAMES,
    Perk::AIR_SUPREMACY,
    Perk::CLOSE_AIR_SUPPORT,
    Perk::ORBITAL_PROGRAM,
    Perk::AIR_FORCE,
];

/// Explosions harm only enemies, but a rocket digs a crater, and nobody wants that between his own houses.
const CRATER: f32 = 90.0 + 30.0;
/// Around a place where a rocket comes down nothing is worth a second one.
const STRUCK: f32 = NUCLEAR_RADIUS * 0.8;
/// Ticks after which half of what it took somebody for is forgotten.
const FORGETS: f32 = 180.0 * TICKS;
/// Ticks for which it keeps a peace before it thinks of war again.
const TRUCE: u32 = (240.0 * TICKS) as u32;
/// Units, and eighths of buildings, of which it has to have seen so many to know how strong somebody is.
const KNOWN: f32 = 40.0;

/// What a building is worth to its owner, roughly in money.
pub fn weight(kind: BuildingKind) -> f32 {
    let cost = &kind.def().cost;
    let [steel, oil, chips] = cost.goods;
    let goods = 8 * steel + 9 * oil + 20 * chips;
    (cost.money + 7 * cost.people + goods) as f32
}

impl Mind {
    /// Plans the next thing to research when nothing is planned.
    pub fn study(&mut self, view: &View, orders: &mut Orders) {
        self.talk(view, orders);
        let nation = &view.nations.side[self.owner as usize];
        if nation.labs == 0 || nation.active.is_some() || !nation.queue.is_empty() {
            return;
        }
        let plan: &[Perk] = match self.traits.character {
            Character::Raider => &RAIDER,
            Character::Warden => &WARDEN,
            Character::Airman => &AIRMAN,
            Character::General | Character::Old => &GENERAL,
        };
        let useful = |p: &Perk| nation.may_plan(*p);
        let next = plan.iter().copied().find(useful).or_else(|| {
            let own = nation.regime().0;
            let more = |p: &Perk| useful(p) && p.def().allows.is_empty() && p.def().lane as u8 != 7;
            Perk::all()
                .filter(more)
                .min_by_key(|p| (p.def().regime != own, p.def().tier, p.0))
        });
        if let Some(perk) = next {
            orders.push(Command::Nation(Job::Research {
                owner: self.owner,
                perk,
            }));
        }
    }

    /// How strong it takes somebody for: by what it has seen of him, and as strong as itself if that is nothing.
    fn might(&self, owner: u8) -> f32 {
        if owner == self.owner {
            return (self.senses.men.len() + 8 * self.senses.houses.len()) as f32;
        }
        let marks = self.senses.marks.iter().filter(|m| m.owner == owner);
        let foes = self.senses.foes.iter().filter(|f| f.owner == owner);
        let seen = (foes.count() + 8 * marks.count()) as f32;
        seen.max(self.senses.peak[owner as usize])
    }

    /// Whoever is weak looks for help against the strongest, and is glad of peace.
    fn talk(&mut self, view: &View, orders: &mut Orders) {
        let me = self.owner;
        let tick = self.senses.tick;
        let fades = 0.5f32.powf(self.traits.every as f32 / FORGETS);
        let own = self.might(me);
        let mut worth = [own; OWNERS];
        for o in (0..OWNERS as u8).filter(|o| *o != me) {
            // Who has lost much is weak, even if he was strong once.
            self.senses.peak[o as usize] *= fades;
            let might = self.might(o);
            self.senses.peak[o as usize] = might;
            if might >= KNOWN {
                self.senses.met_sides |= 1 << o;
            }
            // Of whom nothing is known, much is expected.
            if self.senses.met_sides >> o & 1 != 0 {
                worth[o as usize] = might;
            }
            let truce = &mut self.truce[o as usize];
            if view.relations.stance(me, o) != Stance::Peace {
                *truce = 0;
            } else if *truce == 0 {
                *truce = tick + TRUCE;
            }
        }
        let is_in = |o: u8| view.outcome.is_in(o);
        let foes = |o: &u8| self.senses.enemies >> *o & 1 != 0;
        let foes: Vec<u8> = (0..OWNERS as u8).filter(foes).collect();
        let value = |o: u8| worth[o as usize];
        for offer in view.nations.offers.iter().filter(|o| o.to == me) {
            let by = offer.by;
            let mut others = foes.iter().filter(|o| **o != by);
            let yes = match offer.pact {
                Pact::Peace => own < 0.8 * value(by) || others.any(|o| value(*o) >= value(by)),
                Pact::Alliance => {
                    let shared = view.relations.enemies(by);
                    others.any(|o| shared >> o & 1 != 0 && value(*o) >= 0.8 * own)
                }
            };
            orders.push(Command::Nation(Job::Answer { owner: me, by, yes }));
        }
        // Not more often than twice a minute.
        if self.senses.tick < self.asked + (30.0 * TICKS) as u32 {
            return;
        }
        self.asked = self.senses.tick;
        let by_worth = |a: &u8, b: &u8| value(*a).total_cmp(&value(*b));
        let Some(strongest) = foes.iter().copied().max_by(by_worth) else {
            // Nobody is left but those it is at peace with, and only one side can win. But a peace is worth
            // something for a while.
            let rest = (0..OWNERS as u8).filter(|o| view.relations.stance(me, *o) == Stance::Peace);
            let over = |o: &u8| is_in(*o) && tick >= self.truce[*o as usize];
            if let Some(on) = rest.filter(over).max_by(by_worth) {
                orders.push(Command::Nation(Job::War { owner: me, on }));
            }
            return;
        };
        let alone = view.relations.friends[me as usize] == 1 << me;
        let weakest = foes.iter().copied().filter(|o| *o != strongest);
        if let Some(to) = weakest.min_by(by_worth)
            && alone
            && own < 0.7 * value(strongest)
        {
            orders.push(Command::Nation(Job::Offer {
                owner: me,
                to,
                pact: Pact::Alliance,
            }));
        }
    }

    /// Seconds of the match after which it has rockets, if it wants any at all.
    pub fn wants_rockets(&self) -> bool {
        let from = self.traits.rockets;
        from.is_some_and(|s| self.senses.tick as f32 / TICKS > s)
    }

    /// The place where one explosion of that size does the most harm, and how much. Where something comes down
    /// already there is nothing left to hit. `digs`: it leaves a crater.
    pub fn crowded(&self, reach: f32, digs: bool) -> Option<(Vec2, f32)> {
        /// Places that are looked at: the most valuable buildings.
        const MOST: usize = 40;
        let tick = self.senses.tick;
        let struck = |p: Vec2| {
            let mut strikes = self.strikes.iter().filter(|s| s.1 > tick);
            strikes.any(|s| s.0.distance(p) < STRUCK)
        };
        let marks = self.senses.marks.iter().filter(|m| !struck(m.at));
        let marks: Vec<&Mark> = marks.collect();
        let harm = |p: Vec2| -> f32 {
            let near = |m: &&&Mark| m.at.distance(p) < reach;
            let walls: f32 = marks.iter().filter(near).map(|m| weight(m.kind)).sum();
            // Whoever moves is gone by the time it falls.
            walls + self.senses.money_near(p, reach) * 0.5
        };
        let safe = |p: Vec2| {
            let own = self.senses.houses.iter().map(|h| h.b.at);
            let mut kept = own.chain(self.senses.allies.iter().copied());
            !digs || kept.all(|q| q.distance(p) > CRATER)
        };
        let mut places = marks.clone();
        places.sort_by(|a, b| weight(b.kind).total_cmp(&weight(a.kind)));
        let places = places.into_iter().take(MOST).filter(|m| safe(m.at));
        places
            .map(|m| (m.at, harm(m.at)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Remembers that something comes down there in so many seconds.
    pub(super) fn strikes_at(&mut self, at: Vec2, seconds: f32) {
        let tick = self.senses.tick;
        self.strikes.retain(|s| s.1 > tick);
        // A few more, until it has seen what is left.
        self.strikes
            .push((at, tick + ((seconds + 5.0) * TICKS) as u32));
    }

    /// Rockets go where the most stands together, each to another place.
    pub fn launch(&mut self, view: &View, orders: &mut Orders) {
        let owner = self.owner as usize;
        if view.tasks.ready[owner].load(Relaxed) == 0 || !self.wants_rockets() {
            return;
        }
        if let Some((at, harm)) = self.crowded(NUCLEAR_RADIUS * 0.8, true)
            && harm > 400.0
        {
            let far = at.distance(self.senses.home);
            self.strikes_at(at, far / Weapon::Icbm.def().speed + 12.0);
            orders.push(Command::Launch {
                owner: self.owner,
                at,
            });
        }
    }

    /// Turrets and bunkers it wants by now, with what they are worth to it among all it could build.
    pub fn guards(&self, view: &View) -> Vec<(f32, BuildingKind)> {
        use BuildingKind::*;
        let mut list = Vec::new();
        let minutes = self.minutes();
        let have = |kind| self.senses.have(kind) as f32;
        let walls = self.traits.walls;
        let flies = self.senses.foes.iter().any(|f| f.kind.flies());
        // They stop rockets as well, which everybody has sooner or later.
        let sky = if minutes < 4.0 && !flies {
            0.0
        } else {
            (minutes / 4.0 + if flies { 2.0 } else { 0.0 }) * walls
        };
        if have(AntiAir) < sky.min(10.0) {
            list.push((0.016, AntiAir));
        }
        if minutes > 3.0 && have(Bunker) < (2.0 + minutes / 6.0 * walls).min(10.0) {
            list.push((0.011, Bunker));
        }
        if minutes > 5.0 && have(SentryGun) < (minutes / 6.0 * walls - 1.0).min(8.0) {
            list.push((0.01, SentryGun));
        }
        let silos = match self.traits.level {
            super::super::outcome::Level::Hard | super::super::outcome::Level::Brutal => 3.0,
            _ => 1.0,
        };
        if self.wants_rockets() && have(MissileSilo) < silos {
            list.push((0.02, MissileSilo));
        }
        if view.nations.may_launch(self.owner) && have(LaunchPad) < 1.0 && self.traits.answers {
            list.push((0.013, LaunchPad));
        }
        list
    }
}
