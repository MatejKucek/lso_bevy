//! Who is where, for everything that looks for targets: units sorted into 32 m cells, and which owners have
//! something in each cell of 32 and of 256 m, by layer. The counterpart of `AgentSpatialGrid`.

use super::buildings::BuildingKind;
use super::fight::Gun;
use super::frame::Frame;
use super::nation::powers::{Skills, luck};
use super::rounds::Target;
use super::units::SUBMERGED;
use super::vision::Vision;
use super::weapons::{Armor, WeaponDef};
use super::works::garrison::Shelter;
use super::{Building, Health, Height, Owners, Pos, Seen, Unit};
use crate::nav::Nav;
use bevy::math::{IVec2, Vec2, ivec2};
use bevy::prelude::*;
use rayon::prelude::*;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering::Relaxed};

#[derive(Clone, Copy)]
pub struct Spot {
    pub at: Vec2,
    pub row: u32,
    pub owner: u8,
    /// One of the bits of `layer`.
    pub layer: u8,
    pub armor: u8,
    /// Owners who see it, with eyes, radar or sonar.
    pub seen: Owners,
}

/// A building as a target.
#[derive(Clone, Copy)]
pub struct Stand {
    pub id: Entity,
    pub kind: BuildingKind,
    pub owner: u8,
    pub seen: Owners,
    pub frame: Frame,
}

impl Stand {
    /// The place of its walls that is nearest to `p`.
    pub fn near(&self, p: Vec2) -> Vec2 {
        self.frame.near(p)
    }
}

const CELL: f32 = 32.0;
/// Fine cells along the side of a coarse one.
const COARSE: i32 = 8;
/// Weapons that reach farther go through the coarse cells.
const FAR: f32 = 1000.0;
/// Fine cells in a coarse one.
const INNER: usize = (COARSE * COARSE) as usize;
const LAYERS: usize = 4;

/// Owners who have something in a cell, for each layer.
type Who = [Owners; LAYERS];

/// The bits of `owners` in all layers of `hits`.
fn spread(owners: Owners, hits: u8) -> Who {
    std::array::from_fn(|l| if hits >> l & 1 != 0 { owners } else { 0 })
}

fn meets(who: &Who, want: &Who) -> bool {
    let both = who.iter().zip(want).map(|(a, b)| a & b);
    both.fold(0, |all, one| all | one) != 0
}

/// The fine cells of a coarse one that has units in it. On a large map these are few, and the others cost nothing.
struct Block {
    /// Its units: `spots[start[c]..start[c + 1]]` for cell `c`.
    start: [u32; INNER + 1],
    who: [Who; INNER],
    /// Those of all its cells together.
    all: Who,
}

const EMPTY: Block = Block {
    start: [0; INNER + 1],
    who: [[0; LAYERS]; INNER],
    all: [0; LAYERS],
};
const NO_BLOCK: u32 = u32::MAX;

#[derive(Resource)]
pub struct Sight {
    size: IVec2,
    coarse_size: IVec2,
    /// Who is in each coarse cell, and the place of its fine ones in `blocks`.
    coarse: Vec<Who>,
    block: Vec<u32>,
    blocks: Vec<Block>,
    /// The coarse cells with units, in the order of `blocks`.
    taken: Vec<u32>,
    /// Owners of buildings in each coarse cell, and the cells that have any.
    built: Vec<Owners>,
    housed: Vec<u32>,
    /// Coarse and fine cell of each unit, by row.
    cell: Vec<u32>,
    /// The rows of all units, block by block, and where those of each block begin.
    rows: Vec<u32>,
    first: Vec<u32>,
    /// Walls, until all other buildings are in `standing`.
    walls: Vec<Stand>,
    pub spots: Vec<Spot>,
    /// All buildings; behind this many of them come the walls, which nobody shoots at by himself.
    pub standing: Vec<Stand>,
    pub houses: usize,
    /// What each unit, by row, and each building has been dealt in this tick.
    pub damage: Vec<AtomicI32>,
    pub building_damage: Vec<AtomicI32>,
    /// Whoever has harmed each unit last, as the bits of the entity.
    pub killer: Vec<AtomicU64>,
    pub building_killer: Vec<AtomicU64>,
}

/// What a shooter is after.
pub struct Search<'a> {
    pub from: Vec2,
    pub def: &'a WeaponDef,
    pub range: f32,
    pub enemies: Owners,
    /// Whoever sees for it.
    pub friends: Owners,
    /// Whether nothing is in the way of a shot; only asked for the most promising.
    pub free: &'a dyn Fn(&Spot) -> bool,
}

/// Targets that are asked for a free line before the search is given up.
const MOST_LINES: u32 = 12;

