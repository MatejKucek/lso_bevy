//! Makes the land of a map out of its number (`Render/Terrain/Gen/*.cs`, `RandomMapTerrain*.cs`): large forms, then
//! rain that cuts valleys and slopes that slide, rivers, level ground for the bases and ways between them, and in the
//! end the small things that the coarse grid cannot hold.
//!
//! Every step only reads what the step before has left, so the same number gives the same land on every machine.

use crate::same::{self, Same, SameAngle};
use super::city::towns;
use super::earth::{self, Earth};
use super::states;
use super::kept::Kept;
use super::maps::{Choice, Clime, Style};
use super::terrain::{COVER, Cover, Layers, Terrain, layers, ridges, smooth};
use bevy::math::{IVec2, Vec2, Vec3, ivec2, vec2};
use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::f32::consts::TAU;
use std::sync::Arc;
use std::time::Instant;

/// Steepest way that is made for everybody, and the slope at which loose stones slide.
const WAY: f32 = 0.4;
const SLIDES: f32 = 1.43;
/// Bed of a river, and of the places where one can cross it.
pub(super) const BED: f32 = -2.4;
pub(super) const SHALLOW: f32 = -0.3;
/// Radius of the level ground of a base, and where the land is as it was again.
const COURT: f32 = 290.0;
const AROUND: f32 = 640.0;

/// Makes the land of a map. What takes the most time is taken from `kept`, if it is there, and is put there if not.
pub fn make(choice: &Choice, seed: u32, bases: &[Vec2], kept: Option<&Kept>) -> Terrain {
    if let Some((grids, cover)) = kept.and_then(|kept| again(choice, kept)) {
        let mut land = fine(choice, seed, &grids);
        land.cover = Arc::new(cover);
        return land;
    }
    let start = Instant::now();
    let form = Form::new(choice, seed, bases);
    let grids = coarse(choice, seed, bases, &form);
    let mut took = start.elapsed();
    let land = fine(choice, seed, &grids);
    let start = Instant::now();
    let land = with_forest(land, choice, seed, &open(&form, bases));
    took += start.elapsed();
    if let Some(kept) = kept {
        let [heights, calm] = grids.each_ref().map(|g| bytemuck::cast_slice(&g.heights));
        let Cover { forest, clime, .. } = &*land.cover;
        kept.write(&[heights, calm, forest, clime.as_flattened()], took);
    }
    land
}

/// The grids and the woods of a land that has been made before.
fn again(choice: &Choice, kept: &Kept) -> Option<([Grid; 2], Cover)> {
    let [heights, calm, forest, clime] = kept.read()?;
    let cell = cell(choice);
    let [side, rows] = Grid::sides(choice.extent(), cell);
    let grids = [heights, calm].map(|bytes| Grid {
        side,
        rows,
        cell,
        heights: bytemuck::pod_collect_to_vec(&bytes),
    });
    let cover = Cover {
        across: (choice.extent() / COVER).as_ivec2(),
        forest,
        clime: bytemuck::pod_collect_to_vec(&clime),
    };
    let whole = |grid: &Grid| grid.heights.len() == side * rows;
    grids.iter().all(whole).then_some((grids, cover))
}

/// Water and stones are followed on a grid that keeps the work bearable on the largest maps.
fn cell(choice: &Choice) -> f32 {
    match choice.extent().element_product().sqrt() as i32 / 1024 {
        ..=16 => 16.0,
        17..=64 => 32.0,
        _ => 64.0,
    }
}

/// On these, only every other height both ways is worked out.
fn is_huge(choice: &Choice) -> bool {
    choice.size > 64
}

/// The land on a coarse grid, with its valleys, rivers, courts and ways; and how calm it is in each place, so that
/// nothing small makes it rough again there.
fn coarse(choice: &Choice, seed: u32, bases: &[Vec2], form: &Form) -> [Grid; 2] {
    let size = choice.extent();
    let cell = cell(choice);
    let plains =
        (form.style == Style::Plains).then(|| Terrain::hills(choice.chunks(), bases, 0.0, seed));
    let mut grid = Grid::new(size, cell, |p| match &plains {
        Some(height) => height(p),
        None => form.height(p),
    });
    let mut flow = grid.coarse();
    let before = flow.heights.clone();
    let huge = is_huge(choice);
    let rounds = match choice.size {
        ..=8 => 45,
        _ if huge => 15,
        _ => 30,
    };
    let courses = rain(&mut flow, rounds, form.cuts);
    flow.heights
        .iter_mut()
        .zip(&before)
        .for_each(|(h, old)| *h -= old);
    let middle = size * 0.5;
    grid.map(|p, h| {
        if h <= 0.0 {
            return h;
        }
        let cut = if form.style == Style::Quad {
            // Water knows no quarters, so each gets the mean of all four.
            let mut d = p - middle;
            let four = (0..4).map(|_| {
                d = d.perp();
                flow.at(middle + d)
            });
            four.sum::<f32>() * 0.25
        } else if form.style == Style::Isthmus {
            (flow.at(p) + flow.at(size - p)) * 0.5
        } else {
            flow.at(p)
        };
        (h + cut).max(0.5)
    });
    slide(&mut grid, 20);
    let mut calm = Grid::new(size, cell, |_| 0.0);
    if form.rivers {
        rivers(&mut grid, &flow, &courses);
    }
    for base in bases {
        court(&mut grid, &mut calm, *base);
    }
    for (middle, radius) in &form.towns {
        flatten(&mut grid, &mut calm, *middle, *radius, radius * 1.5, 0.85);
    }
    if form.style == Style::World {
        // By land only on the same continent.
        let seats = choice.seats(seed);
        let starts = earth::starts(seats.len());
        for land in [states::AMERICA, states::OLD_WORLD] {
            let on = |seat: usize| starts[seat].land == land;
            let there = |b: &&Vec2| (0..seats.len()).any(|i| on(i) && seats[i] == **b);
            let bases: Vec<Vec2> = bases.iter().filter(there).copied().collect();
            connect(&mut grid, &mut calm, &bases);
        }
    } else if !choice.map().by_sea {
        connect(&mut grid, &mut calm, bases);
    }
    [grid, calm]
}

/// All heights of the land, with the small things that the grid cannot hold.
fn fine(choice: &Choice, seed: u32, [grid, calm]: &[Grid; 2]) -> Terrain {
    let dunes = choice.clime == Clime::Desert && choice.map().style != Style::World;
    let height = |p: Vec2, last: &mut _, fine: &mut Layers<3>| {
        let h = grid.smooth_at(p, last);
        // Nobody sees the ground of the deep sea.
        if h < HIDDEN {
            return h;
        }
        let slope = grid.slope(p);
        let still = 1.0 - calm.at(p);
        // The finest forms: rough on the slopes, hardly anything where one builds.
        let rough = (0.5 + 5.0 * smooth(0.12, 0.7, slope)) * still;
        let rough = rough * smooth(0.5, 5.0, h.abs()) * smooth(HIDDEN, HIDDEN + 6.0, h);
        let h = h + fine.at(p / 47.0) * rough;
        if !dunes || h < 4.0 {
            return h;
        }
        // Long waves of sand across the wind, in some places only.
        let sway = layers(p / 420.0, 3, seed.wrapping_add(940));
        let there = smooth(0.0, 0.3, layers(p / 1300.0, 2, seed.wrapping_add(950)));
        let wave = (p.dot(vec2(0.8, 0.6)) / 58.0 + sway * 7.0).same_sin() * 0.5 + 0.5;
        h + wave * wave * 7.0 * there * still * smooth(0.45, 0.2, slope) * smooth(4.0, 9.0, h)
    };
    Terrain::from_pieces(choice.chunks(), is_huge(choice), || {
        let mut last = (IVec2::MIN, [[0.0; 4]; 4]);
        let mut fine = Layers::new(seed.wrapping_add(900));
        let height = &height;
        move |p| height(p, &mut last, &mut fine)
    })
}

