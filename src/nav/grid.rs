//! Walkable ground: one bit per 1 m cell in chunks of 128 × 128, the connected areas inside each chunk, and
//! the openings ("portals") between neighbouring chunks.
//!
//! A map never changes. An edit makes a new one that shares every untouched chunk, so searches that are still
//! running on other threads keep reading the old map and nothing has to wait for them.

use bevy::math::{IVec2, Vec2, ivec2};
use rayon::prelude::*;
use std::sync::Arc;

/// Cells along a chunk's side; a cell is one metre.
pub const CHUNK: i32 = 128;
pub const CELLS: usize = (CHUNK * CHUNK) as usize;
const WORDS: usize = CELLS / 64;
/// Label of a blocked cell.
pub const NO_LABEL: u16 = u16::MAX;

pub type Bits = [u64; WORDS];

/// What there is in the cells of one chunk.
#[derive(Default)]
pub struct Ground {
    pub blocked: Option<Box<Bits>>,
    /// Roads, on which everybody is twice as fast.
    pub road: Option<Box<Bits>>,
    /// Gates: 1 + the owner. For the search they are open to everybody; who does not get through is stopped
    /// by whoever moves the units.
    pub gate: Option<Box<[u8; CELLS]>>,
}

impl From<Option<Box<Bits>>> for Ground {
    fn from(blocked: Option<Box<Bits>>) -> Self {
        Self {
            blocked,
            ..Self::default()
        }
    }
}

/// Ground of one chunk. Fully open chunks, most of a map, hold no data at all, and neither do those that are
/// fully blocked, most of the sea map.
#[derive(Default)]
pub struct Chunk {
    detail: Option<Box<Detail>>,
    labels: u16,
    road: Option<Box<Bits>>,
    gate: Option<Box<[u8; CELLS]>>,
    solid: bool,
}

struct Detail {
    blocked: Bits,
    label: Labels,
}

/// The area each cell belongs to. In most chunks there is only one, and hardly ever more than fit in a byte.
enum Labels {
    One,
    Few(Box<[u8; CELLS]>),
    Many(Box<[u16; CELLS]>),
}

pub fn index(x: i32, y: i32) -> usize {
    (y * CHUNK + x) as usize
}

impl Chunk {
    fn new(ground: Ground) -> Self {
        let (road, gate) = (ground.road, ground.gate);
        let Some(blocked) = ground.blocked.filter(|b| b.iter().any(|w| *w != 0)) else {
            return Self {
                detail: None,
                labels: 1,
                road,
                gate,
                solid: false,
            };
        };
        if is_full(&blocked) {
            return Self {
                detail: None,
                labels: 0,
                road,
                gate,
                solid: true,
            };
        }
        let mut label = Box::new([NO_LABEL; CELLS]);
        let mut labels = 0u16;
        let mut stack: Vec<u16> = Vec::new();
        for first in 0..CELLS {
            if get(&blocked, first) || label[first] != NO_LABEL {
                continue;
            }
            // Corners are never cut, so four neighbours decide what hangs together.
            label[first] = labels;
            stack.push(first as u16);
            while let Some(cell) = stack.pop() {
                let (x, y) = (i32::from(cell) % CHUNK, i32::from(cell) / CHUNK);
                for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                    if !(0..CHUNK).contains(&nx) || !(0..CHUNK).contains(&ny) {
                        continue;
                    }
                    let next = index(nx, ny);
                    if !get(&blocked, next) && label[next] == NO_LABEL {
                        label[next] = labels;
                        stack.push(next as u16);
                    }
                }
            }
            labels += 1;
        }
        let label = match labels {
            1 => Labels::One,
            2..=256 => Labels::Few(Box::new(std::array::from_fn(|i| label[i] as u8))),
            _ => Labels::Many(label),
        };
        Self {
            detail: Some(Box::new(Detail {
                blocked: *blocked,
                label,
            })),
            labels,
            road,
            gate,
            solid: false,
        }
    }

    fn is_like(&self, ground: &Ground) -> bool {
        let as_blocked = match (&self.detail, &ground.blocked) {
            (_, blocked) if self.solid => blocked.as_deref().is_some_and(is_full),
            (Some(detail), Some(bits)) => detail.blocked == **bits,
            (None, Some(bits)) => bits.iter().all(|w| *w == 0),
            (Some(_), None) => false,
            (None, None) => true,
        };
        as_blocked && self.road == ground.road && self.gate == ground.gate
    }

    /// The best way across is a straight line, wherever one goes.
    pub fn is_open(&self) -> bool {
        self.detail.is_none() && self.road.is_none() && !self.solid
    }

    pub fn road(&self) -> Option<&Bits> {
        self.road.as_deref()
    }

    /// 1 + the owner of the gate in this cell.
    pub fn gate(&self, cell: usize) -> u8 {
        self.gate.as_ref().map_or(0, |g| g[cell])
    }

    pub fn blocked(&self, cell: usize) -> bool {
        match &self.detail {
            Some(d) => get(&d.blocked, cell),
            None => self.solid,
        }
    }

    pub fn label(&self, cell: usize) -> u16 {
        match &self.detail {
            Some(d) if get(&d.blocked, cell) => NO_LABEL,
            Some(d) => match &d.label {
                Labels::One => 0,
                Labels::Few(label) => u16::from(label[cell]),
                Labels::Many(label) => label[cell],
            },
            None if self.solid => NO_LABEL,
            None => 0,
        }
    }
}