impl Sight {
    pub fn new(map: Vec2) -> Self {
        let size = (map / CELL).ceil().as_ivec2();
        let coarse_size = (size + COARSE - 1) / COARSE;
        let coarse = (coarse_size.x * coarse_size.y) as usize;
        Self {
            size,
            coarse_size,
            coarse: vec![[0; LAYERS]; coarse],
            block: vec![NO_BLOCK; coarse],
            blocks: Vec::new(),
            taken: Vec::new(),
            built: vec![0; coarse],
            housed: Vec::new(),
            cell: Vec::new(),
            rows: Vec::new(),
            first: Vec::new(),
            walls: Vec::new(),
            spots: Vec::new(),
            standing: Vec::new(),
            houses: 0,
            damage: Vec::new(),
            building_damage: Vec::new(),
            killer: Vec::new(),
            building_killer: Vec::new(),
        }
    }

    /// Takes `damage` off the target with this row or index.
    pub fn hit(&self, target: Target, index: usize, damage: i32, by: Entity) {
        match target {
            Target::Unit(_) => {
                self.damage[index].fetch_add(damage, Relaxed);
                self.blame(index, by);
            }
            Target::Building(_) => {
                self.building_damage[index].fetch_add(damage, Relaxed);
                self.building_killer[index].fetch_max(by.to_bits(), Relaxed);
            }
        }
    }

    pub fn blame(&self, row: usize, by: Entity) {
        // The highest of several, so that it is always the same one.
        self.killer[row].fetch_max(by.to_bits(), Relaxed);
    }

    fn cell_of(&self, p: Vec2) -> IVec2 {
        (p / CELL)
            .floor()
            .as_ivec2()
            .clamp(IVec2::ZERO, self.size - 1)
    }

    /// Any of the cells of 256 m around `p` has one of these bits.
    fn any<T>(&self, map: &[T], p: Vec2, range: f32, wanted: impl Fn(&T) -> bool) -> bool {
        let lo = self.cell_of(p - range) / COARSE;
        let hi = self.cell_of(p + range) / COARSE;
        (lo.y..=hi.y).any(|y| {
            let row = (y * self.coarse_size.x) as usize;
            map[row + lo.x as usize..=row + hi.x as usize]
                .iter()
                .any(&wanted)
        })
    }

    /// A building of one of `owners` could be within `range`.
    pub fn any_built(&self, p: Vec2, range: f32, owners: Owners) -> bool {
        self.any(&self.built, p, range, |o| o & owners != 0)
    }

    /// The units in this fine cell, if there are any of those that are wanted.
    fn in_cell(&self, at: IVec2, want: &Who) -> &[Spot] {
        let coarse = at / COARSE;
        let block = self.block[(coarse.y * self.coarse_size.x + coarse.x) as usize];
        let Some(block) = self.blocks.get(block as usize) else {
            return &[];
        };
        let c = inner(at);
        if !meets(&block.who[c], want) {
            return &[];
        }
        &self.spots[block.start[c] as usize..block.start[c + 1] as usize]
    }

    /// The best target: near, and one the weapon can hurt.
    pub fn best(&self, search: &Search) -> Option<Spot> {
        let def = search.def;
        let want = spread(search.enemies, def.hits);
        let (p, range) = (search.from, search.range);
        if !self.any(&self.coarse, p, range, |o| meets(o, &want)) {
            return None;
        }
        let effect = def.warhead.worth();
        let mut best = (f32::MAX, None);
        let mut lines = 0;
        let visit = |c: IVec2, lines: &mut u32, best: &mut (f32, Option<Spot>)| {
            for spot in self.in_cell(c, &want) {
                if search.enemies >> spot.owner & 1 == 0
                    || spot.layer & def.hits == 0
                    || spot.seen & search.friends == 0
                {
                    continue;
                }
                let effect = effect[spot.armor as usize];
                let distance = spot.at.distance(p);
                let score = distance * (2.0 - effect);
                if distance > range || distance < def.least || effect <= 0.0 || score >= best.0 {
                    continue;
                }
                if *lines < MOST_LINES {
                    if !(search.free)(spot) {
                        *lines += 1;
                        continue;
                    }
                    *best = (score, Some(*spot));
                }
            }
        };
        if range > FAR {
            let middle = self.cell_of(p) / COARSE;
            let side = CELL * COARSE as f32;
            spiral(
                middle,
                self.coarse_size,
                (range / side).ceil() as i32,
                |ring, at| {
                    if best.0 <= (ring - 1).max(0) as f32 * side {
                        return false;
                    }
                    if meets(
                        &self.coarse[(at.y * self.coarse_size.x + at.x) as usize],
                        &want,
                    ) {
                        let lo = at * COARSE;
                        let hi = (lo + COARSE).min(self.size);
                        for y in lo.y..hi.y {
                            for x in lo.x..hi.x {
                                visit(ivec2(x, y), &mut lines, &mut best);
                            }
                        }
                    }
                    true
                },
            );
        } else {
            let middle = self.cell_of(p);
            spiral(
                middle,
                self.size,
                (range / CELL).ceil() as i32,
                |ring, at| {
                    // Everything in this ring and beyond is at least this far away.
                    if best.0 <= (ring - 1).max(0) as f32 * CELL {
                        return false;
                    }
                    visit(at, &mut lines, &mut best);
                    true
                },
            );
        }
        best.1
    }

