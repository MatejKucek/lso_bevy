//! Flow field of one chunk: for every cell the direction to the opening, or to the goal. Ports `PortalFlow.cs`.

use super::grid::{CELLS, CHUNK, Chunk, get, index};
use crate::same::{self, SameAngle};
use bevy::math::Vec2;
use std::f32::consts::TAU;
use std::sync::LazyLock;

/// No way from here.
pub const NONE: u8 = 255;

/// Cost of a step; on a road half of it.
const CARDINAL: u32 = 10;
const DIAGONAL: u32 = 14;
const FAR: u32 = u32::MAX;
/// Buckets of the queue. Costs in the queue at one time differ by less than this.
const RING: usize = 4096;

const STEPS: [(i32, i32); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

/// Where a chunk is left: over a border, or not at all because the goal is inside.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize)]
#[repr(u8)]
pub enum Side {
    Right,
    Left,
    Down,
    Up,
    Goal,
}

impl Side {
    pub fn outward(self) -> Vec2 {
        match self {
            Side::Right => Vec2::X,
            Side::Left => -Vec2::X,
            Side::Down => Vec2::Y,
            Side::Up => -Vec2::Y,
            Side::Goal => Vec2::ZERO,
        }
    }
}

/// What a flow field leads to. Coordinates are relative to the chunk.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize)]
pub struct Target {
    pub side: Side,
    /// Open cells of the border.
    pub lo: u8,
    pub hi: u8,
    /// Next corner of the route beyond the border, so that everybody crosses where it is shortest for him; or
    /// the goal cell.
    pub toward: (i16, i16),
}

pub struct Flow {
    pub dirs: Box<[u8; CELLS]>,
}

static DIRECTION: LazyLock<[Vec2; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        if i == NONE as usize {
            Vec2::ZERO
        } else {
            same::from_angle(i as f32 * TAU / 256.0)
        }
    })
});

pub fn decode(dir: u8) -> Vec2 {
    DIRECTION[dir as usize]
}

pub fn encode(way: Vec2) -> u8 {
    let turn = way.same_to_angle().rem_euclid(TAU) * (256.0 / TAU);
    match turn.round() as u32 & 255 {
        255 => 0,
        dir => dir as u8,
    }
}

/// Memory of a flood, used again for the next one.
pub struct Scratch {
    cost: Box<[u32; CELLS]>,
    ring: Vec<Vec<u16>>,
}

impl Default for Scratch {
    fn default() -> Self {
        Self {
            cost: Box::new([FAR; CELLS]),
            ring: vec![Vec::new(); RING],
        }
    }
}

pub fn flood(chunk: &Chunk, target: Target, scratch: &mut Scratch) -> Flow {
    let Scratch { cost, ring } = scratch;
    cost.fill(FAR);
    let mut waiting = 0usize;
    let toward = Vec2::new(f32::from(target.toward.0), f32::from(target.toward.1)) + 0.5;
    let border = |k: i32| match target.side {
        Side::Right => (CHUNK - 1, k),
        Side::Left => (0, k),
        Side::Down => (k, CHUNK - 1),
        Side::Up => (k, 0),
        Side::Goal => (i32::from(target.toward.0), i32::from(target.toward.1)),
    };
    let ends = if target.side == Side::Goal {
        0..1
    } else {
        i32::from(target.lo)..i32::from(target.hi)
    };
    let beyond = |x: i32, y: i32| Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(toward);
    let nearest = ends
        .clone()
        .map(|k| {
            let (x, y) = border(k);
            beyond(x, y)
        })
        .fold(f32::MAX, f32::min);
    for k in ends.clone() {
        let (x, y) = border(k);
        let cell = index(x, y);
        if chunk.blocked(cell) {
            continue;
        }
        cost[cell] = ((beyond(x, y) - nearest) * CARDINAL as f32) as u32;
        ring[cost[cell] as usize % RING].push(cell as u16);
        waiting += 1;
    }

    let road = chunk.road();
    let mut now = 0u32;
    while waiting > 0 {
        while let Some(cell) = ring[now as usize % RING].pop() {
            waiting -= 1;
            let cell = usize::from(cell);
            if cost[cell] != now {
                continue;
            }
            let (x, y) = (cell as i32 % CHUNK, cell as i32 / CHUNK);
            for (i, (dx, dy)) in STEPS.into_iter().enumerate() {
                let Some(next) = passable(chunk, x, y, dx, dy) else {
                    continue;
                };
                let mut step = if i < 4 { CARDINAL } else { DIAGONAL };
                if road.is_some_and(|r| get(r, next)) {
                    step /= 2;
                }
                let reached = now + step;
                if reached < cost[next] {
                    cost[next] = reached;
                    ring[reached as usize % RING].push(next as u16);
                    waiting += 1;
                }
            }
        }
        now += 1;
    }

    let mut dirs = Box::new([NONE; CELLS]);
    for y in 0..CHUNK {
        for x in 0..CHUNK {
            let cell = index(x, y);
            if cost[cell] != FAR {
                dirs[cell] = downhill(chunk, cost, x, y);
            }
        }
    }
    // Across the border itself, unless walking along it first is shorter.
    if target.side != Side::Goal {
        let outward = encode(target.side.outward());
        for k in ends {
            let (x, y) = border(k);
            let cell = index(x, y);
            if cost[cell] != FAR {
                dirs[cell] = outward;
            }
        }
    }
    Flow { dirs }
}

/// The neighbour cell, if one can step there without cutting a corner.
fn passable(chunk: &Chunk, x: i32, y: i32, dx: i32, dy: i32) -> Option<usize> {
    let (nx, ny) = (x + dx, y + dy);
    if !(0..CHUNK).contains(&nx) || !(0..CHUNK).contains(&ny) {
        return None;
    }
    let next = index(nx, ny);
    if chunk.blocked(next)
        || (dx != 0 && dy != 0 && (chunk.blocked(index(nx, y)) || chunk.blocked(index(x, ny))))
    {
        return None;
    }
    Some(next)
}

/// Blends all ways down into one direction, as long as the cell it points to really is lower.
fn downhill(chunk: &Chunk, cost: &[u32; CELLS], x: i32, y: i32) -> u8 {
    let here = cost[index(x, y)];
    let mut sum = Vec2::ZERO;
    let mut best = (0, NONE as usize);
    for (i, (dx, dy)) in STEPS.into_iter().enumerate() {
        let Some(next) = passable(chunk, x, y, dx, dy) else {
            continue;
        };
        let drop = here.saturating_sub(cost[next]);
        if drop == 0 {
            continue;
        }
        if drop > best.0 {
            best = (drop, i);
        }
        let share = drop as f32
            * if i < 4 {
                1.0
            } else {
                std::f32::consts::FRAC_1_SQRT_2
            };
        sum += Vec2::new(dx as f32, dy as f32) * share;
    }
    let Some(&(dx, dy)) = STEPS.get(best.1) else {
        return NONE;
    };
    if sum != Vec2::ZERO {
        let dir = encode(sum);
        let exact = decode(dir);
        let (sx, sy) = (
            (exact.x * 1.3).round() as i32,
            (exact.y * 1.3).round() as i32,
        );
        if passable(chunk, x, y, sx, sy).is_some_and(|next| cost[next] < here) {
            return dir;
        }
    }
    encode(Vec2::new(dx as f32, dy as f32))
}
