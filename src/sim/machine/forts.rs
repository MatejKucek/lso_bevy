//! Field works on the side the enemy comes from: short walls with gaps between them, trenches with people behind
//! those, and rows of mines before them. All of it is an arc in front of where the army gathers, and nothing of it
//! ever closes a way: finding ways knows only one map for all, so whoever is walled in cannot be walked to.

use super::{Mind, Orders, View};
use crate::nav::NavMap;
use crate::same;
use crate::sim::arms::Act;
use crate::sim::buildings::BuildingKind;
use crate::sim::mines::SPACING;
use crate::sim::orders::Command;
use crate::sim::travel::Mode;
use crate::sim::units::{Chassis, TICKS, UnitKind};
use crate::sim::weapons::Weapon;
use crate::sim::works::{Job, territory, trench, trench::Trench, walls};
use bevy::math::Vec2;
use bevy::prelude::Entity;
use std::sync::OnceLock;

/// Minute from which on it digs in, and up to which it waits until it knows where the enemy is.
const FROM: f32 = 5.0;
const WAITS: f32 = 8.0;
/// In the world: how much of a danger somebody has to be.
const DIGS: f32 = 0.2;
/// Ticks between two looks, and those a line stays before it is drawn anew on another side.
const LOOKS: u32 = (6.0 * TICKS) as u32;
const STAYS: u32 = (180.0 * TICKS) as u32;
/// Cosine of the angle by which the enemy has to be somewhere else for that.
const TURNED: f32 = 0.6;
/// How far before the army the walls are, at least so far from the middle of the base.
const AHEAD: f32 = 110.0;
const LEAST: f32 = 340.0;
/// Length of a wall and of the gap beside it, and free ground there has to be around its ends.
const PIECE: f32 = 40.0;
const GAP: f32 = 36.0;
const PASSAGE: f32 = 12.0;
/// How far behind the walls the trenches are, how long, and people for each.
const BEHIND: f32 = 34.0;
const DUG: f32 = 30.0;
const CREW: usize = 8;
const FEWEST: usize = 4;
/// How far people go to a trench.
const WALK: f32 = 800.0;
/// How far before the walls the first row of mines is, how far apart the rows are, and mines in each.
const BEFORE: f32 = 60.0;
const ROWS: f32 = 45.0;
const MINES: usize = 10;
/// A mine this close to its place is there.
const THERE: f32 = 12.0;
const SAPPERS: usize = 2;

/// A straight piece of something.
#[derive(serde::Serialize)]
struct Strip {
    from: Vec2,
    to: Vec2,
    /// It cannot be there.
    bad: bool,
}

impl Strip {
    fn new(middle: Vec2, along: Vec2, length: f32) -> Self {
        let half = along * length * 0.5;
        Self {
            from: middle - half,
            to: middle + half,
            bad: false,
        }
    }

    fn middle(&self) -> Vec2 {
        (self.from + self.to) * 0.5
    }
}

#[derive(serde::Serialize)]
struct Line {
    front: Vec2,
    since: u32,
    walls: Vec<Strip>,
    trenches: Vec<Strip>,
    /// Places for mines.
    rows: Vec<Vec<Vec2>>,
}

#[derive(Default, serde::Serialize)]
pub struct Planner {
    line: Option<Line>,
    due: u32,
    /// People in trenches, and in which one.
    pub(super) posted: Vec<(Entity, usize)>,
}

/// The cheapest one who lays mines.
pub fn sapper() -> UnitKind {
    static KIND: OnceLock<UnitKind> = OnceLock::new();
    *KIND.get_or_init(|| UnitKind::find(Chassis::LightInfantry, "Mines").expect("a sapper"))
}

/// One gets around both ends of the wall.
fn leaves_way(map: &NavMap, wall: &Strip, region: Option<u32>) -> bool {
    let along = (wall.to - wall.from).normalize_or_zero();
    let across = along.perp() * PASSAGE;
    let ends = [
        wall.from - along * PASSAGE,
        wall.to + along * PASSAGE,
        wall.from - along * PASSAGE * 2.0,
        wall.to + along * PASSAGE * 2.0,
    ];
    ends.iter()
        .all(|p| map.region(*p) == region && map.clear(*p - across, *p + across))
}

impl Mind {
    /// What it wants to have in front of the base: walls, trenches and rows of mines.
    fn plans(&self) -> [usize; 3] {
        let likes = self.traits.walls;
        let count = |each: f32, most: usize| ((each * likes).round() as usize).clamp(1, most);
        [count(4.0, 8), count(1.5, 4), count(1.5, 4)]
    }

