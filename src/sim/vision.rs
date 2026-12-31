//! What each side sees: fog of war with hills in the way, radar, sonar and their jamming. Ports the rules of
//! `FogOfWarSystem` and `RadarSystem`.

use super::arms::Tasks;
use super::buildings::VISION;
use super::nation::powers::{Skills, luck};
use super::orbital::Orbit;
use super::smoke::{Cloud, Smoke};
use super::units::Domain;
use super::weapons::layer;
use super::{Building, Height, Land, OWNERS, Owners, Pos, Seen, Unit};
use crate::nav::Nav;
use bevy::math::{IVec2, Vec2, ivec2};
use bevy::prelude::*;
use rayon::prelude::*;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

/// Side of a cell in metres.
pub const CELL: f32 = 32.0;
/// Eyes above the ground: people, vehicles and buildings; and what of a target sticks out.
const EYES: f32 = 2.0;
const ROOF: f32 = 14.0;
const BODY: f32 = 2.0;
/// Every side's view is worked out anew this often.
const EVERY: u32 = 8;
/// From at least this many cells a side looks around in one tick. If it has more of them than that, they are spread
/// over the ticks until its next turn, so that no tick has to do all the work of a large army.
const SLICE: usize = 1024;
/// Ticks between two sweeps of a radar.
const SWEEP: u32 = 8;
/// Cells along the side of a tile. Only the tiles that somebody looks at are gone through.
pub const TILE: i32 = 32;
/// How far a building site sees.
const SITE_VISION: f32 = 100.0;

#[derive(Resource, serde::Serialize)]
pub struct Vision {
    pub size: IVec2,
    /// Bits of the owners who see each cell now, and of those who have ever seen it.
    #[serde(serialize_with = "crate::sim::sums::many")]
    pub visible: Vec<Owners>,
    #[serde(serialize_with = "crate::sim::sums::many")]
    pub known: Vec<Owners>,
    /// Everybody sees everything.
    pub open: bool,
    /// Tiles along each side, bits of the owners who see something of each, and of those who may have found
    /// something there in the view that is being worked out.
    pub tiles: IVec2,
    held: Vec<Owners>,
    touched: Vec<AtomicU64>,
    /// The tick of the last change of each tile.
    pub changed: Vec<u32>,
    /// Height of the ground in the middle of each cell.
    #[serde(serialize_with = "crate::sim::sums::many")]
    ground: Vec<f32>,
    /// The farthest that anybody sees from each cell, in eighths of a metre, and the height of those eyes.
    #[serde(serialize_with = "crate::sim::sums::many")]
    eyes: Vec<AtomicU32>,
    /// Bits of the owners who have found a cell in the view that is being worked out.
    #[serde(serialize_with = "crate::sim::sums::many")]
    mark: Vec<AtomicU64>,
    /// For each owner the cells somebody looks from, how far and from what height; and how many of them are done.
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    viewers: [Vec<(u32, f32, f32)>; OWNERS],
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    done: [usize; OWNERS],
    /// Bits of the owners whose view is being worked out.
    busy: Owners,
    /// Bits of the owners who see anything at all.
    awake: Owners,
    #[serde(skip)]
    disc: Vec<Ray>,
}

/// A cell of the disc around a viewer, nearest first.
#[derive(Clone, Copy)]
struct Ray {
    at: IVec2,
    distance: f32,
    /// The cell in front of it as seen from the middle.
    before: u32,
}

/// Longest view the disc is made for.
const FARTHEST: f32 = 2000.0;

impl Vision {
    pub fn new(land: &Land, map: Vec2) -> Self {
        let size = (map / CELL).ceil().as_ivec2();
        let count = (size.x * size.y) as usize;
        let tiles = (size + TILE - 1) / TILE;
        let all = tiles.element_product() as usize;
        let mut vision = Self {
            size,
            tiles,
            held: vec![0; all],
            touched: zeroed(all),
            changed: vec![0; all],
            visible: vec![0; count],
            known: vec![0; count],
            open: false,
            ground: vec![0.0; count],
            eyes: zeroed(count),
            mark: zeroed(count),
            viewers: std::array::from_fn(|_| Vec::new()),
            done: [0; OWNERS],
            busy: 0,
            awake: 0,
            disc: disc((FARTHEST / CELL) as i32),
        };
        vision.survey(land, Vec2::ZERO, map);
        vision
    }