fn is_full(bits: &Bits) -> bool {
    bits.iter().all(|w| *w == u64::MAX)
}

pub fn get(bits: &Bits, cell: usize) -> bool {
    bits[cell / 64] >> (cell % 64) & 1 != 0
}

/// An opening between chunk `a` and the next one to the right or below, `b`.
#[derive(Clone, Copy, Debug)]
pub struct Portal {
    pub a: u32,
    pub b: u32,
    pub label_a: u16,
    pub label_b: u16,
    /// The border runs along y (crossed in x), or along x.
    pub crossed_in_x: bool,
    /// World coordinate of the border, and the open cells along it.
    pub line: i32,
    pub lo: i32,
    pub hi: i32,
    /// A road leads through it.
    pub road: bool,
}

pub struct NavMap {
    /// Chunks in each direction.
    pub chunks: IVec2,
    chunk: Vec<Arc<Chunk>>,
    pub portals: Vec<Portal>,
    /// Where those of each chunk to its right and lower neighbour begin.
    own_start: Vec<u32>,
    /// Portals of chunk `c`: `ids[start[c]..start[c + 1]]`.
    portal_start: Vec<u32>,
    portal_ids: Vec<u32>,
    /// Areas of the whole map that hang together, by chunk and label.
    region_start: Vec<u32>,
    region: Vec<u32>,
    /// Cells with a road, and whether there is any gate.
    pub paved: u32,
    pub gated: bool,
}

impl NavMap {
    /// Builds the map from the blocked cells of each chunk (`None`: all open).
    pub fn build<G: Into<Ground>>(chunks: IVec2, ground: impl Fn(IVec2) -> G + Sync) -> Self {
        let chunk = (0..chunks.x * chunks.y)
            .into_par_iter()
            .map(|c| Arc::new(Chunk::new(ground(ivec2(c % chunks.x, c / chunks.x)).into())))
            .collect();
        Self::link(chunks, chunk, None)
    }

