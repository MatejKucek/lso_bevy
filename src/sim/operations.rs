//! Attacks of several groups at once (`Operations.cs`). Each group has an arrow over several places: it gathers at
//! the first one, and when the word is given it goes from one to the next, so that all get to the end of their
//! arrows at the same time.

use super::Sea;
use super::groups::{Group, Groups, Job as Form};
use super::nation::powers::Skills;
use super::orders::{Ordered, Party};
use super::travel::{Mode, Order};
use super::units::TICKS;
use crate::nav::Nav;
use crate::nav::path::{self, Scratch};
use bevy::ecs::entity::EntityHashSet;
use bevy::math::Vec2;
use bevy::prelude::*;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub enum Phase {
    /// The groups are on their way to the first place, or all there.
    Gathering,
    Ready,
    Going,
    /// All have got to the end of their arrows and stay there.
    Holding,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub enum Step {
    Gathering,
    Ready,
    /// The word has been given, but the others have a longer way.
    Waiting,
    Going,
    There,
}

/// The arrow of one group.
#[derive(Clone, serde::Serialize)]
pub struct Arrow {
    pub group: u8,
    pub places: Arc<Vec<Vec2>>,
    pub step: Step,
    /// The place it goes to.
    pub next: usize,
    /// Tick in which it leaves, and in which it goes on although not all are there.
    pub leaves: u32,
    until: u32,
}

#[derive(Clone, serde::Serialize)]
pub struct Operation {
    pub owner: u8,
    pub number: u8,
    pub phase: Phase,
    /// Those with a shorter way leave later.
    pub together: bool,
    pub arrows: Vec<Arrow>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Job {
    /// The groups among these units get this arrow; if there is none, they become one.
    Draw {
        owner: u8,
        operation: Option<u8>,
        units: Vec<Entity>,
        places: Vec<Vec2>,
    },
    Start {
        owner: u8,
        number: u8,
    },
    /// All go back to where they have gathered.
    Recall {
        owner: u8,
        number: u8,
    },
    Together {
        owner: u8,
        number: u8,
        on: bool,
    },
    /// Forgets the plan; the groups go on with what they are doing.
    Drop {
        owner: u8,
        number: u8,
    },
}

impl Job {
    pub fn who(&self) -> &[Entity] {
        match self {
            Job::Draw { units, .. } => units,
            _ => &[],
        }
    }
}

#[derive(Resource, Default, Clone, serde::Serialize)]
pub struct Operations {
    pub all: Vec<Operation>,
    /// What has been ordered since the last tick.
    jobs: Vec<Job>,
}

const EVERY: u32 = 5;
/// Share of a group that has to be at a place before it counts as there: where it gathers, and on the way.
const GATHERED: f32 = 0.8;
const PASSED: f32 = 0.6;
/// Ticks after the usual time until a group goes on without the others.
const PATIENCE: u32 = 1800;
/// Groups in an operation, places of an arrow, and operations of a side.
pub const ARROWS: usize = 8;
pub const PLACES: usize = 16;
const MOST: usize = 9;

impl Operations {
    pub fn order(&mut self, job: Job) {
        self.jobs.push(job);
    }

    pub fn find(&self, owner: u8, number: u8) -> Option<&Operation> {
        let mut all = self.all.iter();
        all.find(|o| (o.owner, o.number) == (owner, number))
    }

    /// A group most of which has got other orders is no longer part of the operation.
    pub fn forget(&mut self, who: &[Entity], groups: &Groups) {
        if self.all.is_empty() || who.is_empty() {
            return;
        }
        let who: EntityHashSet = who.iter().copied().collect();
        for operation in &mut self.all {
            let owner = operation.owner;
            operation.arrows.retain(|arrow| {
                let units = groups.find(owner, arrow.group).map(|g| &g.units);
                units.is_some_and(|units| {
                    units.iter().filter(|id| who.contains(*id)).count() * 2 <= units.len()
                })
            });
        }
        self.all.retain(|o| !o.arrows.is_empty());
    }
}

/// Carries out what has been ordered, and leads the groups along their arrows.
pub fn lead(
    mut operations: ResMut<Operations>,
    mut groups: ResMut<Groups>,
    party: Party,
    (nav, sea): (Res<Nav>, Res<Sea>),
    skills: Skills,
    mut units: Query<Ordered>,
    mut kept: Local<Scratch>,
) {
    let Operations { all, jobs } = &mut *operations;
    if all.is_empty() && jobs.is_empty() {
        return;
    }
    let tick = party.tick();
    let map = |group: &Group, units: &Query<Ordered>| {
        let mut kinds = group
            .units
            .iter()
            .filter_map(|id| Some(units.get(*id).ok()?.1.kind));
        let sails = kinds.any(|k| k.sails());
        if sails { &*sea.0.map } else { &*nav.map }
    };
    for job in jobs.drain(..) {
        match job {
            Job::Draw {
                owner,
                operation,
                units: who,
                mut places,
            } => {
                places.truncate(PLACES);
                if places.len() < 2 || who.is_empty() {
                    continue;
                }
                let numbers = chosen(&mut groups, owner, &who);
                for number in numbers {
                    let Some(group) = groups.find(owner, number) else {
                        continue;
                    };
                    for other in all.iter_mut().filter(|o| o.owner == owner) {
                        other.arrows.retain(|a| a.group != number);
                    }
                    let Some(i) = place(all, owner, operation) else {
                        continue;
                    };
                    let plan = &mut all[i];
                    if plan.arrows.len() >= ARROWS {
                        continue;
                    }
                    plan.phase = Phase::Gathering;
                    plan.arrows.push(Arrow {
                        group: number,
                        places: places.clone().into(),
                        step: Step::Gathering,
                        next: 0,
                        leaves: 0,
                        until: 0,
                    });
                    party.go(&mut units, &group.units, places[0], Mode::Move);
                }
                all.retain(|o| !o.arrows.is_empty());
            }
            Job::Start { owner, number } => {
                let Some(plan) = find(all, owner, number) else {
                    continue;
                };
                if matches!(plan.phase, Phase::Going | Phase::Holding) {
                    continue;
                }
                let mut times = Vec::new();
                for arrow in &plan.arrows {
                    let Some(group) = groups.find(owner, arrow.group) else {
                        times.push(0);
                        continue;
                    };
                    // Those who have not gathered yet leave from where they are.
                    let from = match arrow.step {
                        Step::Ready => arrow.places[0],
                        _ => group.at,
                    };
                    let way = [from].into_iter().chain(arrow.places[1..].iter().copied());
                    let way: Vec<Vec2> = way.collect();
                    let map = map(group, &units);
                    let legs = way.windows(2);
                    let metres: f32 = legs.map(|l| length(map, l[0], l[1], &mut kept)).sum();
                    times.push(ticks(metres, pace(group, &units, &skills)));
                }
                let longest = times.iter().copied().max().unwrap_or(0);
                for (arrow, time) in plan.arrows.iter_mut().zip(times) {
                    arrow.step = Step::Waiting;
                    arrow.leaves = tick + if plan.together { longest - time } else { 0 };
                    // Within a group they keep together, too.
                    if plan.together {
                        groups.carry_out(Form::Together {
                            owner,
                            number: arrow.group,
                            on: true,
                        });
                    }
                }
                plan.phase = Phase::Going;
            }
            Job::Recall { owner, number } => {
                let Some(plan) = find(all, owner, number) else {
                    continue;
                };
                plan.phase = Phase::Gathering;
                for arrow in &mut plan.arrows {
                    if let Some(group) = groups.find(owner, arrow.group) {
                        party.go(&mut units, &group.units, arrow.places[0], Mode::Move);
                    }
                    (arrow.step, arrow.next) = (Step::Gathering, 0);
                }
            }
            Job::Together { owner, number, on } => {
                if let Some(plan) = find(all, owner, number) {
                    plan.together = on;
                }
            }
            Job::Drop { owner, number } => all.retain(|o| (o.owner, o.number) != (owner, number)),
        }
    }
    if !tick.is_multiple_of(EVERY) {
        return;
    }

    for plan in all.iter_mut() {
        let owner = plan.owner;
        let there = |a: &Arrow| {
            groups
                .find(owner, a.group)
                .is_some_and(|g| !g.units.is_empty())
        };
        plan.arrows.retain(there);
        for arrow in &mut plan.arrows {
            let Some(group) = groups.find(owner, arrow.group) else {
                continue;
            };
            let goes_on = match arrow.step {
                Step::Gathering => {
                    if arrived(group, &units, arrow.places[0], false) >= GATHERED {
                        arrow.step = Step::Ready;
                    }
                    false
                }
                Step::Waiting => tick >= arrow.leaves,
                Step::Going => {
                    let place = arrow.places[arrow.next];
                    arrived(group, &units, place, true) >= PASSED || tick >= arrow.until
                }
                Step::Ready | Step::There => false,
            };
            if !goes_on {
                continue;
            }
            arrow.next += 1;
            let Some(place) = arrow.places.get(arrow.next).copied() else {
                arrow.step = Step::There;
                continue;
            };
            arrow.step = Step::Going;
            party.go(&mut units, &group.units, place, Mode::Attack);
            // Twice as long as the straight way takes, as it may lead around something.
            let time = ticks(group.at.distance(place), pace(group, &units, &skills));
            arrow.until = tick + 2 * time + PATIENCE;
        }
        let all = |step: Step| plan.arrows.iter().all(|a| a.step == step);
        plan.phase = match plan.phase {
            Phase::Gathering if all(Step::Ready) => Phase::Ready,
            Phase::Going if all(Step::There) => Phase::Holding,
            phase => phase,
        };
    }
    all.retain(|o| !o.arrows.is_empty());
}

fn find(all: &mut [Operation], owner: u8, number: u8) -> Option<&mut Operation> {
    let mut all = all.iter_mut();
    all.find(|o| (o.owner, o.number) == (owner, number))
}

/// The groups that are among these units as a whole. If there is none, all of them become one that is still free.
fn chosen(groups: &mut Groups, owner: u8, who: &[Entity]) -> Vec<u8> {
    let set: EntityHashSet = who.iter().copied().collect();
    let whole = |g: &&Group| {
        g.owner == owner && !g.units.is_empty() && g.units.iter().all(|id| set.contains(id))
    };
    let numbers: Vec<u8> = groups.all.iter().filter(whole).map(|g| g.number).collect();
    if !numbers.is_empty() {
        return numbers;
    }
    let mut digits = (1..=9).chain([0]);
    let Some(number) = digits.find(|n| groups.find(owner, *n).is_none()) else {
        return Vec::new();
    };
    groups.carry_out(Form::Form {
        owner,
        number,
        units: who.to_vec(),
        add: false,
    });
    vec![number]
}

/// The operation with this number, if it has not begun yet, or a new one.
fn place(all: &mut Vec<Operation>, owner: u8, number: Option<u8>) -> Option<usize> {
    let fits = |o: &Operation| {
        o.owner == owner
            && Some(o.number) == number
            && matches!(o.phase, Phase::Gathering | Phase::Ready)
    };
    if let Some(i) = all.iter().position(fits) {
        return Some(i);
    }
    let used = |n: &u8| all.iter().any(|o| (o.owner, o.number) == (owner, *n));
    let number = (1..=MOST as u8).find(|n| !used(n))?;
    all.push(Operation {
        owner,
        number,
        phase: Phase::Gathering,
        together: true,
        arrows: Vec::new(),
    });
    Some(all.len() - 1)
}

/// Share of the group that is at the place, or cannot get any closer.
fn arrived(group: &Group, units: &Query<Ordered>, place: Vec2, or_stuck: bool) -> f32 {
    let (mut all, mut there) = (0, 0);
    let near = 60.0 + 4.0 * (group.units.len() as f32).sqrt();
    for id in group.units.iter() {
        let Ok((at, _, order, route, _)) = units.get(*id) else {
            continue;
        };
        all += 1;
        let close = at.0.distance(goal(order, place)) < near;
        there += u32::from((route.arrived && close) || (route.no_way && or_stuck));
    }
    there as f32 / all.max(1) as f32
}

/// Everybody has his own place in the formation, which may be some way off.
fn goal(order: &Order, place: Vec2) -> Vec2 {
    if order.goal.distance(place) < 400.0 {
        order.goal
    } else {
        place
    }
}

/// Of the slowest on the ground or the water; aircraft wait for nobody.
fn pace(group: &Group, units: &Query<Ordered>, skills: &Skills) -> Option<f32> {
    let speed = |id: &Entity| {
        let (at, unit, ..) = units.get(*id).ok()?;
        (!unit.kind.flies()).then(|| unit.kind.def().speed * skills.at(*unit, at.0).speed)
    };
    group.units.iter().filter_map(speed).reduce(f32::min)
}

/// A group of aircraft needs hardly any time, so that it leaves when the last of the others get there.
fn ticks(metres: f32, pace: Option<f32>) -> u32 {
    pace.map_or(0, |pace| (metres / pace.max(1.0) * TICKS) as u32)
}

/// Metres from one place to the other as one has to walk; as the crow flies, if there is no way.
fn length(map: &crate::nav::NavMap, from: Vec2, to: Vec2, scratch: &mut Scratch) -> f32 {
    let ends = |p: Vec2| map.nearest_free(p, None, 60).unwrap_or(p);
    let Some(steps) = path::find(map, ends(from), ends(to), scratch) else {
        return from.distance(to);
    };
    let mut at = from;
    let mut sum = 0.0;
    for step in steps {
        sum += at.distance(step.bend);
        at = step.bend;
    }
    sum
}
