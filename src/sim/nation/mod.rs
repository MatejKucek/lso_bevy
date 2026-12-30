//! What belongs to a nation as a whole: science and what is researched with it, the way it goes, and how it
//! stands with the others.
//!
//! Everything a player can order here is a `Job`, and the machine gives the same ones. The numbers that come out
//! of research are in `Powers`; systems of the battle ask those, never the perks.

pub mod gifts;
pub mod perks;
pub mod powers;
pub mod relations;
pub mod science;

#[cfg(test)]
mod tests;

use super::buildings::BuildingKind;
use super::economy::Economy;
use super::outcome::Outcome;
use super::units::{Chassis, Good, UnitKind};
use super::works::mend::Standing;
use super::{Relations, Sim};
use crate::nav::Nav;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::ScheduleSystem;
use bevy::math::Vec2;
use bevy::prelude::*;
use gifts::Convoys;
use perks::{Perk, Regime};
use powers::Powers;
use relations::{Offer, Pact, Stance};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Job {
    /// Researches this when its turn comes, and before it whatever it needs.
    Research { owner: u8, perk: Perk },
    /// Takes it out of the plan again, with all that needs it. What has been paid for it comes back.
    Forget { owner: u8, perk: Perk },
    /// Breaks with the other, whatever there was between them.
    War { owner: u8, on: u8 },
    /// Leaves an alliance; there is peace between them then.
    Leave { owner: u8, ally: u8 },
    /// The other has to agree.
    Offer { owner: u8, to: u8, pact: Pact },
    /// To what `by` has offered.
    Answer { owner: u8, by: u8, yes: bool },
    /// Money and people for an ally, at once.
    Give {
        owner: u8,
        to: u8,
        money: i32,
        people: i32,
    },
    /// A truck full of a good drives from an own store to one of an ally.
    Load { owner: u8, to: u8, good: Good },
}

#[derive(Resource, Default)]
pub struct Jobs(pub Vec<Job>);

/// Science of a side, and what it has made of it.
#[derive(Clone, Debug)]
pub struct Nation {
    pub science: f32,
    /// Per second, from the labs that have chips; and how many labs there are.
    pub income: f32,
    pub labs: u32,
    /// Bits of the perks it has.
    pub(super) done: u128,
    /// What is worked on, which has been paid, and the ticks of work done.
    pub active: Option<Perk>,
    pub worked: f32,
    /// What comes after that. Each is paid when its turn comes.
    pub queue: Vec<Perk>,
    /// Its place on the compass.
    pub lean: Vec2,
}

/// Enough for a first step.
const SCIENCE: f32 = 60.0;

impl Default for Nation {
    fn default() -> Self {
        Self {
            science: SCIENCE,
            income: 0.0,
            labs: 0,
            done: 0,
            active: None,
            worked: 0.0,
            queue: Vec::new(),
            lean: Vec2::ZERO,
        }
    }
}

impl Nation {
    pub fn has(&self, perk: Perk) -> bool {
        self.done & perk.bit() != 0
    }

    pub fn regime(&self) -> (Regime, f32) {
        Regime::at(self.lean)
    }

    fn plans(&self, perk: Perk) -> bool {
        self.active == Some(perk) || self.queue.contains(&perk)
    }

    /// Its rival, if that has been chosen.
    pub fn ruled_out(&self, perk: Perk) -> Option<Perk> {
        let rival = perk.def().rival?;
        (self.has(rival) || self.plans(rival)).then_some(rival)
    }

    /// It can be put into the plan.
    pub fn may_plan(&self, perk: Perk) -> bool {
        !self.has(perk) && !self.plans(perk) && self.ruled_out(perk).is_none()
    }

    /// Ticks of work a perk takes, and the share of it that is done.
    pub fn share(&self) -> f32 {
        let ticks = self.active.map_or(1.0, |p| p.def().ticks);
        (self.worked / ticks).min(1.0)
    }
}

/// Something the players want to know.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum News {
    Researched(Perk),
    War {
        by: u8,
    },
    Left {
        by: u8,
    },
    /// Has given up or lost everything.
    Out {
        by: u8,
    },
    Offered {
        by: u8,
        pact: Pact,
    },
    Refused {
        by: u8,
        pact: Pact,
    },
    Agreed {
        with: u8,
        pact: Pact,
    },
    Money {
        by: u8,
        money: i32,
        people: i32,
    },
    Goods {
        by: u8,
        good: Good,
        amount: i32,
    },
}

/// News that are kept.
const PAPERS: usize = 32;

#[derive(Resource, Clone, Default)]
pub struct Nations {
    pub side: super::Each<Nation>,
    /// Offers without an answer.
    pub offers: Vec<Offer>,
    /// The latest news with their numbers, and for whom they are.
    pub news: Vec<(u32, u8, News)>,
    count: u32,
}

