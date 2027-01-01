//! Walls are drawn as a line and stand as pieces of 8 m; where the line crosses a road it gets a gate
//! (`WallPlacement.cs`). Sandbags need nothing but money, every piece of concrete one steel.

use super::super::Building;
use super::super::buildings::BuildingKind;
use super::super::frame::Frame;
use super::super::orders::Ordered;
use super::super::terrain::Terrain;
use super::super::travel::Route;
use super::roads::{HALF, Road, gap};
use crate::nav::NavMap;
use crate::same::{self, SameAngle};
use bevy::math::Vec2;
use bevy::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub kind: BuildingKind,
    pub at: Vec2,
    pub yaw: f32,
}

const PIECE: f32 = 8.0;
const GATE: f32 = 32.0;
const MOST: usize = 256;
impl Tile {
    pub fn frame(&self) -> Frame {
        Frame {
            at: self.at,
            half: self.kind.def().half,
            angle: self.yaw,
        }
    }
}

/// A line that begins or ends this close to the end of an own wall goes on from there.
const SNAP: f32 = 6.0;
/// A road that is crossed flatter than 45° does not fit through a gate.
const FLATTEST: f32 = std::f32::consts::FRAC_1_SQRT_2;

fn snap<'a>(standing: impl Iterator<Item = &'a Building>, owner: u8, p: Vec2) -> Vec2 {
    standing
        .filter(|b| b.owner == owner && b.kind.is_wall())
        .flat_map(|b| {
            let out = same::from_angle(b.angle) * b.kind.def().half.x;
            [b.at - out, b.at + out]
        })
        .filter(|end| end.distance(p) <= SNAP)
        .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
        .unwrap_or(p)
}

/// The pieces of a line, or why it cannot be there.
pub fn plan<'a, I: Iterator<Item = &'a Building>>(
    map: &NavMap,
    terrain: &Terrain,
    roads: &[Road],
    standing: impl Fn() -> I,
    (kind, owner): (BuildingKind, u8),
    from: Vec2,
    to: Vec2,
) -> Result<Vec<Tile>, &'static str> {
    let from = snap(standing(), owner, from);
    let mut to = snap(standing(), owner, to);
    if from.distance(to) < 1.0 {
        to = from + Vec2::X * PIECE;
    }
    let along = (to - from).normalize();
    let yaw = along.same_to_angle();
    let length = from.distance(to);
    if length > MOST as f32 * PIECE {
        return Err("too long");
    }
    let mut tiles = Vec::new();
    if kind.is_gate() {
        tiles.push(Tile {
            kind,
            at: from + along * GATE * 0.5,
            yaw,
        });
    } else {
        let gates = crossings(roads, from, to)?;
        let gate = if kind == BuildingKind::ConcreteWall {
            BuildingKind::IronGate
        } else {
            BuildingKind::BoomBarrier
        };
        let mut done = 0.0;
        for middle in gates.iter().copied().chain([length + GATE * 0.5]) {
            let run = middle - GATE * 0.5 - done;
            // Pieces overlap a little rather than leave a gap.
            let count = (run / PIECE - 0.01).ceil().max(0.0) as usize;
            for i in 0..count {
                let middle = done + (i as f32 + 0.5) * run / count as f32;
                tiles.push(Tile {
                    kind,
                    at: from + along * middle,
                    yaw,
                });
            }
            done = middle + GATE * 0.5;
            if middle < length {
                tiles.push(Tile {
                    kind: gate,
                    at: from + along * middle,
                    yaw,
                });
            }
        }
    }
    for tile in &tiles {
        check(map, terrain, &standing, tile)?;
    }
    Ok(tiles)
}

