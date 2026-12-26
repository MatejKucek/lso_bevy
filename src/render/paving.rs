//! Roads, runways, taxiways and stands as shapes for the shader of the land (`paving.wesl`), which finds for every
//! pixel how far it is to their edges. A grid tells it which shapes are near.

use super::ground::GroundMaterial;
use super::land::Pieces;
use crate::game::{Battle, PLAYER};
use crate::sim::airfield::{ASIDE, HALF_WIDTH};
use crate::sim::buildings::BuildingKind;
use crate::sim::frame::Frame;
use crate::sim::works::roads::{HALF, Road, on_line};
use bevy::asset::RenderAssetUsages;
use bevy::math::{IVec2, UVec2, vec2};
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use std::sync::Arc;

/// Kinds of shapes, as `paving.wesl` numbers them.
const ROAD: f32 = 0.0;
const RUNWAY: f32 = 1.0;
const TAXIWAY: f32 = 2.0;
const STAND: f32 = 3.0;
const LINE: f32 = 4.0;
const ARC: f32 = 5.0;

/// Colours of paint.
const WHITE: f32 = 0.0;
const YELLOW: f32 = 1.0;

/// So far around a paved shape the shader has to know it: for dust, and for the round corners between two.
const AROUND: f32 = 10.0;
/// Side of a cell of the grid, and cells along each side of a block. Only blocks with something in them have cells.
const CELL: f32 = 16.0;
const BLOCK: i32 = 16;
/// Words in front of the cells.
const HEAD: usize = 8;
/// Places on roads closer than this are the same crossing.
const SAME: f32 = 1.5;
/// Stands and the links to them are laid wider than they are used, so that no slits of grass stay between them; those
/// to hangars even more.
const WIDER: f32 = 4.5;
const WIDEST: f32 = 8.0;

type Shape = [f32; 12];

/// What is shown now.
#[derive(Resource, Default)]
pub struct Paved {
    roads: Arc<Vec<Road>>,
    middles: Vec<Vec2>,
}

/// The two buffers of a land on which nothing is paved.
pub fn nothing() -> [ShaderBuffer; 2] {
    Shapes::default().buffers()
}

/// Tells the shader about everything paved whenever some of it has changed.
pub fn pave(
    battle: Res<Battle>,
    mut paved: ResMut<Paved>,
    pieces: Res<Pieces>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
) {
    if !battle.is_changed() {
        return;
    }
    let state = &battle.snapshot;
    let friends = state.relations.friends[PLAYER as usize];
    let built = |kind: BuildingKind| {
        let all = state.buildings.iter().map(|b| &b.1);
        all.filter(move |b| b.kind == kind && b.done && b.noticed & friends != 0)
            .map(|b| b.frame())
    };
    let ways = || state.ways.iter().filter(|f| state.fog.knows(f.at));
    let middles = || {
        let buildings = built(BuildingKind::Runway).chain(built(BuildingKind::Parking));
        buildings.map(|f| f.at).chain(ways().map(|f| f.at))
    };
    let same = Arc::ptr_eq(&paved.roads, &state.works.roads) || *paved.roads == *state.works.roads;
    if same && middles().eq(paved.middles.iter().copied()) {
        return;
    }
    let Some(mut ground) = grounds.get_mut(&pieces.material) else {
        return;
    };
    paved.roads = state.works.roads.clone();
    paved.middles = middles().collect();
    let mut shapes = Shapes::default();
    shapes.roads(&state.works.roads);
    let runways: Vec<Frame> = built(BuildingKind::Runway).collect();
    let stands: Vec<Frame> = built(BuildingKind::Parking).collect();
    let ways: Vec<Frame> = ways().copied().collect();
    shapes.airfields(&runways, &stands, &ways);
    // New buffers, because the old ones may be too small.
    let [shapes, cells] = shapes.buffers();
    ground.extension.shapes = buffers.add(shapes);
    ground.extension.cells = buffers.add(cells);
}

#[derive(Default)]
struct Shapes {
    list: Vec<Shape>,
    /// Where the shader has to look at each of them.
    reach: Vec<Frame>,
}

