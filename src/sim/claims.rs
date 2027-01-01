//! Who may order what, in a match with several people. An order names its owner or only units, and what comes over the
//! network could name anybody's. Every machine looks at each order in the same tick, before it is carried out, and
//! takes out what does not belong to whoever gave it.

use super::arms::{Arms, Stance};
use super::base::Rules;
use super::economy::Economy;
use super::ferry::Ferries;
use super::fight::Gun;
use super::fronts::Fronts;
use super::groups::Groups;
use super::layouts::Layouts;
use super::nation::Nations;
use super::nation::perks::Perk;
use super::nation::regard::{Ask, Regards};
use super::operations::Operations;
use super::orders::Command;
use super::plans::Plans;
use super::transport::Passenger;
use super::work::{Task, Work};
use super::{
    Building, Nav, OWNERS, Relations, Unit, designs, ferry, groups, nation, operations, orbital,
    works,
};
use bevy::prelude::*;

/// Money one can ask for at once. More would not fit into the numbers when it is doubled.
const MOST_ASKED: i32 = i32::MAX / 4;

/// What is left of the order if it comes from this seat: only his own units obey, and only his own buildings.
pub fn allowed(mut command: Command, seat: u8, world: &World) -> Option<Command> {
    let claim = Claim::of(&mut command)?;
    if claim.owner.is_some_and(|owner| owner != seat) || !claim.exists {
        return None;
    }
    let is_own_building = |id| world.get::<Building>(id).is_some_and(|b| b.owner == seat);
    if claim.building.is_some_and(|id| !is_own_building(id)) {
        return None;
    }
    if claim
        .carrier
        .is_some_and(|id| owner(world, id) != Some(seat))
    {
        return None;
    }
    if let Some(units) = claim.units {
        let any = !units.is_empty();
        units.retain(|id| owner(world, *id) == Some(seat));
        if any && units.is_empty() {
            return None;
        }
    }
    Some(command)
}

/// A machine goes on with this side. It never touches some of what a person can set, so all of that goes back to how it
/// is at the start.
pub fn take_over(world: &mut World, seat: u8) {
    world.resource_mut::<Rules>().machine[seat as usize] = true;
    if world.contains_resource::<Regards>() {
        // In the world the others deal with it as with any machine from now on.
        let tick = world.resource::<Nav>().tick;
        world.resource_mut::<Nations>().deaf |= 1 << seat;
        world.resource_scope(|world, mut regards: Mut<Regards>| {
            world.resource_scope(|world, mut relations: Mut<Relations>| {
                let mut nations = world.resource_mut::<Nations>();
                regards.is_left(&mut relations, &mut nations, tick, seat);
            });
        });
    }
    let side = &mut world.resource_mut::<Economy>().side[seat as usize];
    side.repeat = false;
    side.queue.clear();
    let mut all = world.query::<(
        Entity,
        &Unit,
        &mut Gun,
        Option<&mut Work>,
        Option<&mut Arms>,
    )>();
    let mut own = Vec::new();
    for (id, unit, mut gun, work, arms) in all.iter_mut(world) {
        if unit.owner != seat {
            continue;
        }
        own.push(id);
        gun.hold = false;
        if let Some(mut arms) = arms {
            arms.stance = Stance::Free;
        }
        if let Some(mut work) = work
            && work.task == Task::Held
        {
            work.resume(None);
        }
    }
    let mut houses = world.query::<&mut Building>();
    let houses = houses.iter_mut(world).filter(|b| b.owner == seat);
    houses.for_each(|mut b| {
        b.only = None;
        (b.care.buy, b.care.sell) = default();
    });
    world.resource_mut::<Plans>().forget(&own);
    world.resource_mut::<Ferries>().forget(&own);
    world
        .resource_mut::<Fronts>()
        .all
        .retain(|f| f.owner != seat);
    world
        .resource_mut::<Operations>()
        .all
        .retain(|o| o.owner != seat);
    world
        .resource_mut::<Layouts>()
        .open
        .retain(|l| l.owner != seat);
    let mut groups = world.resource_mut::<Groups>();
    groups.all.retain(|g| g.owner != seat);
    groups.feeds.retain(|f| f.owner != seat);
}

