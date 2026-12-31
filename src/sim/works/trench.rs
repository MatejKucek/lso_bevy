//! Trenches (`Trenches.cs`): people dig a line, and whoever is in a finished one takes half the damage. They are
//! no obstacle, and the land around them stays as it is.

use super::super::Owners;
use super::super::orders::Ordered;
use super::super::sight::Sight;
use super::super::travel::{Mode, Order, Route};
use super::super::units::DT;
use super::super::weapons::layer;
use super::super::work::Work;
use super::super::{Relations, Unit};
use super::garrison::Shelter;
use super::roads::{distance, gap, on_line};
use crate::nav::{Nav, NavMap};
use bevy::math::Vec2;
use bevy::prelude::*;

/// Half the width with the earth beside it, and of the inside.
pub const WIDE: f32 = 5.0;
const INSIDE: f32 = 1.7;
/// Seconds one person needs for a metre.
const EFFORT: f32 = 4.0;
const SHORTEST: f32 = 4.0;
const LONGEST: f32 = 400.0;
/// Ticks between two looks at who is in it.
const EVERY: u32 = 10;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub struct Trench {
    pub owner: u8,
    pub a: Vec2,
    pub b: Vec2,
    /// Seconds of work that have been put into it.
    work: f32,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Trenches(pub Vec<Trench>);

impl Trench {
    pub fn new(owner: u8, a: Vec2, b: Vec2) -> Self {
        Self {
            owner,
            a,
            b,
            work: 0.0,
        }
    }

    pub fn length(&self) -> f32 {
        self.a.distance(self.b)
    }

    /// Share that is dug.
    pub fn share(&self) -> f32 {
        (self.work / (self.length() * EFFORT)).min(1.0)
    }

    pub fn is_done(&self) -> bool {
        self.share() >= 1.0
    }

    pub fn distance(&self, p: Vec2) -> f32 {
        distance(self.a, self.b, p)
    }
}

/// Whether it can be dug there, and why not.
pub fn fits(map: &NavMap, others: &[Trench], line: &Trench) -> Result<(), &'static str> {
    let length = line.length();
    if !(SHORTEST..=LONGEST).contains(&length) {
        return Err(if length < SHORTEST {
            "too short"
        } else {
            "too long"
        });
    }
    // Trenches may meet at their ends.
    let ends = |t: &Trench| [t.a, t.b];
    let crossed = others.iter().any(|t| {
        let meet = ends(t)
            .iter()
            .any(|p| ends(line).iter().any(|q| p.distance(*q) < WIDE * 2.0));
        !meet && gap(ends(t), ends(line)) < WIDE * 2.0
    });
    if crossed {
        return Err("another trench is in the way");
    }
    let across = (line.b - line.a).perp() / length;
    for i in 0..=length as i32 {
        let middle = line.a.lerp(line.b, i as f32 / length);
        for j in [-WIDE, 0.0, WIDE] {
            let p = middle + across * j;
            if map.blocked(p) {
                return Err("something is in the way");
            }
            if map.on_road(p) {
                return Err("on a road");
            }
        }
    }
    Ok(())
}

/// Gives everybody who is on foot a place in it, side by side, in the order in which they stand now. Returns the
/// others.
pub fn line_up(
    map: &NavMap,
    units: &mut Query<Ordered>,
    workers: &mut Query<&mut Work>,
    who: &[Entity],
    line: &Trench,
) -> Vec<Entity> {
    let along = (line.b - line.a).normalize_or(Vec2::X);
    let mut people: Vec<(f32, Entity)> = Vec::new();
    let mut left = Vec::new();
    for id in who {
        match units.get(*id) {
            Ok((at, unit, ..)) if unit.kind.is_person() => {
                people.push(((at.0 - line.a).dot(along), *id));
            }
            Ok(_) => left.push(*id),
            Err(_) => {}
        }
    }
    people.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let length = line.length();
    // One per metre, further ones beside them.
    let row = (length as usize).max(1);
    let rows = people.len().div_ceil(row).max(1);
    for (i, (_, id)) in people.iter().enumerate() {
        let share = (i as f32 + 0.5) / people.len() as f32;
        let aside = ((i % rows) as f32 - (rows - 1) as f32 * 0.5) * 1.1;
        let place = line.a.lerp(line.b, share) + along.perp() * aside;
        let Ok((_, _, mut order, mut route, mut gun)) = units.get_mut(*id) else {
            continue;
        };
        *order = Order {
            mode: Mode::Move,
            goal: map.nearest_free(place, None, 8).unwrap_or(place),
            reach: 4.0,
        };
        *route = Route::NEW;
        gun.prey = None;
        if let Ok(mut work) = workers.get_mut(*id) {
            work.hold();
        }
    }
    left
}

/// Whoever stands in an unfinished trench digs, whoever is in a finished one is covered.
pub fn dig(
    nav: Res<Nav>,
    sight: Res<Sight>,
    relations: Res<Relations>,
    mut trenches: ResMut<Trenches>,
    mut units: Query<(&Unit, &Route, &mut Shelter)>,
) {
    const PIECE: f32 = 12.0;
    if trenches.0.is_empty() || !nav.tick.is_multiple_of(EVERY) {
        return;
    }
    let Some((unit, route, mut shelter)) = units.contiguous_iter_mut().unwrap().next() else {
        return;
    };
    let shelter = shelter.bypass_change_detection();
    // Whatever is built on one puts an end to it.
    trenches.0.retain(|t| {
        let steps = (t.length() / 2.0).ceil() as i32;
        !(0..=steps).any(|i| nav.map.blocked(t.a.lerp(t.b, i as f32 / steps as f32)))
    });
    for line in &mut trenches.0 {
        let length = line.length();
        let along = (line.b - line.a) / length;
        let done = line.is_done();
        let friends = relations.friends[line.owner as usize];
        let owners = if done { Owners::MAX } else { friends };
        let mut diggers = 0;
        let pieces = (length / PIECE).ceil().max(1.0) as i32;
        let size = length / pieces as f32;
        for i in 0..pieces {
            let middle = line.a + along * (i as f32 + 0.5) * size;
            let reach = size * 0.5 + INSIDE;
            sight.around(middle, reach, owners, layer::GROUND, |spot| {
                let row = spot.row as usize;
                let place = (spot.at - line.a).dot(along).clamp(0.0, length - 0.01);
                // Each belongs to one piece only.
                if (place / size) as i32 != i
                    || on_line(line.a, line.b, spot.at).distance(spot.at) > INSIDE
                    || !unit[row].kind.is_person()
                {
                    return;
                }
                if done {
                    shelter[row].covered = nav.tick + EVERY;
                } else if route[row].arrived {
                    diggers += 1;
                }
            });
        }
        line.work += diggers as f32 * EVERY as f32 * DT;
    }
}
