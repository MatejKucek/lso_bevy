//! War in the air. Aircraft wait at home until enough of them can strike together. They go for what is worth the most
//! and is badly guarded, one building after the other, and stay at home when too much shoots back. Fighters go for the
//! aircraft that come near.

use super::power::Punch;
use super::production::is_fighter;
use super::senses::{Foe, Man, Mark};
use super::{Mind, Orders, View};
use crate::sim::buildings::BuildingKind;
use crate::sim::orders::Command;
use crate::sim::rounds::Target;
use crate::sim::travel::Mode;
use crate::sim::weapons::Armor;
use bevy::math::Vec2;
use bevy::prelude::Entity;

/// Aircraft that go together at least.
const LEAST: usize = 4;
/// Around its target this is what can shoot at them.
const GUARDED: f32 = 800.0;
/// Seconds they spend in that.
pub(super) const EXPOSED: f32 = 12.0;
/// How far from the base fighters go, how many of them for each enemy, and for how many enemies at once.
const COVERS: f32 = 3500.0;
const PAIR: usize = 2;
const CHASED: usize = 12;

#[derive(Default, serde::Serialize)]
pub struct Planner {
    /// What those that hover, and those that need a runway, are after.
    aim: [Option<Entity>; 2],
    /// Money that has gone into aircraft.
    pub spent: f32,
}

/// What it hurts the enemy to lose this.
pub(super) fn worth(kind: BuildingKind) -> f32 {
    use BuildingKind::*;
    match kind {
        MissileSilo | LaunchPad => 5.0,
        AntiAir => 3.0,
        VehicleFactory | AerialFactory | SpecialFactory | Shipyard => 3.0,
        ChipFactory | SteelMill => 2.5,
        Refinery | Fundraising | OilRig => 1.6,
        Headquarters => 4.0,
        Enlistment | Barracks | ResearchLab | TradeDepot => 1.0,
        _ => 0.5,
    }
}

impl Mind {
    /// What the enemies around this place do to aircraft in a second.
    fn flak(&self, at: Vec2, reach: f32) -> f32 {
        let air = Armor::Airframe as usize;
        let ground = self.senses.enemy_near(at, reach, false).bite[air];
        ground + self.senses.enemy_near(at, reach * 1.5, true).bite[air]
    }

    /// Aircraft with so much health together can fight at this place.
    pub(super) fn flak_is_weak(&self, at: Option<Vec2>, health: f32) -> bool {
        at.is_some_and(|at| self.flak(at, GUARDED) * EXPOSED < health * 0.6)
    }

    pub fn fly(&mut self, orders: &mut Orders) {
        for hovers in [true, false] {
            self.strike(hovers, orders);
        }
        self.intercept(orders);
    }

    /// Two fighters for each aircraft that comes near the base, the nearest ones first.
    fn intercept(&mut self, orders: &mut Orders) {
        let looks = |m: &&Man| self.war.scouts.iter().any(|s| s.0 == m.id);
        let all = self.senses.men.iter();
        let all: Vec<&Man> = all.filter(|m| is_fighter(m.kind) && !looks(m)).collect();
        if all.is_empty() {
            return;
        }
        let home = self.senses.home;
        let mut ready: Vec<&Man> = all.clone();
        ready.retain(|m| m.health > 0.4 && m.loaded > 0.3);
        let health = |m: &&Man| m.health * m.kind.def().health as f32;
        let health: f32 = ready.iter().map(health).sum();
        // Not over what shoots at them from the ground.
        let safe = |p: Vec2| {
            let ground = self.senses.enemy_near(p, GUARDED, false);
            ground.bite[Armor::Airframe as usize] * EXPOSED < health * 0.5
        };
        let tick = self.senses.tick;
        let close = self
            .senses
            .foes
            .iter()
            .filter(|f| f.kind.flies() && tick - f.tick < 100 && f.at.distance(home) < COVERS);
        let mut prey: Vec<(f32, &Foe)> = close.map(|f| (f.at.distance(home), f)).collect();
        prey.sort_by(|a, b| a.0.total_cmp(&b.0));
        let prey: Vec<&Foe> = prey.into_iter().take(CHASED).map(|p| p.1).collect();
        let after = |m: &Man, foe: &Foe| m.prey == Some(Target::Unit(foe.id));
        let (mut busy, mut idle): (Vec<&Man>, Vec<&Man>) = ready
            .into_iter()
            .partition(|m| prey.iter().any(|f| after(m, f)));
        for foe in prey.iter().filter(|f| safe(f.at)) {
            let there = busy.iter().filter(|m| after(m, foe)).count();
            let mut units = Vec::new();
            for _ in there..PAIR {
                let far = |m: &Man| m.at.distance_squared(foe.at);
                let near = (0..idle.len()).min_by(|a, b| far(idle[*a]).total_cmp(&far(idle[*b])));
                let Some(i) = near else { break };
                let man = idle.swap_remove(i);
                units.push(man.id);
                busy.push(man);
            }
            if !units.is_empty() {
                let target = Target::Unit(foe.id);
                orders.push(Command::Attack { units, target });
            }
        }
        // Nobody circles where there is nothing left to do.
        let out = all.iter().filter(|m| {
            let works = busy.iter().any(|b| b.id == m.id);
            !works && !m.homing && m.at.distance(home) > 900.0
        });
        let units: Vec<Entity> = out.map(|m| m.id).collect();
        if !units.is_empty() {
            orders.push(Command::Home { units, near: None });
        }
    }

