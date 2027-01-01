//! Where the bases lie on a map for more than eight players. Up to eight have places of their own that were chosen by
//! hand (`maps`); beyond that they are spread over the ground that the style of the map leaves for them.

use super::relief;
use crate::same::{self, SameAngle};
use bevy::math::{Vec2, vec2};
use std::f32::consts::TAU;

/// How many places a map can be given.
pub const COUNTS: [usize; 7] = [2, 4, 8, 16, 32, 48, 64];
/// The least room between two bases in metres. A base with its pit is 435 m wide.
pub const APART: f32 = 490.0;
/// Bases closer to each other than this all lie the same way round, or their pits would meet.
pub const TIGHT: f32 = 620.0;
/// From the middle of a base to the edge of the map.
const EDGE: f32 = 330.0;

/// Eighths of a circle in the order in which they are taken: every other one is one half of it, every fourth one
/// a quarter. So teams that are dealt out one after the other stand together.
const TURNS: [usize; 8] = [0, 4, 2, 6, 1, 5, 3, 7];

/// The largest of `COUNTS` that is not more than this.
pub fn whole(room: usize) -> usize {
    let mut counts = COUNTS.iter().rev();
    counts.find(|c| **c <= room).copied().unwrap_or(COUNTS[0])
}

/// The least of `COUNTS`, from the usual eight on, that has a place for each of so many players.
pub fn enough(players: usize) -> usize {
    let mut counts = COUNTS.iter().filter(|c| **c >= 8);
    counts.find(|c| **c >= players).copied().unwrap_or(64)
}

/// Puts places that go round the map, or along it, into the order in which seats are taken.
pub fn dealt<T: Copy>(round: &[T]) -> Vec<T> {
    let share = round.len() / TURNS.len();
    (0..share * TURNS.len())
        .map(|i| round[TURNS[i % 8] * share + i / 8])
        .collect()
}

/// The same for places anywhere on a map of this size.
fn dealt_around(mut places: Vec<Vec2>, size: Vec2) -> Vec<Vec2> {
    let turn = |p: &Vec2| (*p - size * 0.5).same_to_angle().rem_euclid(TAU);
    places.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
    dealt(&places)
}

/// Rows of a square field with so many places. What is too much is left out at the corners or in the middle, so that
/// the field looks the same from all four sides.
fn rows(count: usize) -> usize {
    (count as f32).sqrt().ceil() as usize
}

/// Where the first one of so many in a row is, and how far it is from one to the next.
fn step_of(side: f32, count: usize) -> (f32, f32) {
    let edge = (side / count as f32 * 0.5).max(EDGE);
    (edge, (side - 2.0 * edge) / (count - 1).max(1) as f32)
}

pub fn field_room(side: f32, apart: f32) -> usize {
    let fits = |c: &&usize| step_of(side, rows(**c)).1 >= apart;
    COUNTS.iter().rev().find(fits).copied().unwrap_or(2)
}

pub fn field(side: f32, count: usize) -> Vec<Vec2> {
    let across = rows(count);
    let (edge, step) = step_of(side, across);
    let last = across - 1;
    let all = (0..across * across).map(|i| (i % across, i / across));
    let places = all.filter(|(x, y)| match across * across - count {
        0 => true,
        1 => (*x, *y) != (last / 2, last / 2),
        _ => !((*x == 0 || *x == last) && (*y == 0 || *y == last)),
    });
    let places = places.map(|(x, y)| edge + vec2(x as f32, y as f32) * step);
    dealt_around(places.collect(), Vec2::splat(side))
}

/// Between two rings, in eight sectors with the same places in each; the first one begins at `RING`'s first seat.
pub fn sectors(side: f32, count: usize) -> Vec<Vec2> {
    // Share of the side from the middle, and places beside each other.
    let rows: &[(f32, usize)] = match count / 8 {
        ..=2 => &[(0.30, 1), (0.43, 1)],
        3..=4 => &[(0.31, 2), (0.44, 2)],
        5..=6 => &[(0.30, 2), (0.375, 2), (0.45, 2)],
        _ => &[(0.29, 2), (0.37, 3), (0.45, 3)],
    };
    let mut round = Vec::new();
    for sector in 0..8 {
        for (far, beside) in rows {
            for i in 0..*beside {
                // They keep away from the edge of the sector, where the fjords are.
                let aside = ((i as f32 + 0.5) / *beside as f32 - 0.5) * 0.74;
                let turn = (sector as f32 + 0.5 + aside) / 8.0;
                round.push(side * 0.5 + same::from_angle(turn * TAU) * side * *far);
            }
        }
    }
    dealt(&round)
}

pub fn sector_room(side: f32) -> usize {
    match side {
        ..3000.0 => 4,
        ..6000.0 => 16,
        _ => 64,
    }
}