/// Where along the line there are roads to be let through.
fn crossings(roads: &[Road], from: Vec2, to: Vec2) -> Result<Vec<f32>, &'static str> {
    let along = (to - from).normalize();
    let length = from.distance(to);
    let mut found: Vec<f32> = Vec::new();
    for road in roads {
        if gap([from, to], [road.a, road.b]) >= HALF {
            continue;
        }
        let way = (road.b - road.a).normalize();
        if along.dot(way).abs() > FLATTEST {
            return Err("crosses a road too flat");
        }
        let far = ((road.a - from).perp_dot(along) / along.perp_dot(way))
            .clamp(0.0, road.a.distance(road.b));
        let middle = (road.a + way * far - from).dot(along);
        // Two pieces of the same road meet here.
        if found.iter().any(|m| (m - middle).abs() < 6.0) {
            continue;
        }
        if middle < GATE * 0.5 || middle > length - GATE * 0.5 {
            return Err("a gate over the road needs 16 m on both sides");
        }
        if found.iter().any(|m| (m - middle).abs() < GATE) {
            return Err("two roads too close to each other");
        }
        found.push(middle);
    }
    found.sort_by(f32::total_cmp);
    Ok(found)
}

fn check<'a, I: Iterator<Item = &'a Building>>(
    map: &NavMap,
    terrain: &Terrain,
    standing: &impl Fn() -> I,
    tile: &Tile,
) -> Result<(), &'static str> {
    let along = same::from_angle(tile.yaw);
    let half = tile.kind.def().half.x as i32;
    let edge = (map.size() - tile.at).min(tile.at).min_element();
    if edge < half as f32 + 2.0 {
        return Err("off the map");
    }
    let near: Vec<&Building> = standing()
        .filter(|b| (b.at - tile.at).abs().max_element() < b.reach().max_element() + 20.0)
        .collect();
    let gate = |p: Vec2| {
        let mut gates = near.iter().filter(|b| b.kind.is_gate());
        gates.any(|b| b.nearest(p).distance_squared(p) < 0.25)
    };
    // Pieces of one line, and those of another that it goes on from, may touch.
    let wall = |p: Vec2| {
        let mut walls = near.iter().filter(|b| b.kind.is_wall());
        walls.any(|b| b.nearest(p).distance(p) < 2.0)
    };
    for i in 1 - half..half {
        let p = tile.at + along * i as f32;
        if terrain.height(p) < 0.0 {
            return Err("water");
        }
        if (map.blocked(p) && !wall(p)) || (map.gated && gate(p)) {
            return Err("something is in the way");
        }
    }
    if terrain.normal(tile.at).y < 0.75 {
        return Err("too steep");
    }
    if !tile.kind.is_gate()
        && [-2.0, 0.0, 2.0]
            .iter()
            .any(|i| map.on_road(tile.at + along * *i))
    {
        return Err("on a road");
    }
    Ok(())
}

/// Money and people for the whole line.
pub fn price(plan: &[Tile]) -> (i32, i32) {
    let costs = plan.iter().map(|t| &t.kind.def().cost);
    costs.fold((0, 0), |sum, c| (sum.0 + c.money, sum.1 + c.people))
}

pub fn bounds(plan: &[Tile]) -> (Vec2, Vec2) {
    plan.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), t| {
        let reach = t.kind.def().half.x + 1.0;
        (lo.min(t.at - reach), hi.max(t.at + reach))
    })
}

/// Whoever rests where the line goes up, or is on his way there, goes to the nearest free place.
pub fn clear(map: &NavMap, units: &mut Query<Ordered>, plan: &[Tile]) {
    let (lo, hi) = bounds(plan);
    let inside = |p: Vec2| {
        p.cmpgt(lo).all()
            && p.cmplt(hi).all()
            && map.blocked(p)
            && plan.iter().any(|t| t.frame().near(p).distance(p) < 1.5)
    };
    for (place, _, mut order, mut route, _) in units.iter_mut() {
        let rests = route.arrived && inside(place.0);
        if !rests && !inside(order.goal) {
            continue;
        }
        let from = if rests { place.0 } else { order.goal };
        if let Some(free) = map.nearest_free(from, map.region(place.0), 40) {
            order.goal = free;
            if route.arrived {
                *route = Route::REST;
            } else {
                *route = Route::NEW;
            }
        }
    }
}