/// Whose unit this is, on its own feet or aboard another one.
fn owner(world: &World, id: Entity) -> Option<u8> {
    let aboard = || world.get::<Passenger>(id).map(|p| p.unit.owner);
    world.get::<Unit>(id).map(|u| u.owner).or_else(aboard)
}

/// Everything in an order that has to belong to whoever gives it.
struct Claim<'a> {
    owner: Option<u8>,
    units: Option<&'a mut Vec<Entity>>,
    building: Option<Entity>,
    /// A unit that others board.
    carrier: Option<Entity>,
    /// Whether there are such sides and perks at all, as others are looked up by their numbers.
    exists: bool,
}

impl Default for Claim<'_> {
    fn default() -> Self {
        Self {
            owner: None,
            units: None,
            building: None,
            carrier: None,
            exists: true,
        }
    }
}

impl<'a> Claim<'a> {
    /// Nothing for what nobody may order. Every kind of order is named, so that a new one has to be thought about.
    fn of(command: &'a mut Command) -> Option<Self> {
        Some(match command {
            Command::Go { units, .. }
            | Command::Line { units, .. }
            | Command::Later { units, .. }
            | Command::Patrol { units, .. }
            | Command::Guard { units, .. }
            | Command::Stop { units }
            | Command::Work { units, .. }
            | Command::Attack { units, .. }
            | Command::Unload { units, .. }
            | Command::Dive { units, .. }
            | Command::Arms { units, .. }
            | Command::Altitude { units, .. }
            | Command::Home { units, .. }
            | Command::Drop { units, .. } => Self::units(units),
            Command::Board { units, carrier } => Self {
                carrier: Some(*carrier),
                ..Self::units(units)
            },
            Command::Build { owner, .. }
            | Command::Pit { owner, .. }
            | Command::Make { owner, .. }
            | Command::Cancel { owner, .. }
            | Command::Repeat { owner, .. }
            | Command::Surrender { owner }
            | Command::Launch { owner, .. }
            | Command::Layout { owner, .. }
            | Command::Unlayout { owner, .. } => Self::owner(*owner),
            Command::Rally {
                owner, building, ..
            } => Self {
                building: *building,
                ..Self::owner(*owner)
            },
            Command::Only {
                owner, building, ..
            } => Self::building(*owner, *building),
            Command::Front { owner, units, .. } => Self::both(*owner, units),
            Command::Works(job) => Self::works(job),
            Command::Operation(job) => match job {
                operations::Job::Draw { owner, units, .. } => Self::both(*owner, units),
                operations::Job::Start { owner, .. }
                | operations::Job::Recall { owner, .. }
                | operations::Job::Together { owner, .. }
                | operations::Job::Drop { owner, .. } => Self::owner(*owner),
            },
            Command::Ferry(job) => match job {
                ferry::Job::Go { owner, units, .. } => Self::both(*owner, units),
                ferry::Job::Crew {
                    owner,
                    units,
                    factory,
                } => Self {
                    building: Some(*factory),
                    ..Self::both(*owner, units)
                },
            },
            Command::Design(job) => match job {
                designs::Job::Keep { owner, .. } | designs::Job::Drop { owner, .. } => {
                    Self::owner(*owner)
                }
            },
            Command::Group(job) => match job {
                groups::Job::Form { owner, units, .. } => Self::both(*owner, units),
                groups::Job::Together { owner, .. } => Self::owner(*owner),
                groups::Job::Feed {
                    owner, building, ..
                } => Self::building(*owner, *building),
            },
            Command::Nation(job) => match job {
                nation::Job::Ask { owner, to, ask } => {
                    let (perks, money) = match ask {
                        Ask::Pay { money } => (Vec::new(), *money),
                        Ask::Swap { give, take } => (vec![*give, *take], 0),
                        Ask::Buy { perk, money } => (vec![*perk], *money),
                    };
                    let known = perks.iter().all(|p| usize::from(p.0) < Perk::COUNT);
                    Self {
                        exists: usize::from(*to) < OWNERS
                            && known
                            && (0..=MOST_ASKED).contains(&money),
                        ..Self::owner(*owner)
                    }
                }
                nation::Job::Research { owner, perk } | nation::Job::Forget { owner, perk } => {
                    Self {
                        exists: usize::from(perk.0) < Perk::COUNT,
                        ..Self::owner(*owner)
                    }
                }
                nation::Job::War { owner, on: other }
                | nation::Job::Leave { owner, ally: other }
                | nation::Job::Offer {
                    owner, to: other, ..
                }
                | nation::Job::Answer {
                    owner, by: other, ..
                }
                | nation::Job::Give {
                    owner, to: other, ..
                }
                | nation::Job::Load {
                    owner, to: other, ..
                }
                | nation::Job::Threaten { owner, to: other }
                | nation::Job::Reply {
                    owner, by: other, ..
                } => Self {
                    exists: usize::from(*other) < OWNERS,
                    ..Self::owner(*owner)
                },
            },
            // Whose a satellite is, `orbital` looks for itself.
            Command::Orbital(job) => match job {
                orbital::Job::Build { owner, pad, .. }
                | orbital::Job::Cancel { owner, pad }
                | orbital::Job::Launch { owner, pad, .. }
                | orbital::Job::LaunchAt { owner, pad, .. } => Self::building(*owner, *pad),
                orbital::Job::Track { owner, .. }
                | orbital::Job::Burn { owner, .. }
                | orbital::Job::Strike { owner, .. }
                | orbital::Job::Attack { owner, .. }
                | orbital::Job::Auto { owner, .. }
                | orbital::Job::Forget { owner, .. } => Self::owner(*owner),
            },
            // Only the host says that somebody has left.
            Command::TakeOver { .. } => return None,
        })
    }

