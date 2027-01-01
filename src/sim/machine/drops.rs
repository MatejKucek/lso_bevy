//! Paratroopers: people get into a cargo plane at home and jump beside something of the enemy that nobody guards. It
//! only trusts places that somebody has looked at lately. Once they are down they are a squad like any other, except
//! that they cannot come home.

use super::air::worth;
use super::power::{Mix, Punch};
use super::senses::Mark;
use super::sites::home_region;
use super::war::Squad;
use super::{Mind, Orders, View};
use crate::same;
use crate::sim::buildings::BuildingKind;
use crate::sim::orders::Command;
use crate::sim::outcome::Character;
use crate::sim::travel::Mode;
use crate::sim::units::{Chassis, TICKS, UnitKind};
use bevy::math::Vec2;
use bevy::prelude::Entity;
use std::sync::OnceLock;

/// Minute from which on it wants a cargo plane.
const FROM: f32 = 9.0;
/// People who jump together at least, and from each plane at most. A third of those who are free stay at home.
const LEAST: usize = 10;
const EACH: usize = 24;
/// How far they walk to the plane.
const WALK: f32 = 600.0;
/// Ticks after which it leaves without those who are late, after which it no longer waits for a place to jump, and
/// after which a flight has gone wrong.
const BOARDING: u32 = (200.0 * TICKS) as u32;
const WAITING: u32 = (420.0 * TICKS) as u32;
const FLYING: u32 = (240.0 * TICKS) as u32;
/// Ticks between two drops, and until the next plane when one has been lost.
const AGAIN: u32 = (90.0 * TICKS) as u32;
const MOURNS: u32 = (300.0 * TICKS) as u32;
/// Ticks for which it trusts what it has seen of a place.
const NEWS: u32 = (150.0 * TICKS) as u32;
/// Around a place this is whom they would have to fight, and how much better than those they have to be.
const FIELD: f32 = 500.0;
const SURE: f32 = 2.0;
/// How far from it they may come down when its guns against aircraft are too many, and places that are looked at.
const ASIDE: [f32; 3] = [0.0, 450.0, 850.0];
const MARKS: usize = 12;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
enum Stage {
    Board,
    Fly,
}

#[derive(serde::Serialize)]
struct Drop {
    planes: Vec<Entity>,
    men: Vec<Entity>,
    /// All who were to come, as long as they were whole.
    mix: Mix,
    count: usize,
    stage: Stage,
    since: u32,
    /// What they go for when they are down.
    goal: Option<Vec2>,
}

#[derive(Default, serde::Serialize)]
pub struct Planner {
    drop: Option<Drop>,
    due: u32,
    /// A place somebody should look at, because nobody knows who guards it.
    pub(super) wish: Option<Vec2>,
    /// Drops so far.
    pub made: u32,
}

/// They can take on whoever is around this place.
fn dares(mix: &Mix, guards: &Mix) -> bool {
    mix.is_safe_from(guards) || mix.against(guards) > SURE
}

/// The plane that carries people.
pub fn lifter() -> UnitKind {
    static KIND: OnceLock<UnitKind> = OnceLock::new();
    *KIND.get_or_init(|| {
        let cargo = |k: &UnitKind| k.def().chassis == Chassis::CargoPlane && k.def().carries > 0;
        UnitKind::all().find(cargo).expect("a cargo plane")
    })
}

impl Mind {
    /// Those who are about to jump.
    pub fn jumpers(&self) -> &[Entity] {
        self.drops.drop.as_ref().map_or(&[], |d| &d.men)
    }

    /// Cargo planes it still needs.
    pub fn lifters_wanted(&self, view: &View) -> usize {
        let ready = self.traits.answers
            && self.minutes() > FROM
            && self.senses.tick >= self.drops.due
            && self.senses.done(BuildingKind::Runway) > 0
            && !self.senses.marks.is_empty()
            && !self.war.alarmed;
        if !ready {
            return 0;
        }
        let wanted = if self.traits.character == Character::Airman {
            2
        } else {
            1
        };
        self.missing(view, lifter(), wanted)
    }

