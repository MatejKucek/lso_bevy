//! Groups of units that have a number (`BattleGroups.cs`). A group knows how strong it is, what it has lost and what
//! it is about. It keeps together on the way if it is told to, and takes in what factories make for it. A unit is in
//! one group at most.

use super::fronts::Fronts;
use super::nation::powers::Skills;
use super::orders::{Ordered, Party};
use super::transport::Passenger;
use super::travel::{Mode, Route};
use super::{Health, Unit};
use bevy::ecs::entity::EntityHashSet;
use bevy::math::Vec2;
use bevy::prelude::*;
use std::sync::Arc;

/// Groups of one side: one for each digit.
pub const GROUPS: usize = 10;

pub fn name(number: u8) -> &'static str {
    [
        "Juliett", "Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel",
        "India",
    ][number as usize % GROUPS]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub enum Doing {
    Waiting,
    Going,
    Fighting,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Group {
    pub owner: u8,
    pub number: u8,
    pub units: Arc<Vec<Entity>>,
    /// New ones on their way to it.
    pub coming: Vec<Entity>,
    /// They go as fast as the slowest of them and get there at the same time.
    pub together: bool,
    pub lost: u32,
    /// Share of the health they would have if nobody was hurt.
    pub health: f32,
    /// Their middle, and where most of them are going.
    pub at: Vec2,
    pub bound: Option<(Vec2, Mode)>,
    pub doing: Doing,
    /// Some of them have been slowed down.
    slowed: bool,
    /// Tick of the next look at it.
    due: u32,
}

/// Units of this factory go to the group with this number.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Feed {
    pub building: Entity,
    pub owner: u8,
    pub number: u8,
}

#[derive(Resource, Default, Clone, serde::Serialize)]
pub struct Groups {
    pub all: Vec<Group>,
    pub feeds: Vec<Feed>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Job {
    /// The group consists of these units from now on, or gets them, too. They leave the groups they were in.
    Form {
        owner: u8,
        number: u8,
        units: Vec<Entity>,
        add: bool,
    },
    Together {
        owner: u8,
        number: u8,
        on: bool,
    },
    /// Where the units of this factory go; `None` is the rally point again.
    Feed {
        owner: u8,
        building: Entity,
        number: Option<u8>,
    },
}

/// Ticks between two looks at a group.
const EVERY: u32 = 10;
/// Whoever is nearly there goes at this share of the pace of the farthest at least.
const SLOWEST: f32 = 0.5;

impl Groups {
    pub fn find(&self, owner: u8, number: u8) -> Option<&Group> {
        let mut all = self.all.iter();
        all.find(|g| g.owner == owner && g.number == number)
    }

    /// The group that consists of exactly these units.
    pub fn whole(&self, owner: u8, who: &[Entity]) -> Option<&Group> {
        let who: EntityHashSet = who.iter().copied().collect();
        self.all.iter().find(|g| {
            g.owner == owner
                && g.units.len() == who.len()
                && g.units.iter().all(|id| who.contains(id))
        })
    }

    pub fn feed(&self, building: Entity) -> Option<&Feed> {
        self.feeds.iter().find(|f| f.building == building)
    }

    fn at(&mut self, owner: u8, number: u8) -> &mut Group {
        let place = self
            .all
            .iter()
            .position(|g| g.owner == owner && g.number == number);
        let place = place.unwrap_or_else(|| {
            self.all.push(Group {
                owner,
                number,
                units: Arc::default(),
                coming: Vec::new(),
                together: false,
                lost: 0,
                health: 1.0,
                at: Vec2::ZERO,
                bound: None,
                doing: Doing::Waiting,
                slowed: false,
                due: 0,
            });
            self.all.len() - 1
        });
        &mut self.all[place]
    }