    /// One look at the works in front of the base.
    pub fn fortify(&mut self, view: &View, orders: &mut Orders) {
        let tick = self.senses.tick;
        let men = &self.senses.men;
        self.forts
            .posted
            .retain(|p| men.iter().any(|m| m.id == p.0));
        // Across the sea he comes from anywhere, and people are needed on the ships.
        let Some(rally) = self.war.rally.filter(|_| !self.sea.across) else {
            self.forts.posted.clear();
            self.forts.line = None;
            return;
        };
        if self.war.threat.is_some() {
            self.save_sappers(view, orders);
            return;
        }
        let minutes = self.minutes();
        let mut knows = !self.senses.marks.is_empty() || minutes > WAITS;
        if view.regards.is_some() {
            // Everybody knows where the others live, but whoever has no reason to fear them does not dig.
            knows = self.envoy.heat > DIGS;
        }
        if tick < self.forts.due || minutes < FROM || !knows {
            return;
        }
        self.forts.due = tick + LOOKS;
        let front = self.front(view);
        let turned = |l: &Line| front.dot(l.front) < TURNED && tick - l.since > STAYS;
        if self.forts.line.as_ref().is_none_or(turned) {
            self.forts.line = Some(self.draw_line(view, front, rally));
            self.forts.posted.clear();
        }
        self.wall(view, orders);
        self.entrench(view, orders);
        self.lay(view, rally, orders);
    }

    fn draw_line(&self, view: &View, front: Vec2, rally: Vec2) -> Line {
        let map = &*view.nav.map;
        let home = self.senses.home;
        let far = ((rally - home).dot(front) + AHEAD).max(LEAST);
        let region = map.region(rally);
        // Around the base, so that the outer ones are not farther away.
        let arc = |count: usize, far: f32, length: f32| -> Vec<Strip> {
            (0..count)
                .map(|i| {
                    let aside = (i as f32 - (count - 1) as f32 * 0.5) * (PIECE + GAP);
                    let way = same::from_angle(aside / far).rotate(front);
                    Strip::new(home + way * far, way.perp(), length)
                })
                .collect()
        };
        let [walls, trenches, rows] = self.plans();
        let mut walls = arc(walls, far, PIECE);
        walls
            .iter_mut()
            .for_each(|w| w.bad = !leaves_way(map, w, region));
        let row = |i: usize| {
            let middle = home + front * (far + BEFORE + ROWS * i as f32);
            // Those of one row stand before the gaps of the other.
            let shift = if i.is_multiple_of(2) { 0.0 } else { 0.5 };
            let aside = |k: usize| (k as f32 - (MINES - 1) as f32 * 0.5 + shift) * SPACING;
            let places = (0..MINES).map(|k| middle + front.perp() * aside(k));
            places.filter(|p| map.region(*p) == region).collect()
        };
        Line {
            front,
            since: self.senses.tick,
            walls,
            trenches: arc(trenches, far - BEHIND, DUG),
            rows: (0..rows).map(row).collect(),
        }
    }

    /// Puts up the next wall that is not there. One that has only been damaged stays as it is.
    fn wall(&mut self, view: &View, orders: &mut Orders) {
        let owner = self.owner;
        let steel = self.in_stores()[0] - self.owed()[0];
        // Every piece of concrete has to be brought its steel.
        let kind = if self.traits.walls > 2.0 && steel > 150 {
            BuildingKind::ConcreteWall
        } else {
            BuildingKind::Sandbags
        };
        let Some(line) = &mut self.forts.line else {
            return;
        };
        let senses = &self.senses;
        let stands = |w: &Strip| {
            let middle = w.middle();
            let mut own = senses.walls.iter();
            own.any(|h| h.b.at.distance(middle) < PIECE * 0.6)
        };
        let Some(next) = line.walls.iter_mut().find(|w| !w.bad && !stands(w)) else {
            return;
        };
        let standing = || senses.houses.iter().chain(&senses.walls).map(|h| &h.b);
        let plan = walls::plan(
            &view.nav.map,
            &view.land.terrain,
            &view.land.roads,
            standing,
            (kind, owner),
            next.from,
            next.to,
        );
        let foreign = |p: Vec2| territory::is_hostile(view.territory.at(p), &view.relations, owner);
        let Some(plan) = plan.ok().filter(|p| !p.iter().any(|t| foreign(t.at))) else {
            next.bad = true;
            return;
        };
        let (money, people) = walls::price(&plan);
        let (money, people) = view.powers.price(owner, money, people);
        let side = &view.sides.side[owner as usize];
        if !side.can_pay(money + self.economy.saves, people) {
            return;
        }
        self.economy.spent[0] += money as f32;
        orders.push(Command::Works(Job::Wall {
            owner,
            kind,
            from: next.from,
            to: next.to,
        }));
    }