    /// Calls `visit` for every unit of `owners` in `layers` whose middle is within `reach`.
    pub fn around(
        &self,
        p: Vec2,
        reach: f32,
        owners: Owners,
        layers: u8,
        mut visit: impl FnMut(&Spot),
    ) {
        let want = spread(owners, layers);
        if !self.any(&self.coarse, p, reach, |o| meets(o, &want)) {
            return;
        }
        let (lo, hi) = (self.cell_of(p - reach), self.cell_of(p + reach));
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                for spot in self.in_cell(ivec2(x, y), &want) {
                    if owners >> spot.owner & 1 != 0
                        && spot.layer & layers != 0
                        && spot.at.distance_squared(p) <= reach * reach
                    {
                        visit(spot);
                    }
                }
            }
        }
    }
}

/// The number of a fine cell within its coarse one.
fn inner(at: IVec2) -> usize {
    let at = at % COARSE;
    (at.y * COARSE + at.x) as usize
}

/// Goes through the cells around `middle` ring by ring, until `visit` has had enough.
fn spiral(middle: IVec2, size: IVec2, rings: i32, mut visit: impl FnMut(i32, IVec2) -> bool) {
    let mut at = |ring: i32, c: IVec2| -> bool {
        if c.cmplt(IVec2::ZERO).any() || c.cmpge(size).any() {
            return true;
        }
        visit(ring, c)
    };
    if !at(0, middle) {
        return;
    }
    for ring in 1..=rings {
        for i in -ring..ring {
            let go_on = at(ring, middle + ivec2(i, -ring))
                && at(ring, middle + ivec2(ring, i))
                && at(ring, middle + ivec2(-i, ring))
                && at(ring, middle + ivec2(-ring, -i));
            if !go_on {
                return;
            }
        }
    }
}