/// Places around which no wood grows.
fn open(form: &Form, bases: &[Vec2]) -> Vec<Vec2> {
    // Woods keep as far from a town as from a base.
    let mut open: Vec<Vec2> = bases.to_vec();
    for (middle, radius) in &form.towns {
        let ring =
            (0..8).map(|i| same::from_angle(i as f32 / 8.0 * TAU) * (radius - 200.0).max(0.0));
        open.extend(ring.map(|way| *middle + way));
        open.push(*middle);
    }
    open
}

/// Heights of `count.x` × `count.y` places all over the map, as they are before rain and rivers. It takes no time, so
/// that one can look at a map before it is made.
pub fn sketch(choice: &Choice, seed: u32, bases: &[Vec2], count: IVec2) -> Vec<f32> {
    let step = choice.extent() / count.as_vec2();
    let place = |i: i32| (ivec2(i % count.x, i / count.x).as_vec2() + 0.5) * step;
    let all = (0..count.element_product()).into_par_iter();
    if choice.map().style == Style::Plains {
        let height = Terrain::hills(choice.chunks(), bases, 0.0, seed);
        return all.map(|i| height(place(i))).collect();
    }
    let form = Form::new(choice, seed, bases);
    all.map(|i| form.height(place(i))).collect()
}

/// The climate at the same places as those of `sketch`.
pub fn climes(choice: &Choice, seed: u32, count: IVec2) -> Vec<Vec3> {
    let all = (0..count.element_product()).into_par_iter();
    if choice.map().style != Style::World {
        let one = choice.clime.numbers().0;
        return all.map(|_| one).collect();
    }
    let earth = Earth::new(choice.extent(), seed, choice.most_players());
    let step = choice.extent() / count.as_vec2();
    all.map(|i| {
        let c = ivec2(i % count.x, i / count.x);
        earth.clime((c.as_vec2() + 0.5) * step).0
    })
    .collect()
}

/// Grid of numbers over the whole map, in metres.
struct Grid {
    /// Places in a row, and rows.
    side: usize,
    rows: usize,
    cell: f32,
    heights: Vec<f32>,
}

impl Grid {
    /// Places in a row, and rows, of a grid over a map of this size.
    fn sides(size: Vec2, cell: f32) -> [usize; 2] {
        (size / cell).to_array().map(|s| s as usize + 1)
    }

    fn new(size: Vec2, cell: f32, value: impl Fn(Vec2) -> f32 + Sync) -> Self {
        let [side, rows] = Self::sides(size, cell);
        let mut grid = Self {
            side,
            rows,
            cell,
            heights: vec![0.0; side * rows],
        };
        grid.map(|p, _| value(p));
        grid
    }

    /// Gives every place a new value.
    fn map(&mut self, value: impl Fn(Vec2, f32) -> f32 + Sync) {
        let (side, cell) = (self.side, self.cell);
        let rows = self.heights.par_chunks_mut(side).enumerate();
        rows.for_each(|(y, row)| {
            for (x, h) in row.iter_mut().enumerate() {
                *h = value(vec2(x as f32, y as f32) * cell, *h);
            }
        });
    }

    /// Every other place of it.
    fn coarse(&self) -> Self {
        let (side, rows) = (self.side / 2 + 1, self.rows / 2 + 1);
        Self {
            side,
            rows,
            cell: self.cell * 2.0,
            heights: (0..side * rows)
                .map(|i| self.heights[i / side * 2 * self.side + i % side * 2])
                .collect(),
        }
    }

    fn place(&self, i: usize) -> Vec2 {
        vec2((i % self.side) as f32, (i / self.side) as f32) * self.cell
    }

    fn get(&self, at: IVec2) -> f32 {
        let last = ivec2(self.side as i32 - 1, self.rows as i32 - 1);
        let at = at.clamp(IVec2::ZERO, last);
        self.heights[at.y as usize * self.side + at.x as usize]
    }

    fn split(&self, p: Vec2) -> (IVec2, Vec2) {
        let last = vec2(self.side as f32, self.rows as f32) - 1.001;
        let q = (p / self.cell).clamp(Vec2::ZERO, last);
        (q.as_ivec2(), q.fract())
    }

    /// Straight between the four places around it.
    fn at(&self, p: Vec2) -> f32 {
        let (c, f) = self.split(p);
        let row = |y: i32| {
            let (a, b) = (self.get(c + ivec2(0, y)), self.get(c + ivec2(1, y)));
            a + (b - a) * f.x
        };
        let (a, b) = (row(0), row(1));
        a + (b - a) * f.y
    }

    /// Without corners, through all the given heights. `last` are those around the last place, which mostly are the
    /// same again.
    fn smooth_at(&self, p: Vec2, last: &mut (IVec2, [[f32; 4]; 4])) -> f32 {
        let (c, f) = self.split(p);
        if last.0 != c {
            let row = |y| std::array::from_fn(|x| self.get(c + ivec2(x as i32 - 1, y as i32 - 1)));
            *last = (c, std::array::from_fn(row));
        }
        let curve = |v: [f32; 4], t: f32| {
            let [a, b, c, d] = v;
            b + 0.5
                * t
                * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
        };
        curve(last.1.map(|row| curve(row, f.x)), f.y)
    }

    fn slope(&self, p: Vec2) -> f32 {
        let (c, _) = self.split(p);
        let across = self.get(c + IVec2::X) - self.get(c);
        let down = self.get(c + IVec2::Y) - self.get(c);
        vec2(across, down).length() / self.cell
    }

    /// The places within `reach` of `p` and how far away each is.
    fn around(&self, p: Vec2, reach: f32) -> impl Iterator<Item = (usize, f32)> + use<> {
        let (side, cell) = (self.side, self.cell);
        let last = vec2(self.side as f32, self.rows as f32) - 1.0;
        let lo = ((p - reach) / cell)
            .ceil()
            .clamp(Vec2::ZERO, last)
            .as_uvec2();
        let hi = ((p + reach) / cell)
            .floor()
            .clamp(Vec2::ZERO, last)
            .as_uvec2();
        (lo.y..=hi.y).flat_map(move |y| {
            (lo.x..=hi.x).filter_map(move |x| {
                let away = p.distance(vec2(x as f32, y as f32) * cell);
                (away <= reach).then_some((y as usize * side + x as usize, away))
            })
        })
    }
}

/// Below this the sea hides its ground.
const HIDDEN: f32 = -24.0;
/// How far from the middle the bases of the maps that are round lie, as a share of the side.
pub const RING: f32 = 0.37;
/// Between the middles of two islands, if there are more than eight.
pub const ISLE: f32 = 1150.0;
/// Radius of the smallest island on which a base has room.
const LEAST_ISLE: f32 = 430.0;

/// A line on which the land stays open.
pub(super) struct Lane {
    line: Vec<Vec2>,
    lo: Vec2,
    hi: Vec2,
}

impl Lane {
    pub(super) fn new(line: Vec<Vec2>) -> Self {
        let lo = line.iter().fold(Vec2::MAX, |a, b| a.min(*b));
        let hi = line.iter().fold(Vec2::MIN, |a, b| a.max(*b));
        Self { line, lo, hi }
    }
}

