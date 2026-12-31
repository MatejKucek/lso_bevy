//! Orders that take longer than one way (`OrderQueue.cs`, `Patrols.cs`): one place after the other, patrols, and
//! staying with somebody. Only units with such an order are in here, so all others cost nothing.

use super::orders::{Ordered, Party};
use super::travel::Mode;
use bevy::ecs::entity::EntityHashSet;
use bevy::math::Vec2;
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Stop {
    pub at: Vec2,
    pub mode: Mode,
}

#[derive(Clone, Debug, serde::Serialize)]
pub enum Aim {
    /// Through these places; `again` from the beginning, for ever.
    Way {
        stops: Vec<Stop>,
        now: usize,
        again: bool,
    },
    /// Stays with this unit, and where it was when they were last sent.
    Guard { whom: Entity, last: Vec2 },
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Plan {
    pub units: Vec<Entity>,
    pub aim: Aim,
}

#[derive(Resource, Default, Clone, serde::Serialize)]
pub struct Plans {
    pub all: Vec<Plan>,
}

/// Places in one plan.
const MOST: usize = 24;
/// Ticks between two looks at the plans.
const EVERY: u32 = 5;
/// The group moves on when its middle one is this near, on top of the group's own size.
const CLOSE: f32 = 5.0;
/// A guard follows when the other has got this far.
const LEASH: f32 = 14.0;

impl Plans {
    /// These units get an order of another kind.
    pub fn forget(&mut self, who: &[Entity]) {
        if self.all.is_empty() {
            return;
        }
        let who: EntityHashSet = who.iter().copied().collect();
        for plan in &mut self.all {
            plan.units.retain(|id| !who.contains(id));
        }
        self.all.retain(|p| !p.units.is_empty());
    }

    /// Adds a place for these units to go to after everything else. `true` if they have no plan yet: then they
    /// are to finish what they do now first, `now`, if they are on the way at all.
    pub fn append(&mut self, who: &[Entity], stop: Stop, now: Option<Stop>) -> bool {
        let known: EntityHashSet = who.iter().copied().collect();
        let mut rest = known.clone();
        let mut split = Vec::new();
        for plan in &mut self.all {
            let Aim::Way { .. } = plan.aim else { continue };
            let (mine, others): (Vec<Entity>, Vec<Entity>) =
                plan.units.iter().partition(|id| known.contains(*id));
            if mine.is_empty() {
                continue;
            }
            if !others.is_empty() {
                // The others keep the old plan.
                split.push(Plan {
                    units: others,
                    aim: plan.aim.clone(),
                });
            }
            if let Aim::Way { stops, .. } = &mut plan.aim
                && stops.len() < MOST
            {
                stops.push(stop);
            }
            mine.iter().for_each(|id| {
                rest.remove(id);
            });
            plan.units = mine;
        }
        self.all.extend(split);
        if rest.is_empty() {
            return false;
        }
        let fresh: Vec<Entity> = who.iter().copied().filter(|id| rest.contains(id)).collect();
        self.forget(&fresh);
        self.all.push(Plan {
            units: fresh,
            aim: Aim::Way {
                stops: now.into_iter().chain([stop]).collect(),
                now: 0,
                again: false,
            },
        });
        now.is_none()
    }
}

impl Plans {
    /// They all go through a list of places.
    pub fn is_walking(&self, who: &[Entity]) -> bool {
        let walks = |p: &&Plan| matches!(p.aim, Aim::Way { again: true, .. });
        let mut plans = self.all.iter().filter(walks);
        plans.any(|p| who.iter().any(|id| p.units.contains(id)))
    }

    pub fn patrol(&mut self, who: &[Entity], stops: Vec<Stop>) {
        self.forget(who);
        self.all.push(Plan {
            units: who.to_vec(),
            aim: Aim::Way {
                stops,
                now: 0,
                again: true,
            },
        });
    }

    pub fn guard(&mut self, who: Vec<Entity>, whom: Entity, at: Vec2) {
        self.all.push(Plan {
            units: who,
            aim: Aim::Guard { whom, last: at },
        });
    }
}

/// Sends those on who have come to one of their places.
pub fn follow(mut plans: ResMut<Plans>, party: Party, mut units: Query<Ordered>) {
    if plans.all.is_empty() || !party.tick().is_multiple_of(EVERY) {
        return;
    }
    let mut stragglers = Vec::new();
    let place = |units: &Query<Ordered>, id: Entity| units.get(id).ok().map(|u| (u.0.0, u.2.reach));
    for plan in &mut plans.all {
        plan.units.retain(|id| units.contains(*id));
        if plan.units.is_empty() {
            continue;
        }
        match &mut plan.aim {
            Aim::Guard { whom, last } => match place(&units, *whom) {
                Some((at, _)) if at.distance(*last) > LEASH => {
                    *last = at;
                    party.go(&mut units, &plan.units, at, Mode::Attack);
                }
                Some(_) => {}
                None => plan.units.clear(),
            },
            Aim::Way { stops, now, again } => {
                let goal = stops[*now].at;
                let mut far: Vec<(f32, Entity)> = plan
                    .units
                    .iter()
                    .filter_map(|id| Some((place(&units, *id)?, *id)))
                    .map(|((at, reach), id)| (at.distance(goal) - reach, id))
                    .collect();
                let half = far.len() / 2;
                let (_, middle, _) = far.select_nth_unstable_by(half, |a, b| a.0.total_cmp(&b.0));
                let last = *now + 1 == stops.len() && !*again;
                if middle.0 > CLOSE {
                    continue;
                }
                if last {
                    plan.units.clear();
                    continue;
                }
                // Whoever is far behind first comes here as well.
                let limit = 120.0;
                let behind: Vec<Entity> = far.iter().filter(|f| f.0 > limit).map(|f| f.1).collect();
                if !behind.is_empty() {
                    plan.units.retain(|id| !behind.contains(id));
                    stragglers.push(Plan {
                        units: behind,
                        aim: Aim::Way {
                            stops: stops.clone(),
                            now: *now,
                            again: *again,
                        },
                    });
                }
                *now = (*now + 1) % stops.len();
                let next = stops[*now];
                party.go(&mut units, &plan.units, next.at, next.mode);
            }
        }
    }
    plans.all.retain(|p| !p.units.is_empty());
    plans.all.extend(stragglers);
}

/// Middle of these units.
pub fn middle(units: &Query<Ordered>, who: &[Entity]) -> Option<Vec2> {
    let all = who.iter().filter_map(|id| units.get(*id).ok());
    let (sum, count) = all.fold((Vec2::ZERO, 0), |(s, n), u| (s + u.0.0, n + 1));
    (count > 0).then(|| sum / count as f32)
}