    /// Lets everybody see everything.
    pub fn show_all(&mut self) {
        self.open = true;
        self.visible.fill(Owners::MAX);
        self.known.fill(Owners::MAX);
        self.changed.fill(u32::MAX);
    }

    /// Takes over the heights of the land.
    pub fn survey(&mut self, land: &Land, min: Vec2, max: Vec2) {
        let lo = (min / CELL).floor().as_ivec2().max(IVec2::ZERO);
        let hi = (max / CELL).floor().as_ivec2().min(self.size - 1);
        if lo.cmpgt(hi).any() {
            return;
        }
        let width = self.size.x as usize;
        let rows = &mut self.ground[lo.y as usize * width..(hi.y + 1) as usize * width];
        let rows = rows
            .par_chunks_mut(width)
            .with_min_len(64)
            .zip(lo.y..hi.y + 1);
        rows.for_each(|(row, y)| {
            for x in lo.x..=hi.x {
                let middle = (ivec2(x, y).as_vec2() + 0.5) * CELL;
                row[x as usize] = land.terrain.top(middle);
            }
        });
    }

    fn index(&self, p: Vec2) -> usize {
        let c = (p / CELL)
            .floor()
            .as_ivec2()
            .clamp(IVec2::ZERO, self.size - 1);
        (c.y * self.size.x + c.x) as usize
    }

    /// Owners who see this place.
    pub fn at(&self, p: Vec2) -> Owners {
        if self.open {
            return Owners::MAX;
        }
        self.visible[self.index(p)]
    }

    /// Owners who have ever seen it.
    pub fn known_at(&self, p: Vec2) -> Owners {
        if self.open {
            return Owners::MAX;
        }
        self.known[self.index(p)]
    }

    /// Notes somebody who looks from here, and gives the cell if he is the first one in it.
    fn note(&self, p: Vec2, reach: f32, height: f32) -> Option<u32> {
        let value = ((reach.min(FARTHEST - CELL) * 8.0) as u32) << 12 | (height as u32).min(4095);
        let cell = self.index(p);
        // Whoever sees nothing at all counts as nobody.
        let first = value > 0 && self.eyes[cell].fetch_max(value, Relaxed) == 0;
        first.then_some(cell as u32)
    }

    /// Notes that the tiles between these cells may be marked.
    fn touch(&self, lo: IVec2, hi: IVec2, bit: Owners) {
        let lo = lo.max(IVec2::ZERO) / TILE;
        let hi = hi.min(self.size - 1) / TILE;
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let touched = &self.touched[(y * self.tiles.x + x) as usize];
                if touched.load(Relaxed) & bit == 0 {
                    touched.fetch_or(bit, Relaxed);
                }
            }
        }
    }

    fn mark(&self, cell: usize, bit: Owners) {
        let mark = &self.mark[cell];
        // Most are marked already, and looking is cheaper than writing.
        if mark.load(Relaxed) & bit == 0 {
            mark.fetch_or(bit, Relaxed);
        }
    }

    /// Marks everything around this place, as it is seen from straight above.
    fn look_down(&self, at: Vec2, reach: f32, bit: Owners) {
        let lo = ((at - reach) / CELL).floor().as_ivec2().max(IVec2::ZERO);
        let hi = ((at + reach) / CELL).floor().as_ivec2().min(self.size - 1);
        self.touch(lo, hi, bit);
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let middle = (ivec2(x, y).as_vec2() + 0.5) * CELL;
                if middle.distance_squared(at) <= reach * reach {
                    self.mark((y * self.size.x + x) as usize, bit);
                }
            }
        }
    }

    /// Marks what is seen from the middle of a cell: a cell is hidden if one in front of it stands higher
    /// in the view.
    fn sweep(
        &self,
        (from, reach, eyes): (u32, f32, f32),
        bit: Owners,
        smoke: &Smoke,
        scratch: &mut Scratch,
    ) {
        let middle = ivec2(from as i32 % self.size.x, from as i32 / self.size.x);
        let eyes = self.ground[from as usize] + eyes;
        let far = IVec2::splat((reach / CELL) as i32 + 2);
        self.touch(middle - far, middle + far, bit);
        let Scratch { slope, clouds } = scratch;
        slope.clear();
        clouds.clear();
        let centre = |c: IVec2| (c.as_vec2() + 0.5) * CELL;
        let near = |c: &&Cloud| c.at.distance(centre(middle)) < reach + c.radius;
        clouds.extend(smoke.clouds.iter().filter(near));
        for ray in &self.disc {
            if ray.distance > reach {
                break;
            }
            let c = middle + ray.at;
            let before = slope.get(ray.before as usize).copied().unwrap_or(f32::MIN);
            if c.cmplt(IVec2::ZERO).any() || c.cmpge(self.size).any() {
                slope.push(before);
                continue;
            }
            let i = (c.y * self.size.x + c.x) as usize;
            let ground = self.ground[i] - eyes;
            let away = ray.distance.max(CELL * 0.5);
            let smoky = |s: &Cloud| s.at.distance_squared(centre(c)) < s.radius * s.radius;
            if clouds.iter().any(smoky) {
                // Nothing within or behind smoke is seen, except at arm's length.
                if ray.distance < CELL * 1.5 {
                    self.mark(i, bit);
                }
                slope.push(f32::MAX);
                continue;
            }
            if (ground + BODY) / away >= before || ray.distance < CELL * 1.5 {
                self.mark(i, bit);
            }
            slope.push(before.max(ground / away));
        }
    }
}