    fn works(job: &'a mut works::Job) -> Self {
        use works::Job;
        match job {
            Job::Road { owner, .. }
            | Job::Wall { owner, .. }
            | Job::Level { owner, .. }
            | Job::Want { owner, .. }
            | Job::People { owner, .. } => Self::owner(*owner),
            Job::Trench { owner, units, .. } => Self::both(*owner, units),
            Job::Man { units, .. } | Job::Enter { units, .. } => Self::units(units),
            Job::Trade {
                owner, building, ..
            } => Self {
                building: *building,
                ..Self::owner(*owner)
            },
            Job::Demolish {
                owner, building, ..
            }
            | Job::Mend {
                owner, building, ..
            }
            | Job::First {
                owner, building, ..
            }
            | Job::Convoys {
                owner, building, ..
            }
            | Job::Limits {
                owner, building, ..
            }
            | Job::Leave { owner, building } => Self::building(*owner, *building),
        }
    }

    fn owner(owner: u8) -> Self {
        Self {
            owner: Some(owner),
            ..Self::default()
        }
    }

    fn units(units: &'a mut Vec<Entity>) -> Self {
        Self {
            units: Some(units),
            ..Self::default()
        }
    }

    fn both(owner: u8, units: &'a mut Vec<Entity>) -> Self {
        Self {
            owner: Some(owner),
            ..Self::units(units)
        }
    }