/// How far the nearest of them is, if that is less than `most`. There can be many, but only few are near.
pub(super) fn nearest_lane(lanes: &[Lane], p: Vec2, most: f32) -> f32 {
    lanes.iter().fold(most, |least, lane| {
        if p.distance_squared(p.clamp(lane.lo, lane.hi)) >= least * least {
            least
        } else {
            least.min(distance_to_line(p, &lane.line))
        }
    })
}

/// The large forms of one map.
struct Form<'a> {
    style: Style,
    /// The longer side, and both.
    side: f32,
    size: Vec2,
    seed: u32,
    earth: Option<Earth>,
    bases: &'a [Vec2],
    /// Middle and radius of each.
    towns: Vec<(Vec2, f32)>,
    /// Lines from each base to the middle that stay open.
    lanes: Vec<Lane>,
    /// The middle of each island and its radius, and the radius of the volcano.
    isles: Vec<(Vec2, f32)>,
    peak: f32,
    /// Below this the first layer is water, and above that there can be mountains.
    sea: f32,
    peaks: f32,
    hills: f32,
    /// How deep the rain cuts.
    cuts: f32,
    rivers: bool,
}

/// Where the coast of the strait is in this row.
pub fn strait_shore(side: f32, y: f32, west: bool) -> f32 {
    let wave = |y: f32| (y / 310.0).same_sin() * 60.0 + (y / 797.0 + 1.0).same_sin() * 0.03 * side;
    let share = if side < 3000.0 { 0.38 } else { 0.31 };
    if west {
        side * share + wave(y)
    } else {
        side * (1.0 - share) + wave(y + 900.0)
    }
}

/// Middle of the valley at this place, going from left to right.
pub fn valley_line(side: f32, seed: u32, x: f32) -> f32 {
    let turn = x / side * TAU;
    let start = (seed % 97) as f32;
    side * (0.5 + 0.09 * (turn * 0.9 + start).same_sin() + 0.03 * (turn * 2.3 + start * 2.0).same_sin())
}

fn distance_to_line(p: Vec2, line: &[Vec2]) -> f32 {
    let nearest = line.windows(2).map(|w| {
        let way = w[1] - w[0];
        let share = (p - w[0]).dot(way) / way.length_squared().max(1e-3);
        p.distance_squared(w[0] + way * share.clamp(0.0, 1.0))
    });
    nearest.fold(f32::MAX, f32::min).sqrt()
}

pub(super) fn mix(a: f32, b: f32, share: f32) -> f32 {
    a + (b - a) * share
}

impl<'a> Form<'a> {
    fn new(choice: &Choice, seed: u32, bases: &'a [Vec2]) -> Self {
        let (side, style) = (choice.side(), choice.map().style);
        let size = choice.extent();
        let middle = size * 0.5;
        let lanes = bases
            .iter()
            .map(|base| {
                let way = toward(bases, *base, middle) - *base;
                let across = way.perp() * 0.16;
                let line = (0..=20).map(|i| {
                    let t = i as f32 / 20.0;
                    let bow = (t * 7.0 + 0.6).same_sin() * (t * std::f32::consts::PI).same_sin();
                    *base + way * t + across * bow
                });
                Lane::new(line.collect())
            })
            .collect();
        let (isles, peak) = match style {
            Style::Islands => isles(choice, seed, bases),
            _ => (Vec::new(), 0.0),
        };
        let (water, mountains) = match style {
            Style::Natural => (choice.water.min(3), choice.mountains.min(3)),
            Style::Quad => (1, 2),
            Style::Metropolis => (1, 1),
            _ => (0, 0),
        };
        let mut form = Self {
            style,
            side,
            size,
            seed,
            earth: (style == Style::World).then(|| Earth::new(size, seed, choice.most_players())),
            bases,
            towns: towns(choice),
            lanes,
            isles,
            peak,
            sea: f32::MIN,
            peaks: f32::MAX,
            hills: [14.0, 24.0, 38.0, 52.0][usize::from(mountains)],
            cuts: 1.0,
            rivers: matches!(style, Style::Natural | Style::Metropolis) && water > 0,
        };
        // Which share of the map is water and which can have mountains is what was asked for, whatever the
        // noise is like.
        let part = |value: &(dyn Fn(Vec2) -> f32 + Sync), share: f32| {
            let mut all: Vec<f32> = (0..64 * 64)
                .into_par_iter()
                .map(|i| value((vec2((i % 64) as f32, (i / 64) as f32) + 0.5) * side / 64.0))
                .collect();
            all.sort_by(f32::total_cmp);
            all[((all.len() - 1) as f32 * share) as usize]
        };
        let share = [0.0, 0.10, 0.24, 0.40][usize::from(water)];
        if share > 0.0 {
            form.sea = part(&|p| form.coast(p), share);
        }
        let share = [0.0, 0.22, 0.36, 0.52][usize::from(mountains)];
        if share > 0.0 {
            form.peaks = part(&|p| form.belt(p), 1.0 - share);
        }
        form
    }

    /// Noise with waves of this length; the same in all four quarters, if everybody is to have the same.
    fn noise(&self, p: Vec2, wave: f32, octaves: u32, salt: u32) -> f32 {
        let seed = self.seed.wrapping_mul(7919).wrapping_add(salt * 16);
        let one = |p: Vec2| layers(p / wave + salt as f32 * 3.7, octaves, seed);
        if self.style == Style::Isthmus {
            let d = p - self.side * 0.5;
            return (one(d) + one(-d)) * std::f32::consts::FRAC_1_SQRT_2;
        }
        if self.style != Style::Quad {
            return one(p);
        }
        let mut d = p - self.side * 0.5;
        let mut sum = 0.0;
        for _ in 0..4 {
            sum += one(d);
            d = d.perp();
        }
        sum * 0.5
    }

    fn crests(&self, p: Vec2, wave: f32, salt: u32) -> f32 {
        let seed = self.seed.wrapping_mul(7919).wrapping_add(salt * 16);
        if self.style == Style::Isthmus {
            let d = (p - self.side * 0.5) / wave;
            return ridges(d, 7, seed).max(ridges(-d, 7, seed));
        }
        if self.style != Style::Quad {
            return ridges(p / wave, 7, seed);
        }
        let mut d = p - self.side * 0.5;
        let mut most = 0f32;
        for _ in 0..4 {
            most = most.max(ridges(d / wave, 7, seed));
            d = d.perp();
        }
        most
    }

    fn coast(&self, p: Vec2) -> f32 {
        self.noise(p, (self.side * 0.3).clamp(1200.0, 5000.0), 5, 1)
    }

    /// High along winding lines, on which the mountains stand.
    fn belt(&self, p: Vec2) -> f32 {
        let wave = (self.side * 0.28).clamp(1300.0, 4200.0);
        1.0 - self.noise(p, wave, 2, 2).abs() * 2.0 + self.noise(p, wave * 0.8, 2, 3) * 0.7
    }

    fn away_from_bases(&self, p: Vec2) -> f32 {
        let all = self.bases.iter().map(|b| b.distance_squared(p));
        all.fold(f32::MAX, f32::min).sqrt()
    }

