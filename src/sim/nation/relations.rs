//! War, peace and alliances (`PlayerDiplomacy`). In the original every change holds at once and nobody is asked;
//! here only war does, everything friendlier is an offer that the other has to agree to.

use super::super::base::Rules;
use super::super::outcome::Outcome;
use super::super::{Building, OWNERS, Relations, Stats};
use super::{Job, Jobs, Nations, News};
use crate::nav::Nav;
use bevy::prelude::*;

/// How two sides stand with each other.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Debug)]
pub enum Stance {
    War,
    /// They leave each other alone.
    Peace,
    /// They also share what they see and win together.
    Allied,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Debug, serde::Serialize, serde::Deserialize)]
pub enum Pact {
    Peace,
    Alliance,
}

impl Pact {
    fn stance(self) -> Stance {
        match self {
            Pact::Peace => Stance::Peace,
            Pact::Alliance => Stance::Allied,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub struct Offer {
    pub by: u8,
    pub to: u8,
    pub pact: Pact,
    tick: u32,
}

/// Ticks an offer stands, and those after which the machine answers.
const STANDS: u32 = 1200;
const THINKS: u32 = 50;
/// Ticks between two times the machine looks for friends or enemies by itself.
const EVERY: u32 = 2400;

impl Relations {
    pub fn stance(&self, a: u8, b: u8) -> Stance {
        if self.friends[a as usize] >> b & 1 != 0 {
            Stance::Allied
        } else if self.peace[a as usize] >> b & 1 != 0 {
            Stance::Peace
        } else {
            Stance::War
        }
    }

    /// It is always the same from both sides.
    pub fn set(&mut self, a: u8, b: u8, stance: Stance) {
        for (a, b) in [(a as usize, b), (b as usize, a)] {
            self.friends[a] &= !(1 << b);
            self.peace[a] &= !(1 << b);
            match stance {
                Stance::War => {}
                Stance::Peace => self.peace[a] |= 1 << b,
                Stance::Allied => self.friends[a] |= 1 << b,
            }
        }
    }
}

/// Both are in the match, and if they become allies there is still somebody left to win against.
pub fn possible(outcome: &Outcome, relations: &Relations, a: u8, b: u8, pact: Pact) -> bool {
    let both = relations.friends[a as usize] & relations.friends[b as usize];
    let others = |o: u8| o != a && o != b && outcome.is_in(o) && both >> o & 1 == 0;
    a != b
        && outcome.is_in(a)
        && outcome.is_in(b)
        && relations.stance(a, b) < pact.stance()
        && (pact == Pact::Peace || !outcome.counts || (0..OWNERS as u8).any(others))
}

impl Nations {
    /// What the two have offered each other does not count any more.
    pub(super) fn settle(&mut self, a: u8, b: u8) {
        let between = |o: &Offer| (o.by, o.to) == (a, b) || (o.by, o.to) == (b, a);
        self.offers.retain(|o| !between(o));
    }

    pub fn offered(&self, by: u8, to: u8) -> Option<Pact> {
        let mut offers = self.offers.iter();
        let offer = offers.find(|o| (o.by, o.to) == (by, to))?;
        Some(offer.pact)
    }

    /// If the other has offered as much before, they agree at once.
    pub(super) fn offer(
        &mut self,
        relations: &mut Relations,
        outcome: &Outcome,
        tick: u32,
        by: u8,
        to: u8,
        pact: Pact,
    ) {
        if !possible(outcome, relations, by, to, pact) || self.offered(by, to) == Some(pact) {
            return;
        }
        if self.offered(to, by).is_some_and(|other| other >= pact) {
            self.agree(relations, by, to, pact);
            return;
        }
        self.offers.retain(|o| (o.by, o.to) != (by, to));
        self.offers.push(Offer { by, to, pact, tick });
        self.tell(to, News::Offered { by, pact });
    }

    pub(super) fn answer(
        &mut self,
        relations: &mut Relations,
        outcome: &Outcome,
        owner: u8,
        by: u8,
        yes: bool,
    ) {
        let Some(pact) = self.offered(by, owner) else {
            return;
        };
        if yes && possible(outcome, relations, by, owner, pact) {
            self.agree(relations, by, owner, pact);
        } else {
            self.settle(by, owner);
            self.tell(by, News::Refused { by: owner, pact });
        }
    }

    fn agree(&mut self, relations: &mut Relations, a: u8, b: u8, pact: Pact) {
        relations.set(a, b, pact.stance());
        self.settle(a, b);
        self.tell(a, News::Agreed { with: b, pact });
        self.tell(b, News::Agreed { with: a, pact });
    }
}

/// The old machine answers offers, and from time to time makes one itself: whoever is weak looks for help against the
/// strongest (`AiDirectorPlanner.DiplomacyMove`).
pub fn answer(
    nav: Res<Nav>,
    rules: Res<Rules>,
    stats: Res<Stats>,
    outcome: Res<Outcome>,
    relations: Res<Relations>,
    mut nations: ResMut<Nations>,
    mut jobs: ResMut<Jobs>,
    buildings: Query<&Building>,
) {
    let turn = |owner: usize| (nav.tick + owner as u32 * 70).is_multiple_of(EVERY);
    let looks = |owner: usize| rules.is_old(owner) && nav.tick > EVERY && turn(owner);
    if nations.offers.is_empty() && !(0..OWNERS).any(looks) {
        return;
    }
    nations.offers.retain(|o| nav.tick < o.tick + STANDS);
    let mut strength = stats.units.0;
    buildings
        .iter()
        .for_each(|b| strength[b.owner as usize] += 8);
    let strength = strength.map(|s| s as f32);
    let worth = |owner: u8| strength[owner as usize];
    let foes = |owner: u8| {
        let enemies = relations.enemies(owner);
        (0..OWNERS as u8).filter(move |o| *o != owner && enemies >> o & 1 != 0)
    };
    let foes = |owner: u8| foes(owner).filter(|o| outcome.is_in(*o) && worth(*o) > 0.0);

    for offer in &nations.offers {
        if !rules.is_old(offer.to as usize) || nav.tick != offer.tick + THINKS {
            continue;
        }
        let (me, by) = (offer.to, offer.by);
        let mut others = foes(me).filter(|o| *o != by);
        let yes = match offer.pact {
            // Whoever is losing is glad of it, and whoever has somebody worse to fight.
            Pact::Peace => worth(me) < 0.8 * worth(by) || others.any(|o| worth(o) >= worth(by)),
            // Only against somebody who is a danger, and whom the other fights as well.
            Pact::Alliance => {
                let shared = relations.enemies(by);
                others.any(|o| shared >> o & 1 != 0 && worth(o) >= 0.8 * worth(me))
            }
        };
        jobs.0.push(Job::Answer { owner: me, by, yes });
    }

    for owner in (0..OWNERS).filter(|o| looks(*o)) {
        let me = owner as u8;
        if !outcome.is_in(me) {
            continue;
        }
        let by_worth = |a: &u8, b: &u8| worth(*a).total_cmp(&worth(*b));
        let strongest = foes(me).max_by(by_worth);
        let Some(strongest) = strongest else {
            // Nobody left to fight but those it is at peace with, and only one side can win.
            let rest = (0..OWNERS as u8).filter(|o| relations.stance(me, *o) == Stance::Peace);
            if let Some(on) = rest.filter(|o| outcome.is_in(*o)).max_by(by_worth) {
                jobs.0.push(Job::War { owner: me, on });
            }
            continue;
        };
        let alone = relations.friends[owner] == 1 << me;
        let weakest = foes(me).filter(|o| *o != strongest).min_by(by_worth);
        if let Some(to) = weakest.filter(|_| alone && worth(me) < 0.7 * worth(strongest)) {
            jobs.0.push(Job::Offer {
                owner: me,
                to,
                pact: Pact::Alliance,
            });
        }
    }
}
