//! Gates (`GateSystem.cs`, `GateNavRaster.cs`). Finding ways takes every gate for open, because one map serves all
//! sides. An enemy who comes to one is stopped there and shoots at it. That it opens and closes is only to be seen.

use super::super::fight::Gun;
use super::super::rounds::Target;
use super::super::sight::Sight;
use super::super::travel::{Mode, Order};
use super::super::units::DT;
use super::super::weapons::layer;
use super::super::{Building, Pos, Prev, Relations, Unit};
use crate::nav::Nav;
use bevy::prelude::*;
use rayon::prelude::*;

/// A friend this close to the middle opens it.
const OPENS: f32 = 24.0;
/// Ticks it stays open after the last one, and seconds it takes to open.
const STAYS: u32 = 20;
const TRAVEL: f32 = 1.2;
/// Enemies this close to it with nothing else to shoot at shoot at the gate.
const BREACH: f32 = 14.0;
/// Ticks between two looks around.
const EVERY: u32 = 5;

pub fn work(
    nav: Res<Nav>,
    sight: Res<Sight>,
    relations: Res<Relations>,
    mut buildings: Query<(Entity, &mut Building), Without<Unit>>,
    mut units: Query<(&Unit, &Order, &mut Gun)>,
) {
    let mut columns = units.contiguous_iter_mut().unwrap().next();
    for (id, mut b) in &mut buildings {
        if !b.kind.is_wall() {
            continue;
        }
        let gate = b.kind.is_gate();
        let every = if gate { EVERY } else { EVERY * 4 };
        let looks = (nav.tick + id.index_u32()).is_multiple_of(every);
        if gate {
            if looks {
                let friends = relations.friends[b.owner as usize];
                sight.around(b.at, OPENS, friends, layer::GROUND, |_| {
                    b.care.passed = nav.tick;
                });
            }
            let open = b.done && b.care.passed > 0 && nav.tick < b.care.passed + STAYS;
            let step = if open { DT / TRAVEL } else { -DT / TRAVEL };
            let now = (b.care.open + step).clamp(0.0, 1.0);
            if now != b.care.open {
                b.care.open = now;
            }
        }
        let Some((unit, order, gun)) = &mut columns else {
            continue;
        };
        if !looks {
            continue;
        }
        let gun = gun.bypass_change_detection();
        let reach = b.kind.def().half.x + BREACH;
        let enemies = relations.enemies(b.owner);
        sight.around(b.at, reach, enemies, layer::GROUND, |spot| {
            let row = spot.row as usize;
            let gun = &mut gun[row];
            // A plain wall is only in the way of those who attack; others may stand beside it in peace.
            if unit[row].kind.fights()
                && (gate || order[row].mode == Mode::Attack)
                && gun.prey.is_none()
                && gun.target().is_none()
                && !gun.hold
                && b.nearest(spot.at).distance(spot.at) < BREACH
            {
                gun.prey = Some(Target::Building(id));
            }
        });
    }
}

/// Whoever got into a foreign gate in this tick, by walking or by being pushed, is back where he was.
pub fn hold_back(
    nav: Res<Nav>,
    relations: Res<Relations>,
    mut units: Query<(&Unit, &Prev, &mut Pos)>,
) {
    if !nav.map.gated {
        return;
    }
    let Some((unit, before, mut at)) = units.contiguous_iter_mut().unwrap().next() else {
        return;
    };
    (unit, before, at.bypass_change_detection())
        .into_par_iter()
        .with_min_len(2048)
        .for_each(|(unit, before, at)| {
            let friends = relations.friends[unit.owner as usize];
            if before.0 != at.0 && unit.kind.walks() && nav.map.barred(before.0, at.0, friends) {
                at.0 = before.0;
            }
        });
}