/// Columns on each coast of the strait, and rows in them.
fn coasts(side: f32, count: usize) -> (usize, usize) {
    let most = ((side - 2.0 * EDGE) / APART) as usize + 1;
    let columns = (count / 2).div_ceil(most).max(1);
    (columns, (count / 2).div_ceil(columns))
}

pub fn strait_room(side: f32) -> usize {
    if side < 3000.0 {
        return 4;
    }
    let deep = side * 0.31 - 60.0 - side * 0.03 - 480.0 - EDGE;
    let columns = (deep / APART).max(0.0) as usize + 1;
    let rows = ((side - 2.0 * EDGE) / APART) as usize + 1;
    whole(2 * columns * rows).max(8)
}

pub fn strait(side: f32, count: usize) -> Vec<Vec2> {
    let (columns, rows) = coasts(side, count);
    let (first, step) = step_of(side, rows);
    let place = |west: bool, i: usize| {
        let (row, column) = (i / columns, i % columns);
        // From the south up on one side and back down on the other, as one goes around.
        let row = if west { rows - 1 - row } else { row };
        let y = first + step * row as f32;
        let shore = relief::strait_shore(side, y, west);
        let away = 480.0 + column as f32 * APART;
        let x = if west { shore - away } else { shore + away };
        vec2(x.clamp(EDGE, side - EDGE), y)
    };
    let half = count / 2;
    let west = (0..half).map(|i| place(true, i));
    let round: Vec<Vec2> = west.chain((0..half).map(|i| place(false, i))).collect();
    dealt(&round)
}

pub fn valley_room(side: f32) -> usize {
    match side {
        ..3000.0 => 4,
        ..6000.0 => 32,
        _ => 64,
    }
}

/// Two or four rows on both sides of the river.
pub fn valley(side: f32, seed: u32, count: usize) -> Vec<Vec2> {
    let near = (side * 0.06).clamp(450.0, 1100.0);
    let far = near + (side * 0.06).clamp(550.0, 1500.0);
    let rows: &[f32] = if (count / 2) as f32 * TIGHT <= side {
        &[-near, near]
    } else {
        &[-far, -near, near, far]
    };
    let columns = count / rows.len();
    let (first, step) = step_of(side, columns);
    // Whoever is in the same part of the valley is beside each other.
    let place = |i: usize| {
        let x = first + step * (i / rows.len()) as f32;
        let y = relief::valley_line(side, seed, x) + rows[i % rows.len()];
        vec2(x, y.clamp(EDGE, side - EDGE))
    };
    let round: Vec<Vec2> = (0..count).map(place).collect();
    dealt(&round)
}

/// The south-western half of the isthmus, as shares of the side; the other half is the same turned around. Those
/// of the first eight are about where people begin on the map this is made after.
#[rustfmt::skip]
const ISTHMUS: [(f32, f32); 32] = [
    (0.21, 0.65), (0.39, 0.90), (0.07, 0.85), (0.41, 0.70), (0.18, 0.96), (0.06, 0.59), (0.36, 0.80), (0.37, 0.61),
    (0.13, 0.50), (0.30, 0.86), (0.12, 0.78), (0.46, 0.95), (0.29, 0.69), (0.11, 0.91), (0.43, 0.80), (0.04, 0.68),
    (0.24, 0.91), (0.14, 0.58), (0.30, 0.77), (0.04, 0.47), (0.47, 0.72), (0.12, 0.70), (0.36, 0.97), (0.17, 0.85),
    (0.24, 0.81), (0.45, 0.62), (0.04, 0.94), (0.08, 0.42), (0.28, 0.97), (0.05, 0.77), (0.30, 0.62), (0.46, 0.55),
];

pub fn isthmus(side: f32, count: usize) -> Vec<Vec2> {
    let mut half: Vec<Vec2> = ISTHMUS[..(count / 2).clamp(1, 32)]
        .iter()
        .map(|(x, y)| vec2(*x, *y))
        .collect();
    if half.len() >= 8 {
        // From the north-west to the south-east, in four parts.
        let turn = |p: &Vec2| (*p - 0.5).same_to_angle().rem_euclid(TAU);
        half.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
        let share = half.len() / 4;
        let parts = (0..half.len()).map(|i| half[[0, 2, 1, 3][i % 4] * share + i / 4]);
        half = parts.collect();
    }
    let both = half.into_iter().flat_map(|p| [p, 1.0 - p]);
    both.map(|p| p * side).collect()
}

/// The least distance between two of these places.
pub fn closest(places: &[Vec2]) -> f32 {
    let mut least = f32::MAX;
    for (i, a) in places.iter().enumerate() {
        for b in &places[i + 1..] {
            least = least.min(a.distance(*b));
        }
    }
    least
}