impl Shapes {
    fn add(&mut self, reach: Frame, a: [Vec2; 2], b: [f32; 4], c: [f32; 4]) {
        let [p, q] = a;
        self.list.push([
            p.x, p.y, q.x, q.y, b[0], b[1], b[2], b[3], c[0], c[1], c[2], c[3],
        ]);
        self.reach.push(reach);
    }

    fn line(&mut self, a: Vec2, b: Vec2, half: f32, color: f32, dash: f32) {
        if a.distance(b) < 0.1 {
            return;
        }
        let reach = Frame::between(a, b, half).grown(0.6);
        self.add(reach, [a, b], [LINE, half, color, dash], [0.0; 4]);
    }

    /// A bow that leads from the way `u` out of a corner into the way `v`, `far` from the corner on both.
    fn bow(&mut self, corner: Vec2, u: Vec2, v: Vec2, far: f32, half: f32, color: f32) {
        let open = u.dot(v).clamp(-1.0, 1.0).acos();
        // Nearly straight on, or nearly back: nobody turns there.
        if !(0.3..2.9).contains(&open) {
            return;
        }
        let radius = far * (open * 0.5).tan();
        let middle = (u + v).normalize();
        let at = corner + middle * radius / (open * 0.5).sin();
        let turn = (std::f32::consts::PI - open) * 0.5;
        let reach = Frame {
            at: corner + middle * far * 0.5,
            half: Vec2::splat(far),
            angle: 0.0,
        };
        let numbers = [ARC, half, color, radius];
        self.add(reach, [at, -middle], numbers, [turn.cos(), 0.0, 0.0, 0.0]);
    }

    fn roads(&mut self, roads: &[Road]) {
        for part in cut(roads) {
            let reach = Frame::between(part.a, part.b, HALF).grown(HALF + AROUND);
            let reach = Frame {
                half: vec2(reach.half.x, HALF + AROUND),
                ..reach
            };
            let [from, to] = part.ends;
            let numbers = [ROAD, HALF, from, to];
            self.add(
                reach,
                [part.a, part.b],
                numbers,
                [part.phase, 0.0, 0.0, 0.0],
            );
        }
    }

    /// Paves this rectangle. `slabs` has its middle and direction where the joints of the concrete begin.
    fn field(&mut self, kind: f32, frame: &Frame, number: f32, slabs: &Frame) {
        let way = Vec2::from_angle(frame.angle);
        let along = Vec2::from_angle(slabs.angle);
        self.add(
            frame.grown(AROUND),
            [frame.at, way],
            [kind, frame.half.x, frame.half.y, number],
            [slabs.at.x, slabs.at.y, along.x, along.y],
        );
    }