    pub fn carry_out(&mut self, job: Job) {
        match job {
            Job::Form {
                owner,
                number,
                units,
                add,
            } => {
                let who: EntityHashSet = units.iter().copied().collect();
                for group in self.all.iter_mut().filter(|g| g.owner == owner) {
                    let same = group.number == number;
                    if group.units.iter().any(|id| who.contains(id)) || (same && !add) {
                        let stays = |id: &Entity| !who.contains(id) && (add || !same);
                        Arc::make_mut(&mut group.units).retain(stays);
                    }
                    group.coming.retain(|id| !who.contains(id));
                }
                let group = self.at(owner, number);
                if !add {
                    group.lost = 0;
                    group.coming.clear();
                }
                Arc::make_mut(&mut group.units).extend(units);
                group.due = 0;
            }
            Job::Together { owner, number, on } => {
                let group = self.at(owner, number);
                group.together = on;
                group.due = 0;
            }
            Job::Feed {
                owner,
                building,
                number,
            } => {
                self.feeds.retain(|f| f.building != building);
                if let Some(number) = number {
                    self.at(owner, number);
                    self.feeds.push(Feed {
                        building,
                        owner,
                        number,
                    });
                }
            }
        }
    }

    /// Whoever gets an order of his own does not run after his group any more. He belongs to it all the same.
    pub fn forget(&mut self, who: &[Entity]) {
        if who.is_empty() || self.all.iter().all(|g| g.coming.is_empty()) {
            return;
        }
        let who: EntityHashSet = who.iter().copied().collect();
        for group in &mut self.all {
            let (gone, coming): (Vec<Entity>, Vec<Entity>) =
                group.coming.iter().partition(|id| who.contains(*id));
            group.coming = coming;
            Arc::make_mut(&mut group.units).extend(gone);
        }
    }

    /// A factory, or all of them, send what they make to their rally points again.
    pub fn starve(&mut self, owner: u8, building: Option<Entity>) {
        let stays = |f: &Feed| f.owner != owner || building.is_some_and(|b| b != f.building);
        self.feeds.retain(stays);
    }

