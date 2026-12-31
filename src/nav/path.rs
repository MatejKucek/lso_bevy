//! Route over the openings between chunks: A* from portal to portal, then the string is pulled tight.
//! Ports `PortalGraph.cs` and `NavCorridorBuilder.cs`.

use super::flow::Side;
use super::grid::NavMap;
use bevy::math::Vec2;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// Way through one chunk.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Step {
    pub chunk: u32,
    pub label: u16,
    pub side: Side,
    /// World coordinate of the border, and its open stretch.
    pub line: f32,
    pub lo: f32,
    pub hi: f32,
    /// Next corner of the tight route at or after this border; the goal, if there is none.
    pub bend: Vec2,
}

impl Step {
    /// Point on the border to walk to: the straight way to the next corner, kept within the opening. Units
    /// side by side stay side by side instead of all meeting in one point.
    pub fn aim(&self, from: Vec2, radius: f32) -> Vec2 {
        let margin = (radius + 0.5).min((self.hi - self.lo) * 0.5);
        let (lo, hi) = (self.lo + margin, self.hi - margin);
        let cross = |from: Vec2, to: Vec2| {
            let way = to.x - from.x;
            let share = if way.abs() < 1e-3 {
                0.0
            } else {
                (self.line - from.x) / way
            };
            let share = if (0.0..=1.0).contains(&share) {
                share
            } else {
                1.0
            };
            (from.y + (to.y - from.y) * share).clamp(lo, hi)
        };
        // One metre past the border, so that nobody stops on it.
        let past = self.line + self.side.outward().element_sum();
        match self.side {
            Side::Right | Side::Left => Vec2::new(past, cross(from, self.bend)),
            Side::Down | Side::Up => Vec2::new(cross(from.yx(), self.bend.yx()), past),
            Side::Goal => self.bend,
        }
    }
}

use bevy::math::Vec2Swizzles;

#[derive(PartialEq)]
struct Open {
    guess: f32,
    node: u32,
}

impl Eq for Open {}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .guess
            .total_cmp(&self.guess)
            .then(other.node.cmp(&self.node))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A portal crossed in one direction.
#[derive(Clone, Copy, Default)]
struct Node {
    round: u32,
    parent: u32,
    way: f32,
    at: Vec2,
    done: bool,
}

const START: u32 = u32::MAX;
/// The goal's own area, which has no portal.
const GOAL: u32 = u32::MAX - 1;
/// Width of a road in cells.
const ROAD: f32 = 20.0;

#[derive(Default)]
pub struct Scratch {
    nodes: Vec<Node>,
    open: BinaryHeap<Open>,
    round: u32,
}

