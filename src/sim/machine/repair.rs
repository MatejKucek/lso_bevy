//! Repair of damaged vehicles. Engineers stand aside from where the army gathers, and those who are damaged go to them.
//! An engineer takes one money for each point of health, and never less: a whole tank costs him more money than a new
//! one, which takes steel, oil and chips as well. So this is for times in which there is money to spare.

use super::{Mind, Orders, View};
use crate::sim::buildings::BuildingKind;
use crate::sim::orders::Command;
use crate::sim::travel::Mode;
use crate::sim::units::{TICKS, UnitKind};
use crate::sim::works::mend::REACH;
use bevy::math::Vec2;
use bevy::prelude::Entity;

/// Share of its health below which a vehicle goes there, and above which it comes back.
const HURT: f32 = 0.6;
const WELL: f32 = 0.95;
/// Money that is never spent on this, besides what it saves for the next building, and the share of the rest that is.
const KEEPS: f64 = 400.0;
const SHARE: f64 = 0.5;
/// Engineers it wants, and how far they stand from the others, so that they only help who comes to them.
const ENGINEERS: usize = 2;
const ASIDE: f32 = REACH + 100.0;
/// Ticks after which somebody comes back in any case.
const PATIENCE: u32 = (90.0 * TICKS) as u32;

impl Mind {
    /// Where the engineers stand: beside those who gather, as seen from the base.
    fn workshop(&self, view: &View) -> Option<Vec2> {
        let rally = self.war.rally?;
        let map = &*view.nav.map;
        let region = map.region(rally);
        let way = (rally - self.senses.home).normalize_or(Vec2::X).perp();
        let sides = [way, -way].into_iter();
        sides
            .filter_map(|way| map.nearest_free(rally + way * ASIDE, region, 60))
            .find(|p| p.distance(rally) > REACH)
    }

    /// Sends damaged vehicles to the engineers as long as there is money for it, and those who are whole back.
    pub fn mend(&mut self, view: &View, orders: &mut Orders) {
        let owner = self.owner;
        let tick = self.senses.tick;
        let side = &view.sides.side[owner as usize];
        let men = &self.senses.men;
        let find = |id: Entity| men.iter().find(|m| m.id == id);
        let rally = self.war.rally.unwrap_or(self.senses.home);
        // Who is needed fights as he is.
        if self.war.alarmed {
            self.war.patients.clear();
            return;
        }
        // A building that comes later because of a few damaged vehicles is not worth it.
        let saves = f64::from(self.economy.saves);
        let mut back = Vec::new();
        self.war.patients.retain(|(id, since)| {
            let Some(man) = find(*id) else { return false };
            let stays = man.health < WELL && tick - since < PATIENCE && side.money > saves + 50.0;
            if !stays {
                back.push(*id);
            }
            stays
        });
        if !back.is_empty() {
            orders.push(Command::Go {
                units: back.clone(),
                goal: rally,
                mode: Mode::Move,
            });
        }

        let spare = (side.money - saves - KEEPS) * SHARE;
        let lacks = |id: &Entity| {
            let man = find(*id);
            man.map_or(0.0, |m| {
                f64::from((1.0 - m.health) * m.kind.def().health as f32)
            })
        };
        let mut bill: f64 = self.war.patients.iter().map(|p| lacks(&p.0)).sum();
        let mut hurt: Vec<(f32, Entity)> = self
            .free()
            .into_iter()
            .map(|i| &men[i])
            .filter(|m| {
                m.health < HURT && !m.kind.is_person() && !m.fights && !back.contains(&m.id)
            })
            .map(|m| (m.health, m.id))
            .collect();
        let engineers: Vec<_> = men.iter().filter(|m| m.kind.def().repairs).collect();
        if hurt.is_empty() && engineers.is_empty() {
            return;
        }
        let Some(place) = self.workshop(view) else {
            return;
        };

        // Engineers come from the barracks.
        let queued = side.queue.iter().filter(|k| k.def().repairs).count();
        let making = self.senses.houses.iter().filter_map(|h| h.b.making);
        let coming = queued + making.filter(|k| k.def().repairs).count();
        let cost = UnitKind::ENGINEER.def().cost.money;
        if spare > f64::from(cost)
            && !hurt.is_empty()
            && engineers.len() + coming < ENGINEERS
            && coming == 0
            && self.senses.done(BuildingKind::Barracks) > 0
        {
            self.economy.spent[1] += cost as f32;
            orders.push(Command::Make {
                owner,
                kind: UnitKind::ENGINEER,
                count: 1,
            });
        }
        let away = engineers
            .iter()
            .filter(|m| m.rests && m.at.distance(place) > REACH * 0.4);
        let away: Vec<Entity> = away.map(|m| m.id).collect();
        if !away.is_empty() {
            orders.push(Command::Go {
                units: away,
                goal: place,
                mode: Mode::Move,
            });
        }
        if engineers.iter().all(|m| m.at.distance(place) > REACH * 0.5) {
            return;
        }

        // Those who are worst off come first, as they are of no use at all.
        hurt.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut units = Vec::new();
        for (_, id) in hurt {
            bill += lacks(&id);
            if bill > spare {
                break;
            }
            units.push(id);
        }
        if !units.is_empty() {
            self.war.patients.extend(units.iter().map(|id| (*id, tick)));
            self.war.taken.extend(units.iter().copied());
            orders.push(Command::Go {
                units,
                goal: place,
                mode: Mode::Move,
            });
        }
    }
}