    /// The map after the ground of the chunks touching `min..max` (metres) has changed, or nothing if it is as
    /// open as before.
    pub fn edited<G: Into<Ground>>(
        &self,
        min: Vec2,
        max: Vec2,
        ground: impl Fn(IVec2) -> G + Sync,
    ) -> Option<Self> {
        let (lo, hi) = self.chunks_touching(min, max);
        let mut new = Vec::new();
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let c = (y * self.chunks.x + x) as usize;
                let ground = ground(ivec2(x, y)).into();
                if !self.chunk[c].is_like(&ground) {
                    new.push((c, Arc::new(Chunk::new(ground))));
                }
            }
        }
        if new.is_empty() {
            return None;
        }
        let mut chunk = self.chunk.clone();
        let changed: Vec<usize> = new.iter().map(|n| n.0).collect();
        for (c, changed) in new {
            chunk[c] = changed;
        }
        Some(Self::link(self.chunks, chunk, Some((self, &changed))))
    }

    pub fn chunks_touching(&self, min: Vec2, max: Vec2) -> (IVec2, IVec2) {
        let last = self.chunks - 1;
        (
            (min.floor().as_ivec2() / CHUNK).clamp(IVec2::ZERO, last),
            (max.floor().as_ivec2() / CHUNK).clamp(IVec2::ZERO, last),
        )
    }

    /// Finds the openings between the chunks and what hangs together. Only the numbers of the chunks that have
    /// `changed` since the map `before` can be different.
    fn link(chunks: IVec2, chunk: Vec<Arc<Chunk>>, before: Option<(&NavMap, &[usize])>) -> Self {
        let count = chunk.len();
        let width = chunks.x as usize;
        let find = |c: usize| {
            let at = ivec2(c as i32 % chunks.x, c as i32 / chunks.x);
            let mut found = Vec::new();
            if at.x + 1 < chunks.x {
                openings(&chunk, c, c + 1, at, true, &mut found);
            }
            if at.y + 1 < chunks.y {
                openings(&chunk, c, c + width, at, false, &mut found);
            }
            found
        };
        let mut own_start = Vec::with_capacity(count + 1);
        let mut portals: Vec<Portal> = Vec::new();
        if let Some((before, changed)) = before {
            // An opening belongs to the chunk on its left or above it.
            let mut anew: Vec<usize> = changed
                .iter()
                .flat_map(|c| [Some(*c), c.checked_sub(1), c.checked_sub(width)])
                .flatten()
                .collect();
            anew.sort_unstable();
            anew.dedup();
            portals.reserve(before.portals.len() + 64);
            let mut from = 0;
            for c in anew.into_iter().chain([count]) {
                // Everything up to the next changed one stays as it is.
                let old = before.own_start[from]..before.own_start[c];
                let shift = portals.len() as u32;
                let starts = &before.own_start[from..c];
                own_start.extend(starts.iter().map(|s| s - old.start + shift));
                portals.extend_from_slice(&before.portals[old.start as usize..old.end as usize]);
                own_start.push(portals.len() as u32);
                if c < count {
                    portals.extend(find(c));
                }
                from = c + 1;
            }
        } else {
            let found: Vec<Vec<Portal>> = (0..count).into_par_iter().map(find).collect();
            for own in found {
                own_start.push(portals.len() as u32);
                portals.extend(own);
            }
            own_start.push(portals.len() as u32);
        }

        let mut portal_start = vec![0u32; count + 1];
        for p in &portals {
            portal_start[p.a as usize + 1] += 1;
            portal_start[p.b as usize + 1] += 1;
        }
        for c in 0..count {
            portal_start[c + 1] += portal_start[c];
        }
        let mut next = portal_start.clone();
        let mut portal_ids = vec![0u32; portals.len() * 2];
        for (id, p) in portals.iter().enumerate() {
            for c in [p.a, p.b] {
                portal_ids[next[c as usize] as usize] = id as u32;
                next[c as usize] += 1;
            }
        }

        let mut region_start = vec![0u32; count + 1];
        for c in 0..count {
            region_start[c + 1] = region_start[c] + u32::from(chunk[c].labels);
        }
        let mut region: Vec<u32> = (0..region_start[count]).collect();
        fn root(region: &mut [u32], mut i: u32) -> u32 {
            while region[i as usize] != i {
                region[i as usize] = region[region[i as usize] as usize];
                i = region[i as usize];
            }
            i
        }
        for p in &portals {
            let a = root(
                &mut region,
                region_start[p.a as usize] + u32::from(p.label_a),
            );
            let b = root(
                &mut region,
                region_start[p.b as usize] + u32::from(p.label_b),
            );
            region[a.max(b) as usize] = a.min(b);
        }
        for i in 0..region.len() as u32 {
            region[i as usize] = root(&mut region, i);
        }

        let roads = chunk.iter().filter_map(|c| c.road());
        Self {
            chunks,
            paved: roads.flatten().map(|w| w.count_ones()).sum(),
            gated: chunk.iter().any(|c| c.gate.is_some()),
            chunk,
            portals,
            own_start,
            portal_start,
            portal_ids,
            region_start,
            region,
        }
    }

    pub fn size(&self) -> Vec2 {
        (self.chunks * CHUNK).as_vec2()
    }

    /// Not a single cell is free.
    pub fn is_closed(&self) -> bool {
        self.region.is_empty()
    }

    pub fn chunk(&self, c: u32) -> &Chunk {
        &self.chunk[c as usize]
    }

    pub fn shared_chunk(&self, c: u32) -> Arc<Chunk> {
        self.chunk[c as usize].clone()
    }

    pub fn portals_of(&self, c: u32) -> &[u32] {
        let c = c as usize;
        &self.portal_ids[self.portal_start[c] as usize..self.portal_start[c + 1] as usize]
    }

    /// World position of a chunk's corner.
    pub fn corner(&self, c: u32) -> IVec2 {
        ivec2(c as i32 % self.chunks.x, c as i32 / self.chunks.x) * CHUNK
    }

    /// Chunk and cell within it, if the point is on the map.
    pub fn locate(&self, p: Vec2) -> Option<(u32, usize)> {
        self.locate_cell(p.floor().as_ivec2())
    }

    fn locate_cell(&self, cell: IVec2) -> Option<(u32, usize)> {
        let size = self.chunks * CHUNK;
        if cell.x < 0 || cell.y < 0 || cell.x >= size.x || cell.y >= size.y {
            return None;
        }
        let at = cell / CHUNK;
        let local = cell - at * CHUNK;
        Some((
            (at.y * self.chunks.x + at.x) as u32,
            index(local.x, local.y),
        ))
    }

    pub fn blocked(&self, p: Vec2) -> bool {
        self.blocked_cell(p.floor().as_ivec2())
    }

    pub fn blocked_cell(&self, cell: IVec2) -> bool {
        self.locate_cell(cell)
            .is_none_or(|(c, cell)| self.chunk(c).blocked(cell))
    }

    /// Nothing can be built in this cell: it is blocked, or there is a road or a gate.
    pub fn used_cell(&self, p: IVec2) -> bool {
        self.blocked_cell(p)
            || (self.paved > 0 || self.gated) && {
                let p = p.as_vec2() + 0.5;
                self.on_road(p)
                    || self
                        .locate(p)
                        .is_some_and(|(c, cell)| self.chunk(c).gate(cell) > 0)
            }
    }

    /// A road leads through this place.
    pub fn on_road(&self, p: Vec2) -> bool {
        self.paved > 0
            && self
                .locate(p)
                .is_some_and(|(c, cell)| self.chunk(c).road().is_some_and(|r| get(r, cell)))
    }

    /// A gate that is not one of these owners' is in the way from `a` to `b`. Whoever stands in one already
    /// gets out of it.
    pub fn barred(&self, a: Vec2, b: Vec2, friends: u8) -> bool {
        let closed = |p: Vec2| {
            self.locate(p).is_some_and(|(c, cell)| {
                let gate = self.chunk(c).gate(cell);
                gate > 0 && friends >> (gate - 1) & 1 == 0
            })
        };
        let steps = (a.distance(b) * 2.0).ceil().max(1.0);
        !closed(a) && (1..=steps as i32).any(|i| closed(a.lerp(b, i as f32 / steps)))
    }

    /// Two free points with the same region can reach each other.
    pub fn region(&self, p: Vec2) -> Option<u32> {
        let (c, cell) = self.locate(p)?;
        self.region_of(c, self.chunk(c).label(cell))
    }

    pub fn region_of(&self, c: u32, label: u16) -> Option<u32> {
        (label != NO_LABEL)
            .then(|| self.region[(self.region_start[c as usize] + u32::from(label)) as usize])
    }

    /// Nothing blocks the straight way from `a` to `b`.
    pub fn clear(&self, a: Vec2, b: Vec2) -> bool {
        let (Some((ca, cell_a)), Some((cb, cell_b))) = (self.locate(a), self.locate(b)) else {
            return false;
        };
        if ca == cb {
            let chunk = self.chunk(ca);
            if chunk.detail.is_none() {
                return true;
            }
            if cell_a == cell_b {
                return !chunk.blocked(cell_a);
            }
        }
        let mut cell = a.floor().as_ivec2();
        let last = b.floor().as_ivec2();
        let way = b - a;
        let step = ivec2(way.x.signum() as i32, way.y.signum() as i32);
        let per = Vec2::new(1.0 / way.x.abs().max(1e-9), 1.0 / way.y.abs().max(1e-9));
        let mut next = Vec2::new(
            if way.x > 0.0 {
                cell.x as f32 + 1.0 - a.x
            } else {
                a.x - cell.x as f32
            },
            if way.y > 0.0 {
                cell.y as f32 + 1.0 - a.y
            } else {
                a.y - cell.y as f32
            },
        ) * per;
        let mut left = (last - cell).abs().element_sum();
        loop {
            if self.blocked_cell(cell) {
                return false;
            }
            if left <= 0 {
                return true;
            }
            left -= 1;
            if next.x < next.y {
                cell.x += step.x;
                next.x += per.x;
            } else {
                cell.y += step.y;
                next.y += per.y;
            }
        }
    }

    /// The free point nearest to `p` that belongs to `region` (any, if `None`), at most `reach` metres away.
    pub fn nearest_free(&self, p: Vec2, region: Option<u32>, reach: i32) -> Option<Vec2> {
        let fits = |q: Vec2| match region {
            Some(_) => self.region(q) == region,
            None => !self.blocked(q),
        };
        if fits(p) {
            return Some(p);
        }
        let middle = p.floor().as_ivec2();
        let mut best: Option<(f32, Vec2)> = None;
        for ring in 1..=reach {
            if best.is_some_and(|(d, _)| d <= ((ring - 1) as f32).powi(2)) {
                break;
            }
            let mut visit = |cell: IVec2| {
                let q = cell.as_vec2() + 0.5;
                let d = q.distance_squared(p);
                if best.is_none_or(|(b, _)| d < b) && fits(q) {
                    best = Some((d, q));
                }
            };
            for i in -ring..=ring {
                visit(middle + ivec2(i, -ring));
                visit(middle + ivec2(i, ring));
                visit(middle + ivec2(-ring, i));
                visit(middle + ivec2(ring, i));
            }
        }
        best.map(|(_, q)| q)
    }
}