pub fn find(map: &NavMap, start: Vec2, goal: Vec2, scratch: &mut Scratch) -> Option<Vec<Step>> {
    let (from, from_cell) = map.locate(start)?;
    let (to, to_cell) = map.locate(goal)?;
    let from_label = map.chunk(from).label(from_cell);
    let to_label = map.chunk(to).label(to_cell);
    let region = map.region_of(to, to_label)?;
    if map.region_of(from, from_label) != Some(region) {
        return None;
    }
    let last = Step {
        chunk: to,
        label: to_label,
        side: Side::Goal,
        line: 0.0,
        lo: 0.0,
        hi: 0.0,
        bend: goal,
    };
    if from == to && from_label == to_label {
        return Some(vec![last]);
    }

    let Scratch { nodes, open, round } = scratch;
    // What an earlier search has left there is of an earlier round, on whatever map that was.
    let most = map.portal_count() as usize * 2;
    if nodes.len() < most {
        nodes.resize(most, Node::default());
    }
    *round += 1;
    let round = *round;
    open.clear();

    // Along a road every metre costs half. No way can save more than half of all roads there are, which keeps the
    // search narrow while there are few.
    let saved = map.paved as f32 / ROAD * 0.5;
    let least = |metres: f32| (metres * 0.5).max(metres - saved);
    let goal_road = map.on_road(goal);
    let cost = |metres: f32, road: bool| if road { metres * 0.5 } else { metres };

    // The search runs until the goal's own area is taken off the queue.
    let mut goal_best = (f32::MAX, START);
    let mut spread = |chunk: u32,
                      label: u16,
                      parent: u32,
                      at: Vec2,
                      road: bool,
                      way: f32,
                      nodes: &mut Vec<Node>,
                      open: &mut BinaryHeap<Open>| {
        if chunk == to && label == to_label {
            let total = way + cost(at.distance(goal), road && goal_road);
            if total < goal_best.0 {
                goal_best = (total, parent);
                open.push(Open {
                    guess: total,
                    node: GOAL,
                });
            }
        }
        for (id, portal) in map.portals_of(chunk) {
            let forward = portal.a == chunk;
            let own = if forward {
                portal.label_a
            } else {
                portal.label_b
            };
            if own != label || (parent != START && parent / 2 == id) {
                continue;
            }
            let node = id * 2 + u32::from(!forward);
            let line = portal.line as f32;
            let (lo, hi) = (portal.lo as f32 + 0.5, portal.hi as f32 - 0.5);
            let pick = |a: Vec2, b: Vec2| {
                let share = (line - a.x) / (b.x - a.x);
                if (0.0..=1.0).contains(&share) {
                    (a.y + (b.y - a.y) * share).clamp(lo, hi)
                } else {
                    // The goal is not on that side: cross where the detour is smallest.
                    ((a.y + b.y) * 0.5).clamp(lo, hi)
                }
            };
            let crossing = if portal.crossed_in_x {
                Vec2::new(line, pick(at, goal))
            } else {
                Vec2::new(pick(at.yx(), goal.yx()), line)
            };
            let reached = way + cost(at.distance(crossing), road && portal.road);
            let entry = &mut nodes[node as usize];
            if entry.round == round && (entry.done || entry.way <= reached) {
                continue;
            }
            *entry = Node {
                round,
                parent,
                way: reached,
                at: crossing,
                done: false,
            };
            open.push(Open {
                guess: reached + least(crossing.distance(goal)),
                node,
            });
        }
    };
    let on_road = map.on_road(start);
    spread(from, from_label, START, start, on_road, 0.0, nodes, open);
    loop {
        let Open { node, .. } = open.pop()?;
        if node == GOAL {
            break;
        }
        let entry = &mut nodes[node as usize];
        if entry.done {
            continue;
        }
        entry.done = true;
        let (at, way) = (entry.at, entry.way);
        let portal = map.portal(node / 2);
        let (chunk, label) = if node % 2 == 0 {
            (portal.b, portal.label_b)
        } else {
            (portal.a, portal.label_a)
        };
        spread(chunk, label, node, at, portal.road, way, nodes, open);
    }

    let mut steps = vec![last];
    let mut node = goal_best.1;
    while node != START {
        let portal = map.portal(node / 2);
        let forward = node.is_multiple_of(2);
        let side = match (portal.crossed_in_x, forward) {
            (true, true) => Side::Right,
            (true, false) => Side::Left,
            (false, true) => Side::Down,
            (false, false) => Side::Up,
        };
        steps.push(Step {
            chunk: if forward { portal.a } else { portal.b },
            label: if forward {
                portal.label_a
            } else {
                portal.label_b
            },
            side,
            line: portal.line as f32,
            lo: portal.lo as f32,
            hi: portal.hi as f32,
            bend: goal,
        });
        node = nodes[node as usize].parent;
    }
    steps.reverse();
    tighten(start, goal, &mut steps);
    Some(steps)
}

/// Finds the corners where the shortest way through all openings turns ("funnel").
fn tighten(start: Vec2, goal: Vec2, steps: &mut [Step]) {
    let gates = steps.len() - 1;
    // Left and right end of a gate as seen by somebody walking through it; the goal is a gate of no width.
    let ends = |i: usize| -> (Vec2, Vec2) {
        if i == gates {
            return (goal, goal);
        }
        let s = &steps[i];
        let inset = 0.5f32.min((s.hi - s.lo) * 0.5);
        let (lo, hi) = (s.lo + inset, s.hi - inset);
        match s.side {
            Side::Right => (Vec2::new(s.line, hi), Vec2::new(s.line, lo)),
            Side::Left => (Vec2::new(s.line, lo), Vec2::new(s.line, hi)),
            Side::Down => (Vec2::new(lo, s.line), Vec2::new(hi, s.line)),
            _ => (Vec2::new(hi, s.line), Vec2::new(lo, s.line)),
        }
    };
    let mut bends: Vec<(usize, Vec2)> = Vec::new();
    let mut apex = start;
    let (mut left, mut right) = (start, start);
    let (mut left_at, mut right_at) = (0, 0);
    let mut i = 0;
    while i <= gates {
        let (l, r) = ends(i);
        // The right end moves in from the right (counterclockwise) or stays.
        if (right - apex).perp_dot(r - apex) >= 0.0 {
            if apex == right || apex == left || (left - apex).perp_dot(r - apex) < 0.0 {
                right = r;
                right_at = i;
            } else {
                bends.push((left_at, left));
                apex = left;
                right = apex;
                i = left_at + 1;
                right_at = left_at;
                continue;
            }
        }
        if (left - apex).perp_dot(l - apex) <= 0.0 {
            if apex == left || apex == right || (right - apex).perp_dot(l - apex) > 0.0 {
                left = l;
                left_at = i;
            } else {
                bends.push((right_at, right));
                apex = right;
                left = apex;
                i = right_at + 1;
                left_at = right_at;
                continue;
            }
        }
        i += 1;
    }
    let mut next = 0;
    for (i, step) in steps.iter_mut().enumerate() {
        while next < bends.len() && bends[next].0 < i {
            next += 1;
        }
        step.bend = bends.get(next).map_or(goal, |b| b.1);
    }
}
