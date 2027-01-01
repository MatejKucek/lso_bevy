//! Where buildings go. What takes or gives goods stands beside a store, because neighbours hand them on without
//! anybody carrying them; mills stand at the rim of a pit; everything else stays out of their way.

use super::{Mind, View};
use crate::nav::NavMap;
use crate::same::{self, Same};
use crate::sim::airfield;
use crate::sim::base;
use crate::sim::buildings::{BuildingKind, Site};
use crate::sim::frame::Frame;
use crate::sim::pit::{self, Pit};
use crate::sim::works;
use bevy::math::Vec2;
use bevy::prelude::Entity;

/// Metres between two places that are tried, and how far from the middle.
const STEP: f32 = 12.0;
const REACH: f32 = 420.0;
/// How far from home it drills and digs at most, and the poorest field that is worth it.
const FAR: f32 = 1500.0;
const POOR: f32 = 0.3;
const GOOD: f32 = 500.0;
/// Free ground around a building, so that tanks get through.
const LANE: f32 = 9.0;
/// Places whose ground is looked at in one go.
const TRIES: usize = 14;
/// Neighbours this close hand each other goods (`works::near`).
const HANDS: f32 = 20.0;

/// Gap between two upright rectangles, along the axis on which they are farther apart.
fn gap(a: Vec2, half_a: Vec2, b: Vec2, half_b: Vec2) -> f32 {
    ((a - b).abs() - half_a - half_b).max_element()
}

impl Mind {
    /// The way to the enemy, as far as it knows.
    pub fn front(&self, view: &View) -> Vec2 {
        let home = self.senses.home;
        let middle = view.nav.map.size() * 0.5;
        let rival = || {
            let regards = view.regards.as_ref()?;
            Some(regards.home(self.envoy.rival?))
        };
        let there = self.senses.nearest_mark(home).map(|m| m.at);
        let there = there.or_else(rival).unwrap_or(middle);
        (there - home).try_normalize().unwrap_or(Vec2::X)
    }

    /// The best free place for a building of this kind.
    pub fn site(&mut self, view: &View, kind: BuildingKind) -> Option<Vec2> {
        let front = self.front(view);
        let home = self.senses.home;
        let half = kind.def().half;
        let stores: Vec<(Vec2, Vec2)> = self
            .senses
            .houses
            .iter()
            .filter(|h| h.b.kind.stores())
            .map(|h| (h.b.at, h.b.kind.def().half))
            .collect();
        let gives =
            kind.gives().is_some() || kind.is_factory() || kind == BuildingKind::ResearchLab;
        if kind == BuildingKind::SteelMill {
            return self.at_pit(view);
        }
        if kind.def().site != Site::Land {
            return self.by_water(view, kind);
        }
        if kind == BuildingKind::Refinery && !view.land.terrain.riches.is_even() {
            return self.at_field(view);
        }
        // Around the factory that makes planes, within reach of its runway.
        if matches!(
            kind,
            BuildingKind::Runway | BuildingKind::Parking | BuildingKind::Hangar
        ) {
            let (hub, reach) = if kind == BuildingKind::Runway {
                (BuildingKind::AerialFactory, 200.0)
            } else {
                (BuildingKind::Runway, 140.0)
            };
            let at = self.senses.own(hub).next()?.b.at;
            return self.site_near(view, kind, at, reach);
        }
        let guards = matches!(
            kind,
            BuildingKind::Bunker | BuildingKind::SentryGun | BuildingKind::AntiAir
        );
        let posts: Vec<Vec2> = self.senses.own(kind).map(|h| h.b.at).collect();
        let score = |p: Vec2| {
            let far = p.distance(home);
            let ahead = (p - home).dot(front);
            let near = stores.iter().map(|(at, h)| gap(p, half, *at, *h));
            let near = near.fold(f32::MAX, f32::min);
            if guards {
                // In a loose belt on the side the enemy comes from.
                let apart = posts.iter().map(|q| q.distance(p)).fold(400.0, f32::min);
                let belt = if kind == BuildingKind::AntiAir {
                    90.0
                } else {
                    260.0
                };
                (far - belt).abs() * 0.4 - ahead * 0.5 - apart.min(150.0)
            } else if kind.stores() {
                // Room for a ring of buildings around each.
                let apart = stores
                    .iter()
                    .map(|s| s.0.distance(p))
                    .fold(f32::MAX, f32::min);
                (apart.min(1000.0) - 130.0).abs() + far * 0.3
            } else if gives {
                let hands = if near <= HANDS { 0.0 } else { 40.0 + near };
                let side = if kind.is_factory() { -0.1 } else { 0.1 };
                hands + far * 0.15 + ahead * side
            } else {
                // Off the stores, at the back.
                let crowds = if near < 48.0 { 120.0 } else { 0.0 };
                (far - 170.0).abs() * 0.5 + far * 0.3 + ahead * 0.25 + crowds
            }
        };
        self.best(view, kind, home, REACH, &score)
    }