/// Zeros that take memory only where somebody writes.
fn zeroed<T: bytemuck::Zeroable>(count: usize) -> Vec<T> {
    bytemuck::zeroed_vec(count)
}

/// What a thread needs while it looks around.
#[derive(Default)]
struct Scratch {
    slope: Vec<f32>,
    clouds: Vec<Cloud>,
}

fn disc(radius: i32) -> Vec<Ray> {
    let mut cells: Vec<IVec2> = (-radius..=radius)
        .flat_map(|y| (-radius..=radius).map(move |x| ivec2(x, y)))
        .filter(|c| c.length_squared() <= radius * radius)
        .collect();
    cells.sort_by_key(|c| (c.length_squared(), c.y, c.x));
    let place: std::collections::HashMap<IVec2, u32> =
        cells.iter().zip(0..).map(|(c, i)| (*c, i)).collect();
    cells
        .iter()
        .map(|c| {
            let far = c.as_vec2().length();
            let before = if far < 1.5 {
                u32::MAX
            } else {
                let inner = (c.as_vec2() * ((far - 1.0) / far)).round().as_ivec2();
                place[&inner]
            };
            Ray {
                at: *c,
                distance: far * CELL,
                before,
            }
        })
        .collect()
}

/// Works out what one side sees, beginning with another one each tick.
pub fn look(
    nav: Res<Nav>,
    land: Res<Land>,
    mut vision: ResMut<Vision>,
    units: Query<(&Pos, &Unit, &Height)>,
    buildings: Query<&Building>,
    events: Res<super::Events>,
    (smoke, skills, orbit): (Res<Smoke>, Skills, Res<Orbit>),
) {
    let vision = &mut *vision;
    for (min, max) in &events.dug {
        vision.survey(&land, *min, *max);
    }
    if vision.open {
        return;
    }
    // In the first tick, which is number 2, everybody opens their eyes.
    let first = nav.tick <= 2;
    let due = |owner: u8| first || u32::from(owner) % EVERY == nav.tick % EVERY;
    // The units of all whose turn it is, so that the others are gone through only once.
    let mut looking: Vec<(u8, Vec2, f32, f32)> = Vec::new();
    if let Some((at, unit, height)) = units.contiguous_iter().unwrap().next() {
        looking = (at, unit, height)
            .into_par_iter()
            .with_min_len(4096)
            .filter(|(_, unit, _)| due(unit.owner))
            .map(|(at, unit, height)| {
                let def = unit.kind.def();
                // A diver sees nothing above him, and an aircraft on the ground no more than a car.
                let reach = match def.domain {
                    Domain::Air if height.now < 2.0 => 300.0,
                    _ => def.vision * skills.at(*unit, at.0).vision,
                };
                (unit.owner, at.0, reach, EYES + height.now.max(0.0))
            })
            .collect();
    }
    looking.extend(buildings.iter().filter(|b| due(b.owner)).map(|b| {
        let (reach, eyes) = if b.done {
            (VISION, ROOF)
        } else {
            (SITE_VISION, EYES)
        };
        (b.owner, b.at, reach, eyes)
    }));
    looking.par_sort_by_key(|l| l.0);
    let mut rest = &looking[..];
    for owner in (0..OWNERS as u8).filter(|o| due(*o)) {
        let (own, others) = rest.split_at(rest.partition_point(|l| l.0 == owner));
        rest = others;
        let bit = 1 << owner;
        let mut nobody = own.is_empty();
        for (at, reach) in orbit.eyes(owner) {
            vision.look_down(at, reach, bit);
            nobody = false;
        }
        if nobody && vision.awake & bit == 0 {
            continue;
        }
        vision.awake = if nobody {
            vision.awake & !bit
        } else {
            vision.awake | bit
        };
        vision.busy |= bit;
        vision.done[owner as usize] = 0;
        let mut cells: Vec<u32> = {
            let vision = &*vision;
            let own = own.par_iter().with_min_len(2048);
            own.filter_map(|(_, at, reach, eyes)| vision.note(*at, *reach, *eyes))
                .collect()
        };
        cells.sort_unstable();
        let viewers = &mut vision.viewers[owner as usize];
        viewers.clear();
        viewers.extend(cells.into_iter().map(|cell| {
            // Taken out again, so that the next owner finds nobody.
            let value = std::mem::take(vision.eyes[cell as usize].get_mut());
            (cell, (value >> 12) as f32 / 8.0, (value & 4095) as f32)
        }));
    }

    // Each side does a part of its cells in this tick; the parts of all of them are done together.
    let mut parts: Vec<(Owners, (u32, f32, f32))> = Vec::new();
    let mut ready: Owners = 0;
    for owner in 0..OWNERS {
        let bit = 1 << owner;
        if vision.busy & bit == 0 {
            continue;
        }
        let (all, from) = (&vision.viewers[owner], vision.done[owner]);
        let slice = SLICE.max(all.len().div_ceil(EVERY as usize));
        let to = if first {
            all.len()
        } else {
            all.len().min(from + slice)
        };
        parts.extend(all[from..to].iter().map(|v| (bit, *v)));
        let finished = to == all.len();
        vision.done[owner] = to;
        if finished {
            vision.busy &= !bit;
            ready |= bit;
        }
    }
    let view = &*vision;
    parts
        .par_iter()
        .with_min_len(16)
        .for_each_init(Scratch::default, |scratch, (bit, viewer)| {
            view.sweep(*viewer, *bit, &smoke, scratch)
        });
    if ready != 0 {
        vision.settle(ready, nav.tick);
    }
}

