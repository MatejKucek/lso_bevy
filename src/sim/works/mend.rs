//! Repair (`Repair.cs`, `BuildingSelfRepairSystem.cs`), and tearing buildings down.

use super::super::arms::Arms;
use super::super::economy::{Economy, Side};
use super::super::nation::powers::Powers;
use super::super::sight::Sight;
use super::super::units::{Good, UnitKind};
use super::super::weapons::layer;
use super::super::{Building, Events, HEALTH_UNIT, Health, Land, Pos, Relations, Unit};
use crate::nav::Nav;
use crate::same;
use bevy::prelude::*;

/// Ticks without a hit after which a building begins to repair itself, by one health per tick.
const REST: u32 = 200;
const STEP: i32 = HEALTH_UNIT as i32;
/// An engineer repairs this much per tick for everything around him, at one money each, and looks around every
/// so many ticks.
const ENGINEER: i32 = 2;
pub const REACH: f32 = 120.0;
const EVERY: u32 = 4;
/// Share of the price one gets back for a finished building. The C# version gives nothing back.
const BACK: f64 = 0.5;

/// One tick of one worker at a building; false, if there is nothing to do or no money.
pub fn strike(b: &mut Building, health: &mut Health, full: i32, side: &mut Side) -> bool {
    if health.0 >= full {
        b.care.mend = false;
        return false;
    }
    if !side.pay(1, 0) {
        return false;
    }
    health.0 = (health.0 + STEP).min(full);
    true
}

pub fn recover(
    nav: Res<Nav>,
    sight: Res<Sight>,
    relations: Res<Relations>,
    powers: Res<Powers>,
    mut economy: ResMut<Economy>,
    mut buildings: Query<(&Building, &mut Health), Without<Unit>>,
    mut units: Query<(&Unit, &Pos, &Arms, &mut Health), Without<Building>>,
    mut engineers: Local<Option<Vec<bool>>>,
) {
    let full = |b: &Building| powers.walls(b.kind, b.owner);
    let mut damaged = false;
    for (b, mut health) in &mut buildings {
        if b.done && health.0 > 0 && health.0 < full(b) {
            damaged = true;
            if b.care.hurt == 0 || nav.tick >= b.care.hurt + REST {
                health.0 = (health.0 + STEP).min(full(b));
            }
        }
    }
    if !nav.tick.is_multiple_of(EVERY) {
        return;
    }
    let engineers = engineers.get_or_insert_with(|| {
        UnitKind::all()
            .map(|k| k.def().repairs)
            .collect::<Vec<bool>>()
    });
    let Some((unit, at, arms, mut health)) = units.contiguous_iter_mut().unwrap().next() else {
        return;
    };
    let health = health.bypass_change_detection();
    let amount = ENGINEER * EVERY as i32;
    let repairs = |kind: UnitKind| {
        let known = engineers.get(kind.index()).copied();
        known.unwrap_or_else(|| kind.def().repairs)
    };
    for row in (0..unit.len()).filter(|r| repairs(unit[*r].kind)) {
        let owner = unit[row].owner;
        let friends = relations.friends[owner as usize];
        let side = &mut economy.side[owner as usize];
        let mut heal = |health: &mut i32, most: i32| {
            let lacks = (most - *health).max(0);
            let units = (lacks + STEP - 1) / STEP;
            if units > 0 && side.pay(units.min(amount), 0) {
                *health = (*health + amount * STEP).min(most);
            }
        };
        let layers = layer::GROUND | layer::SURFACE;
        sight.around(at[row].0, REACH, friends, layers, |spot| {
            let other = spot.row as usize;
            let kind = unit[other].kind;
            // The dead are removed at the end of the tick, nobody brings them back.
            if !kind.is_person() && health[other].0 > 0 {
                let full = arms[other].full_health(powers.health(unit[other]));
                heal(&mut health[other].0, full);
            }
        });
        if damaged {
            for (b, mut health) in &mut buildings {
                let close = b.nearest(at[row].0).distance(at[row].0) <= REACH;
                let alive = b.done && health.0 > 0;
                if alive && close && friends >> b.owner & 1 != 0 && health.0 < full(b) {
                    heal(&mut health.0, full(b));
                }
            }
        }
    }
}