    fn height(&self, p: Vec2) -> f32 {
        if let Some(earth) = &self.earth {
            return earth.height(p, self.bases);
        }
        let warp = vec2(self.noise(p, 1400.0, 3, 4), self.noise(p, 1400.0, 3, 5));
        let warp = if self.style == Style::Quad {
            // What bends the lines must turn with the quarters: outwards and around the middle.
            let d = (p - self.side * 0.5).normalize_or_zero();
            d * warp.x + d.perp() * warp.y
        } else if self.style == Style::Isthmus {
            // The same way round on both halves.
            warp * if p.x > p.y { 1.0 } else { -1.0 } * smooth(0.0, 900.0, (p.x - p.y).abs())
        } else {
            warp
        };
        let q = p + warp * 260.0;
        let h = match self.style {
            Style::Strait => self.strait(p, q),
            Style::Islands => self.islands(p, q),
            Style::Highland => self.highland(p, q),
            Style::Valley => self.valley(p, q),
            Style::Canyons => self.canyons(p, q),
            Style::Alpine => self.alpine(p, q),
            Style::Fjords => self.fjords(p, q),
            Style::Caldera => self.caldera(p, q),
            Style::Isthmus => self.isthmus(p, q),
            _ => self.natural(p, q),
        };
        if self.style == Style::Islands || self.style == Style::Strait || h < 0.0 {
            return h;
        }
        // The rim rises, so that the map has an end one can see.
        let rim = p.min(self.size - p).min_element();
        h + (1.0 - smooth(0.0, 110.0, rim)) * 26.0
    }

    /// How much a place has to stay open: 1 near a base or on the way to the middle.
    fn open(&self, p: Vec2) -> f32 {
        let wide = (self.side * 0.02).clamp(60.0, 220.0);
        let lane = nearest_lane(&self.lanes, p, wide + 420.0);
        let lane = 1.0 - smooth(wide, wide + 420.0, lane);
        let base = 1.0 - smooth(450.0, 1050.0, self.away_from_bases(p));
        let town = self
            .towns
            .iter()
            .map(|(middle, radius)| 1.0 - smooth(*radius, radius * 1.7, p.distance(*middle)));
        let town = town.fold(0.0, f32::max);
        lane.max(base).max(town)
    }

    fn natural(&self, p: Vec2, q: Vec2) -> f32 {
        let open = self.open(p);
        let mut level = if self.sea == f32::MIN {
            0.3
        } else {
            self.coast(q) - self.sea
        };
        level = mix(level, level.max(0.12), open);
        // Small islands off the coast.
        let quad = self.style == Style::Quad;
        if !quad && level < 0.0 && level > -0.16 {
            let rock = self.noise(p, 230.0, 3, 12) - 0.42;
            level = level.max((rock * 0.4).min(0.02));
        }
        if level < 0.0 {
            return (level * 90.0).max(-26.0) - 2.0 * (1.0 - (level * 60.0).same_exp());
        }
        // Most shores are flat, and some fall into the sea as cliffs.
        let cliff = if quad {
            0.0
        } else {
            smooth(0.10, 0.3, self.noise(p, 1300.0, 2, 13)) * (1.0 - open)
        };
        let shore = 7.0 * (1.0 - (-level * 60.0).same_exp()) + cliff * 24.0 * smooth(0.0, 0.02, level);
        let inland = smooth(0.01, 0.2, level);
        let hills = self.noise(q, 1100.0, 6, 6);
        let hills = (hills + 0.32).max(hills * 0.15) * self.hills + 5.0;
        let calm = mix(1.0, 0.35, open);
        // A base stands a little higher, so that no river comes its way.
        let mound = 8.0 * (1.0 - smooth(330.0, 800.0, self.away_from_bases(p)));
        let mut h = shore + hills.max(0.0) * inland * calm + mound;
        if self.peaks < f32::MAX {
            let mask =
                smooth(self.peaks - 0.02, self.peaks + 0.3, self.belt(q)) * (1.0 - open) * inland;
            if mask > 0.0 {
                h += self.crests(q, 1500.0, 7).same_powf(1.5) * 520.0 * mask;
            }
        }
        h
    }

    fn strait(&self, p: Vec2, q: Vec2) -> f32 {
        let (side, middle) = (self.side, Vec2::splat(self.side * 0.5));
        let bays = self.noise(p, 500.0, 3, 8)
            * 90.0
            * smooth(300.0, 700.0, self.away_from_bases(p) - 100.0);
        let coast =
            (strait_shore(side, p.y, true) - p.x).max(p.x - strait_shore(side, p.y, false)) + bays;
        // Islands in the middle that are worth having.
        let island = |y: f32, size: f32| {
            let way = (p - middle - vec2(0.0, side * y)) * vec2(1.3, 0.8);
            side * size + bays * 1.2 - way.length()
        };
        let inland = coast
            .max(island(-0.27, 0.055))
            .max(island(0.27, 0.055))
            .max(island(0.0, 0.035));
        if inland < 0.0 {
            return (inland * 0.12).max(-26.0) - 2.0 * (1.0 - (inland / 20.0).same_exp());
        }
        let beach = 7.0 * (1.0 - (-inland / 45.0).same_exp());
        let hills = self.noise(q, 1000.0, 6, 6) * 80.0 + 30.0;
        let crests =
            self.crests(q, 1500.0, 7).same_powf(1.6) * 300.0 * smooth(side * 0.12, side * 0.28, coast);
        let free = smooth(500.0, 900.0, self.away_from_bases(p));
        beach + (hills.max(0.0) * smooth(60.0, 500.0, inland) + crests) * free
    }

    fn islands(&self, p: Vec2, q: Vec2) -> f32 {
        let middle = Vec2::splat(self.side * 0.5);
        let bent = q + vec2(self.noise(p, 420.0, 4, 8), self.noise(p, 420.0, 4, 9)) * 170.0;
        // Metres from the shore of each island, below 0 at sea. Around a base nothing is bent.
        let mut inland = f32::MIN;
        for (seat, home) in self.isles.iter().copied() {
            // No bend brings it closer than this.
            if inland > f32::MIN && home + 700.0 - p.distance(seat) < inland {
                continue;
            }
            let near = self.bases.iter().any(|b| b.distance(seat) < 1.0);
            // On the smallest map there is only room for those of the players.
            if !near && self.side < 3000.0 {
                continue;
            }
            let place = if near {
                p.lerp(bent, smooth(home * 0.4, home * 0.9, p.distance(seat)) * 0.8)
            } else {
                bent
            };
            inland = inland.max(home * if near { 1.0 } else { 0.8 } - place.distance(seat));
        }
        let peak = self.peak;
        let high = peak - bent.distance(middle);
        if peak > 0.0 {
            inland = inland.max(high);
        }
        if inland < 0.0 {
            return (inland * 0.1).max(-28.0) - 2.0 * (1.0 - (inland / 20.0).same_exp());
        }
        let beach = 7.0 * (1.0 - (-inland / 45.0).same_exp());
        let free = smooth(330.0, 700.0, self.away_from_bases(p));
        let hills =
            (self.noise(q, 600.0, 6, 6) * 70.0 + 22.0).max(0.0) * smooth(40.0, 350.0, inland);
        // A cone with a hole in its top.
        let far = 1.0 - (high / peak.max(1.0)).clamp(0.0, 1.0);
        let tall = (peak * 0.35).min(420.0);
        let cone = (1.0 - far).same_powf(1.35) * tall;
        let crater = (1.0 - smooth(0.05, 0.17, far)) * tall * 0.3;
        let flanks = 1.0 + self.crests(q, 700.0, 7) * 0.5;
        beach + hills * free + cone * flanks - crater
    }