impl Vision {
    /// Takes over what the owners in `ready` have found.
    fn settle(&mut self, ready: Owners, tick: u32) {
        let width = self.size.x as usize;
        let row = self.tiles.x as usize;
        let band = width * TILE as usize;
        let bands = (
            self.visible.par_chunks_mut(band),
            self.known.par_chunks_mut(band),
            self.mark.par_chunks_mut(band),
            self.held.par_chunks_mut(row),
            self.touched.par_chunks_mut(row),
            self.changed.par_chunks_mut(row),
        );
        bands
            .into_par_iter()
            .for_each(|(visible, known, mark, held, touched, changed)| {
                for tile in 0..row {
                    let touched = touched[tile].get_mut();
                    if (*touched | held[tile]) & ready == 0 {
                        continue;
                    }
                    *touched &= !ready;
                    let (mut there, mut other) = (0, false);
                    let from = tile * TILE as usize;
                    let to = (from + TILE as usize).min(width);
                    for start in (0..visible.len()).step_by(width) {
                        let cells = start + from..start + to;
                        let visible = visible[cells.clone()].iter_mut();
                        let known = known[cells.clone()].iter_mut();
                        for ((visible, known), mark) in visible.zip(known).zip(&mut mark[cells]) {
                            let mark = mark.get_mut();
                            let found = *mark & ready;
                            *mark &= !ready;
                            let now = *visible & !ready | found;
                            other |= now != *visible || *known & found != found;
                            *visible = now;
                            *known |= found;
                            there |= found;
                        }
                    }
                    held[tile] = held[tile] & !ready | there;
                    if other {
                        changed[tile] = tick;
                    }
                }
            });
    }
}

/// A radar, sonar or jammer.
#[derive(Clone, Copy)]
struct Mast {
    at: Vec2,
    owner: u8,
    reach: f32,
}

#[derive(Default)]
pub struct Masts {
    radars: Vec<Mast>,
    sonars: Vec<Mast>,
    jammers: Vec<Mast>,
}