    fn strike(&mut self, hovers: bool, orders: &mut Orders) {
        let slot = usize::from(!hovers);
        let does = |m: &&Man| {
            let hurts = Punch::of_unit(m.kind).bite[Armor::Structure as usize] > 0.0;
            m.kind.flies() && m.kind.fights() && m.kind.def().hovers() == hovers && hurts
        };
        let looks = |m: &&Man| self.war.scouts.iter().any(|s| s.0 == m.id);
        let all = self.senses.men.iter().filter(|m| does(m) && !looks(m));
        let flock: Vec<Man> = all.copied().collect();
        let ready = flock.iter().filter(|m| m.health > 0.5 && m.loaded > 0.4);
        let ready: Vec<&Man> = ready.collect();
        let busy = flock.iter().filter(|m| m.prey.is_some()).count();
        if ready.is_empty() || (ready.len() < LEAST && busy == 0) {
            return;
        }
        let health: f32 = ready
            .iter()
            .map(|m| m.health * m.kind.def().health as f32)
            .sum();
        let safe = |m: &Mark| self.flak(m.at, GUARDED) * EXPOSED < health * 0.4;
        // Whoever stands before the own base comes first, and then who stands before that of an ally.
        let calm = self.flak_is_weak(self.war.call, health);
        let call = if self.war.alarmed {
            self.war.threat
        } else {
            self.war.call.filter(|_| calm)
        };
        if let Some(at) = call {
            if self.flak(at, GUARDED) * EXPOSED < health * 0.6 {
                let units: Vec<Entity> = ready.iter().filter(|m| m.rests).map(|m| m.id).collect();
                if !units.is_empty() {
                    orders.push(Command::Go {
                        units,
                        goal: at,
                        mode: Mode::Attack,
                    });
                }
            }
            self.air.aim[slot] = None;
            return;
        }
        let marks = &self.senses.marks;
        let old = marks.iter().find(|m| Some(m.id) == self.air.aim[slot]);
        let aim = old.filter(|m| safe(m)).or_else(|| {
            let from = ready.iter().map(|m| m.at).sum::<Vec2>() / ready.len() as f32;
            let whole = marks.iter().filter(|m| !m.kind.is_wall());
            let score = |m: &&Mark| {
                let tough = m.kind.def().health as f32 / 1000.0 + 0.3;
                worth(m.kind) / tough / (3000.0 + m.at.distance(from))
            };
            let mut list: Vec<(f32, &Mark)> = whole.map(|m| (score(&m), m)).collect();
            list.sort_by(|a, b| b.0.total_cmp(&a.0));
            list.into_iter().take(12).map(|l| l.1).find(|m| safe(m))
        });
        let aim = aim.copied();
        self.air.aim[slot] = aim.map(|a| a.id);
        let Some(aim) = aim else {
            // Goods on their way are better than nothing.
            let from = ready.iter().map(|m| m.at).sum::<Vec2>() / ready.len() as f32;
            // A truck is not worth as much as a building.
            let safe = |p: Vec2| self.flak(p, GUARDED) * EXPOSED < health * 0.15;
            if let Some(prey) = self.easy_prey(from, safe) {
                let target = Target::Unit(prey);
                let units = ready.iter().filter(|m| m.prey != Some(target));
                let units: Vec<Entity> = units.map(|m| m.id).collect();
                if !units.is_empty() {
                    orders.push(Command::Attack { units, target });
                }
                return;
            }
            // Nothing they could do: back, those who are still out there.
            let home = self.senses.home;
            let out = flock
                .iter()
                .filter(|m| m.at.distance(home) > 900.0 && !m.homing);
            let units: Vec<Entity> = out.map(|m| m.id).collect();
            if !units.is_empty() {
                orders.push(Command::Home { units, near: None });
            }
            return;
        };
        let target = Target::Building(aim.id);
        let units: Vec<Entity> = ready
            .iter()
            .filter(|m| m.prey != Some(target))
            .map(|m| m.id)
            .collect();
        if !units.is_empty() {
            orders.push(Command::Attack { units, target });
        }
    }

    /// Share of the army's money that aircraft should get by now.
    pub fn air_share(&self, _view: &View) -> f32 {
        // They are the only ones who get everywhere.
        let share = if self.sea.across { 0.45 } else { 0.22 } * self.traits.wings;
        if self.minutes() < 5.0 {
            0.0
        } else {
            share.min(0.7)
        }
    }
}