impl Nations {
    pub(super) fn tell(&mut self, owner: u8, news: News) {
        self.count += 1;
        if self.news.len() == PAPERS {
            self.news.remove(0);
        }
        self.news.push((self.count, owner, news));
    }

    /// Its space programme has been opened: it may build launch pads and use them.
    pub fn may_launch(&self, owner: u8) -> bool {
        self.side[owner as usize].has(Perk::ORBITAL_PROGRAM)
    }

    /// What has to be researched before a unit can be made.
    pub fn lacks_for(&self, owner: u8, kind: UnitKind) -> Option<Perk> {
        self.lacks_for_chassis(owner, kind.def().chassis)
    }

    pub fn lacks_for_chassis(&self, owner: u8, chassis: Chassis) -> Option<Perk> {
        let perk = match chassis {
            Chassis::HeavyFighter | Chassis::HeavyBomber => Perk::HEAVY_AIRFRAMES,
            Chassis::ArmoredAttack => Perk::CLOSE_AIR_SUPPORT,
            Chassis::AdvancedFighter | Chassis::StealthBomber => Perk::STEALTH_AIRFRAMES,
            Chassis::StrategicRecon => Perk::STRATEGIC_RECON,
            _ => return None,
        };
        Some(perk).filter(|p| !self.side[owner as usize].has(*p))
    }

    /// The same for a building.
    pub fn lacks_to_build(&self, owner: u8, kind: BuildingKind) -> Option<Perk> {
        (kind == BuildingKind::LaunchPad && !self.may_launch(owner))
            .then_some(Perk::ORBITAL_PROGRAM)
    }
}

/// All of this, for the picture.
#[derive(Clone, Default)]
pub struct View {
    pub nations: Nations,
    pub powers: Powers,
}

pub fn prepare(world: &mut World) {
    world.init_resource::<Jobs>();
    world.init_resource::<Nations>();
    world.init_resource::<Powers>();
    world.init_resource::<Convoys>();
}

pub fn show(world: &World, view: &mut View) {
    view.nations.clone_from(world.resource::<Nations>());
    view.powers.clone_from(world.resource::<Powers>());
}

pub fn systems() -> ScheduleConfigs<ScheduleSystem> {
    (
        science::study,
        science::choose,
        relations::answer,
        gifts::drive,
    )
        .chain()
}

/// Gives a nation all of these at once, for pictures and tests.
pub fn advance(sim: &mut Sim, owner: u8, perks: &[Perk]) {
    for perk in perks {
        let mut nations = sim.world.resource_mut::<Nations>();
        let side = &mut nations.side[owner as usize];
        (side.active, side.worked) = (Some(*perk), f32::MAX);
        sim.step();
    }
}

/// Carries out what has been ordered since the last tick.
pub fn carry_out(
    mut jobs: ResMut<Jobs>,
    mut commands: Commands,
    nav: Res<Nav>,
    outcome: Res<Outcome>,
    powers: Res<Powers>,
    mut nations: ResMut<Nations>,
    mut relations: ResMut<Relations>,
    mut economy: ResMut<Economy>,
    mut convoys: ResMut<Convoys>,
    mut buildings: Standing,
) {
    for job in jobs.0.drain(..) {
        match job {
            Job::Research { owner, perk } => nations.side[owner as usize].plan(perk),
            Job::Forget { owner, perk } => nations.side[owner as usize].forget(perk),
            Job::War { owner, on } => {
                if owner != on && relations.stance(owner, on) != Stance::War {
                    relations.set(owner, on, Stance::War);
                    nations.settle(owner, on);
                    nations.tell(on, News::War { by: owner });
                }
            }
            Job::Leave { owner, ally } => {
                if owner != ally && relations.stance(owner, ally) == Stance::Allied {
                    relations.set(owner, ally, Stance::Peace);
                    nations.settle(owner, ally);
                    nations.tell(ally, News::Left { by: owner });
                }
            }
            Job::Offer { owner, to, pact } => {
                nations.offer(&mut relations, &outcome, nav.tick, owner, to, pact);
            }
            Job::Answer { owner, by, yes } => {
                nations.answer(&mut relations, &outcome, owner, by, yes);
            }
            Job::Give {
                owner,
                to,
                money,
                people,
            } => {
                let allied = owner != to && relations.stance(owner, to) == Stance::Allied;
                if allied
                    && money.min(people) >= 0
                    && economy.side[owner as usize].pay(money, people)
                {
                    let side = &mut economy.side[to as usize];
                    side.money += f64::from(money);
                    side.people += f64::from(people);
                    let by = owner;
                    nations.tell(to, News::Money { by, money, people });
                }
            }
            Job::Load { owner, to, good } => {
                if owner != to && relations.stance(owner, to) == Stance::Allied {
                    let health = powers.full(UnitKind::TRUCK, owner);
                    let whose = (owner, to, good);
                    convoys.send(&nav.map, &mut commands, &mut buildings, whose, health);
                }
            }
        }
    }
}
