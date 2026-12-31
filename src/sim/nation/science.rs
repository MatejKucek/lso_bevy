//! Science and research (`ScienceSystem`, `ResearchSystem`). Workers bring chips to the labs, which make science of
//! them; one thing at a time is researched, and what is to come next waits in a list.

use super::super::arms::Arms;
use super::super::base::Rules;
use super::super::buildings::BuildingKind;
use super::super::outcome::Outcome;
use super::super::sight::Sight;
use super::super::transport::Passenger;
use super::super::units::{Good, TICKS};
use super::super::{Building, Health, OWNERS, Unit};
use super::perks::{Perk, Regime, Stat};
use super::powers::Powers;
use super::{Job, Jobs, Nation, Nations, News};
use crate::nav::Nav;
use bevy::prelude::*;
use rayon::prelude::*;
use std::sync::atomic::Ordering::Relaxed;

/// Science from one chip, and the ticks a lab works on it.
pub const PER_CHIP: f32 = 6.0;
const CHIP_TICKS: u32 = 200;
/// Chips that stay in each store for factories and building sites; labs only get what is above it.
const CHIPS_KEPT: i32 = 30;

impl Nation {
    /// Puts it at the end of the plan, and before it whatever it needs.
    pub(super) fn plan(&mut self, perk: Perk) {
        if self.may_plan(perk) {
            let before = perk.before().into_iter().filter(|p| self.may_plan(*p));
            let list: Vec<Perk> = before.chain([perk]).collect();
            self.queue.extend(list);
        }
    }

    pub(super) fn forget(&mut self, perk: Perk) {
        if self.active == Some(perk) {
            self.science += perk.def().price;
            (self.active, self.worked) = (None, 0.0);
        }
        self.queue
            .retain(|p| *p != perk && !p.before().contains(&perk));
    }
}

/// One tick of all labs, and of what is researched.
pub fn study(
    nav: Res<Nav>,
    mut nations: ResMut<Nations>,
    mut powers: ResMut<Powers>,
    mut buildings: Query<(&mut Building, &mut Health), Without<Unit>>,
    mut units: Query<(&Unit, &mut Health), Without<Building>>,
    mut guests: Query<&mut Passenger>,
) {
    let nations = &mut *nations;
    if nav.tick.is_multiple_of(20) {
        let mut labs = [(0, 0); OWNERS];
        for (mut b, _) in &mut buildings {
            if b.kind != BuildingKind::ResearchLab || !b.done {
                continue;
            }
            let owner = b.owner as usize;
            let chips = &mut b.stock[Good::Chips as usize];
            let works = *chips > 0;
            if works && nav.tick.is_multiple_of(CHIP_TICKS) {
                *chips -= 1;
                nations.side[owner].science += PER_CHIP * powers.of(owner as u8, Stat::Science);
            }
            labs[owner] = (labs[owner].0 + 1, labs[owner].1 + u32::from(works));
        }
        for (owner, (all, busy)) in labs.into_iter().enumerate() {
            let each = PER_CHIP * powers.of(owner as u8, Stat::Science) * TICKS / CHIP_TICKS as f32;
            let nation = &mut nations.side[owner];
            (nation.labs, nation.income) = (all, busy as f32 * each);
        }
    }
    for owner in 0..OWNERS {
        let nation = &mut nations.side[owner];
        if nation.active.is_none()
            && let Some(next) = nation.queue.first().copied()
            && nation.science >= next.def().price
        {
            nation.queue.remove(0);
            nation.science -= next.def().price;
            (nation.active, nation.worked) = (Some(next), 0.0);
        }
        let perk = if let Some(perk) = nation.learned.pop() {
            perk
        } else {
            let Some(perk) = nation.active else { continue };
            nation.worked += 1.0 / powers.of(owner as u8, Stat::Research);
            if nation.worked < perk.def().ticks {
                continue;
            }
            (nation.active, nation.worked) = (None, 0.0);
            perk
        };
        nation.done |= perk.bit();
        nation.lean += perk.def().regime.way() * perk.def().push;
        nations.tell(owner as u8, News::Researched(perk));
        let before = powers.clone();
        powers.renew(owner, &nations.side[owner]);
        // Everybody keeps his share of the health.
        let owner = owner as u8;
        let after = &*powers;
        let rescale = |health: &mut Health, old: i32, new: i32| {
            if old != new && health.0 > 0 {
                health.0 = (i64::from(health.0) * i64::from(new) / i64::from(old)).max(1) as i32;
            }
        };
        for (unit, mut health) in units.iter_mut().filter(|u| u.0.owner == owner) {
            rescale(&mut health, before.health(*unit), after.health(*unit));
        }
        for mut guest in guests.iter_mut().filter(|g| g.unit.owner == owner) {
            let unit = guest.unit;
            rescale(&mut guest.health, before.health(unit), after.health(unit));
        }
        for (b, mut health) in buildings.iter_mut().filter(|b| b.0.owner == owner) {
            let (old, new) = (before.walls(b.kind, owner), after.walls(b.kind, owner));
            rescale(&mut health, old, new);
        }
    }
}