    fn building(owner: u8, building: Entity) -> Self {
        Self {
            building: Some(building),
            ..Self::owner(owner)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::match_of;
    use crate::sim::maps::Choice;
    use crate::sim::rounds::Target;
    use crate::sim::travel::Mode;
    use crate::sim::{Scenario, Settings, Sim};

    fn sim() -> Sim {
        let map = Choice::named("plains", Some(2)).unwrap();
        Scenario::Match(match_of(map, 2, 7)).start(Settings::default())
    }

    fn units_of(sim: &mut Sim, seat: u8) -> Vec<Entity> {
        let mut all = sim.world.query::<(Entity, &Unit)>();
        let all = all.iter(&sim.world).filter(|u| u.1.owner == seat);
        all.map(|u| u.0).take(3).collect()
    }

    #[test]
    fn nobody_moves_the_units_of_others() {
        let mut sim = sim();
        let (own, others) = (units_of(&mut sim, 1), units_of(&mut sim, 0));
        let go = |units: Vec<Entity>| Command::Go {
            units,
            goal: Vec2::ONE,
            mode: Mode::Move,
        };
        let mixed = go([others.clone(), own.clone()].concat());
        let Some(Command::Go { units, .. }) = allowed(mixed, 1, &sim.world) else {
            panic!("his own should have gone");
        };
        assert_eq!(units, own);
        assert!(allowed(go(others.clone()), 1, &sim.world).is_none());
        // Boarding stops the carrier, too.
        let board = Command::Board {
            units: own.clone(),
            carrier: others[0],
        };
        assert!(allowed(board, 1, &sim.world).is_none());
        // One may shoot at others, of course.
        let shoot = Command::Attack {
            units: own,
            target: Target::Unit(others[0]),
        };
        assert!(allowed(shoot, 1, &sim.world).is_some());
    }

    #[test]
    fn nobody_speaks_or_builds_for_others() {
        let mut sim = sim();
        let give_up = |owner| Command::Surrender { owner };
        assert!(allowed(give_up(0), 1, &sim.world).is_none());
        assert!(allowed(give_up(1), 1, &sim.world).is_some());
        assert!(allowed(Command::TakeOver { owner: 1 }, 1, &sim.world).is_none());
        // Nor to sides that there are not, which would be looked up in vain.
        let war = |on| Command::Nation(nation::Job::War { owner: 1, on });
        assert!(allowed(war(OWNERS as u8), 1, &sim.world).is_none());
        assert!(allowed(war(0), 1, &sim.world).is_some());
        // What he asks for has to exist, too.
        let ask = |ask| {
            Command::Nation(nation::Job::Ask {
                owner: 1,
                to: 0,
                ask,
            })
        };
        let (good, bad) = (Perk(0), Perk(Perk::COUNT as u8));
        for wrong in [
            Ask::Swap {
                give: bad,
                take: good,
            },
            Ask::Swap {
                give: good,
                take: bad,
            },
            Ask::Buy {
                perk: bad,
                money: 10,
            },
            Ask::Buy {
                perk: good,
                money: -10,
            },
            Ask::Pay { money: i32::MIN },
            Ask::Pay { money: i32::MAX },
        ] {
            assert!(allowed(ask(wrong), 1, &sim.world).is_none(), "{wrong:?}");
        }
        assert!(allowed(ask(Ask::Pay { money: 200 }), 1, &sim.world).is_some());
        let study = |perk| {
            let perk = Perk(perk);
            Command::Nation(nation::Job::Research { owner: 1, perk })
        };
        assert!(allowed(study(Perk::COUNT as u8), 1, &sim.world).is_none());
        assert!(allowed(study(0), 1, &sim.world).is_some());
        let mut all = sim.world.query::<(Entity, &Building)>();
        let theirs = all.iter(&sim.world).find(|b| b.1.owner == 0).unwrap().0;
        let tear = |owner| {
            Command::Works(works::Job::Demolish {
                owner,
                building: theirs,
                line: false,
            })
        };
        assert!(allowed(tear(1), 1, &sim.world).is_none());
        assert!(allowed(tear(0), 1, &sim.world).is_none());
        assert!(allowed(tear(0), 0, &sim.world).is_some());
    }
}