/// Sorts all units into the cells and notes who sees them.
pub fn gather(
    mut sight: ResMut<Sight>,
    vision: Res<Vision>,
    nav: Res<Nav>,
    skills: Skills,
    mut units: Query<(Entity, &Pos, &Unit, &Height, &Shelter, &Gun, &mut Seen)>,
    mut buildings: Query<(Entity, &mut Building), (With<Health>, With<Gun>, Without<Unit>)>,
) {
    let sight = &mut *sight;
    for c in sight.housed.drain(..) {
        sight.built[c as usize] = 0;
    }
    sight.standing.clear();
    for (id, mut b) in &mut buildings {
        let seen = vision.at(b.at) | 1 << b.owner;
        b.noticed |= seen;
        let stand = Stand {
            id,
            kind: b.kind,
            owner: b.owner,
            seen,
            frame: b.frame(),
        };
        // All cells it reaches into: a blast near its wall must find it, too.
        let reach = stand.frame.half.length();
        let lo = sight.cell_of(b.at - reach) / COARSE;
        let hi = sight.cell_of(b.at + reach) / COARSE;
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let c = (y * sight.coarse_size.x + x) as usize;
                if sight.built[c] == 0 {
                    sight.housed.push(c as u32);
                }
                sight.built[c] |= 1 << b.owner;
            }
        }
        if b.kind.is_wall() {
            sight.walls.push(stand);
        } else {
            sight.standing.push(stand);
        }
    }
    sight.houses = sight.standing.len();
    sight.standing.append(&mut sight.walls);
    sight
        .building_damage
        .resize_with(sight.standing.len(), AtomicI32::default);
    sight.building_killer.clear();
    sight
        .building_killer
        .resize_with(sight.standing.len(), AtomicU64::default);
    for c in sight.taken.drain(..) {
        sight.coarse[c as usize] = [0; LAYERS];
        sight.block[c as usize] = NO_BLOCK;
    }
    let Some((id, at, unit, height, shelter, gun, mut seen)) =
        units.contiguous_iter_mut().unwrap().next()
    else {
        sight.spots.clear();
        return;
    };
    sight.damage.resize_with(at.len(), AtomicI32::default);
    sight.killer.clear();
    sight.killer.resize_with(at.len(), AtomicU64::default);
    let seen = seen.bypass_change_detection();
    let (size, across) = (sight.size, sight.coarse_size.x);
    (id, at, unit, height, gun, &mut *seen)
        .into_par_iter()
        .with_min_len(2048)
        .map(|(id, p, unit, height, gun, seen)| {
            // Eyes do not find what is under water.
            seen.eyes = if unit.kind.def().class.is_sub() && height.now <= SUBMERGED {
                0
            } else if seen.hidden {
                vision.at(p.0) & seen.finders
            } else {
                vision.at(p.0)
            } | 1 << unit.owner;
            // Whoever shoots gives himself away, everybody else may be overlooked.
            let mut others = seen.eyes & !(1 << unit.owner);
            if skills.powers.stealth
                && others != 0
                && gun.target().is_none()
                && !gun.shells
                && skills.at(*unit, p.0).stealth > 0.0
            {
                let luck = luck(*id, nav.tick);
                while others != 0 {
                    let owner = others.trailing_zeros() as u8;
                    others &= others - 1;
                    if luck < skills.hidden(*unit, p.0, owner) {
                        seen.eyes &= !(1 << owner);
                    }
                }
            }
            let c = (p.0 / CELL).floor().as_ivec2().clamp(IVec2::ZERO, size - 1);
            ((c.y / COARSE * across + c.x / COARSE) as u32) << 6 | inner(c) as u32
        })
        .collect_into_vec(&mut sight.cell);
    // Which blocks there are, and whose rows belong to each. The rest every block does by itself.
    sight.first.clear();
    for c in &mut sight.cell {
        let coarse = (*c >> 6) as usize;
        if sight.block[coarse] == NO_BLOCK {
            sight.block[coarse] = sight.taken.len() as u32;
            sight.taken.push(coarse as u32);
            sight.first.push(0);
        }
        let block = sight.block[coarse];
        // From here on the block counts, not the coarse cell.
        *c = block << 6 | *c & 63;
        sight.first[block as usize] += 1;
    }
    let mut total = 0;
    for first in &mut sight.first {
        total += *first;
        *first = total;
    }
    sight.rows.resize(at.len(), 0);
    for (row, c) in sight.cell.iter().enumerate().rev() {
        let first = &mut sight.first[(c >> 6) as usize];
        *first -= 1;
        sight.rows[*first as usize] = row as u32;
    }
    let nobody = Spot {
        at: Vec2::ZERO,
        row: 0,
        owner: 0,
        layer: 0,
        armor: Armor::None as u8,
        seen: 0,
    };
    sight.spots.resize(at.len(), nobody);
    let count = sight.taken.len();
    if sight.blocks.len() < count {
        sight.blocks.resize_with(count, || EMPTY);
    }
    let (mut rows, mut spots) = (&sight.rows[..], &mut sight.spots[..]);
    let ends = sight.first.iter().skip(1).copied().chain([total]);
    let parts: Vec<_> = sight.blocks[..count]
        .iter_mut()
        .zip(sight.first.iter().zip(ends))
        .map(|(block, (first, end))| {
            let size = (end - first) as usize;
            let (own, others) = rows.split_at(size);
            let (places, free) = std::mem::take(&mut spots).split_at_mut(size);
            (rows, spots) = (others, free);
            (block, *first, own, places)
        })
        .collect();
    let (cell, seen) = (&sight.cell[..], &*seen);
    parts
        .into_par_iter()
        .with_min_len(16)
        .for_each(|(block, first, rows, spots)| {
            *block = EMPTY;
            let layer_of = |row: usize| unit[row].kind.layer_at(height[row].now);
            for row in rows {
                let row = *row as usize;
                let inner = (cell[row] & 63) as usize;
                let layer = layer_of(row).trailing_zeros() as usize;
                let bit = 1 << unit[row].owner;
                block.start[inner] += 1;
                block.who[inner][layer] |= bit;
                block.all[layer] |= bit;
            }
            let mut total = first;
            for start in &mut block.start {
                total += *start;
                *start = total;
            }
            for row in rows.iter().rev() {
                let row = *row as usize;
                let start = &mut block.start[(cell[row] & 63) as usize];
                *start -= 1;
                spots[(*start - first) as usize] = Spot {
                    at: at[row].0,
                    row: row as u32,
                    owner: unit[row].owner,
                    // Nobody hits whoever is inside a bunker.
                    layer: if shelter[row].inside { 0 } else { layer_of(row) },
                    armor: unit[row].kind.def().armor as u8,
                    seen: seen[row].eyes | seen[row].found,
                };
            }
        });
    for (coarse, block) in sight.taken.iter().zip(&sight.blocks) {
        sight.coarse[*coarse as usize] = block.all;
    }
}
