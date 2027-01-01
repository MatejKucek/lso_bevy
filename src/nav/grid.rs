//! Walkable ground: one bit per 1 m cell in chunks of 128 × 128, the connected areas inside each chunk, and
//! the openings ("portals") between neighbouring chunks.
//!
//! A map never changes. An edit makes a new one that shares every untouched chunk, so searches that are still
//! running on other threads keep reading the old map and nothing has to wait for them.

use crate::same::Same;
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

impl serde::Serialize for Chunk {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let Self {
            detail,
            labels,
            road,
            gate,
            solid,
        } = self;
        let detail = detail.as_ref().map(|d| {
            let Detail { blocked, label } = &**d;
            let label = match label {
                Labels::One => Vec::new(),
                Labels::Few(all) => all.iter().map(|l| u16::from(*l)).collect(),
                Labels::Many(all) => all.to_vec(),
            };
            (&blocked[..], label)
        });
        let road = road.as_ref().map(|r| &r[..]);
        let gate = gate.as_ref().map(|g| &g[..]);
        (detail, labels, road, gate, solid).serialize(to)
    }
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
#[derive(Clone, Copy, Debug, serde::Serialize)]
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

/// Chunks along the side of a block, which is what is shared and what is linked anew when something changes: an edit
/// costs the same however large the map is.
const BLOCK: i32 = 16;
const PER_BLOCK: usize = (BLOCK * BLOCK) as usize;

/// The chunks of a block, row by row. Those beyond the edge of the map are closed.
#[derive(Clone, serde::Serialize)]
struct Block {
    chunk: Vec<Arc<Chunk>>,
    paved: u32,
    gated: bool,
}

impl Block {
    fn new(chunk: Vec<Arc<Chunk>>) -> Self {
        let roads = chunk.iter().filter_map(|c| c.road());
        Self {
            paved: roads.flatten().map(|w| w.count_ones()).sum(),
            gated: chunk.iter().any(|c| c.gate.is_some()),
            chunk,
        }
    }
}

/// The openings of a block and what hangs together within it.
#[derive(serde::Serialize)]
struct Links {
    /// To the right and lower neighbours of its chunks, chunk by chunk. Those of chunk `c` that lead to the right are
    /// `start[c]..down[c]`, and those that lead down `down[c]..start[c + 1]`.
    portals: Vec<Portal>,
    #[serde(skip)]
    start: [u32; PER_BLOCK + 1],
    #[serde(skip)]
    down: [u32; PER_BLOCK],
    /// Areas that hang together without leaving the block, by chunk and label.
    #[serde(skip)]
    label_start: [u32; PER_BLOCK + 1],
    area: Vec<u32>,
    areas: u32,
}

/// An area of a block that hangs together with one of another block.
type Door = (u32, u32, u32);

#[derive(serde::Serialize)]
pub struct NavMap {
    /// Chunks in each direction.
    pub chunks: IVec2,
    /// Blocks from left to right.
    across: i32,
    #[serde(serialize_with = "crate::sim::sums::many")]
    block: Vec<Arc<Block>>,
    #[serde(serialize_with = "crate::sim::sums::many")]
    links: Vec<Arc<Links>>,
    /// How the areas of each block hang together with those to its right and below: own area, block, area there.
    doors: Vec<Arc<[Door]>>,
    /// Numbers of the first portal and the first area of each block, and after the last one how many there are.
    portal_start: Vec<u32>,
    area_start: Vec<u32>,
    /// Areas of the whole map that hang together.
    #[serde(serialize_with = "crate::sim::sums::many")]
    region: Vec<u32>,
    /// Cells with a road, and whether there is any gate.
    pub paved: u32,
    pub gated: bool,
}

fn root(of: &mut [u32], mut i: u32) -> u32 {
    while of[i as usize] != i {
        of[i as usize] = of[of[i as usize] as usize];
        i = of[i as usize];
    }
    i
}

fn unite(of: &mut [u32], a: u32, b: u32) {
    let (a, b) = (root(of, a), root(of, b));
    of[a.max(b) as usize] = a.min(b);
}