    /// People who stand about in the base dig the trenches and stay in them.
    fn entrench(&mut self, view: &View, orders: &mut Orders) {
        let map = &*view.nav.map;
        let owner = self.owner;
        let free = self.free();
        let free = free.iter().map(|i| &self.senses.men[*i]);
        let idle = free.filter(|m| m.kind.is_person() && m.rests && !m.fights && m.health > 0.5);
        let mut idle: Vec<(Entity, Vec2)> = idle.map(|m| (m.id, m.at)).collect();
        let Some(line) = &mut self.forts.line else {
            return;
        };
        for (i, strip) in line.trenches.iter_mut().enumerate() {
            let middle = strip.middle();
            let posted = self.forts.posted.iter().filter(|p| p.1 == i);
            let mut crew: Vec<Entity> = posted.map(|p| p.0).collect();
            if strip.bad || crew.len() >= CREW {
                continue;
            }
            let far = |p: Vec2| p.distance_squared(middle);
            idle.retain(|m| map.region(m.1) == map.region(middle));
            idle.sort_by(|a, b| far(a.1).total_cmp(&far(b.1)).then(a.0.cmp(&b.0)));
            let near = idle.iter().filter(|m| far(m.1) < WALK * WALK);
            let new: Vec<Entity> = near.take(CREW - crew.len()).map(|m| m.0).collect();
            let mut trenches = view.trenches.0.iter();
            let there = trenches.any(|t| t.owner == owner && t.distance(middle) < trench::WIDE);
            if !there {
                let new_one = Trench::new(owner, strip.from, strip.to);
                if trench::fits(map, &view.trenches.0, &new_one).is_err() {
                    strip.bad = true;
                    self.forts.posted.retain(|p| p.1 != i);
                    continue;
                }
            }
            let least = if there { 2 } else { FEWEST };
            if new.len() < least {
                continue;
            }
            self.forts.posted.extend(new.iter().map(|id| (*id, i)));
            self.war.taken.extend(new.iter().copied());
            crew.extend(new);
            orders.push(Command::Works(if there {
                // All of them, so that everybody has room.
                Job::Man {
                    units: crew,
                    at: middle,
                }
            } else {
                Job::Trench {
                    owner,
                    units: crew,
                    from: strip.from,
                    to: strip.to,
                }
            }));
            return;
        }
    }

    /// The longest part of a row in which there are no mines.
    fn unmined(&self, view: &View) -> Option<(Vec2, Vec2)> {
        let line = self.forts.line.as_ref()?;
        let own = view.mines.all.iter().filter(|m| m.owner == self.owner);
        let own: Vec<Vec2> = own.map(|m| m.at).collect();
        let lies = |p: &Vec2| own.iter().any(|m| m.distance(*p) < THERE);
        line.rows.iter().find_map(|row| {
            let runs = row.split(lies).filter(|run| run.len() > 1);
            let run = runs.max_by_key(|run| run.len())?;
            let (first, last) = (*run.first()?, *run.last()?);
            // A little farther, or the last one may be left out.
            Some((first, last + (last - first).normalize_or_zero()))
        })
    }

    /// Sappers it still needs.
    pub fn sappers_wanted(&self, view: &View) -> usize {
        if self.unmined(view).is_none() {
            return 0;
        }
        self.missing(view, sapper(), SAPPERS)
    }

    fn lay(&self, view: &View, rally: Vec2, orders: &mut Orders) {
        let all = self.senses.men.iter();
        let idle = all.filter(|m| m.kind.def().has(Weapon::MineLayer) && !busy(view, m.id));
        let idle: Vec<_> = idle.collect();
        if idle.is_empty() {
            return;
        }
        if let Some((from, to)) = self.unmined(view) {
            orders.push(Command::Arms {
                units: idle.iter().map(|m| m.id).collect(),
                act: Act::LayMines { from, to },
            });
            return;
        }
        let out = idle.iter().filter(|m| m.at.distance(rally) > 150.0);
        let units: Vec<Entity> = out.filter(|m| m.rests).map(|m| m.id).collect();
        if !units.is_empty() {
            orders.push(Command::Go {
                units,
                goal: rally,
                mode: Mode::Move,
            });
        }
    }

    /// Nobody lays mines while he is shot at.
    fn save_sappers(&self, view: &View, orders: &mut Orders) {
        let all = self.senses.men.iter();
        let out = all.filter(|m| m.kind.def().has(Weapon::MineLayer) && busy(view, m.id));
        let units: Vec<Entity> = out.map(|m| m.id).collect();
        if !units.is_empty() {
            orders.push(Command::Go {
                units,
                goal: self.senses.home,
                mode: Mode::Move,
            });
        }
    }
}

fn busy(view: &View, id: Entity) -> bool {
    view.tasks.sappers.contains(&id)
}