    /// A plane waits for people.
    pub fn wants_jumpers(&self) -> bool {
        let men = &self.senses.men;
        self.drops.drop.is_none()
            && men.iter().any(|m| m.kind == lifter())
            && men.iter().filter(|m| m.kind.is_person()).count() < 2 * EACH
    }

    /// One look at the paratroopers.
    pub fn jump(&mut self, view: &View, orders: &mut Orders) {
        let busy = self.drops.drop.as_ref().map_or(&[][..], |d| &d.planes);
        let planes = self.senses.men.iter().filter(|m| m.kind == lifter());
        let idle: Vec<_> = planes.filter(|m| !busy.contains(&m.id)).copied().collect();
        // New ones circle where everybody gathers.
        let aloft = idle.iter().filter(|m| m.height > 2.0 && !m.homing);
        let units: Vec<Entity> = aloft.map(|m| m.id).collect();
        if !units.is_empty() {
            orders.push(Command::Home { units, near: None });
        }
        if let Some(drop) = self.drops.drop.take() {
            self.drops.drop = self.go_on(view, drop, orders);
            return;
        }
        self.drops.wish = None;
        let quiet = !self.war.alarmed && self.war.threat.is_none();
        let parked = idle.iter().filter(|m| m.height < 1.0 && m.berth.is_some());
        let parked: Vec<_> = parked.collect();
        if parked.is_empty() || !quiet || self.senses.tick < self.drops.due {
            return;
        }
        let map = &*view.nav.map;
        let from = parked[0].at;
        let region = map.region(from);
        let far = |m: &super::senses::Man| m.at.distance_squared(from);
        let free = self.free();
        let men = free.iter().map(|i| &self.senses.men[*i]);
        let mut men: Vec<_> = men
            .filter(|m| m.kind.is_person() && m.rests && !m.fights && m.health > 0.6)
            .filter(|m| m.at.distance(from) < WALK && map.region(m.at) == region)
            .collect();
        men.sort_by(|a, b| far(a).total_cmp(&far(b)).then(a.id.cmp(&b.id)));
        men.truncate((men.len() * 2 / 3).min(EACH * parked.len()));
        if men.len() < LEAST {
            return;
        }
        let mut mix = Mix::default();
        for man in &men {
            mix.add(&Punch::of_unit(man.kind), man.health);
        }
        let planes: Vec<Entity> = parked.iter().map(|m| m.id).collect();
        if self.unguarded(view, &mix, &planes).is_none() {
            self.drops.wish = self.unknown_mark(&mix);
            return;
        }
        let men: Vec<Entity> = men.iter().map(|m| m.id).collect();
        for (plane, men) in planes.iter().zip(men.chunks(EACH)) {
            orders.push(Command::Board {
                units: men.to_vec(),
                carrier: *plane,
            });
        }
        self.war.taken.extend(men.iter().copied());
        self.drops.drop = Some(Drop {
            planes: planes.into_iter().take(men.len().div_ceil(EACH)).collect(),
            count: men.len(),
            men,
            mix,
            stage: Stage::Board,
            since: self.senses.tick,
            goal: None,
        });
    }

    /// Things of the enemy they can take on as far as is known, the best first: those that somebody has looked at
    /// lately, or those that nobody has.
    fn prizes(&self, mix: &Mix, fresh: bool) -> Vec<&Mark> {
        let tick = self.senses.tick;
        let marks = self.senses.marks.iter().filter(|m| !m.kind.is_wall());
        let marks = marks.filter(|m| (m.seen > 0 && tick - m.seen < NEWS) == fresh);
        let mut open: Vec<&Mark> = marks
            .filter(|m| dares(mix, &self.senses.guards_near(m.at, FIELD)))
            .collect();
        let score = |m: &Mark| {
            let tough = m.kind.def().health as f32 / 1000.0 + 0.3;
            worth(m.kind) / tough
        };
        open.sort_by(|a, b| score(b).total_cmp(&score(a)).then(a.id.cmp(&b.id)));
        open
    }

    fn unknown_mark(&self, mix: &Mix) -> Option<Vec2> {
        self.prizes(mix, false).first().map(|m| m.at)
    }