fn openings(
    chunk: &[Arc<Chunk>],
    a: usize,
    b: usize,
    at: IVec2,
    crossed_in_x: bool,
    found: &mut Vec<Portal>,
) {
    let (first, second) = (&chunk[a], &chunk[b]);
    let cells = |k: i32| {
        if crossed_in_x {
            (index(CHUNK - 1, k), index(0, k))
        } else {
            (index(k, CHUNK - 1), index(k, 0))
        }
    };
    let corner = at * CHUNK;
    let (line, along) = if crossed_in_x {
        (corner.x + CHUNK, corner.y)
    } else {
        (corner.y + CHUNK, corner.x)
    };
    let paved = |chunk: &Chunk, cell| chunk.road().is_some_and(|r| get(r, cell));
    let mut from: Option<(i32, bool)> = None;
    for k in 0..=CHUNK {
        // A road is an opening of its own, so that a search can go along it.
        let free = (k < CHUNK)
            .then(|| cells(k))
            .filter(|(i, j)| !first.blocked(*i) && !second.blocked(*j))
            .map(|(i, j)| paved(first, i) && paved(second, j));
        if let Some((lo, road)) = from
            && free != Some(road)
        {
            let (i, j) = cells(lo);
            found.push(Portal {
                a: a as u32,
                b: b as u32,
                label_a: first.label(i),
                label_b: second.label(j),
                crossed_in_x,
                line,
                lo: along + lo,
                hi: along + k,
                road,
            });
            from = None;
        }
        if from.is_none() {
            from = free.map(|road| (k, road));
        }
    }
}