    /// This factory has made a unit.
    pub fn born(&mut self, building: Entity, unit: Entity) {
        if let Some(feed) = self.feed(building).copied() {
            self.at(feed.owner, feed.number).coming.push(unit);
        }
    }
}

/// Counts the groups, slows down those who would get there too early, and leads the new ones to them.
pub fn keep(
    mut groups: ResMut<Groups>,
    mut fronts: ResMut<Fronts>,
    party: Party,
    mut units: Query<Ordered>,
    healths: Query<&Health, With<Unit>>,
    skills: Skills,
    aboard: Query<&Passenger>,
    buildings: Query<&super::Building>,
    mut goals: Local<Vec<Vec2>>,
) {
    if groups.all.is_empty() {
        return;
    }
    let tick = party.tick();
    let Groups { all, feeds } = &mut *groups;
    if tick.is_multiple_of(EVERY) {
        feeds.retain(|f| buildings.contains(f.building));
    }
    for group in all.iter_mut().filter(|g| g.due <= tick) {
        group.due = tick + EVERY;
        let there = |id: &Entity| units.contains(*id) || aboard.contains(*id);
        if !group.units.iter().all(there) {
            let before = group.units.len();
            Arc::make_mut(&mut group.units).retain(there);
            group.lost += (before - group.units.len()) as u32;
        }
        count(group, &units, &healths, &skills, &mut goals);
        if group.together || group.slowed {
            keep_pace(group, &mut units, &skills);
        }
        if !group.coming.is_empty() {
            take_in(group, &party, &mut fronts, &mut units);
        }
    }
    all.retain(|g| {
        let fed = |f: &Feed| (f.owner, f.number) == (g.owner, g.number);
        !g.units.is_empty() || !g.coming.is_empty() || feeds.iter().any(fed)
    });
}

/// How they are, where they are, and where most of them are going.
fn count(
    group: &mut Group,
    units: &Query<Ordered>,
    healths: &Query<&Health, With<Unit>>,
    skills: &Skills,
    goals: &mut Vec<Vec2>,
) {
    let (mut middle, mut seen) = (Vec2::ZERO, 0);
    let (mut left, mut full) = (0.0, 0.0);
    let mut mode = Mode::Move;
    let mut fights = false;
    goals.clear();
    for id in group.units.iter() {
        let Ok((at, unit, order, route, gun)) = units.get(*id) else {
            continue;
        };
        middle += at.0;
        seen += 1;
        left += healths.get(*id).map_or(0.0, |h| h.0 as f32);
        full += skills.powers.health(*unit) as f32;
        fights |= gun.target().is_some();
        if !route.arrived {
            goals.push(order.goal);
            mode = order.mode;
        }
    }
    if seen > 0 {
        group.at = middle / seen as f32;
        group.health = (left / full).min(1.0);
    }
    group.bound = None;
    if !goals.is_empty() {
        // The middle one of all goals, so that a few who go somewhere else do not count.
        let half = goals.len() / 2;
        let x = goals
            .select_nth_unstable_by(half, |a, b| a.x.total_cmp(&b.x))
            .1
            .x;
        let y = goals
            .select_nth_unstable_by(half, |a, b| a.y.total_cmp(&b.y))
            .1
            .y;
        group.bound = Some((Vec2::new(x, y), mode));
    }
    group.doing = if fights {
        Doing::Fighting
    } else if goals.len() * 2 > seen {
        Doing::Going
    } else {
        Doing::Waiting
    };
}

/// All who go to the same place take as long as the one who has the longest way at the pace of the slowest.
fn keep_pace(group: &mut Group, units: &mut Query<Ordered>, skills: &Skills) {
    let bound = group.bound.filter(|_| group.together);
    let (mut slowest, mut farthest) = (f32::INFINITY, 0.0f32);
    if let Some((bound, _)) = bound {
        for id in group.units.iter() {
            if let Ok((at, unit, order, route, _)) = units.get(*id)
                && !(route.arrived || route.no_way || unit.kind.flies())
                && order.goal.distance(bound) < order.reach.max(20.0) * 2.0
            {
                let speed = unit.kind.def().speed * skills.at(*unit, at.0).speed;
                slowest = slowest.min(speed);
                farthest = farthest.max(at.0.distance(order.goal));
            }
        }
    }
    group.slowed = slowest.is_finite();
    for id in group.units.iter() {
        let Ok((at, unit, order, mut route, _)) = units.get_mut(*id) else {
            continue;
        };
        if route.arrived || unit.kind.flies() {
            continue;
        }
        let part = bound.is_some_and(|b| order.goal.distance(b.0) < order.reach.max(20.0) * 2.0);
        let share = at.0.distance(order.goal) / farthest.max(1.0);
        route.pace = if part && slowest.is_finite() {
            Route::at_most(slowest * share.clamp(SLOWEST, 1.0))
        } else {
            Route::NEW.pace
        };
    }
}

/// The new ones follow the group until they have caught up with it, and then do what it does.
fn take_in(group: &mut Group, party: &Party, fronts: &mut Fronts, units: &mut Query<Ordered>) {
    let near = 40.0 + 3.0 * (group.units.len() as f32).sqrt();
    let alone = group.units.is_empty();
    let (mut late, mut here) = (Vec::new(), Vec::new());
    let before = group.coming.len();
    group.coming.retain(|id| {
        let Ok((at, _, order, ..)) = units.get(*id) else {
            return false;
        };
        let far = at.0.distance(group.at);
        if alone || far < near {
            here.push(*id);
            return false;
        }
        if order.goal.distance(group.at) > near.max(far * 0.25) {
            late.push(*id);
        }
        true
    });
    group.lost += (before - group.coming.len() - here.len()) as u32;
    if !late.is_empty() {
        party.go(units, &late, group.at, Mode::Attack);
    }
    if !here.is_empty() {
        if !fronts.join(group.owner, group.number, &here)
            && let Some((goal, mode)) = group.bound
        {
            party.go(units, &here, goal, mode);
        }
        Arc::make_mut(&mut group.units).extend(here);
    }
}
