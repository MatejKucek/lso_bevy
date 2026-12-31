//! Lines that units hold (`Fronts.cs`). A line may have bends; whoever does not fit into it stands in ranks behind
//! it. A gap is closed from behind, or the others spread out again.

use super::groups::Groups;
use super::orders::{Ordered, Party};
use super::travel::Mode;
use super::units::UnitKind;
use bevy::ecs::entity::{EntityHashMap, EntityHashSet};
use bevy::math::Vec2;
use bevy::prelude::*;
use std::sync::Arc;

#[derive(Clone, Debug, serde::Serialize)]
pub struct Front {
    pub owner: u8,
    /// The group that holds it, whose new units take part.
    pub group: Option<u8>,
    pub line: Arc<Vec<Vec2>>,
    /// The enemy is to the left of the line, as seen along it, or to the right with -1.
    pub side: f32,
    /// Who stands where, from the first rank to the last.
    pub posts: Arc<Vec<(Entity, Vec2)>>,
    /// Metres between two of them.
    pitch: f32,
    /// Those who have come since the posts were given out.
    fresh: Vec<Entity>,
    /// Tick from which the posts may be given out again.
    due: u32,
    /// Somebody is missing or has come.
    changed: bool,
}

#[derive(Resource, Default, Clone, serde::Serialize)]
pub struct Fronts {
    pub all: Vec<Front>,
}

/// Bends a line can have.
pub const MOST: usize = 64;
const EVERY: u32 = 10;
/// Ticks between two times the posts of a front are given out.
const PATIENCE: u32 = 30;
/// A rank is this many times as far behind the next as its men stand apart.
const DEPTH: f32 = 1.5;
/// Bodies above this radius stand in front of the smaller ones.
const BIG: f32 = 0.75;

/// Metres from one to the next, if this is the widest of them.
pub fn pitch(radius: f32) -> f32 {
    (2.0 * radius + 0.5).max(2.25)
}