    fn airfields(&mut self, runways: &[Frame], stands: &[Frame], ways: &[Frame]) {
        /// Half the width of a line for taxiing, and how far from a corner its bows begin.
        const THIN: f32 = 0.16;
        const BOW: f32 = 9.0;
        let nearest = |p: Vec2| {
            let near = |r: &&Frame| r.near(p).distance_squared(p);
            runways.iter().min_by(|a, b| near(a).total_cmp(&near(b)))
        };
        let ends = |f: &Frame| {
            let side = Vec2::from_angle(f.angle) * f.half.x;
            [f.at - side, f.at + side]
        };
        let is_link = |f: &&Frame| f.half.y < HALF_WIDTH;
        // From the line beside a runway to the runway itself.
        let is_entry = |f: &&Frame| !is_link(f) && f.half.x < ASIDE * 0.5;
        for way in ways {
            let slabs = *nearest(way.at).unwrap_or(way);
            let to_stand = || {
                let [gate, _] = ends(way);
                stands.iter().any(|s| s.near(gate).distance(gate) < 1.0)
            };
            let wide = match is_link(&way) {
                true if to_stand() => way.grown(WIDER),
                true => way.grown(WIDEST),
                false => *way,
            };
            self.field(TAXIWAY, &wide, 0.0, &slabs);
        }
        for (i, stand) in stands.iter().enumerate() {
            let slabs = *nearest(stand.at).unwrap_or(stand);
            // Its front is where the way to the runway begins.
            let gate = ways.iter().filter(is_link).map(|w| ends(w)[0]);
            let gate = gate
                .filter(|g| stand.near(*g).distance(*g) < 1.0)
                .min_by(|a, b| {
                    a.distance_squared(stand.at)
                        .total_cmp(&b.distance_squared(stand.at))
                });
            let turns = gate.map_or(0.0, |g| {
                let way = stand.inner(g).to_angle();
                (way / std::f32::consts::FRAC_PI_2).round() * std::f32::consts::FRAC_PI_2
            });
            let stand = Frame {
                angle: stand.angle + turns,
                ..*stand
            };
            self.field(STAND, &stand.grown(WIDER), (i % 99 + 1) as f32, &slabs);
        }
        for runway in runways {
            let number = |way: Vec2| {
                // North is -y, and numbers are tens of degrees, clockwise.
                let ten = (way.x.atan2(-way.y).to_degrees() / 10.0).round() as i32;
                (ten + 35).rem_euclid(36) + 1
            };
            let way = Vec2::from_angle(runway.angle);
            let both = number(way) * 100 + number(-way);
            self.field(RUNWAY, runway, both as f32, runway);
        }
        let entries: Vec<[Vec2; 2]> = ways.iter().filter(is_entry).map(ends).collect();
        let links: Vec<[Vec2; 2]> = ways.iter().filter(is_link).map(ends).collect();
        for line in ways.iter().filter(|w| !is_link(w) && !is_entry(w)) {
            let along = Vec2::from_angle(line.angle);
            let [mut from, mut to] = ends(line);
            (from, to) = (from + along * HALF_WIDTH, to - along * HALF_WIDTH);
            for (corner, inwards) in [(from, along), (to, -along)] {
                let Some(entry) = entries.iter().find(|e| e[0].distance(corner) < 1.0) else {
                    continue;
                };
                let out = (entry[1] - entry[0]).normalize_or_zero();
                self.bow(corner, out, inwards, BOW, THIN, YELLOW);
            }
            self.line(from + along * BOW, to - along * BOW, THIN, YELLOW, 0.0);
            let on = |p: Vec2| on_line(from, to, p).distance(p) < 1.0;
            for [gate, foot] in links.iter().filter(|l| on(l[1])) {
                let away = (*gate - *foot).normalize_or_zero();
                let far = BOW.min(gate.distance(*foot));
                for (side, end) in [(along, to), (-along, from)] {
                    if foot.distance(end) > far {
                        self.bow(*foot, away, side, far, THIN, YELLOW);
                    }
                }
            }
        }
        for [gate, foot] in &links {
            self.line(*gate, *foot, THIN, YELLOW, 0.0);
        }
        for [corner, edge] in &entries {
            let out = (*edge - *corner).normalize_or_zero();
            self.line(*corner + out * BOW, *edge, THIN, YELLOW, 0.0);
            // Here one waits for the runway: whole lines on the side of those who wait, dashes behind them.
            let side = out.perp() * (HALF_WIDTH - 0.6);
            for (i, dash) in [0.0, 0.0, 1.0, 1.0].into_iter().enumerate() {
                let p = *edge - out * (6.0 - i as f32 * 0.65);
                self.line(p - side, p + side, 0.15, YELLOW, dash);
            }
        }
        // Corners around each stand, and the line on which one rolls in.
        for stand in stands {
            let gate = links
                .iter()
                .find(|l| stand.near(l[0]).distance(l[0]) < 1.0)
                .map(|l| l[0]);
            if let Some(gate) = gate {
                let way = (gate - stand.at).normalize_or_zero();
                let stop = stand.at - way * 2.0;
                self.line(gate, stop, THIN, YELLOW, 0.0);
                let side = way.perp() * 1.5;
                self.line(stop - side, stop + side, 0.2, YELLOW, 0.0);
            }
            let corners = stand.grown(-0.4).corners();
            for i in 0..4 {
                let corner = corners[i];
                for other in [corners[(i + 1) % 4], corners[(i + 3) % 4]] {
                    let end = corner + (other - corner).normalize_or_zero() * 3.0;
                    self.line(corner, end, 0.13, WHITE, 0.0);
                }
            }
        }
    }

