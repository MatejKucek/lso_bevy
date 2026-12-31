//! What belongs to a nation as a whole: science and what is researched with it, the way it goes, and how it
//! stands with the others.
//!
//! Everything a player can order here is a `Job`, and the machine gives the same ones. The numbers that come out
//! of research are in `Powers`; systems of the battle ask those, never the perks.

pub mod gifts;
pub mod perks;
pub mod powers;
pub mod regard;
pub mod relations;
pub mod science;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod world_tests;

use super::buildings::BuildingKind;
use super::economy::Economy;
use super::outcome::Outcome;
use super::units::{Chassis, Good, UnitKind};
use super::works::barter::Barter;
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
use regard::{Ask, Regards};
use relations::{Offer, Pact, Stance};

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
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
    /// Money and people for an ally, at once. In the world for everybody one is not at war with.
    Give {
        owner: u8,
        to: u8,
        money: i32,
        people: i32,
    },
    /// A truck full of a good drives from an own store to one of an ally.
    Load { owner: u8, to: u8, good: Good },
    /// Only in the world: shows somebody what would happen to him.
    Threaten { owner: u8, to: u8 },
    /// Only in the world: asks for something, and what the other says to it.
    Ask { owner: u8, to: u8, ask: Ask },
    Reply { owner: u8, by: u8, yes: bool },
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Jobs(pub Vec<Job>);

/// Science of a side, and what it has made of it.
#[derive(Clone, Debug, serde::Serialize)]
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
    /// What others have taught it, which it knows from the next tick on.
    learned: Vec<Perk>,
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
            learned: Vec::new(),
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
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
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
    /// Only in the world. Somebody threatens the one who reads it, or answers his threat.
    Threatened {
        by: u8,
    },
    Answered {
        by: u8,
        bows: bool,
    },
    /// Wants something, gives it, or does not.
    Asked {
        by: u8,
        ask: Ask,
    },
    Granted {
        by: u8,
        ask: Ask,
    },
    Denied {
        by: u8,
    },
    /// An ally is attacked and waits for help.
    Called {
        by: u8,
        on: u8,
    },
    /// A convoy was shot, with all that was on it.
    Waylaid {
        good: Good,
        amount: i32,
    },
    /// Goods that nobody wants to sell, or to buy.
    NoTrade {
        good: Good,
        buy: bool,
    },
}

/// News that are kept.
const PAPERS: usize = 32;

#[derive(Resource, Clone, Default, serde::Serialize)]
pub struct Nations {
    pub side: super::Each<Nation>,
    /// Offers without an answer.
    pub offers: Vec<Offer>,
    /// The latest news with their numbers, and for whom they are.
    pub news: Vec<(u32, u8, News)>,
    count: u32,
    /// Owners who never read any.
    pub(super) deaf: super::Owners,
}

impl Nations {
    pub(super) fn tell(&mut self, owner: u8, news: News) {
        if self.deaf >> owner & 1 != 0 {
            return;
        }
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
    /// What they think of each other, in the world.
    pub regards: Option<Regards>,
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
    view.regards = world.get_resource::<Regards>().cloned();
}

pub fn systems() -> ScheduleConfigs<ScheduleSystem> {
    (
        science::study,
        science::choose,
        relations::answer,
        gifts::drive,
        regard::pass,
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
    (mut regards, mut barter): (Option<ResMut<Regards>>, Option<ResMut<Barter>>),
    mut buildings: Standing,
) {
    for job in jobs.0.drain(..) {
        if let Some(regards) = &mut regards {
            let tick = nav.tick;
            let globe = Globe {
                regards,
                relations: &mut relations,
                nations: &mut nations,
                economy: &mut economy,
                outcome: &outcome,
                tick,
            };
            let Some(job) = globe.carry_out(job) else {
                continue;
            };
            if let (Job::Load { owner, to, good }, Some(barter)) = (job, &mut barter) {
                let whose = (owner, to, good);
                barter.give(&nav, &mut commands, &mut buildings, &powers, whose);
                continue;
            }
        }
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
            // There is no world.
            Job::Threaten { .. } | Job::Ask { .. } | Job::Reply { .. } => {}
        }
    }
}

/// What the orders of the nations change where they think about each other.
struct Globe<'a> {
    regards: &'a mut Regards,
    relations: &'a mut Relations,
    nations: &'a mut Nations,
    economy: &'a mut Economy,
    outcome: &'a Outcome,
    tick: u32,
}

