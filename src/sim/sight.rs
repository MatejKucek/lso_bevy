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
use super::{Building, Health, Height, OWNERS, Pos, Seen, Unit};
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
    pub seen: u8,
}

/// A building as a target.
#[derive(Clone, Copy)]
pub struct Stand {
    pub id: Entity,
    pub kind: BuildingKind,
    pub owner: u8,
    pub seen: u8,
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
/// Owners' bits of the layers lie side by side in one number.
const LAYERS: usize = 4;

/// The bits of `owners` in all layers of `hits`.
fn spread(owners: u8, hits: u8) -> u32 {
    (0..LAYERS)
        .filter(|l| hits >> l & 1 != 0)
        .map(|l| u32::from(owners) << (8 * l))
        .sum()
}

#[derive(Resource)]
pub struct Sight {
    size: IVec2,
    coarse_size: IVec2,
    start: Vec<u32>,
    who: Vec<u32>,
    coarse: Vec<u32>,
    /// Owners of buildings in each coarse cell.
    built: Vec<u8>,
    cell: Vec<u32>,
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
    pub enemies: u8,
    /// Whoever sees for it.
    pub friends: u8,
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
            start: vec![0; (size.x * size.y) as usize + 1],
            who: vec![0; (size.x * size.y) as usize],
            coarse: vec![0; coarse],
            built: vec![0; coarse],
            cell: Vec::new(),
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
    fn any<T: Copy>(&self, map: &[T], p: Vec2, range: f32, wanted: impl Fn(T) -> bool) -> bool {
        let lo = self.cell_of(p - range) / COARSE;
        let hi = self.cell_of(p + range) / COARSE;
        (lo.y..=hi.y).any(|y| {
            let row = (y * self.coarse_size.x) as usize;
            map[row + lo.x as usize..=row + hi.x as usize]
                .iter()
                .any(|o| wanted(*o))
        })
    }

    /// A building of one of `owners` could be within `range`.
    pub fn any_built(&self, p: Vec2, range: f32, owners: u8) -> bool {
        self.any(&self.built, p, range, |o| o & owners != 0)
    }

    fn in_cell(&self, c: usize) -> &[Spot] {
        &self.spots[self.start[c] as usize..self.start[c + 1] as usize]
    }

    /// The best target: near, and one the weapon can hurt.
    pub fn best(&self, search: &Search) -> Option<Spot> {
        let def = search.def;
        let want = spread(search.enemies, def.hits);
        let (p, range) = (search.from, search.range);
        if !self.any(&self.coarse, p, range, |o| o & want != 0) {
            return None;
        }
        let effect = def.warhead.worth();
        let mut best = (f32::MAX, None);
        let mut lines = 0;
        let mut visit = |c: usize, best: &mut (f32, Option<Spot>)| {
            if self.who[c] & want == 0 {
                return;
            }
            for spot in self.in_cell(c) {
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
                if lines < MOST_LINES {
                    if !(search.free)(spot) {
                        lines += 1;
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
                    if self.coarse[(at.y * self.coarse_size.x + at.x) as usize] & want != 0 {
                        let lo = at * COARSE;
                        let hi = (lo + COARSE).min(self.size);
                        for y in lo.y..hi.y {
                            for x in lo.x..hi.x {
                                visit((y * self.size.x + x) as usize, &mut best);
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
                    visit((at.y * self.size.x + at.x) as usize, &mut best);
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
        owners: u8,
        layers: u8,
        mut visit: impl FnMut(&Spot),
    ) {
        let want = spread(owners, layers);
        if !self.any(&self.coarse, p, reach, |o| o & want != 0) {
            return;
        }
        let (lo, hi) = (self.cell_of(p - reach), self.cell_of(p + reach));
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let c = (y * self.size.x + x) as usize;
                if self.who[c] & want == 0 {
                    continue;
                }
                for spot in self.in_cell(c) {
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
    sight.built.fill(0);
    sight.standing.clear();
    for walls in [false, true] {
        for (id, mut b) in &mut buildings {
            if b.kind.is_wall() != walls {
                continue;
            }
            let seen = vision.at(b.at) | 1 << b.owner;
            b.noticed |= seen;
            sight.standing.push(Stand {
                id,
                kind: b.kind,
                owner: b.owner,
                seen,
                frame: b.frame(),
            });
            // All cells it reaches into: a blast near its wall must find it, too.
            let reach = b.frame().half.length();
            let lo = sight.cell_of(b.at - reach) / COARSE;
            let hi = sight.cell_of(b.at + reach) / COARSE;
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    sight.built[(y * sight.coarse_size.x + x) as usize] |= 1 << b.owner;
                }
            }
        }
        if !walls {
            sight.houses = sight.standing.len();
        }
    }
    sight
        .building_damage
        .resize_with(sight.standing.len(), AtomicI32::default);
    sight.building_killer.clear();
    sight
        .building_killer
        .resize_with(sight.standing.len(), AtomicU64::default);
    sight.start.fill(0);
    sight.who.fill(0);
    sight.coarse.fill(0);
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
    let (size, width) = (sight.size, sight.size.x);
    (id, at, unit, height, gun, &mut *seen)
        .into_par_iter()
        .with_min_len(8192)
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
            if skills.powers.stealth && gun.target().is_none() && !gun.shells {
                for owner in (0..OWNERS as u8).filter(|o| *o != unit.owner) {
                    if luck(*id, nav.tick) < skills.hidden(*unit, p.0, owner) {
                        seen.eyes &= !(1 << owner);
                    }
                }
            }
            let c = (p.0 / CELL).floor().as_ivec2().clamp(IVec2::ZERO, size - 1);
            (c.y * width + c.x) as u32
        })
        .collect_into_vec(&mut sight.cell);
    let layer_of = |unit: &Unit, height: &Height| unit.kind.layer_at(height.now);
    for (row, c) in sight.cell.iter().enumerate() {
        sight.start[*c as usize] += 1;
        let layer = layer_of(&unit[row], &height[row]).trailing_zeros();
        sight.who[*c as usize] |= 1 << (8 * layer + u32::from(unit[row].owner));
    }
    let mut total = 0;
    for start in &mut sight.start {
        total += *start;
        *start = total;
    }
    let rows = sight
        .coarse
        .par_chunks_mut(sight.coarse_size.x as usize)
        .zip(sight.who.par_chunks((width * COARSE) as usize));
    rows.with_min_len(16).for_each(|(coarse, who)| {
        for row in who.chunks(width as usize) {
            for (coarse, who) in coarse.iter_mut().zip(row.chunks(COARSE as usize)) {
                *coarse |= who.iter().fold(0, |all, who| all | who);
            }
        }
    });
    let nobody = Spot {
        at: Vec2::ZERO,
        row: 0,
        owner: 0,
        layer: 0,
        armor: Armor::None as u8,
        seen: 0,
    };
    sight.spots.resize(at.len(), nobody);
    for row in (0..at.len()).rev() {
        let start = &mut sight.start[sight.cell[row] as usize];
        *start -= 1;
        sight.spots[*start as usize] = Spot {
            at: at[row].0,
            row: row as u32,
            owner: unit[row].owner,
            // Nobody hits whoever is inside a bunker.
            layer: if shelter[row].inside {
                0
            } else {
                layer_of(&unit[row], &height[row])
            },
            armor: unit[row].kind.def().armor as u8,
            seen: seen[row].eyes | seen[row].found,
        };
    }
}