    /// Where it knows enemy buildings.
    fn marks(&self) -> Vec<Vec2> {
        let marks = self.senses.marks.iter().filter(|m| !m.kind.is_wall());
        marks.map(|m| m.at).collect()
    }

    /// Where a refinery brings the most, less what the way costs.
    fn at_field(&mut self, view: &View) -> Option<Vec2> {
        let (terrain, home) = (&*view.land.terrain, self.senses.home);
        let marks = self.marks();
        let reach = [500.0, 1200.0][usize::from(view.convoys.on[self.owner as usize])];
        let score = |p: Vec2| {
            let oil = terrain.oil(p);
            if oil < POOR {
                return f32::INFINITY;
            }
            let safe = safety(&marks, home, p);
            if safe == 0.0 {
                return f32::INFINITY;
            }
            // Convoys only cost money, while one's own trucks are away for so long.
            let carried = 1.0 / (1.0 + p.distance(home) / reach);
            -oil * carried * safe
        };
        let place = self.best(view, BuildingKind::Refinery, home, FAR, &score)?;
        // It pays as much as the place is good.
        self.economy.well = terrain.oil(place);
        Some(place)
    }

    /// On the shore or in the water, not far from home.
    fn by_water(&mut self, view: &View, kind: BuildingKind) -> Option<Vec2> {
        const PITCH: f32 = 24.0;
        let sea = &*view.sea.0.map;
        let terrain = &*view.land.terrain;
        let home = self.senses.home;
        let mut yards = self.senses.own(BuildingKind::Shipyard);
        let middle = yards.next().map_or(home, |h| h.b.at);
        let steps = (900.0 / PITCH) as i32;
        let mut places: Vec<(f32, Vec2)> = (-steps..=steps)
            .flat_map(|y| (-steps..=steps).map(move |x| Vec2::new(x as f32, y as f32) * PITCH))
            .map(|d| base::snap(middle + d))
            .filter(|p| match kind.def().site {
                // Not in the way of the ships that come out of the yard.
                Site::Water => !sea.blocked(*p) && p.distance(middle) > 160.0,
                // Open water in front of it, also for the longest ships.
                _ => {
                    // Mostly it is nowhere near, which is seen at once.
                    let wet = |i: i32| {
                        let way = same::from_angle(i as f32 * std::f32::consts::TAU / 8.0);
                        !sea.blocked(*p + way * 33.0)
                    };
                    sea.blocked(*p)
                        && (0..8).any(wet)
                        && base::water_beside(sea, kind, *p).is_some_and(|way| {
                            let side = way.perp() * 24.0;
                            [48.0, 80.0, 120.0].iter().all(|far| {
                                let q = *p + way * *far;
                                [q - side, q, q + side].iter().all(|q| !sea.blocked(*q))
                            })
                        })
                }
            })
            .map(|p| {
                // Better far away than under the guns of ships.
                let fire = self.senses.shelled(p).max(0.0);
                let far = p.distance(middle) + 0.3 * p.distance(home);
                let rig = kind == BuildingKind::OilRig;
                let brings = if rig {
                    terrain.deep_oil(p).max(0.05)
                } else {
                    1.0
                };
                ((far + if rig { 500.0 } else { 0.0 }) / brings + fire, p)
            })
            .collect();
        places.sort_by(|a, b| a.0.total_cmp(&b.0));
        let skip = self.economy.tries[kind as usize] as usize;
        let mut near = places.iter().skip(skip).take(4 * TRIES).map(|p| p.1);
        let place = near.find(|p| self.fits(view, kind, *p));
        self.economy.tries[kind as usize] = if place.is_some() || skip > places.len() {
            0
        } else {
            (skip + 4 * TRIES) as u16
        };
        place
    }

    /// A free place as near as possible to this one.
    pub fn site_near(
        &mut self,
        view: &View,
        kind: BuildingKind,
        at: Vec2,
        reach: f32,
    ) -> Option<Vec2> {
        self.best(view, kind, at, reach, &|p| p.distance(at))
    }