impl Globe<'_> {
    /// Hands back what is the same as everywhere else.
    fn carry_out(self, job: Job) -> Option<Job> {
        let Globe {
            regards,
            relations,
            nations,
            economy,
            outcome,
            tick,
        } = self;
        match job {
            Job::Research { .. } | Job::Forget { .. } => return Some(job),
            Job::Load { owner, to, .. } => {
                let at_war = relations.stance(owner, to) == Stance::War;
                return Some(job).filter(|_| owner != to && !at_war);
            }
            Job::War { owner, on } => {
                let both = outcome.is_in(owner) && outcome.is_in(on);
                if owner != on && both && relations.stance(owner, on) != Stance::War {
                    regards.wage(relations, nations, outcome, tick, owner, on);
                    nations.tell(on, News::War { by: owner });
                }
            }
            Job::Leave { owner, ally } => {
                if owner != ally && relations.stance(owner, ally) == Stance::Allied {
                    regards.left(tick, owner, ally);
                    return Some(job);
                }
            }
            Job::Offer { owner, to, .. } | Job::Answer { owner, by: to, .. } => {
                let before = relations.stance(owner, to);
                match job {
                    Job::Offer { pact, .. } => {
                        nations.offer(relations, outcome, tick, owner, to, pact);
                    }
                    Job::Answer { yes, .. } => nations.answer(relations, outcome, owner, to, yes),
                    _ => {}
                }
                let now = relations.stance(owner, to);
                if now != before {
                    let pact = if now == Stance::Allied {
                        Pact::Alliance
                    } else {
                        Pact::Peace
                    };
                    regards.agreed(tick, owner, to, pact);
                }
            }
            Job::Give {
                owner,
                to,
                money,
                people,
            } => {
                let may = owner != to && relations.stance(owner, to) != Stance::War;
                if may && money.min(people) >= 0 && economy.side[owner as usize].pay(money, people)
                {
                    let side = &mut economy.side[to as usize];
                    side.money += f64::from(money);
                    side.people += f64::from(people);
                    regards.give(owner, to, (money + 7 * people) as f32);
                    let by = owner;
                    nations.tell(to, News::Money { by, money, people });
                }
            }
            Job::Threaten { owner, to } => {
                if let Some(bows) = regards.threaten(relations, tick, owner, to) {
                    nations.tell(to, News::Threatened { by: owner });
                    if !regards.is_person(to) {
                        nations.tell(owner, News::Answered { by: to, bows });
                    }
                }
            }
            Job::Ask { owner, to, ask } => {
                let both = outcome.is_in(owner) && outcome.is_in(to);
                if both && regards.ask(relations, tick, owner, to, ask) {
                    nations.tell(to, News::Asked { by: owner, ask });
                }
            }
            Job::Reply { owner, by, yes } => {
                let Some(ask) = regards.take_ask(by, owner) else {
                    return None;
                };
                let done = yes && nations.grant(economy, by, owner, ask);
                match ask {
                    Ask::Pay { .. } => regards.tribute_answered(tick, by, owner, done),
                    Ask::Swap { .. } if done => {
                        regards.move_by(by, owner, 8.0);
                        regards.happened(tick, regard::Event::Swap { a: by, b: owner });
                    }
                    Ask::Buy { .. } if done => regards.move_by(by, owner, 5.0),
                    _ => {}
                }
                let by_owner = if done {
                    News::Granted { by: owner, ask }
                } else {
                    News::Denied { by: owner }
                };
                nations.tell(by, by_owner);
            }
        }
        None
    }
}

impl Nations {
    /// `owner` does what `by` has asked it for, if both still can.
    fn grant(&mut self, economy: &mut Economy, by: u8, owner: u8, ask: Ask) -> bool {
        let [asks, gives] = [by, owner].map(|o| &self.side[o as usize]);
        match ask {
            Ask::Pay { money } => {
                let has = economy.side[owner as usize].money as i32;
                // Half of it is better than nothing.
                let money = money.min(has);
                if !matches!(ask, Ask::Pay { money: all } if money * 2 >= all) {
                    return false;
                }
                economy.side[owner as usize].money -= f64::from(money);
                economy.side[by as usize].money += f64::from(money);
            }
            Ask::Swap { give, take } => {
                let both = asks.has(give)
                    && gives.has(take)
                    && gives.may_learn(give)
                    && asks.may_learn(take);
                if !both {
                    return false;
                }
                self.side[by as usize].learn(take);
                self.side[owner as usize].learn(give);
            }
            Ask::Buy { perk, money } => {
                let can = gives.has(perk) && asks.may_learn(perk);
                if !can || !economy.side[by as usize].pay(money, 0) {
                    return false;
                }
                economy.side[owner as usize].money += f64::from(money);
                self.side[by as usize].learn(perk);
            }
        }
        true
    }
}