/// All buildings and sites.
pub type Standing<'w, 's> =
    Query<'w, 's, (Entity, &'static mut Building, &'static Health), Without<Unit>>;

/// The building, and with `line` all walls that hang together with it.
pub fn to_tear_down(buildings: &Standing, owner: u8, first: Entity, line: bool) -> Vec<Entity> {
    let Ok((_, b, _)) = buildings.get(first) else {
        return Vec::new();
    };
    if b.owner != owner {
        return Vec::new();
    }
    if !line || !b.kind.is_wall() {
        return vec![first];
    }
    let mut walls: Vec<(Entity, Building)> = buildings
        .iter()
        .filter(|(id, b, _)| *id != first && b.owner == owner && b.kind.is_wall())
        .map(|(id, b, _)| (id, *b))
        .collect();
    let mut found = vec![(first, *b)];
    let mut next = 0;
    while next < found.len() {
        let me = found[next].1;
        let out = same::from_angle(me.angle) * me.kind.def().half.x;
        walls.retain(|(id, b)| {
            let other = same::from_angle(b.angle) * b.kind.def().half.x;
            let touches = [me.at - out, me.at + out]
                .iter()
                .any(|p| b.nearest(*p).distance(*p) < 1.5)
                || [b.at - other, b.at + other]
                    .iter()
                    .any(|p| me.nearest(*p).distance(*p) < 1.5);
            if touches {
                found.push((*id, *b));
            }
            !touches
        });
        next += 1;
    }
    found.into_iter().map(|f| f.0).collect()
}

/// Takes a building away. Half of what it cost comes back, all of it for a site, and the goods go to the next
/// stores.
pub fn tear_down(
    id: Entity,
    commands: &mut Commands,
    land: &mut Land,
    nav: &mut Nav,
    economy: &mut Economy,
    events: &mut Events,
    buildings: &mut Standing,
    powers: &Powers,
) {
    // Whoever orders it twice in a tick gets the money once.
    let stands = land.built.iter().any(|b| b.0 == id) || land.gates.iter().any(|b| b.0 == id);
    let Some(b) = buildings.get(id).ok().map(|b| *b.1).filter(|_| stands) else {
        return;
    };
    let cost = &b.kind.def().cost;
    // What it would cost today.
    let (money, people) = powers.price(b.owner, cost.money, cost.people);
    let side = &mut economy.side[b.owner as usize];
    let share = if b.done { BACK } else { 1.0 };
    side.money += f64::from(money) * share;
    side.people += f64::from(people);
    let mut goods = b.stock;
    if b.done {
        for (have, good) in goods.iter_mut().zip(cost.goods) {
            *have += (f64::from(good) * BACK) as i32;
        }
        if let Some(kind) = b.making {
            let cost = &kind.def().cost;
            let (money, people) = powers.price(b.owner, cost.money, cost.people);
            side.money += f64::from(money);
            side.people += f64::from(people);
            (0..3).for_each(|g| goods[g] += cost.goods[g]);
        }
    }
    let mut stores: Vec<(f32, Entity)> = buildings
        .iter()
        .filter(|(other, s, _)| *other != id && s.owner == b.owner && s.done && s.kind.stores())
        .map(|(other, s, _)| (s.at.distance_squared(b.at), other))
        .collect();
    stores.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (_, store) in stores {
        let Ok((_, mut s, _)) = buildings.get_mut(store) else {
            continue;
        };
        for g in Good::ALL.map(|g| g as usize) {
            let amount = goods[g].min(s.kind.def().room[g] - s.stock[g]).max(0);
            s.stock[g] += amount;
            goods[g] -= amount;
        }
    }
    commands.entity(id).despawn();
    land.take_away(id);
    if b.roofed {
        land.roof(&b, false);
    }
    land.changed(nav, b.at - b.reach(), b.at + b.reach());
    if b.done {
        events.collapses.push(b);
    }
}
