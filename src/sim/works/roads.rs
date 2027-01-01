//! Roads: 20 m wide, for everybody. Whoever walks or drives on one is twice as fast, the search for ways prefers
//! them, and they cross water (`RoadTuning.cs`, `RoadEditing.cs`, `RoadNavRaster.cs`).
//!
//! A road is a list of straight pieces. The C# version keeps a graph of them and cuts them where they cross; here
//! the cells they cover are all anybody asks for, and those join by themselves.

use super::super::Land;
use super::super::economy::Side;
use super::super::terrain::Terrain;
use crate::nav::grid::{self, CELLS, CHUNK, Ground, NavMap, Shape};
use crate::same::SameAngle;
use bevy::math::{IVec2, Vec2};
use std::sync::Arc;

/// A straight piece of road from `a` to `b`.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub struct Road {
    pub a: Vec2,
    pub b: Vec2,
}

pub const HALF: f32 = 10.0;
/// Ends closer than this to another road join it.
const SNAP: f32 = 10.0;
/// Money per metre.
const PRICE: f32 = 0.08;
/// A bridge is this high above the water.
pub const DECK: f32 = 1.4;

impl Road {
    pub fn distance(&self, p: Vec2) -> f32 {
        distance(self.a, self.b, p)
    }

    pub fn bounds(&self) -> (Vec2, Vec2) {
        (self.a.min(self.b) - HALF, self.a.max(self.b) + HALF)
    }

    /// The paved band with its round ends.
    fn shapes(&self) -> [Shape; 3] {
        let way = self.b - self.a;
        [
            Shape::Box {
                middle: (self.a + self.b) * 0.5,
                half: Vec2::new(way.length() * 0.5, HALF),
                angle: way.same_to_angle(),
            },
            Shape::Circle {
                middle: self.a,
                radius: HALF,
            },
            Shape::Circle {
                middle: self.b,
                radius: HALF,
            },
        ]
    }
}

/// The place on the line from `a` to `b` that is nearest to `p`.
pub fn on_line(a: Vec2, b: Vec2, p: Vec2) -> Vec2 {
    let way = b - a;
    let share = (p - a).dot(way) / way.length_squared().max(1e-6);
    a + way * share.clamp(0.0, 1.0)
}

pub fn distance(a: Vec2, b: Vec2, p: Vec2) -> f32 {
    on_line(a, b, p).distance(p)
}

/// Two lines, and how close they come to each other.
pub fn gap(a: [Vec2; 2], b: [Vec2; 2]) -> f32 {
    let side = |line: [Vec2; 2], p: Vec2| (line[1] - line[0]).perp_dot(p - line[0]);
    let across = |a: [Vec2; 2], b: [Vec2; 2]| side(a, b[0]) * side(a, b[1]) < 0.0;
    if across(a, b) && across(b, a) {
        return 0.0;
    }
    let ends = [
        distance(a[0], a[1], b[0]),
        distance(a[0], a[1], b[1]),
        distance(b[0], b[1], a[0]),
        distance(b[0], b[1], a[1]),
    ];
    ends.into_iter().fold(f32::MAX, f32::min)
}

/// An end of a road near `p`, or else a place on one.
pub fn snap(roads: &[Road], p: Vec2) -> Vec2 {
    let nearest = |places: &mut dyn Iterator<Item = Vec2>| {
        places
            .filter(|q| q.distance(p) <= SNAP)
            .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
    };
    nearest(&mut roads.iter().flat_map(|r| [r.a, r.b]))
        .or_else(|| nearest(&mut roads.iter().map(|r| on_line(r.a, r.b, p))))
        .unwrap_or(p)
}