    fn highland(&self, p: Vec2, q: Vec2) -> f32 {
        let open = self.open(p);
        let level = (self.noise(q, 1500.0, 4, 1) * 1.6 + 0.85) * 2.0 * (1.0 - open * 0.92);
        // Steps with steep fronts.
        let step = level.max(0.0);
        let plateau = step.floor() + smooth(0.32, 0.62, step.fract());
        let hills = self.noise(q, 420.0, 5, 6) * 16.0;
        let crests = self.crests(q, 1200.0, 7).same_powf(1.7) * 150.0 * smooth(1.6, 2.6, level);
        14.0 + plateau * 62.0 + (hills + 4.0).max(0.0) * (1.0 - open * 0.7) + crests
    }

    fn valley(&self, p: Vec2, q: Vec2) -> f32 {
        let side = self.side;
        let away = (p.y - valley_line(side, self.seed, p.x)).abs();
        let floor = (side * 0.15).max(780.0);
        let up = smooth(
            floor,
            floor + side * 0.22,
            away + self.noise(p, 900.0, 3, 8) * 260.0,
        );
        let free = smooth(400.0, 900.0, self.away_from_bases(p));
        let crests = self.crests(q, 1500.0, 7).same_powf(1.4);
        let hills = (self.noise(q, 700.0, 5, 6) * 26.0 + 8.0).max(0.0) * free;
        let h = 11.0 + hills + up * (90.0 + crests * 420.0);
        let bed = (p.y - self.river(p.x)).abs() + self.noise(p, 90.0, 2, 9) * 10.0;
        // At its fords the river is wide and shallow.
        let ford = smooth(0.90, 0.97, (p.x / side * TAU * 2.5 + 0.8).same_cos());
        let depth = mix(BED, SHALLOW, ford);
        let wide = mix(26.0, 40.0, ford);
        h.min(depth + (bed - wide).max(0.0) * 0.17)
    }

    /// How open the land is in the wild styles, whose ways are narrow: around the bases, on the lanes to the middle and
    /// on one from each base to the next.
    fn free(&self, p: Vec2, wide: f32) -> f32 {
        let away = p - self.size * 0.5;
        let turn = away.same_to_angle();
        let sway = (turn * 5.0 + (self.seed % 31) as f32).same_sin() * 0.02 + (turn * 9.0).same_sin() * 0.012;
        let ring = (away.length() - self.side * (RING + sway)).abs();
        let lane = nearest_lane(&self.lanes, p, ring) + self.noise(p, 300.0, 3, 14) * 90.0;
        let base = 1.0 - smooth(COURT + 40.0, COURT + 330.0, self.away_from_bases(p));
        base.max(1.0 - smooth(wide, wide * 2.2 + 90.0, lane))
    }

    /// Table mountains of two storeys, and the sandy ground between them on which everything goes on.
    fn canyons(&self, p: Vec2, q: Vec2) -> f32 {
        let wave = (self.side * 0.2).clamp(750.0, 2000.0);
        let free = self.free(p, (self.side * 0.014).clamp(55.0, 140.0));
        let level = (self.noise(q, wave, 3, 1).abs() * 4.6 + self.noise(q, 300.0, 3, 8) * 0.22)
            * (1.0 - free);
        // Here and there a wall has fallen down, and one can get up.
        let ramp = smooth(0.12, 0.32, self.noise(p, 520.0, 2, 9)) * 0.42;
        let first = smooth(0.20, 0.26 + ramp, level);
        let second = smooth(0.62, 0.67 + ramp, level);
        let floor = 11.0 + (self.noise(q, 420.0, 5, 6) * 14.0 + 3.0).max(0.0) * (1.0 - free * 0.6);
        let top = self.noise(q, 260.0, 4, 10) * 7.0 * first;
        floor + first * 58.0 + second * 64.0 + top
    }

    /// Mountains everywhere but on the lanes, with snow on them.
    fn alpine(&self, p: Vec2, q: Vec2) -> f32 {
        let free = self.free(p, (self.side * 0.022).clamp(70.0, 230.0));
        let middle = 1.0 - smooth(0.05, 0.11, p.distance(self.size * 0.5) / self.side);
        let up = 1.0 - free.max(middle);
        let crests = self.crests(q, (self.side * 0.3).clamp(900.0, 1700.0), 7);
        let tall = (self.side * 0.09).clamp(260.0, 560.0);
        let hills = (self.noise(q, 600.0, 5, 6) * 26.0 + 6.0).max(0.0);
        10.0 + hills * (0.3 + 0.7 * up) + up * (tall * 0.12 + crests.same_powf(1.35) * tall)
    }

    /// High land into which the sea reaches from the edge, between each two bases.
    fn fjords(&self, p: Vec2, q: Vec2) -> f32 {
        let away = p - self.size * 0.5;
        let far = away.length();
        let bent = away.same_to_angle() / TAU + self.noise(p, self.side * 0.16, 3, 8) * 0.022;
        // Between the seats, which lie at a sixteenth of a turn and every eighth from there.
        let share = (bent * 8.0).fract().rem_euclid(1.0);
        let aside = share.min(1.0 - share) / 8.0 * TAU * far;
        let start = self.side * (0.17 + 0.03 * self.noise(p, self.side * 0.3, 2, 9));
        let wide = self.side * 0.05 * smooth(start, self.side * 0.52, far).same_powf(0.7);
        let rough = self.noise(p, 300.0, 4, 10) * 46.0;
        let inland = aside - wide + rough * smooth(0.0, 200.0, far - start);
        let inland = inland.max(start - far);
        let home = self.away_from_bases(p);
        let inland = inland.max(COURT + 20.0 - home);
        if inland < 0.0 {
            return (inland * 0.35).max(-28.0) - 2.0 * (1.0 - (inland / 14.0).same_exp());
        }
        let free = self.free(p, (self.side * 0.016).clamp(60.0, 170.0));
        let wall = smooth(0.0, 150.0, inland) * (1.0 - free);
        let tall = (self.side * 0.05).clamp(130.0, 330.0);
        let crests = self.crests(q, 1100.0, 7);
        let beach = 7.0 * (1.0 - (-inland / 30.0).same_exp());
        let hills =
            (self.noise(q, 500.0, 5, 6) * 18.0 + 5.0).max(0.0) * smooth(20.0, 200.0, inland);
        beach + hills + wall * tall * (0.45 + crests * 0.9)
    }

    /// The rest of an old volcano: a lake with a young one in it, and a wall around it that is open towards each base.
    fn caldera(&self, p: Vec2, q: Vec2) -> f32 {
        let (side, middle) = (self.side, self.size * 0.5);
        let bend = vec2(self.noise(p, 700.0, 4, 8), self.noise(p, 700.0, 4, 9)) * side * 0.03;
        let far = (p + bend).distance(middle) / side;
        let lake = (0.125 - far) * side;
        let cone = 0.05 - far;
        if lake > 0.0 && cone < 0.0 {
            let out = lake.min(-cone * side);
            return -(out * 0.14).min(24.0) - 2.0 * (1.0 - (-out / 16.0).same_exp());
        }
        if cone >= 0.0 {
            let up = cone / 0.05;
            let tall = side * 0.036;
            return 1.0 + up.same_powf(1.3) * tall - smooth(0.80, 0.95, up) * tall * 0.3;
        }
        let free = self.free(p, (side * 0.018).clamp(60.0, 170.0));
        let wall = (far - 0.215) / if far < 0.215 { 0.030 } else { 0.055 };
        let tall = (side * 0.055).clamp(140.0, 360.0);
        let crests = self.crests(q, 900.0, 7);
        let rim = (-wall * wall).same_exp() * tall * (0.55 + crests * 0.7);
        // Old streams of lava lie as low ridges on the plain outside.
        let lava = self.crests(q, 1400.0, 11).same_powf(3.0) * 60.0 * smooth(0.26, 0.34, far);
        let beach = 7.0 * (1.0 - (lake / 30.0).same_exp());
        let hills = (self.noise(q, 700.0, 5, 6) * 22.0 + 6.0).max(0.0);
        beach + hills * smooth(0.13, 0.17, far) * (1.0 - free * 0.6) + (rim + lava) * (1.0 - free)
    }