impl NavMap {
    /// Builds the map from the blocked cells of each chunk (`None`: all open).
    pub fn build<G: Into<Ground>>(chunks: IVec2, ground: impl Fn(IVec2) -> G + Sync) -> Self {
        let blocks = (chunks + BLOCK - 1) / BLOCK;
        let closed = Arc::new(Chunk {
            solid: true,
            ..Chunk::default()
        });
        let all = (0..blocks.element_product()).into_par_iter();
        let block = all.map(|b| {
            let first = ivec2(b % blocks.x, b / blocks.x) * BLOCK;
            let chunk = (0..PER_BLOCK as i32).into_par_iter().map(|c| {
                let at = first + ivec2(c % BLOCK, c / BLOCK);
                if at.cmpge(chunks).any() {
                    return closed.clone();
                }
                Arc::new(Chunk::new(ground(at).into()))
            });
            Arc::new(Block::new(chunk.collect()))
        });
        Self::link(chunks, block.collect(), None)
    }

    /// The map after the ground of the chunks touching `min..max` (metres) has changed, or nothing if it is as
    /// open as before.
    pub fn edited<G: Into<Ground>>(
        &self,
        min: Vec2,
        max: Vec2,
        ground: impl Fn(IVec2) -> G + Sync,
    ) -> Option<Self> {
        self.edited_at(&[(min, max)], |at, _| ground(at))
    }

    /// The same for several places at once, which takes hardly longer than for one. `ground` is also told which of
    /// the places the chunk belongs to.
    pub fn edited_at<G: Into<Ground>>(
        &self,
        places: &[(Vec2, Vec2)],
        ground: impl Fn(IVec2, usize) -> G + Sync,
    ) -> Option<Self> {
        let mut touched = Vec::new();
        for (i, (min, max)) in places.iter().enumerate() {
            let (lo, hi) = self.chunks_touching(*min, *max);
            for y in lo.y..=hi.y {
                touched.extend((lo.x..=hi.x).map(|x| (self.number(ivec2(x, y)), i)));
            }
        }
        touched.sort_unstable();
        touched.dedup_by_key(|t| t.0);
        let mut new = Vec::new();
        for (c, i) in touched {
            let ground = ground(self.place(c), i).into();
            if !self.chunk(c).is_like(&ground) {
                new.push((c, Arc::new(Chunk::new(ground))));
            }
        }
        if new.is_empty() {
            return None;
        }
        let changed: Vec<u32> = new.iter().map(|n| n.0).collect();
        let mut block = self.block.clone();
        for same in new.chunk_by(|a, b| a.0 / PER_BLOCK as u32 == b.0 / PER_BLOCK as u32) {
            let old = &mut block[same[0].0 as usize / PER_BLOCK];
            let mut chunk = old.chunk.clone();
            for (c, changed) in same {
                chunk[*c as usize % PER_BLOCK] = changed.clone();
            }
            *old = Arc::new(Block::new(chunk));
        }
        Some(Self::link(self.chunks, block, Some((self, &changed))))
    }

    pub fn chunks_touching(&self, min: Vec2, max: Vec2) -> (IVec2, IVec2) {
        let last = self.chunks - 1;
        (
            (min.floor().as_ivec2() / CHUNK).clamp(IVec2::ZERO, last),
            (max.floor().as_ivec2() / CHUNK).clamp(IVec2::ZERO, last),
        )
    }