    /// The shapes, and the grid: how many blocks of cells, how large a cell, where they begin, for each block where its
    /// cells are or 0, for each cell where its list begins and how long it is, and the lists.
    fn buffers(self) -> [ShaderBuffer; 2] {
        let bounds = self.reach.iter().map(Frame::bounds);
        let (lo, hi) = bounds
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            .unwrap_or_default();
        let cell = CELL;
        let blocks = ((hi - lo) / (cell * BLOCK as f32)).ceil().as_ivec2();
        let blocks = blocks.max(IVec2::ONE);
        let size = blocks * BLOCK;
        const PER_BLOCK: usize = (BLOCK * BLOCK) as usize;
        let top = HEAD + blocks.element_product() as usize;
        let mut tops = vec![0u32; blocks.element_product() as usize];
        let mut near: Vec<Vec<u32>> = Vec::new();
        for (i, reach) in self.reach.iter().enumerate() {
            let (min, max) = reach.bounds();
            let first = ((min - lo) / cell).floor().as_ivec2().max(IVec2::ZERO);
            let last = ((max - lo) / cell).floor().as_ivec2().min(size - 1);
            for y in first.y..=last.y {
                for x in first.x..=last.x {
                    let square = Frame {
                        at: lo + (vec2(x as f32, y as f32) + 0.5) * cell,
                        half: Vec2::splat(cell * 0.5),
                        angle: 0.0,
                    };
                    if square.overlaps(reach) {
                        let block = &mut tops[(y / BLOCK * blocks.x + x / BLOCK) as usize];
                        if *block == 0 {
                            *block = (top + near.len()) as u32;
                            near.resize(near.len() + PER_BLOCK, Vec::new());
                        }
                        let cell = (y % BLOCK * BLOCK + x % BLOCK) as usize;
                        near[*block as usize - top + cell].push(i as u32);
                    }
                }
            }
        }
        let UVec2 { x, y } = blocks.as_uvec2();
        let mut words = vec![
            x,
            y,
            cell.to_bits(),
            lo.x.to_bits(),
            lo.y.to_bits(),
            0,
            0,
            0,
        ];
        words.extend(tops);
        let mut start = (top + near.len()) as u32;
        for list in &near {
            let count = list.len().min(255) as u32;
            words.push(if count == 0 { 0 } else { start << 8 | count });
            start += count;
        }
        for list in &near {
            words.extend(list.iter().take(255));
        }
        // No buffer may be empty.
        let mut shapes = self.list;
        if shapes.is_empty() {
            shapes.push([0.0; 12]);
        }
        let numbers: Vec<f32> = shapes.into_iter().flatten().collect();
        [
            ShaderBuffer::new(numbers, RenderAssetUsages::RENDER_WORLD),
            ShaderBuffer::new(words, RenderAssetUsages::RENDER_WORLD),
        ]
    }
}

/// How a piece of road ends: it stops in the land, it goes on, or it leads into a crossing. In the last case the
/// number tells how far before its end one waits there.
const LOOSE: f32 = -1.0;
const ON: f32 = 0.0;

/// A piece of road between two crossings or bends.
#[derive(Debug)]
struct Part {
    a: Vec2,
    b: Vec2,
    ends: [f32; 2],
    /// Metres of road before it, so that dashes go on.
    phase: f32,
}

/// Where two pieces of road cross, away from their ends.
fn crossing(a: &Road, b: &Road) -> Option<Vec2> {
    let (u, v) = (a.b - a.a, b.b - b.a);
    let turn = u.perp_dot(v);
    if turn.abs() < 0.05 * u.length() * v.length() {
        return None;
    }
    let s = (b.a - a.a).perp_dot(v) / turn;
    let t = (b.a - a.a).perp_dot(u) / turn;
    let inside = (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t);
    inside.then(|| a.a + u * s)
}