    /// The place with the lowest score that is free, if it has one. Only a few are looked at in one go; if none of them
    /// is, it goes on with the next ones the next time.
    fn best(
        &mut self,
        view: &View,
        kind: BuildingKind,
        middle: Vec2,
        reach: f32,
        score: &dyn Fn(Vec2) -> f32,
    ) -> Option<Vec2> {
        let steps = (reach / STEP) as i32;
        let half = kind.def().half;
        let size = view.nav.map.size();
        let free = |p: Vec2| {
            let edge = half.max_element() + 16.0;
            p.cmpgt(Vec2::splat(edge)).all()
                && p.cmplt(size - edge).all()
                && self
                    .senses
                    .houses
                    .iter()
                    .chain(&self.senses.walls)
                    .all(|h| {
                        let other = h.b.kind.def().half;
                        let lane = if h.b.kind.is_flat() { 3.0 } else { LANE };
                        gap(p, half, h.b.at, other) >= lane
                    })
        };
        let mut places: Vec<(f32, Vec2)> = (-steps..=steps)
            .flat_map(|y| (-steps..=steps).map(move |x| Vec2::new(x as f32, y as f32) * STEP))
            .filter(|d| d.length() <= reach)
            .map(|d| base::snap(middle + d))
            .map(|p| (score(p), p))
            .filter(|p| p.0.is_finite())
            .collect();
        places.sort_by(|a, b| a.0.total_cmp(&b.0));
        let skip = self.economy.tries[kind as usize] as usize;
        let fits = |p| self.fits(view, kind, p) && self.joins(view, kind, p);
        let (place, next) = first(&places, skip, free, fits);
        self.economy.tries[kind as usize] = next as u16;
        place
    }

    /// Planes can taxi from a factory to a runway here, and from the runway of a factory to a place to live here.
    fn joins(&self, view: &View, kind: BuildingKind, at: Vec2) -> bool {
        use BuildingKind::*;
        if !matches!(kind, Runway | Parking | Hangar) {
            return true;
        }
        let map = &*view.nav.map;
        let frame = base::site(kind, at, 0.0);
        let frames = |kind| self.senses.own(kind).map(|h| (h.id, h.b.frame()));
        let parking: Vec<Frame> = frames(Parking).map(|f| f.1).collect();
        let way = |strips: &[(Entity, Frame)], kind, from: &Frame| {
            airfield::link(map, strips.iter().copied(), &parking, kind, from).map(|l| l.strip)
        };
        let mut works = frames(AerialFactory);
        if kind == Runway {
            return works.any(|(id, f)| way(&[(id, frame)], AerialFactory, &f).is_some());
        }
        let mut strips: Vec<(Entity, Frame)> = frames(Runway).collect();
        let used: Vec<Entity> = works
            .filter_map(|(_, f)| way(&strips, AerialFactory, &f))
            .collect();
        strips.retain(|s| used.contains(&s.0));
        way(&strips, kind, &frame).is_some()
    }

    /// The building can stand there, and its people get to it.
    pub fn fits(&self, view: &View, kind: BuildingKind, at: Vec2) -> bool {
        let map = &*view.nav.map;
        let frame = base::site(kind, at, 0.0);
        let paved = view.land.flat.iter().map(|f| f.1);
        let paved = paved.chain(view.fields.ways.iter().copied());
        let ground = (map, &*view.sea.0.map);
        let terrain = &view.land.terrain;
        works::may_build(
            terrain,
            &view.territory,
            &view.relations,
            kind,
            self.owner,
            at,
        ) && (kind.def().site != Site::Land || map.region(at) == home_region(map, self.senses.home))
            && base::fits_turned(ground, terrain, &view.pits.0, paved, kind, frame)
    }

    /// Beside the pit that has the most diggers for each of its mills, on the side where it has none yet.
    fn at_pit(&self, view: &View) -> Option<Vec2> {
        let kind = BuildingKind::SteelMill;
        let half = kind.def().half.x;
        let mills: Vec<Vec2> = self.senses.own(kind).map(|h| h.b.at).collect();
        let near = |p: &Pit| {
            let close = |m: &&Vec2| m.distance(p.at) < p.radius + 70.0;
            mills.iter().filter(close).count()
        };
        let own = view
            .pits
            .0
            .iter()
            .filter(|p| p.owner == self.owner && !p.is_empty());
        let pit = own.max_by(|a, b| {
            let need = |p: &Pit| p.rich * p.crew() as f32 / (near(p) as f32 + 0.2);
            need(a).total_cmp(&need(b))
        })?;
        let mut places: Vec<(f32, Vec2)> = (0..36)
            .flat_map(|i| {
                let way = same::from_angle(i as f32 * std::f32::consts::TAU / 36.0);
                // As close as the corners of the mill allow.
                let wall = half / way.abs().max_element();
                [0.0, 8.0].map(|more| base::snap(pit.at + way * (pit.radius + 6.0 + wall + more)))
            })
            .map(|p| {
                let other = mills.iter().map(|m| m.distance(p)).fold(400.0, f32::min);
                (p.distance(self.senses.home) * 0.4 - other, p)
            })
            .collect();
        places.sort_by(|a, b| a.0.total_cmp(&b.0));
        places
            .iter()
            .map(|p| p.1)
            .find(|p| self.fits(view, kind, *p))
    }