/// Ticks between two looks of the machine at its plan.
const EVERY: u32 = 400;

/// The old machine goes one way: the lowest steps of its regime first, then what is left of the others.
pub fn choose(
    nav: Res<Nav>,
    rules: Res<Rules>,
    outcome: Res<Outcome>,
    nations: Res<Nations>,
    mut jobs: ResMut<Jobs>,
) {
    const WAYS: [Regime; 4] = [
        Regime::Dictatorship,
        Regime::Communism,
        Regime::Capitalism,
        Regime::Anarchy,
    ];
    if !nav.tick.is_multiple_of(EVERY) {
        return;
    }
    for owner in (0..OWNERS).filter(|o| rules.is_old(*o)) {
        let nation = &nations.side[owner];
        let me = owner as u8;
        if nation.labs == 0 || nation.active.is_some() || !nation.queue.is_empty() {
            continue;
        }
        let own = WAYS[owner % WAYS.len()];
        // It makes no use of what only opens something, and keeps its own half of a choice open.
        let useful = |p: &Perk| {
            let def = p.def();
            let foreign = def.rival.is_some() && def.regime != own;
            nation.may_plan(*p) && def.allows.is_empty() && !foreign && def.lane as u8 != 7
        };
        let next = Perk::all()
            .filter(useful)
            .min_by_key(|p| (p.def().regime != own, p.def().tier, p.0));
        if let Some(perk) = next.filter(|_| outcome.is_in(me)) {
            jobs.0.push(Job::Research { owner: me, perk });
        }
    }
}

/// Tick in which a unit was last hurt; only kept while somebody can repair in the field.
#[derive(Component, Clone, Copy, Default, serde::Serialize)]
pub struct Rest(u32);

/// Ticks without a hit, and those between two repairs.
const UNHURT: u32 = 200;
const STEP: u32 = 20;

/// Units that have not been hurt for a while get their health back (`FieldRepairSystem`). It has to run while the
/// damage of this tick has not been taken off yet.
pub fn recover(
    nav: Res<Nav>,
    powers: Res<Powers>,
    sight: Res<Sight>,
    mut units: Query<(&Unit, &Arms, &mut Health, &mut Rest)>,
) {
    if !powers.repair {
        return;
    }
    let Some((unit, arms, mut health, mut rest)) = units.contiguous_iter_mut().unwrap().next()
    else {
        return;
    };
    let turn = nav.tick.is_multiple_of(STEP);
    let health = health.bypass_change_detection();
    let rest = rest.bypass_change_detection();
    let damage = &sight.damage[..unit.len()];
    (unit, arms, health, rest, damage)
        .into_par_iter()
        .with_min_len(4096)
        .for_each(|(unit, arms, health, rest, damage)| {
            if damage.load(Relaxed) > 0 {
                rest.0 = nav.tick;
            } else if turn && health.0 > 0 && nav.tick >= rest.0 + UNHURT {
                let share = powers.of(unit.owner, Stat::Repair);
                let full = arms.full_health(powers.health(*unit));
                if share > 0.0 && health.0 < full {
                    let more = full as f32 * share * STEP as f32 / TICKS;
                    health.0 = (health.0 + more.ceil() as i32).min(full);
                }
            }
        });
}

/// What a truck or a worker takes at once.
pub fn hold(powers: &Powers, unit: Unit) -> i32 {
    (unit.kind.def().carries as f32 * powers.of(unit.owner, Stat::Haul)).round() as i32
}

/// How much of a good has to stay where it is when a building like this asks for it.
pub fn kept(kind: BuildingKind, good: Good) -> i32 {
    if kind == BuildingKind::ResearchLab && good == Good::Chips {
        CHIPS_KEPT
    } else {
        0
    }
}