/// Radars find everything but people, sonars what is in the water. A jammer blinds the radars of others for all
/// that lies behind or within its circle.
pub fn scan(
    nav: Res<Nav>,
    relations: Res<super::Relations>,
    tasks: Res<Tasks>,
    smoke: Res<Smoke>,
    mut masts: Local<Masts>,
    skills: Skills,
    mut units: Query<(Entity, &Pos, &Unit, &Height, &mut Seen)>,
    buildings: Query<(Entity, &Building)>,
) {
    let Some((id, at, unit, height, mut seen)) = units.contiguous_iter_mut().unwrap().next() else {
        return;
    };
    let seen = seen.bypass_change_detection();
    let masts = &mut *masts;
    masts.radars.clear();
    masts.sonars.clear();
    masts.jammers.clear();
    let mut add = |at: Vec2, owner: u8, radar: f32, sonar: f32, jams: f32| {
        let lists = [
            (&mut masts.radars, radar),
            (&mut masts.sonars, sonar),
            (&mut masts.jammers, jams),
        ];
        for (list, reach) in lists {
            if reach > 0.0 {
                list.push(Mast { at, owner, reach });
            }
        }
    };
    // An EMP switches them off for a while.
    let works = |id: Entity| !tasks.is_stunned(id);
    for (_, b) in buildings.iter().filter(|(id, b)| b.done && works(*id)) {
        let def = b.kind.def();
        add(b.at, b.owner, def.radar, def.sonar, def.jams);
    }
    for (row, unit) in unit.iter().enumerate() {
        let def = unit.kind.def();
        if def.radar + def.sonar + def.jams == 0.0 || !works(id[row]) {
            continue;
        }
        let flies = def.domain == Domain::Air;
        // On the ground an aircraft keeps its radar off.
        if flies && height[row].now < 2.0 {
            continue;
        }
        let mut radar = def.radar;
        if radar == super::units::AWACS_RADAR && flies {
            radar = (radar + 5.0 * height[row].now).min(5000.0);
        }
        add(at[row].0, unit.owner, radar, def.sonar, def.jams);
    }
    let masts = &*masts;
    let tick = nav.tick % SWEEP;
    (id, at, unit, height, seen)
        .into_par_iter()
        .with_min_len(1024)
        .enumerate()
        .filter(|(row, _)| *row as u32 % SWEEP == tick)
        .for_each(|(_, (id, at, unit, height, seen))| {
            seen.found = 0;
            let def = unit.kind.def();
            if unit.kind.is_person() || (masts.radars.is_empty() && masts.sonars.is_empty()) {
                return;
            }
            // Share of the reach of this owner's radar or sonar that is left, and none if he overlooks it.
            let notices = |owner: u8| {
                if !skills.powers.stealth {
                    return 1.0;
                }
                let hidden = skills.hidden(*unit, at.0, owner);
                if luck(*id, nav.tick) < hidden {
                    0.0
                } else {
                    1.0 - hidden
                }
            };
            let layer = unit.kind.layer_at(height.now);
            if layer != layer::SUBMERGED {
                for radar in &masts.radars {
                    if seen.found >> radar.owner & 1 != 0 || radar.owner == unit.owner {
                        continue;
                    }
                    // Low flyers are found late.
                    let low = def.domain == Domain::Air && height.now < 60.0;
                    let reach = radar.reach * def.echo * if low { 0.5 } else { 1.0 };
                    // Most are far away, and that is the quickest to find out.
                    let far = at.0.distance_squared(radar.at);
                    if far > reach * reach || far > (reach * notices(radar.owner)).powi(2) {
                        continue;
                    }
                    let friends = relations.friends[radar.owner as usize];
                    let jammed = masts.jammers.iter().any(|j| {
                        friends >> j.owner & 1 == 0 && from_line(j.at, radar.at, at.0) < j.reach
                    });
                    if !jammed && !smoke.blocks(radar.at, at.0) {
                        seen.found |= 1 << radar.owner;
                    }
                }
            }
            if layer & (layer::SUBMERGED | layer::SURFACE) != 0 {
                for sonar in &masts.sonars {
                    let reach = sonar.reach * def.echo;
                    let far = at.0.distance_squared(sonar.at);
                    if far < reach * reach && far < (reach * notices(sonar.owner)).powi(2) {
                        seen.found |= 1 << sonar.owner;
                    }
                }
            }
        });
}

/// Distance of `p` from the line between `a` and `b`.
fn from_line(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let way = b - a;
    let share = ((p - a).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + way * share)
}