    /// Two lands that meet in the middle, each the other one turned around (after "Supreme Isthmus" of Beyond All
    /// Reason, from its layout only). All places here are shares of the side.
    fn isthmus(&self, p: Vec2, q: Vec2) -> f32 {
        let side = self.side;
        let share = p / side;
        // The half in the south-west; what is said of it holds for the other one.
        let turned = share.x > share.y;
        let (at, bent) = if turned {
            (1.0 - share, 1.0 - q / side)
        } else {
            (share, q / side)
        };
        let round = |middle: Vec2, half: Vec2| ((at - middle) / half).length();
        let bays = self.noise(p, 1700.0, 4, 8) * 230.0 + self.noise(p, 380.0, 3, 15) * 45.0;
        let (one, other) = (beyond(&NORTH_WEST, share), beyond(&NORTH_WEST, 1.0 - share));
        let coast = one.min(other) * side + bays;
        // An island at the edge of each sea, and shoals off the coast. These lie on the side of the sea, which is
        // the other half for one of the two.
        let out = |middle: Vec2, half: Vec2| {
            let near = |s: Vec2| (1.0 - ((s - middle) / half).length()) * half.min_element();
            near(share).max(near(1.0 - share)) * side + bays * 0.5
        };
        let island = out(vec2(0.02, 0.155), vec2(0.075, 0.085));
        let shoals = SHOALS
            .iter()
            .map(|(x, y)| out(vec2(*x, *y), vec2(0.024, 0.009)));
        let shoals = shoals.fold(f32::MIN, f32::max);
        let home = self.away_from_bases(p);
        let inland = coast.max(island).max(COURT + 60.0 - home);
        if inland < 0.0 {
            let deep = (inland * 0.03).max(-30.0) - 2.0 * (1.0 - (inland / 20.0).same_exp());
            // Ships go around the shoals; people cannot stand on them for long.
            return deep.max((shoals * 0.05).clamp(-40.0, 2.5));
        }
        let free = smooth(COURT + 60.0, COURT + 700.0, home);
        let beach = 9.0 * (1.0 - (-inland / 90.0).same_exp());
        let within = smooth(120.0, 1500.0, inland);
        let hills = (self.noise(q, 1300.0, 6, 6) * 46.0 + 12.0).max(0.0) * within * free;
        // The corners in the back lie higher.
        let back = smooth(0.25, 0.65, (vec2(0.0, 1.0) - at).length());
        let back = (1.0 - back) * 34.0 * within;
        // A plateau at the coast: a wall towards the sea, a ramp towards the south.
        let table = round(vec2(0.155, 0.47), vec2(0.062, 0.085));
        let ramp = mix(0.10, 0.55, smooth(0.47, 0.54, bent.y));
        let table = (1.0 - smooth(1.0 - ramp, 1.0, table)) * 46.0;
        let crests = self.crests(q, 1500.0, 7);
        // The rock in front of the bridge, and the mountains in the back.
        let rock =
            |x: f32, y: f32, w: f32, h: f32| 1.0 - smooth(0.45, 1.0, round(vec2(x, y), vec2(w, h)));
        let front = rock(0.415, 0.655, 0.045, 0.035) * 0.75;
        let far = rock(0.0, 1.0, 0.15, 0.19)
            .max(rock(0.33, 1.0, 0.11, 0.05))
            .max(rock(0.0, 0.64, 0.05, 0.05))
            .max(rock(0.285, 0.575, 0.05, 0.022) * 0.5);
        let mountains = front.max(far) * free * crests.same_powf(1.3) * 330.0;
        let mut h = beach + (hills + back + mountains).max(table * within.max(0.6));
        // A lake in an old crater, with a wall around its south.
        let lake = round(vec2(0.20, 0.74), vec2(0.058, 0.032));
        let wall = (-((lake - 1.45) / 0.28).powi(2)).same_exp() * smooth(0.735, 0.775, at.y) * 75.0;
        h += wall * free;
        h.min(mix(
            -9.0,
            h,
            smooth(0.75, 1.15, lake + self.noise(p, 500.0, 3, 9) * 0.12),
        ))
    }

    /// Where the river of the valley is.
    fn river(&self, x: f32) -> f32 {
        let start = (self.seed % 89) as f32;
        let sway = (x / 330.0 + start).same_sin() * 70.0 + (x / 811.0 + start * 1.7).same_sin() * 90.0;
        valley_line(self.side, self.seed, x) + sway
    }
}

/// The sea in the north-west of the isthmus: its coast, and the corners of the map behind it.
const NORTH_WEST: [(f32, f32); 13] = [
    (0.43, -0.2),
    (0.43, 0.0),
    (0.55, 0.13),
    (0.48, 0.32),
    (0.44, 0.47),
    (0.39, 0.55),
    (0.30, 0.585),
    (0.23, 0.56),
    (0.20, 0.45),
    (0.15, 0.39),
    (0.0, 0.355),
    (-0.2, 0.355),
    (-0.2, -0.2),
];
/// Shoals in it.
const SHOALS: [(f32, f32); 9] = [
    (0.13, 0.05),
    (0.24, 0.03),
    (0.31, 0.12),
    (0.17, 0.14),
    (0.25, 0.21),
    (0.13, 0.24),
    (0.33, 0.29),
    (0.22, 0.32),
    (0.29, 0.40),
];

/// How far a place lies outside of a closed line, below 0 within it.
fn beyond(line: &[(f32, f32)], p: Vec2) -> f32 {
    let (mut away, mut inside) = (f32::MAX, false);
    for (i, a) in line.iter().enumerate() {
        let (a, b) = (Vec2::from(*a), Vec2::from(line[(i + 1) % line.len()]));
        away = away.min(distance_to_line(p, &[a, b]));
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            inside = !inside;
        }
    }
    if inside { -away } else { away }
}

/// Where the way from a base leads first: to the middle, or, where many play, to the next base on the way there.
pub(super) fn toward(bases: &[Vec2], base: Vec2, middle: Vec2) -> Vec2 {
    if bases.len() <= 8 {
        return middle;
    }
    let own = base.distance(middle);
    let nearer = bases.iter().filter(|b| b.distance(middle) < own * 0.95);
    let next = nearer.min_by(|a, b| a.distance(base).total_cmp(&b.distance(base)));
    // Nobody goes past the middle.
    next.filter(|n| n.distance(base) < own)
        .copied()
        .unwrap_or(middle)
}

/// The islands with their radius, and that of the volcano between them.
fn isles(choice: &Choice, seed: u32, bases: &[Vec2]) -> (Vec<(Vec2, f32)>, f32) {
    let side = choice.side();
    let middle = Vec2::splat(side * 0.5);
    let near = |seat: Vec2| bases.iter().any(|b| b.distance(seat) < 1.0);
    if choice.most_players() <= 8 {
        let home = (side * 0.105).clamp(LEAST_ISLE, 1500.0);
        let seat =
            |i: u8| middle + same::from_angle((f32::from(i) / 8.0 + 0.0625) * TAU) * side * RING;
        // On the smallest map there is only room for those of the players.
        let seats = (0..8).map(seat).filter(|s| near(*s) || side >= 3000.0);
        let isles = seats.map(|s| (s, home)).collect();
        return (isles, (side * 0.15).min(side * RING - home - 250.0));
    }
    let seats = choice.seats(seed);
    let home = (super::places::closest(&seats) * 0.37).clamp(LEAST_ISLE - 10.0, 1500.0);
    let free = seats
        .iter()
        .map(|s| s.distance(middle))
        .fold(f32::MAX, f32::min);
    let peak = (side * 0.1).min(free - home - 250.0);
    let isles = seats.into_iter().map(|s| (s, home)).collect();
    (isles, if peak > 200.0 { peak } else { 0.0 })
}

