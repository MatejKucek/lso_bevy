//! Buildings side by side hand goods to each other without anybody carrying them (`Adjacency.cs`): a factory takes
//! what it needs from a store or a producer next to it, and a producer that is full puts what is too much there.

use super::super::Building;
use super::super::nation::science;
use super::super::units::Good;
use crate::nav::Nav;
use bevy::prelude::*;

/// Widest gap: a road with a metre on each side.
const GAP: f32 = 22.0;
/// Ticks between two exchanges. A producer has to have so much room left until the next one.
const EVERY: u32 = 20;
const RESERVE: i32 = 20;

/// They stand side by side.
pub fn touch(a: &Building, b: &Building) -> bool {
    let gap = (a.at - b.at).abs() - a.kind.def().half - b.kind.def().half;
    gap.max_element() <= GAP
}

pub fn exchange(nav: Res<Nav>, mut buildings: Query<&mut Building>) {
    if !nav.tick.is_multiple_of(EVERY) {
        return;
    }
    let mut all: Vec<Mut<Building>> = buildings
        .iter_mut()
        .filter(|b| b.done && b.kind.def().room != [0; 3])
        .collect();
    for i in 0..all.len() {
        for good in Good::ALL {
            let g = good as usize;
            let me = *all[i];
            // What is missing here comes from whoever has the most of it.
            let lacks = me.kind.wants(good) - me.stock[g];
            if lacks > 0 {
                let from = beside(&all, i, |b| {
                    let has = b.kind.stores() || b.kind.gives() == Some(good);
                    if has {
                        b.stock[g] - science::kept(me.kind, good)
                    } else {
                        0
                    }
                });
                if let Some((from, there)) = from {
                    let amount = lacks.min(there);
                    all[from].stock[g] -= amount;
                    all[i].stock[g] += amount;
                }
            }
            // What is too much goes into a store first, then to whoever needs it.
            let over = all[i].stock[g] - (me.kind.def().room[g] - RESERVE);
            if me.kind.gives() == Some(good) && over > 0 {
                let room = |b: &Building| b.kind.def().room[g] - b.stock[g];
                let to =
                    beside(&all, i, |b| if b.kind.stores() { room(b) } else { 0 }).or_else(|| {
                        beside(
                            &all,
                            i,
                            |b| if b.kind.wants(good) > 0 { room(b) } else { 0 },
                        )
                    });
                if let Some((to, room)) = to {
                    let amount = over.min(room);
                    all[i].stock[g] -= amount;
                    all[to].stock[g] += amount;
                }
            }
        }
    }
}

/// The neighbour of building `i` for which `worth` is highest, if that is more than nothing.
fn beside(
    all: &[Mut<Building>],
    i: usize,
    worth: impl Fn(&Building) -> i32,
) -> Option<(usize, i32)> {
    let me = &*all[i];
    (0..all.len())
        .filter(|j| *j != i && all[*j].owner == me.owner && touch(me, &all[*j]))
        .map(|j| (j, worth(&all[j])))
        .filter(|(_, worth)| *worth > 0)
        .max_by_key(|(j, worth)| (*worth, std::cmp::Reverse(*j)))
}