    /// Finds the openings between the chunks and what hangs together. Only the blocks around those chunks that have
    /// `changed` since the map `before` are looked at.
    fn link(chunks: IVec2, block: Vec<Arc<Block>>, before: Option<(&NavMap, &[u32])>) -> Self {
        let across = (chunks.x + BLOCK - 1) / BLOCK;
        let count = block.len();
        let place = |b: usize| ivec2(b as i32 % across, b as i32 / across);
        // An opening belongs to the chunk on its left or above it, a door to the block there.
        let beside = |list: &[usize]| {
            let mut all = list.to_vec();
            all.extend(list.iter().filter(|b| place(**b).x > 0).map(|b| b - 1));
            let below = list.iter().filter(|b| place(**b).y > 0);
            all.extend(below.map(|b| b - across as usize));
            all.sort_unstable();
            all.dedup();
            all
        };
        let (links, doors);
        if let Some((before, changed)) = before {
            let mut anew: Vec<IVec2> = Vec::new();
            for c in changed {
                let at = before.place(*c);
                anew.extend([at, at - IVec2::X, at - IVec2::Y]);
            }
            anew.retain(|at| at.cmpge(IVec2::ZERO).all());
            let mut touched: Vec<usize> = anew
                .iter()
                .map(|at| before.number(*at) as usize / PER_BLOCK)
                .collect();
            touched.sort_unstable();
            touched.dedup();
            let mut list = before.links.clone();
            for &b in &touched {
                let is_new = |at: IVec2| anew.contains(&at);
                let old = &before.links[b];
                let new = Links::new(chunks, &block, b, |at, local| {
                    (!is_new(at)).then(|| old.of(local))
                });
                list[b] = Arc::new(new);
            }
            let mut ways = before.doors.clone();
            for b in beside(&touched) {
                ways[b] = find_doors(&list, across, b);
            }
            (links, doors) = (list, ways);
        } else {
            let all = (0..count).into_par_iter();
            let list: Vec<_> = all
                .map(|b| Arc::new(Links::new(chunks, &block, b, |_, _| None)))
                .collect();
            let all = (0..count).into_par_iter();
            doors = all.map(|b| find_doors(&list, across, b)).collect();
            links = list;
        }

        let sums = |size: &dyn Fn(&Links) -> u32| {
            let mut sum = 0;
            let mut starts = vec![0];
            starts.extend(links.iter().map(|l| {
                sum += size(l);
                sum
            }));
            starts
        };
        let portal_start = sums(&|l| l.portals.len() as u32);
        let area_start = sums(&|l| l.areas);
        let mut region: Vec<u32> = (0..area_start[count]).collect();
        for (b, doors) in doors.iter().enumerate() {
            for (own, other, area) in doors.iter() {
                let there = area_start[*other as usize] + area;
                unite(&mut region, area_start[b] + own, there);
            }
        }
        for i in 0..region.len() as u32 {
            region[i as usize] = root(&mut region, i);
        }
        Self {
            chunks,
            across,
            paved: block.iter().map(|b| b.paved).sum(),
            gated: block.iter().any(|b| b.gated),
            block,
            links,
            doors,
            portal_start,
            area_start,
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

    /// The number of the chunk at this place, counted in chunks.
    fn number(&self, at: IVec2) -> u32 {
        let (block, d) = (at / BLOCK, at % BLOCK);
        ((block.y * self.across + block.x) * PER_BLOCK as i32 + d.y * BLOCK + d.x) as u32
    }

    /// Where the chunk with this number is, counted in chunks.
    pub fn place(&self, c: u32) -> IVec2 {
        let (block, local) = (c as i32 / PER_BLOCK as i32, c as i32 % PER_BLOCK as i32);
        ivec2(block % self.across, block / self.across) * BLOCK
            + ivec2(local % BLOCK, local / BLOCK)
    }

    pub fn chunk(&self, c: u32) -> &Chunk {
        self.shared_chunk(c)
    }

    pub fn shared_chunk(&self, c: u32) -> &Arc<Chunk> {
        &self.block[c as usize / PER_BLOCK].chunk[c as usize % PER_BLOCK]
    }

    /// How many portals there are; their numbers are below this.
    pub fn portal_count(&self) -> u32 {
        self.portal_start[self.links.len()]
    }

    pub fn portals(&self) -> impl Iterator<Item = &Portal> {
        self.links.iter().flat_map(|l| &l.portals)
    }

    pub fn portal(&self, id: u32) -> &Portal {
        let block = self.portal_start.partition_point(|s| *s <= id) - 1;
        &self.links[block].portals[(id - self.portal_start[block]) as usize]
    }

    /// The portals of a chunk with their numbers: from above, from the left, to the right and down.
    pub fn portals_of(&self, c: u32) -> impl Iterator<Item = (u32, &Portal)> {
        const SIDE: usize = BLOCK as usize;
        let (block, local) = (c as usize / PER_BLOCK, c as usize % PER_BLOCK);
        let across = self.across as usize;
        let above = if local >= SIDE {
            Some((block, local - SIDE))
        } else {
            let above = block.checked_sub(across);
            above.map(|b| (b, local + PER_BLOCK - SIDE))
        };
        let left = if !local.is_multiple_of(SIDE) {
            Some((block, local - 1))
        } else {
            (!block.is_multiple_of(across)).then(|| (block - 1, local + SIDE - 1))
        };
        let part = |b: usize, range: std::ops::Range<u32>| {
            let first = self.portal_start[b] + range.start;
            let list = &self.links[b].portals[range.start as usize..range.end as usize];
            (first..).zip(list)
        };
        let above = above.map(|(b, c)| {
            let links = &self.links[b];
            part(b, links.down[c]..links.start[c + 1])
        });
        let left = left.map(|(b, c)| {
            let links = &self.links[b];
            part(b, links.start[c]..links.down[c])
        });
        let own = &self.links[block].start;
        let own = part(block, own[local]..own[local + 1]);
        above
            .into_iter()
            .flatten()
            .chain(left.into_iter().flatten())
            .chain(own)
    }

    /// World position of a chunk's corner.
    pub fn corner(&self, c: u32) -> IVec2 {
        self.place(c) * CHUNK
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
        Some((self.number(at), index(local.x, local.y)))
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
    pub fn barred(&self, a: Vec2, b: Vec2, friends: u64) -> bool {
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
        (label != NO_LABEL).then(|| {
            let block = c as usize / PER_BLOCK;
            let area = self.links[block].area_of(c as usize % PER_BLOCK, label);
            self.region[(self.area_start[block] + area) as usize]
        })
    }

    /// Whether there is free ground of this region in the chunk, or any at all.
    fn has(&self, c: u32, region: Option<u32>) -> bool {
        let labels = self.chunk(c).labels;
        labels > 0 && region.is_none_or(|r| (0..labels).any(|l| self.region_of(c, l) == Some(r)))
    }

    /// Free ground of this region, or any at all, is at least this many metres from `p` along one of the axes; `None`
    /// if it is farther than `reach`. Only looks at whole chunks.
    pub fn gap(&self, p: Vec2, region: Option<u32>, reach: i32) -> Option<i32> {
        let middle = p.floor().as_ivec2();
        let lo = ((middle - reach).div_euclid(IVec2::splat(CHUNK))).max(IVec2::ZERO);
        let hi = ((middle + reach).div_euclid(IVec2::splat(CHUNK))).min(self.chunks - 1);
        let mut best = None;
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let corner = ivec2(x, y) * CHUNK;
                let near = middle.clamp(corner, corner + CHUNK - 1);
                let far = (near - middle).abs().max_element();
                let nearer = far <= reach && best.is_none_or(|b| far < b);
                if nearer && self.has(self.number(ivec2(x, y)), region) {
                    best = Some(far);
                }
            }
        }
        best
    }

    /// Some point of this region lies within `reach` metres of `p` both ways, of those that are `step` metres apart.
    /// Chunks without the region, which are most where one asks in vain, are passed over at once.
    pub fn is_near(&self, p: Vec2, region: u32, reach: i32, step: i32) -> bool {
        (-reach..=reach).step_by(step as usize).any(|y| {
            let mut x = -reach;
            let mut last = (u32::MAX, false);
            while x <= reach {
                let q = p + ivec2(x, y).as_vec2();
                let Some((c, cell)) = self.locate(q) else {
                    x += step;
                    continue;
                };
                if last.0 != c {
                    last = (c, self.has(c, Some(region)));
                }
                if !last.1 {
                    let left = (self.corner(c).x + CHUNK) as f32 - q.x;
                    x += ((left / step as f32).ceil() as i32).max(1) * step;
                    continue;
                }
                if self.region_of(c, self.chunk(c).label(cell)) == Some(region) {
                    return true;
                }
                x += step;
            }
            false
        })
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
        // Rings get long. When the first ones have nothing, whole chunks tell where to go on.
        const CLOSE: i32 = 12;
        let mut skip = 0;
        for ring in 1..=reach {
            if ring == CLOSE && best.is_none() {
                skip = self.gap(p, region, reach)?;
            }
            if ring < skip {
                continue;
            }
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

impl Links {
    /// Those of block `b`. Where `old` still knows the openings of a chunk, nothing is looked for.
    fn new<'a>(
        chunks: IVec2,
        block: &[Arc<Block>],
        b: usize,
        old: impl Fn(IVec2, usize) -> Option<(&'a [Portal], usize)>,
    ) -> Self {
        let across = ((chunks.x + BLOCK - 1) / BLOCK) as usize;
        let first = ivec2((b % across) as i32, (b / across) as i32) * BLOCK;
        let own = &block[b].chunk;
        let mut portals: Vec<Portal> = Vec::new();
        let mut start = [0; PER_BLOCK + 1];
        let mut down = [0; PER_BLOCK];
        let mut label_start = [0; PER_BLOCK + 1];
        for local in 0..PER_BLOCK {
            let d = ivec2(local as i32 % BLOCK, local as i32 / BLOCK);
            let at = first + d;
            let from = portals.len();
            if at.cmpge(chunks).any() {
                down[local] = from as u32;
            } else if let Some((same, to_the_right)) = old(at, local) {
                portals.extend_from_slice(same);
                down[local] = (from + to_the_right) as u32;
            } else {
                let a = (b * PER_BLOCK + local, &*own[local]);
                if at.x + 1 < chunks.x {
                    let (b, local) = match d.x + 1 < BLOCK {
                        true => (b, local + 1),
                        false => (b + 1, local + 1 - BLOCK as usize),
                    };
                    let next = (b * PER_BLOCK + local, &*block[b].chunk[local]);
                    openings(a, next, at, true, &mut portals);
                }
                down[local] = portals.len() as u32;
                if at.y + 1 < chunks.y {
                    let (b, local) = match d.y + 1 < BLOCK {
                        true => (b, local + BLOCK as usize),
                        false => (b + across, local + BLOCK as usize - PER_BLOCK),
                    };
                    let next = (b * PER_BLOCK + local, &*block[b].chunk[local]);
                    openings(a, next, at, false, &mut portals);
                }
            }
            start[local + 1] = portals.len() as u32;
            label_start[local + 1] = label_start[local] + u32::from(own[local].labels);
        }
        let mut area: Vec<u32> = (0..label_start[PER_BLOCK]).collect();
        for p in &portals {
            if p.a as usize / PER_BLOCK == b && p.b as usize / PER_BLOCK == b {
                let number =
                    |c: u32, label: u16| label_start[c as usize % PER_BLOCK] + u32::from(label);
                unite(&mut area, number(p.a, p.label_a), number(p.b, p.label_b));
            }
        }
        // Numbers without gaps, in the order in which the areas come; the root of an area comes first.
        let mut areas = 0;
        for i in 0..area.len() {
            let first = area[i] as usize;
            area[i] = if first == i {
                areas += 1;
                areas - 1
            } else {
                // What it points to comes before it and has its number already.
                area[first]
            };
        }
        Self {
            portals,
            start,
            down,
            label_start,
            area,
            areas,
        }
    }

    /// The openings of one chunk, and how many of them lead to the right.
    fn of(&self, local: usize) -> (&[Portal], usize) {
        let from = self.start[local];
        let own = &self.portals[from as usize..self.start[local + 1] as usize];
        (own, (self.down[local] - from) as usize)
    }

    fn area_of(&self, local: usize, label: u16) -> u32 {
        self.area[(self.label_start[local] + u32::from(label)) as usize]
    }
}

/// How the areas of block `b` hang together with those of the blocks to its right and below.
fn find_doors(links: &[Arc<Links>], across: i32, b: usize) -> Arc<[Door]> {
    const SIDE: usize = BLOCK as usize;
    let own = &links[b];
    let mut doors: Vec<Door> = Vec::new();
    let mut add = |portals: std::ops::Range<u32>| {
        for p in &own.portals[portals.start as usize..portals.end as usize] {
            let (to, there) = (p.b as usize / PER_BLOCK, p.b as usize % PER_BLOCK);
            let here = own.area_of(p.a as usize % PER_BLOCK, p.label_a);
            let door = (here, to as u32, links[to].area_of(there, p.label_b));
            if !doors.contains(&door) {
                doors.push(door);
            }
        }
    };
    if (b + 1) % across as usize != 0 {
        let edge = (0..SIDE).map(|y| y * SIDE + SIDE - 1);
        edge.for_each(|c| add(own.start[c]..own.down[c]));
    }
    if b + (across as usize) < links.len() {
        let edge = PER_BLOCK - SIDE..PER_BLOCK;
        edge.for_each(|c| add(own.down[c]..own.start[c + 1]));
    }
    doors.into()
}

fn openings(
    (a, first): (usize, &Chunk),
    (b, second): (usize, &Chunk),
    at: IVec2,
    crossed_in_x: bool,
    found: &mut Vec<Portal>,
) {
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
#[derive(Clone, Debug, serde::Serialize)]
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
                let (s, c) = angle.same_sin_cos();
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
                let (s, c) = angle.same_sin_cos();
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