/// Lets it rain again and again on the coarse land: water runs down, joins and cuts in, the deeper the more there
/// is. Returns for each place where its water goes, and how much comes along, in cells.
fn rain(land: &mut Grid, rounds: u32, strength: f32) -> Vec<(u32, f32)> {
    let (side, rows) = (land.side, land.rows);
    let count = side * rows;
    let mut order: Vec<u32> = Vec::with_capacity(count);
    let mut into = vec![(0u32, 1.0f32); count];
    let mut filled = vec![0f32; count];
    let mut heap: BinaryHeap<Reverse<u64>> = BinaryHeap::new();
    let deepest = land.heights.iter().fold(0f32, |a, b| a.max(*b)) * 0.3;
    let first = land.heights.clone();
    let key = |h: f32, i: usize| Reverse((((h + 1000.0) * 256.0) as u64) << 32 | i as u64);
    let beside = |i: usize| {
        let (x, y) = ((i % side) as i32, (i / side) as i32);
        [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ]
        .into_iter()
        .filter_map(move |(dx, dy)| {
            let (nx, ny) = (x + dx, y + dy);
            let on = nx >= 0 && ny >= 0 && nx < side as i32 && ny < rows as i32;
            let far = if dx != 0 && dy != 0 {
                std::f32::consts::SQRT_2
            } else {
                1.0
            };
            on.then(|| (ny as usize * side + nx as usize, far))
        })
    };
    let cell = land.cell;
    for round in 0..rounds {
        // From the sea and the edge of the map upwards. A hollow fills until it runs over, so every place has a way
        // down.
        order.clear();
        filled.fill(f32::MAX);
        for i in 0..count {
            let (x, y) = (i % side, i / side);
            let edge = x == 0 || y == 0 || x == side - 1 || y == rows - 1;
            if edge || land.heights[i] <= 0.0 {
                filled[i] = land.heights[i];
                into[i].0 = i as u32;
                heap.push(key(filled[i], i));
            }
        }
        while let Some(Reverse(next)) = heap.pop() {
            let i = (next & 0xFFFF_FFFF) as usize;
            order.push(i as u32);
            for (n, _) in beside(i) {
                if filled[n] == f32::MAX {
                    filled[n] = land.heights[n].max(filled[i]);
                    into[n].0 = i as u32;
                    heap.push(key(filled[n], n));
                }
            }
        }
        // Down the steepest way, more or less, or else all valleys would follow the grid.
        for i in &order {
            let i = *i as usize;
            if into[i].0 as usize == i {
                continue;
            }
            let mut best = 0.0;
            for (k, (n, far)) in beside(i).enumerate() {
                let luck = (i as u32 ^ round.wrapping_mul(0x9E37_79B1))
                    .wrapping_mul(0x85EB_CA77)
                    .wrapping_add(k as u32)
                    .wrapping_mul(0x2C1B_3C6D);
                let drop = (filled[i] - filled[n]) / far * (0.3 + (luck >> 16) as f32 / 65536.0);
                if drop > best && filled[n] < filled[i] - 0.01 {
                    best = drop;
                    into[i].0 = n as u32;
                }
            }
        }
        into.iter_mut().for_each(|i| i.1 = 1.0);
        for i in order.iter().rev() {
            let (to, amount) = into[*i as usize];
            if to != *i {
                into[to as usize].1 += amount;
            }
        }
        for i in &order {
            let i = *i as usize;
            let (to, amount) = into[i];
            let (h, low) = (land.heights[i], land.heights[to as usize]);
            if to as usize == i || h <= low || first[i] - h > deepest {
                continue;
            }
            let force = 0.045 * strength * (amount * cell / 32.0).same_powf(0.45);
            land.heights[i] = (h + force * low) / (1.0 + force);
        }
        // Earth creeps down between the valleys.
        let old = land.heights.clone();
        let lines = land.heights.par_chunks_mut(side).enumerate();
        lines.for_each(|(y, row)| {
            for (x, h) in row.iter_mut().enumerate() {
                let i = y * side + x;
                if old[i] > 0.0 && x > 0 && y > 0 && x + 1 < side && y + 1 < rows {
                    let mean = (old[i - 1] + old[i + 1] + old[i - side] + old[i + side]) * 0.25;
                    *h += (mean - *h) * 0.08;
                }
            }
        });
    }
    into
}

/// Slopes on which stones do not stay give away to those below.
fn slide(land: &mut Grid, rounds: u32) {
    let (side, rows) = (land.side, land.rows);
    let give = SLIDES * land.cell;
    let around = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    for _ in 0..rounds {
        let old = land.heights.clone();
        let lines = land.heights.par_chunks_mut(side).enumerate();
        lines.for_each(|(y, row)| {
            for (x, h) in row.iter_mut().enumerate() {
                let here = old[y * side + x];
                let mut sum = 0.0;
                for (dx, dy) in around {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= side as i32 || ny >= rows as i32 {
                        continue;
                    }
                    // What one loses here the other gets there, by the same rule.
                    let drop = here - old[ny as usize * side + nx as usize];
                    let over = drop.abs() - give;
                    if over > 0.0 {
                        sum -= over * 0.2 * drop.signum();
                    }
                }
                *h += sum;
            }
        });
    }
}

/// Digs the beds of the larger streams where the land is low, with gentle banks.
fn rivers(land: &mut Grid, flow: &Grid, courses: &[(u32, f32)]) {
    /// Streams only have water below this height: the bed has to be below the sea.
    const LOW: f32 = 24.0;
    const BANK: f32 = 0.2;
    let area = (flow.cell / 1000.0).powi(2);
    // In square kilometres.
    let least = (flow.side as f32 * flow.cell / 1000.0 * 0.42).clamp(1.2, 5.0);
    let is_river = |i: usize| courses[i].1 * area > least && flow_height(land, flow, i) < LOW;
    let mut fed = vec![false; courses.len()];
    for i in (0..courses.len()).filter(|i| is_river(*i)) {
        if courses[i].0 as usize != i {
            fed[courses[i].0 as usize] = true;
        }
    }
    let mut done = vec![false; courses.len()];
    let mut lines: Vec<Vec<(Vec2, f32)>> = Vec::new();
    for spring in (0..courses.len()).filter(|i| is_river(*i) && !fed[*i]) {
        let mut line = Vec::new();
        let mut i = spring;
        loop {
            line.push((flow.place(i), courses[i].1 * area));
            let next = courses[i].0 as usize;
            if done[i] || next == i {
                break;
            }
            done[i] = true;
            i = next;
        }
        if line.len() < 12 {
            continue;
        }
        // The grid only knows eight directions; the river does not.
        for _ in 0..6 {
            let old = line.clone();
            for k in 1..line.len() - 1 {
                line[k].0 = (old[k - 1].0 + old[k].0 * 2.0 + old[k + 1].0) * 0.25;
            }
        }
        lines.push(line);
    }
    let reach = (LOW - BED) / BANK;
    let mut bank = vec![f32::MAX; land.heights.len()];
    for line in &lines {
        for pair in line.windows(2) {
            let ((a, amount), (b, _)) = (pair[0], pair[1]);
            let wide = (7.0 + 4.5 * amount.sqrt()).min(34.0);
            for (i, _) in land.around((a + b) * 0.5, reach + wide) {
                let away = distance_to_line(land.place(i), &[a, b]) - wide;
                bank[i] = bank[i].min(BED + away.max(0.0) * BANK);
            }
        }
    }
    for (h, bank) in land.heights.iter_mut().zip(&bank) {
        *h = h.min(*bank);
    }
}