/// Cuts roads where they meet and finds out how each piece ends.
fn cut(roads: &[Road]) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for (i, road) in roads.iter().enumerate() {
        let twin = |r: &Road| (r.a, r.b) == (road.a, road.b) || (r.b, r.a) == (road.a, road.b);
        if roads[..i].iter().any(twin) {
            continue;
        }
        let (lo, hi) = road.bounds();
        let mut places = vec![road.a, road.b];
        for other in roads {
            let (min, max) = other.bounds();
            if min.cmpgt(hi).any() || max.cmplt(lo).any() {
                continue;
            }
            let ends = [other.a, other.b].into_iter();
            places.extend(ends.filter(|p| road.distance(*p) < SAME));
            places.extend(crossing(road, other));
        }
        let way = (road.b - road.a).normalize_or_zero();
        let far = |p: Vec2| (p - road.a).dot(way);
        let length = far(road.b);
        let mut cuts: Vec<f32> = places.into_iter().map(far).collect();
        cuts.retain(|c| (SAME..length - SAME).contains(c));
        cuts.push(0.0);
        cuts.sort_unstable_by(f32::total_cmp);
        cuts.dedup_by(|a, b| *a - *b < SAME);
        cuts.push(length);
        for pair in cuts.windows(2) {
            let place = |c: f32| {
                if c == length {
                    road.b
                } else {
                    road.a + way * c
                }
            };
            let (a, b) = (place(pair[0]), place(pair[1]));
            let phase = match parts.last() {
                Some(last) if last.b.distance(a) < SAME => last.phase + last.a.distance(last.b),
                _ => 0.0,
            };
            let ends = [ON; 2];
            parts.push(Part { a, b, ends, phase });
        }
    }
    // Which pieces begin at the same place, and in which direction they lead from there.
    let mut knots: Vec<(Vec2, Vec<(usize, usize, Vec2)>)> = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let way = (part.b - part.a).normalize_or_zero();
        for (end, p, way) in [(0, part.a, way), (1, part.b, -way)] {
            match knots.iter_mut().find(|k| k.0.distance(p) < SAME) {
                Some(knot) => knot.1.push((i, end, way)),
                None => knots.push((p, vec![(i, end, way)])),
            }
        }
    }
    for (_, arms) in knots {
        let mut ways: Vec<Vec2> = Vec::new();
        for (_, _, way) in &arms {
            if !ways.iter().any(|w| w.dot(*way) > 0.99) {
                ways.push(*way);
            }
        }
        for (part, end, way) in arms {
            let others = || ways.iter().filter(move |w| w.dot(way) <= 0.99);
            let goes_on = others().any(|w| w.dot(way) < -0.94);
            parts[part].ends[end] = match ways.len() {
                1 => LOOSE,
                2 => ON,
                // Where one road ends at another, only those on the first one wait.
                3 if goes_on => ON,
                _ => {
                    others()
                        .map(|w| HALF * (1.0 + w.dot(way).abs()) / w.perp_dot(way).abs().max(0.35))
                        .fold(HALF, f32::max)
                        .min(28.0)
                        + 3.0
                }
            };
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(a: (f32, f32), b: (f32, f32)) -> Road {
        Road {
            a: a.into(),
            b: b.into(),
        }
    }

    #[test]
    fn a_road_that_ends_at_another_waits_there() {
        let parts = cut(&[
            road((0.0, 0.0), (200.0, 0.0)),
            road((100.0, 90.0), (100.0, 0.0)),
        ]);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].ends, [LOOSE, ON]);
        assert_eq!(parts[1].ends, [ON, LOOSE]);
        assert_eq!(parts[1].phase, 100.0);
        assert_eq!(parts[2].ends, [LOOSE, 13.0]);
    }

    #[test]
    fn everybody_waits_where_two_roads_cross() {
        let parts = cut(&[
            road((0.0, 0.0), (200.0, 0.0)),
            road((100.0, 90.0), (100.0, -90.0)),
        ]);
        assert_eq!(parts.len(), 4);
        let waits = parts.iter().flat_map(|p| p.ends).filter(|e| *e > ON);
        assert_eq!(waits.count(), 4);
    }

    #[test]
    fn bends_go_on_and_twins_count_once() {
        let bend = [
            road((0.0, 0.0), (100.0, 0.0)),
            road((100.0, 0.0), (150.0, 80.0)),
            road((100.0, 0.0), (0.0, 0.0)),
        ];
        let parts = cut(&bend);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].ends, [LOOSE, ON]);
        assert_eq!(parts[1].ends, [ON, LOOSE]);
    }
}