/// Outline of something that blocks the ground.
#[derive(Clone, Debug)]
pub enum Shape {
    Circle {
        middle: Vec2,
        radius: f32,
    },
    Box {
        middle: Vec2,
        half: Vec2,
        angle: f32,
    },
    /// Convex, corners in order.
    Polygon(Vec<Vec2>),
}

impl Shape {
    pub fn bounds(&self) -> (Vec2, Vec2) {
        match self {
            Shape::Circle { middle, radius } => (*middle - *radius, *middle + *radius),
            Shape::Box {
                middle,
                half,
                angle,
            } => {
                let (s, c) = angle.sin_cos();
                let reach = Vec2::new(
                    (c * half.x).abs() + (s * half.y).abs(),
                    (s * half.x).abs() + (c * half.y).abs(),
                );
                (*middle - reach, *middle + reach)
            }
            Shape::Polygon(corners) => {
                corners.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), p| {
                    (lo.min(*p), hi.max(*p))
                })
            }
        }
    }

    /// The shape overlaps the cell. Touching its edge is not enough, so a wall that ends on a cell border does
    /// not block the cell beside it.
    fn overlaps(&self, cell: IVec2) -> bool {
        const SLACK: f32 = 1.0 / 16.0;
        let middle_of_cell = cell.as_vec2() + 0.5;
        let half_cell = 0.5 - SLACK;
        match self {
            Shape::Circle { middle, radius } => {
                let gap = ((*middle - middle_of_cell).abs() - half_cell).max(Vec2::ZERO);
                gap.length_squared() < radius * radius
            }
            Shape::Box {
                middle,
                half,
                angle,
            } => {
                let d = middle_of_cell - *middle;
                let (s, c) = angle.sin_cos();
                let turned = Vec2::new(c * d.x + s * d.y, c * d.y - s * d.x);
                let reach = half_cell * (s.abs() + c.abs());
                let spread = Vec2::new(
                    (c * half.x).abs() + (s * half.y).abs(),
                    (s * half.x).abs() + (c * half.y).abs(),
                );
                (turned.abs() - *half).max_element() < reach
                    && (d.abs() - spread).max_element() < half_cell
            }
            Shape::Polygon(corners) => {
                let middle = corners.iter().sum::<Vec2>() / corners.len() as f32;
                (0..corners.len()).all(|i| {
                    let (p, q) = (corners[i], corners[(i + 1) % corners.len()]);
                    let mut normal = (q - p).perp().normalize_or_zero();
                    if normal.dot(middle - p) > 0.0 {
                        normal = -normal;
                    }
                    let reach = half_cell * (normal.x.abs() + normal.y.abs());
                    normal.dot(middle_of_cell - p) < reach
                })
            }
        }
    }

    /// Marks the cells of chunk `at` that the shape covers.
    pub fn stamp(&self, at: IVec2, bits: &mut Option<Box<Bits>>) {
        let corner = at * CHUNK;
        let (min, max) = self.bounds();
        let lo = (min.floor().as_ivec2() - corner).max(IVec2::ZERO);
        let hi = (max.floor().as_ivec2() - corner).min(IVec2::splat(CHUNK - 1));
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                if self.overlaps(corner + ivec2(x, y)) {
                    block(bits, index(x, y));
                }
            }
        }
    }
}

pub fn block(bits: &mut Option<Box<Bits>>, cell: usize) {
    bits.get_or_insert_with(|| Box::new([0; WORDS]))[cell / 64] |= 1 << (cell % 64);
}

pub fn open(bits: &mut Option<Box<Bits>>, cell: usize) {
    if let Some(bits) = bits {
        bits[cell / 64] &= !(1 << (cell % 64));
    }
}