/// The pieces a road through these places has, or why it cannot be there.
pub fn plan(
    roads: &[Road],
    terrain: &Terrain,
    map: &NavMap,
    through: &[Vec2],
) -> Result<Vec<Road>, &'static str> {
    let places: Vec<Vec2> = through.iter().map(|p| snap(roads, *p)).collect();
    let pieces: Vec<Road> = places
        .windows(2)
        .filter(|w| w[0].distance(w[1]) >= 1.0)
        .map(|w| Road { a: w[0], b: w[1] })
        .collect();
    if pieces.is_empty() {
        return Err("too short");
    }
    for road in &pieces {
        let (min, max) = road.bounds();
        if min.min_element() < 0.0 || (map.size() - max).min_element() < 0.0 {
            return Err("off the map");
        }
        let way = road.b - road.a;
        let length = way.length();
        let (along, across) = (way / length, way.perp() / length);
        for i in 0..=(length / 2.0).ceil() as i32 {
            for j in -5..=5 {
                let p = road.a + along * (i as f32 * 2.0).min(length) + across * j as f32 * 1.96;
                // What is blocked is a building, a cliff or water, and only over the last one leads a bridge.
                if map.blocked(p) && terrain.height(p) >= 0.0 {
                    return Err(if terrain.is_level() || terrain.normal(p).y > 0.7 {
                        "something is in the way"
                    } else {
                        "too steep"
                    });
                }
            }
        }
    }
    Ok(pieces)
}

pub fn price(pieces: &[Road]) -> i32 {
    let length: f32 = pieces.iter().map(|r| r.a.distance(r.b)).sum();
    (length * PRICE).ceil() as i32
}

/// Builds the road at once, as the C# version does, and says which land has changed.
pub fn build(
    land: &mut Land,
    map: &NavMap,
    side: &mut Side,
    through: &[Vec2],
) -> Option<(Vec2, Vec2)> {
    let pieces = plan(&land.roads, &land.terrain, map, through).ok()?;
    if !side.pay(price(&pieces), 0) {
        return None;
    }
    let bounds = pieces
        .iter()
        .map(Road::bounds)
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
    Arc::make_mut(&mut land.roads).extend(pieces);
    bounds
}

/// Height of what a land unit stands on: the ground, or a bridge.
pub fn footing(terrain: &Terrain, map: Option<&NavMap>, p: Vec2) -> f32 {
    let height = terrain.height(p);
    if height < DECK && map.is_some_and(|m| m.on_road(p)) {
        DECK
    } else {
        height
    }
}

impl Land {
    /// Everything about the ground of a chunk that finding ways asks for.
    pub fn cells(&self, at: IVec2, shapes: &[Shape]) -> Ground {
        let lo = (at * CHUNK).as_vec2();
        let near =
            |(min, max): (Vec2, Vec2)| min.cmplt(lo + CHUNK as f32).all() && max.cmpgt(lo).all();
        let mut road = None;
        for r in self.roads.iter().filter(|r| near(r.bounds())) {
            r.shapes().iter().for_each(|s| s.stamp(at, &mut road));
        }
        let mut blocked;
        if let Some(road) = &road {
            // A bridge opens the water under it, but nothing that stands on the ground.
            blocked = self.terrain.ground(at, &[]);
            if let Some(blocked) = &mut blocked {
                for (b, r) in blocked.iter_mut().zip(road.iter()) {
                    *b &= !r;
                }
            }
            for shape in shapes.iter().filter(|s| near(s.bounds())) {
                shape.stamp(at, &mut blocked);
            }
        } else {
            blocked = self.terrain.ground(at, shapes);
        }
        let mut gate: Option<Box<[u8; CELLS]>> = None;
        for (_, shape, owner) in self.gates.iter().filter(|g| near(g.1.bounds())) {
            let mut bits = None;
            shape.stamp(at, &mut bits);
            let Some(bits) = bits else { continue };
            let gate = gate.get_or_insert_with(|| Box::new([0; CELLS]));
            for cell in (0..CELLS).filter(|c| grid::get(&bits, *c)) {
                gate[cell] = owner + 1;
            }
        }
        Ground {
            blocked,
            road,
            gate,
        }
    }

    /// Forgets the footprint of a building.
    pub fn take_away(&mut self, building: bevy::prelude::Entity) {
        self.built.retain(|b| b.0 != building);
        self.gates.retain(|b| b.0 != building);
    }
}