fn flow_height(land: &Grid, flow: &Grid, i: usize) -> f32 {
    land.at(flow.place(i))
}

/// Level ground for a base.
fn court(land: &mut Grid, calm: &mut Grid, base: Vec2) {
    flatten(land, calm, base, COURT, AROUND, 1.0);
}

/// Evens out the land within `inner` metres, as far as `share` says, and less and less up to `outer`.
fn flatten(land: &mut Grid, calm: &mut Grid, at: Vec2, inner: f32, outer: f32, share: f32) {
    let heights = land
        .around(at, inner)
        .map(|(i, _)| land.heights[i].max(0.0));
    let (count, sum) = heights.fold((0, 0.0), |(n, sum), h| (n + 1, sum + h));
    let level = (sum / count.max(1) as f32).clamp(7.0, 60.0);
    for (i, away) in land.around(at, outer) {
        let h = &mut land.heights[i];
        let mut part = (1.0 - smooth(inner, outer, away)) * share;
        if away > inner {
            // The shore stays where it is.
            part *= smooth(0.0, 5.0, *h);
        }
        *h = mix(*h, level, part);
        calm.heights[i] = calm.heights[i].max(part);
    }
}

/// Makes sure that everybody can walk from each base to every other: finds the easiest way and takes off what is too
/// steep on it, or makes a ford where it is too deep.
fn connect(land: &mut Grid, calm: &mut Grid, bases: &[Vec2]) {
    let Some((first, others)) = bases.split_first() else {
        return;
    };
    let (side, rows) = (land.side, land.rows);
    let cell = land.cell;
    let node = |p: Vec2| {
        let c = (p / cell).round().as_uvec2();
        c.y as usize * side + c.x as usize
    };
    let mut way = vec![f32::MAX; side * rows];
    let mut from = vec![u32::MAX; side * rows];
    let mut heap = BinaryHeap::new();
    let key = |way: f32, i: usize| Reverse(((way * 4.0) as u64) << 32 | i as u64);
    let start = node(*first);
    way[start] = 0.0;
    heap.push(key(0.0, start));
    let around = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ];
    while let Some(Reverse(next)) = heap.pop() {
        let i = (next & 0xFFFF_FFFF) as usize;
        if ((way[i] * 4.0) as u64) < next >> 32 {
            continue;
        }
        let (x, y) = ((i % side) as i32, (i / side) as i32);
        for (dx, dy) in around {
            let (nx, ny) = (x + dx, y + dy);
            // Not along the edge of the map.
            if nx < 6 || ny < 6 || nx >= side as i32 - 6 || ny >= rows as i32 - 6 {
                continue;
            }
            let n = ny as usize * side + nx as usize;
            let far = vec2(dx as f32, dy as f32).length() * cell;
            let slope = (land.heights[n] - land.heights[i]).abs() / far;
            let steep = (slope - WAY * 0.5).max(0.0) * 25.0;
            let deep = (SHALLOW - land.heights[n]).max(0.0);
            let reached = way[i] + far * (1.0 + steep + deep.min(6.0) * 4.0);
            if reached < way[n] {
                way[n] = reached;
                from[n] = i as u32;
                heap.push(key(reached, n));
            }
        }
    }
    let reach = 90.0f32;
    let core = 26.0;
    let mut nearest = vec![(f32::MAX, 0f32); side * rows];
    for base in others {
        let mut line = vec![node(*base)];
        while let Some(before) = line.last().map(|i| from[*i]).filter(|i| *i != u32::MAX) {
            line.push(before as usize);
        }
        let mut heights: Vec<f32> = line.iter().map(|i| land.heights[*i].max(SHALLOW)).collect();
        for _ in 0..3 {
            let old = heights.clone();
            for k in 0..old.len() {
                let part = &old[k.saturating_sub(2)..(k + 3).min(old.len())];
                heights[k] = part.iter().sum::<f32>() / part.len() as f32;
            }
        }
        // No steeper than anybody can climb, both there and back; what is too high is taken off.
        let far = |k: usize| land.place(line[k]).distance(land.place(line[k - 1]));
        for k in 1..line.len() {
            heights[k] = heights[k].min(heights[k - 1] + far(k) * WAY);
        }
        for k in (1..line.len()).rev() {
            heights[k - 1] = heights[k - 1].min(heights[k] + far(k) * WAY);
        }
        for (i, height) in line.iter().zip(&heights) {
            for (n, away) in land.around(land.place(*i), reach) {
                if away < nearest[n].0 {
                    nearest[n] = (away, *height);
                }
            }
        }
    }
    for (i, (away, height)) in nearest.into_iter().enumerate() {
        if away < reach {
            let share = 1.0 - smooth(core, reach, away);
            land.heights[i] = mix(land.heights[i], height, share);
            calm.heights[i] = calm.heights[i].max(share);
        }
    }
}

/// Gives the land its climate, and lets forests grow where it is neither wet nor steep nor high, but not where the
/// bases stand.
pub fn with_forest(mut land: Terrain, choice: &Choice, seed: u32, bases: &[Vec2]) -> Terrain {
    let across = (land.size() / COVER).as_ivec2();
    let count = across.element_product();
    let place = |i: i32| (ivec2(i % across.x, i / across.x).as_vec2() + 0.5) * COVER;
    let earth = (choice.map().style == Style::World)
        .then(|| Earth::new(choice.extent(), seed, choice.most_players()));
    let (all, more) = choice.clime.numbers();
    let read = |c: Vec3| (c * 255.0).round().to_array().map(|v| v as u8);
    let clime = match &earth {
        Some(earth) => (0..count)
            .into_par_iter()
            .map(|i| read(earth.clime(place(i)).0))
            .collect(),
        None if all == Vec3::ZERO => Vec::new(),
        None => vec![read(all)],
    };
    let least = [None, Some(0.16), Some(0.02), Some(-0.12)][usize::from(choice.forest.min(3))];
    let Some(least) = least else {
        land.cover = Arc::new(Cover {
            across,
            forest: Vec::new(),
            clime,
        });
        return land;
    };
    let seed = seed.wrapping_add(4000);
    let forest = (0..count)
        .into_par_iter()
        .map(|i| {
            let p = place(i);
            let more = earth.as_ref().map_or(more, |earth| earth.clime(p).1);
            let least = least - more;
            let wide = layers(p / 760.0, 4, seed) + layers(p / 130.0, 2, seed + 8) * 0.25;
            let mut dense = smooth(least, least + 0.16, wide);
            if dense == 0.0 {
                return 0;
            }
            let h = land.height(p);
            dense *= smooth(2.5, 6.0, h) * (1.0 - smooth(150.0, 230.0, h));
            dense *= smooth(0.80, 0.90, land.normal(p).y);
            let home = bases.iter().map(|b| b.distance(p)).fold(f32::MAX, f32::min)
                + layers(p / 160.0, 3, seed + 16) * 160.0;
            (dense * smooth(300.0, 420.0, home) * 255.0) as u8
        })
        .collect();
    land.cover = Arc::new(Cover {
        across,
        forest,
        clime,
    });
    land
}