    /// Where they jump, and what for: the best thing of the enemy that neither they nor the planes have to fear for.
    /// If too much shoots at planes there, they come down farther away and walk.
    pub(super) fn unguarded(
        &self,
        view: &View,
        mix: &Mix,
        planes: &[Entity],
    ) -> Option<(Vec2, Vec2)> {
        let map = &*view.nav.map;
        let own = self.senses.men.iter().filter(|m| planes.contains(&m.id));
        let health: f32 = own.map(|m| m.health * m.kind.def().health as f32).sum();
        let prizes = self.prizes(mix, true);
        prizes.into_iter().take(MARKS).find_map(|m| {
            let ground = home_region(map, m.at)?;
            let ways = (0..8).map(|i| same::from_angle(i as f32 * std::f32::consts::TAU / 8.0));
            let around = |far: f32| ways.clone().map(move |way| m.at + way * far);
            let mut places = ASIDE.into_iter().flat_map(around);
            let place = places.find_map(|p| {
                let place = map.nearest_free(p, Some(ground), 80)?;
                let guards = self.senses.guards_near(place, FIELD);
                (self.flak_is_weak(Some(place), health) && dares(mix, &guards)).then_some(place)
            })?;
            Some((place, m.at))
        })
    }

    /// What comes next for those who are about to jump.
    fn go_on(&mut self, view: &View, mut drop: Drop, orders: &mut Orders) -> Option<Drop> {
        let tick = self.senses.tick;
        let men = &self.senses.men;
        let find = |id: &Entity| men.iter().find(|m| m.id == *id);
        let inside = |id: &Entity| self.senses.aboard.contains(id);
        drop.planes.retain(|id| find(id).is_some());
        drop.men.retain(|id| inside(id) || find(id).is_some());
        if drop.planes.is_empty() {
            self.drops.due = tick + MOURNS;
        }
        if drop.men.is_empty() || (drop.planes.is_empty() && drop.stage == Stage::Board) {
            return None;
        }
        let aboard = drop.men.iter().filter(|id| inside(id)).count();
        let passed = tick - drop.since;
        if drop.stage == Stage::Board {
            if aboard < drop.men.len() && passed < BOARDING {
                return Some(drop);
            }
            // Those who are late have something else to do from now on.
            drop.men.retain(inside);
            if drop.men.is_empty() {
                return None;
            }
            let mut mix = Mix::default();
            mix.join(&drop.mix, aboard as f32 / drop.count as f32);
            let place = self.unguarded(view, &mix, &drop.planes);
            if place.is_none() && passed < WAITING {
                self.drops.wish = self.unknown_mark(&mix);
                return Some(drop);
            }
            self.drops.wish = None;
            // If there is nothing left to jump for, they get out in the same way at home.
            let rally = self.war.rally.unwrap_or(self.senses.home);
            let at = place.map_or(rally, |p| p.0);
            drop.goal = place.map(|p| p.1);
            (drop.stage, drop.since) = (Stage::Fly, tick);
            orders.push(Command::Drop {
                units: drop.planes.clone(),
                at,
            });
            return Some(drop);
        }
        let falling = |id: &Entity| find(id).is_some_and(|m| m.height > 0.5);
        if aboard > 0 || drop.men.iter().any(falling) {
            if passed > FLYING && aboard > 0 {
                (drop.goal, drop.since) = (None, tick);
                orders.push(Command::Drop {
                    units: drop.planes.clone(),
                    at: self.war.rally.unwrap_or(self.senses.home),
                });
            }
            return Some(drop);
        }
        self.drops.due = self.drops.due.max(tick + AGAIN);
        if !drop.planes.is_empty() {
            orders.push(Command::Home {
                units: drop.planes,
                near: None,
            });
        }
        if let Some(goal) = drop.goal {
            self.drops.made += 1;
            orders.push(Command::Go {
                units: drop.men.clone(),
                goal,
                mode: Mode::Attack,
            });
            self.war.squads.push(Squad::new(drop.men, goal, tick));
        }
        None
    }
}