fn length(line: &[Vec2]) -> f32 {
    line.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// To the left of the line at each of its corners.
fn normals(line: &[Vec2]) -> Vec<Vec2> {
    let left = |w: &[Vec2]| (w[1] - w[0]).perp().normalize_or_zero();
    let legs: Vec<Vec2> = line.windows(2).map(left).collect();
    (0..line.len())
        .map(|i| {
            let before = i.checked_sub(1).map(|i| legs[i]);
            let sum = before.unwrap_or_default() + legs.get(i).copied().unwrap_or_default();
            sum.normalize_or(before.or(legs.first().copied()).unwrap_or(Vec2::Y))
        })
        .collect()
}

/// Metres along the line to the point of it that is nearest to `p`, and on which side of it `p` is.
fn along(line: &[Vec2], p: Vec2) -> (f32, f32) {
    let mut best = (f32::MAX, 0.0, 0.0);
    let mut gone = 0.0;
    for leg in line.windows(2) {
        let way = leg[1] - leg[0];
        let t = ((p - leg[0]).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let far = p.distance_squared(leg[0] + way * t);
        if far < best.0 {
            best = (far, gone + way.length() * t, way.perp_dot(p - leg[0]));
        }
        gone += way.length();
    }
    (best.1, best.2)
}

/// The side of the line that is away from those who come from here.
pub fn side(line: &[Vec2], from: Vec2) -> f32 {
    if along(line, from).1 > 0.0 { -1.0 } else { 1.0 }
}

/// Posts for this many units, and how many of them stand in a full rank. The last rank spreads over the whole line.
pub fn posts(line: &[Vec2], side: f32, count: usize, pitch: f32) -> (Vec<Vec2>, usize) {
    let whole = length(line);
    let wide = (whole / pitch) as usize + 1;
    let normals = normals(line);
    let mut places = Vec::with_capacity(count);
    let mut rank = 0;
    while places.len() < count {
        let here = wide.min(count - places.len());
        let back = -side * rank as f32 * pitch * DEPTH;
        let (mut leg, mut before) = (0, 0.0);
        for i in 0..here {
            let far = match here {
                1 => whole * 0.5,
                _ => whole * i as f32 / (here - 1) as f32,
            };
            let mut long = line[leg].distance(line[leg + 1]);
            while leg + 2 < line.len() && before + long < far {
                before += long;
                leg += 1;
                long = line[leg].distance(line[leg + 1]);
            }
            let t = ((far - before) / long.max(1e-3)).clamp(0.0, 1.0);
            let out = normals[leg].lerp(normals[leg + 1], t).normalize_or_zero();
            places.push(line[leg].lerp(line[leg + 1], t) + out * back);
        }
        rank += 1;
    }
    (places, wide)
}

/// Leaves out the points of a line that are hardly beside the straight way.
pub fn straighten(line: &[Vec2], off: f32) -> Vec<Vec2> {
    let (Some(first), Some(last)) = (line.first(), line.last()) else {
        return Vec::new();
    };
    let way = *last - *first;
    let beside = |p: &Vec2| {
        let t = ((*p - *first).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
        p.distance(*first + way * t)
    };
    let farthest = (1..line.len().max(1) - 1)
        .map(|i| (i, beside(&line[i])))
        .max_by(|a, b| a.1.total_cmp(&b.1));
    match farthest {
        Some((i, far)) if far > off => {
            let mut all = straighten(&line[..=i], off);
            all.pop();
            all.extend(straighten(&line[i..], off));
            all
        }
        _ => vec![*first, *last],
    }
}

impl Fronts {
    /// These have got other orders, or have died.
    pub fn forget(&mut self, who: &[Entity]) {
        if self.all.is_empty() || who.is_empty() {
            return;
        }
        let who: EntityHashSet = who.iter().copied().collect();
        for front in &mut self.all {
            if front.posts.iter().any(|p| who.contains(&p.0)) {
                Arc::make_mut(&mut front.posts).retain(|p| !who.contains(&p.0));
                front.changed = true;
            }
            front.fresh.retain(|id| !who.contains(id));
        }
        self.all
            .retain(|f| !f.posts.is_empty() || !f.fresh.is_empty());
    }

    /// The units go and hold this line. They look away from where they come from.
    pub fn draw(
        &mut self,
        owner: u8,
        group: Option<u8>,
        line: Vec<Vec2>,
        who: &[Entity],
        units: &Query<Ordered>,
    ) {
        let (mut middle, mut widest) = (Vec2::ZERO, 0.0f32);
        let mut fresh = Vec::new();
        for id in who {
            if let Ok((at, unit, ..)) = units.get(*id)
                && !unit.kind.flies()
                && unit.owner == owner
            {
                middle += at.0;
                widest = widest.max(unit.kind.def().radius);
                fresh.push(*id);
            }
        }
        let mut line = line;
        line.truncate(MOST);
        line.dedup_by(|a, b| a.distance(*b) < 0.5);
        if fresh.is_empty() || line.len() < 2 {
            return;
        }
        let side = side(&line, middle / fresh.len() as f32);
        self.all.push(Front {
            owner,
            group,
            line: line.into(),
            side,
            posts: Arc::default(),
            pitch: pitch(widest),
            fresh,
            due: 0,
            changed: true,
        });
    }

    /// New units of this group stand in line with the others, if it holds one.
    pub fn join(&mut self, owner: u8, group: u8, who: &[Entity]) -> bool {
        let mut fronts = self.all.iter_mut();
        let front = fronts.find(|f| (f.owner, f.group) == (owner, Some(group)));
        if let Some(front) = front {
            front.fresh.extend(who);
            front.changed = true;
            return true;
        }
        false
    }
}

/// Closes the gaps.
pub fn hold(
    mut fronts: ResMut<Fronts>,
    groups: Res<Groups>,
    party: Party,
    mut units: Query<Ordered>,
) {
    if fronts.all.is_empty() {
        return;
    }
    let tick = party.tick();
    for front in &mut fronts.all {
        let looks = (tick + u32::from(front.owner)).is_multiple_of(EVERY);
        if looks || (front.changed && front.due <= tick) {
            if front.posts.iter().any(|p| !units.contains(p.0)) {
                Arc::make_mut(&mut front.posts).retain(|p| units.contains(p.0));
                front.changed = true;
            }
            // A group that has been taken apart holds nothing.
            let there = |n: &u8| groups.find(front.owner, *n).is_some();
            front.group = front.group.filter(there);
        }
        if front.changed && front.due <= tick {
            front.due = tick + PATIENCE;
            front.changed = false;
            let moved = man(front, &units);
            party.station(&mut units, &moved, Mode::Attack, front.pitch * 3.0);
        }
    }
    fronts
        .all
        .retain(|f| !f.posts.is_empty() || !f.fresh.is_empty());
}

/// Gives out the posts anew and says who has got another one. Those in the full ranks stay where they are; gaps
/// between them are filled by the nearest of those behind.
fn man(front: &mut Front, units: &Query<Ordered>) -> Vec<(Entity, Vec2)> {
    let known = |id: &Entity| {
        let (at, unit, ..) = units.get(*id).ok()?;
        Some((*id, at.0, unit.kind))
    };
    let old: EntityHashMap<Vec2> = front.posts.iter().copied().collect();
    let fresh: Vec<(Entity, Vec2, UnitKind)> =
        front.fresh.drain(..).filter_map(|e| known(&e)).collect();
    let count = old.len() + fresh.len();
    if count == 0 {
        front.posts = Arc::default();
        return Vec::new();
    }
    let widest = fresh.iter().map(|f| pitch(f.2.def().radius));
    let wider = widest.fold(front.pitch, f32::max);
    let again = wider > front.pitch || old.is_empty();
    front.pitch = wider;
    let (places, wide) = posts(&front.line, front.side, count, front.pitch);
    let full = count / wide * wide;
    let mut holders: Vec<Option<Entity>> = vec![None; count];
    let mut others: Vec<(Entity, Vec2, UnitKind)> = fresh;
    if again {
        others.extend(front.posts.iter().filter_map(|p| known(&p.0)));
        // Big bodies in front, and before all those who have the shortest way.
        let line = &front.line;
        let middle = line[line.len() / 2];
        others.sort_by(|a, b| {
            let small = |u: &(Entity, Vec2, UnitKind)| u.2.def().radius <= BIG;
            let far = |u: &(Entity, Vec2, UnitKind)| u.1.distance_squared(middle);
            small(a)
                .cmp(&small(b))
                .then(far(a).total_cmp(&far(b)))
                .then(a.0.cmp(&b.0))
        });
        for rank in 0..full / wide {
            let men = &mut others[rank * wide..(rank + 1) * wide];
            sort_along(line, men);
            for (i, man) in men.iter().enumerate() {
                holders[rank * wide + i] = Some(man.0);
            }
        }
        others.drain(..full);
    } else {
        // Both lists go from the first rank to the last.
        let mut next = 0;
        for (id, place) in front.posts.iter() {
            let near = |p: &Vec2| p.distance_squared(*place) < 0.01;
            if let Some(i) = places[next..full].iter().position(near) {
                holders[next + i] = Some(*id);
                next += i + 1;
            } else {
                others.extend(known(id));
            }
        }
        for i in 0..full {
            if holders[i].is_some() {
                continue;
            }
            let far = |u: &(Entity, Vec2, UnitKind)| u.1.distance_squared(places[i]);
            let nearest = (0..others.len()).min_by(|a, b| {
                let (a, b) = (&others[*a], &others[*b]);
                far(a).total_cmp(&far(b)).then(a.0.cmp(&b.0))
            });
            if let Some(n) = nearest {
                holders[i] = Some(others.swap_remove(n).0);
            }
        }
    }
    sort_along(&front.line, &mut others);
    for (i, man) in others.iter().enumerate() {
        holders[full + i] = Some(man.0);
    }
    let posts: Vec<(Entity, Vec2)> = holders
        .into_iter()
        .zip(places)
        .filter_map(|(id, place)| Some((id?, place)))
        .collect();
    let stays = |p: &(Entity, Vec2)| {
        let before = old.get(&p.0);
        before.is_some_and(|b| b.distance(p.1) < front.pitch * 0.3)
    };
    let moved = posts.iter().filter(|p| !stays(p)).copied().collect();
    front.posts = posts.into();
    moved
}

/// From one end of the line to the other, so that nobody crosses the way of the next.
fn sort_along(line: &[Vec2], men: &mut [(Entity, Vec2, UnitKind)]) {
    let mut keyed: Vec<(f32, (Entity, Vec2, UnitKind))> =
        men.iter().map(|m| (along(line, m.1).0, *m)).collect();
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0)));
    for (man, key) in men.iter_mut().zip(keyed) {
        *man = key.1;
    }
}