    /// A place for a new pit: beside a mill, not far from home, and not on the side of the enemy.
    pub fn pit_site(&mut self, view: &View, radius: f32) -> Option<Vec2> {
        const PITCH: f32 = 24.0;
        let home = self.senses.home;
        let front = self.front(view);
        let map = &*view.nav.map;
        let mills: Vec<Vec2> = self
            .senses
            .own(BuildingKind::SteelMill)
            .map(|h| h.b.at)
            .collect();
        let terrain = &*view.land.terrain;
        let far = if terrain.riches.is_even() { 560.0 } else { FAR };
        let steps = (far / PITCH) as i32;
        let whole = self.senses.houses.iter().chain(&self.senses.walls);
        let whole: Vec<Frame> = whole.map(|h| h.b.frame()).collect();
        let mut places: Vec<(f32, Vec2)> = (-steps..=steps)
            .flat_map(|y| (-steps..=steps).map(move |x| Vec2::new(x as f32, y as f32) * PITCH))
            .map(|d| (d, home + d))
            // The ground around the headquarters is for buildings.
            .filter(|(d, _)| (radius + 95.0..far).contains(&d.length()))
            .map(|(d, p)| {
                let mill = mills.iter().map(|m| m.distance(p)).fold(500.0, f32::min);
                let beside = (mill - radius - 26.0).max(0.0);
                // Four times the ore is worth a way of more than a kilometre and a mill of its own.
                let rich = GOOD * terrain.ore(p).max(0.1).same_ln();
                (
                    beside * 0.6 + d.length() * 0.4 + d.dot(front) * 0.3 - rich,
                    p,
                )
            })
            .collect();
        places.sort_by(|a, b| a.0.total_cmp(&b.0));
        let region = home_region(map, home);
        let marks = self.marks();
        let safe = |p: Vec2| p.distance(home) < 560.0 || safety(&marks, home, p) > 0.5;
        let pits = &view.pits.0;
        // On an island most places are at sea.
        let dry = |p: Vec2| {
            let rim = (0..8).map(|i| same::from_angle(i as f32 * std::f32::consts::TAU / 8.0));
            rim.map(|way| p + way * radius)
                .chain([p])
                .all(|p| map.region(p) == region)
        };
        let free = |p: Vec2| {
            let apart = |o: &Pit| o.at.distance(p) > o.radius + radius + 10.0;
            safe(p)
                && dry(p)
                && pits.iter().all(apart)
                && whole.iter().all(|f| f.near(p).distance(p) > radius + 5.0)
        };
        let fits = |p: Vec2| {
            let walls = whole.iter().copied();
            pit::fits(map, &view.land.terrain, pits, walls, p, radius)
        };
        let (place, next) = first(&places, self.economy.pit_tries, free, fits);
        self.economy.pit_tries = next;
        place
    }
}

/// How safe it is there, from 0 to 1: nothing where the enemy stands, and little where he is nearer than home.
fn safety(marks: &[Vec2], home: Vec2, p: Vec2) -> f32 {
    let his = marks.iter().map(|m| m.distance(p)).fold(f32::MAX, f32::min);
    match his {
        ..450.0 => 0.0,
        _ if his < p.distance(home) => 0.35,
        _ => 1.0,
    }
}

/// The first of these places from `skip` on that is free and fits, and where to go on the next time. Whether it is
/// free is asked of as many as it takes, but only a few may be tried whether they fit, which takes long.
fn first(
    places: &[(f32, Vec2)],
    skip: usize,
    free: impl Fn(Vec2) -> bool,
    fits: impl Fn(Vec2) -> bool,
) -> (Option<Vec2>, usize) {
    let mut left = TRIES;
    for (i, (_, p)) in places.iter().enumerate().skip(skip) {
        if !free(*p) {
            continue;
        }
        if left == 0 {
            return (None, i);
        }
        left -= 1;
        if fits(*p) {
            return (Some(*p), 0);
        }
    }
    (None, 0)
}

/// Ground of this part of the land at the place or a few steps from it. Only some places around it are looked at,
/// because it is asked often, and the answer is often no.
pub fn beside(map: &NavMap, p: Vec2, region: Option<u32>) -> Option<Vec2> {
    let is_there = |p: &Vec2| map.region(*p) == region;
    let around = (0..24).map(|i| {
        let way = same::from_angle(i as f32 * std::f32::consts::TAU / 8.0);
        p + way * [12.0, 28.0, 50.0][i / 8]
    });
    std::iter::once(p).chain(around).find(is_there)
}

/// The part of the land one can walk to from the base.
pub fn home_region(map: &NavMap, home: Vec2) -> Option<u32> {
    map.nearest_free(home, None, 60).and_then(|p| map.region(p))
}
