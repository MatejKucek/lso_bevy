//! What a side knows. Its own units and buildings, the enemies it or its friends see at this moment, and those it
//! has seen: units for a while, buildings until it has looked again and found them gone. Nothing else in `machine`
//! may ask about things of others.

use super::navy::is_sub;
use super::power::{Mix, Punch};
use super::{Mind, View};
use crate::same::{self, Same};
use crate::sim::air;
use crate::sim::buildings::{BuildingKind, Site};
use crate::sim::rounds::Target;
use crate::sim::travel::Mode;
use crate::sim::units::{Domain, TICKS, UnitKind};
use crate::sim::weapons::layer;
use crate::sim::work::Task;
use crate::sim::{Building, HEALTH_UNIT, OWNERS, Owners, Unit};
use bevy::math::{IVec2, UVec2, Vec2};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::Entity;

/// Ticks for which it remembers a unit that it does not see any more.
const REMEMBERS: u32 = (60.0 * TICKS) as u32;
/// Share of what it has met that still counts after a minute.
const FADES: f32 = 0.75;
/// A place lies open when most of what is this far around it is in sight, as it is for a scout who comes close.
const AROUND: f32 = 250.0;
/// Ticks after which half of the aircraft it has met are forgotten.
const LANDS: f32 = 180.0 * TICKS;

/// How far it shoots at what stands on the ground.
fn bombards(kind: UnitKind) -> f32 {
    let weapons = kind.def().armed().filter(|w| !w.is_manual());
    let guns = weapons.map(|w| w.def());
    let guns = guns.filter(|d| d.hits & layer::GROUND != 0);
    guns.map(|d| d.range).fold(0.0, f32::max)
}

/// An own unit that does no work.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Man {
    pub id: Entity,
    pub kind: UnitKind,
    pub at: Vec2,
    pub height: f32,
    /// Share of its health.
    pub health: f32,
    /// It is not on its way anywhere.
    pub rests: bool,
    /// It has somebody to shoot at.
    pub fights: bool,
    /// What it has been told to attack.
    pub prey: Option<Target>,
    /// Share of its ammunition, and whether it is on its way home, for aircraft.
    pub loaded: f32,
    pub homing: bool,
    /// The place, hangar or ship an aircraft lives on.
    pub berth: Option<Entity>,
    pub mode: Mode,
}

/// An own building.
#[derive(Clone, Copy, serde::Serialize)]
pub struct House {
    pub id: Entity,
    pub b: Building,
    pub health: f32,
}

/// A unit of an enemy, as it was when it was last seen.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Foe {
    pub id: Entity,
    pub kind: UnitKind,
    pub owner: u8,
    pub at: Vec2,
    pub tick: u32,
}

/// A building of an enemy.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Mark {
    pub id: Entity,
    pub kind: BuildingKind,
    pub owner: u8,
    pub at: Vec2,
    /// Tick in which the place lay open the last time, so that whoever guards it was seen; 0 for never.
    pub seen: u32,
}

/// Own things that carry something, by what they can do.
#[derive(Clone, Copy, Default, Debug, serde::Serialize)]
pub struct Carriers {
    pub workers: u32,
    pub trucks: u32,
    pub ships: u32,
}

#[derive(Default, serde::Serialize)]
pub struct Senses {
    /// Tick of the last look; 0 before the first.
    pub tick: u32,
    pub men: Vec<Man>,
    pub houses: Vec<House>,
    /// Walls and gates, which are no part of the base for anything but where one can build.
    pub walls: Vec<House>,
    pub carriers: Carriers,
    /// Cargo ships, and who is aboard of something.
    pub boats: Vec<(Entity, Vec2)>,
    pub aboard: Vec<Entity>,
    /// By their numbers.
    pub foes: Vec<Foe>,
    pub marks: Vec<Mark>,
    /// Where the buildings of its allies stand.
    pub allies: Vec<Vec2>,
    /// Finished buildings and all, by kind, without walls.
    pub done: [u16; BuildingKind::COUNT],
    pub have: [u16; BuildingKind::COUNT],
    /// What it has met lately, for choosing what to build.
    pub met: Mix,
    /// The most armed aircraft it has met at once. It forgets them slowly.
    pub wings: f32,
    /// Its base: the headquarters, or the middle of what is left.
    pub home: Vec2,
    /// The most it has seen of each side at once, in units and eights of buildings. It forgets that slowly.
    pub peak: crate::sim::Each<f32>,
    /// Sides of which it has ever seen enough to know how strong they are.
    pub met_sides: Owners,
    /// Enemies that still take part.
    pub enemies: Owners,
    /// Enemies summed up by region, those on the ground and those in the air apart.
    clumps: Vec<Clump>,
}

/// Enemies that are close to each other.
#[derive(Clone, Copy, serde::Serialize)]
struct Clump {
    /// Their middle.
    at: Vec2,
    count: f32,
    flies: bool,
    /// Ships and submarines.
    sails: bool,
    mix: Mix,
    /// Those of them that shoot at the shore.
    shells: Mix,
    /// What they have cost.
    money: f32,
    /// Tick in which one of them was last seen.
    tick: u32,
}

/// Side of the squares in which enemies are summed up.
const CELL: f32 = 160.0;
/// Ticks for which somebody who was seen counts as still being there.
const FRESH: u32 = 200;
/// Side of the squares in which it looks for the buildings of allies.
const HELPS: f32 = 400.0;

impl Senses {
    pub fn done(&self, kind: BuildingKind) -> usize {
        self.done[kind as usize] as usize
    }

    pub fn have(&self, kind: BuildingKind) -> usize {
        self.have[kind as usize] as usize
    }

    pub fn own(&self, kind: BuildingKind) -> impl Iterator<Item = &House> {
        self.houses.iter().filter(move |h| h.b.kind == kind)
    }

    /// Enemies that were around this place when they were last seen, with their guns.
    pub fn enemy_near(&self, p: Vec2, reach: f32, flying: bool) -> Mix {
        let mut mix = if flying {
            Mix::default()
        } else {
            self.walls_near(p, reach)
        };
        let clumps = self.clumps.iter().filter(|c| c.flies == flying);
        for clump in clumps.filter(|c| c.at.distance(p) < reach) {
            mix.join(&clump.mix, 1.0);
        }
        mix
    }

    /// Those whom an army on land has to beat there. Hardly anything on land hits a ship, so ships count only with what
    /// they do to the army; otherwise a few freighters at the coast would look like a fight that never ends.
    pub fn guards_near(&self, p: Vec2, reach: f32) -> Mix {
        self.guards_at(p, reach, reach)
    }

    /// The same, with those of the buildings that are not further away than `walls`.
    pub fn guards_at(&self, p: Vec2, reach: f32, walls: f32) -> Mix {
        let mut mix = self.walls_near(p, walls);
        for clump in self.clumps.iter().filter(|c| c.at.distance(p) < reach) {
            if clump.sails {
                mix.threaten(&clump.shells);
            } else if !clump.flies {
                mix.join(&clump.mix, 1.0);
            }
        }
        mix
    }

    /// Buildings of the enemy that shoot.
    fn walls_near(&self, p: Vec2, reach: f32) -> Mix {
        let mut mix = Mix::default();
        let armed = |m: &&Mark| m.kind.def().weapon.def().range > 0.0 && !m.kind.is_wall();
        for mark in self.marks.iter().filter(armed) {
            if mark.kind != BuildingKind::MissileSilo && mark.at.distance(p) < reach {
                mix.add(&Punch::of_building(mark.kind), 1.0);
            }
        }
        mix
    }

    /// What the enemies on the ground around this place have cost.
    pub fn money_near(&self, p: Vec2, reach: f32) -> f32 {
        let ground = self.clumps.iter().filter(|c| !c.flies);
        let near = ground.filter(|c| c.at.distance(p) < reach);
        near.map(|c| c.money).sum()
    }

    /// How far within the reach of enemy warships this place is, or less than 0 for how far outside.
    pub fn shelled(&self, p: Vec2) -> f32 {
        let ships = self.foes.iter().filter(|f| f.kind.sails());
        let deep = ships.map(|f| bombards(f.kind) - f.at.distance(p));
        deep.fold(f32::MIN, f32::max)
    }

    /// Nobody who is armed has been seen on the ground around this place in the last ten seconds.
    pub fn is_quiet(&self, p: Vec2, reach: f32) -> bool {
        let fresh = |c: &&Clump| !c.flies && self.tick - c.tick < FRESH && c.mix.strength() > 0.0;
        let mut near = self.clumps.iter().filter(fresh);
        near.all(|c| c.at.distance(p) >= reach)
    }

    /// Where armed enemies are among the buildings of its allies, those nearest to its own base first.
    pub fn calls(&self) -> Vec<Vec2> {
        if self.allies.is_empty() {
            return Vec::new();
        }
        let cell = |p: Vec2| (p / HELPS).as_ivec2();
        let built: HashSet<IVec2> = self.allies.iter().map(|p| cell(*p)).collect();
        let among = |p: Vec2| {
            let c = cell(p);
            (-1..=1).any(|y| (-1..=1).any(|x| built.contains(&(c + IVec2::new(x, y)))))
        };
        let fresh = |c: &&Clump| !c.flies && self.tick - c.tick < FRESH && c.mix.strength() > 0.0;
        let clumps = self.clumps.iter().filter(fresh).map(|c| c.at);
        let mut places: Vec<Vec2> = clumps.filter(|p| among(*p)).collect();
        let far = |p: &Vec2| p.distance_squared(self.home);
        places.sort_by(|a, b| far(a).total_cmp(&far(b)));
        places
    }

    fn sum_up(&mut self) {
        self.clumps.clear();
        // Enemies are in few of the squares of a large map.
        let mut place: HashMap<(UVec2, bool, bool), usize> = HashMap::default();
        for foe in &self.foes {
            let (flies, sails) = (foe.kind.flies(), foe.kind.sails());
            let cell = (foe.at / CELL).as_uvec2();
            let clumps = &mut self.clumps;
            let place = *place.entry((cell, flies, sails)).or_insert_with(|| {
                clumps.push(Clump {
                    at: Vec2::ZERO,
                    count: 0.0,
                    flies,
                    sails,
                    mix: Mix::default(),
                    shells: Mix::default(),
                    money: 0.0,
                    tick: 0,
                });
                clumps.len() - 1
            });
            let clump = &mut self.clumps[place];
            // Who has not been seen for a while may be somewhere else by now.
            let age = (self.tick - foe.tick) as f32 / REMEMBERS as f32;
            let punch = Punch::of_unit(foe.kind);
            clump.mix.add(&punch, 1.0 - 0.6 * age);
            if sails && bombards(foe.kind) > 0.0 {
                clump.shells.add(&punch, 1.0 - 0.6 * age);
            }
            clump.at += foe.at;
            clump.count += 1.0;
            clump.tick = clump.tick.max(foe.tick);
            clump.money += foe.kind.def().cost.money as f32;
        }
        for clump in &mut self.clumps {
            clump.at /= clump.count;
        }
    }

    /// Somebody else has seen this one too.
    #[cfg(test)]
    pub fn meet(&mut self, foe: Foe) {
        self.foes.push(foe);
        self.foes.sort_by_key(|f| f.id);
        self.sum_up();
    }

    /// The building of an enemy it knows of that is nearest to this place.
    pub fn nearest_mark(&self, p: Vec2) -> Option<&Mark> {
        let far = |m: &Mark| m.at.distance_squared(p);
        let marks = self.marks.iter().filter(|m| !m.kind.is_wall());
        marks.min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// The nearest one that does not stand in the sea, where no army gets to.
    pub fn nearest_ashore(&self, p: Vec2) -> Option<&Mark> {
        let far = |m: &Mark| m.at.distance_squared(p);
        let marks = self.marks.iter().filter(|m| !m.kind.is_wall());
        let marks = marks.filter(|m| m.kind.def().site != Site::Water);
        marks.min_by(|a, b| far(a).total_cmp(&far(b)))
    }
}

impl Mind {
    /// Looks around.
    pub fn look(&mut self, view: &View) {
        let tick = view.nav.tick.max(1);
        let me = self.owner;
        let friends = view.relations.friends[me as usize];
        let senses = &mut self.senses;
        let passed = tick - senses.tick;
        senses.tick = tick;
        senses.enemies = (0..OWNERS as u8)
            .filter(|o| view.relations.enemies(me) >> o & 1 != 0 && view.outcome.is_in(*o))
            .fold(0, |bits, o| bits | 1 << o);
        let enemies = view.relations.enemies(me);
        let sees = |p: Vec2| view.vision.at(p) & friends != 0;
        let lies_open = |p: Vec2| {
            let around = (0..8).filter(|i| {
                let way = same::from_angle(*i as f32 * std::f32::consts::TAU / 8.0);
                sees(p + way * AROUND)
            });
            sees(p) && around.count() >= 4
        };

        senses.houses.clear();
        senses.walls.clear();
        senses.allies.clear();
        (senses.done, senses.have) = ([0; _], [0; _]);
        let mut standing: Vec<Entity> = Vec::new();
        for (id, b, health) in &view.buildings {
            if b.owner == me {
                let full = view.powers.walls(b.kind, me).max(1) as f32;
                let house = House {
                    id,
                    b: *b,
                    health: health.0 as f32 / full,
                };
                if b.kind.is_wall() {
                    senses.walls.push(house);
                    continue;
                }
                senses.houses.push(house);
                senses.have[b.kind as usize] += 1;
                senses.done[b.kind as usize] += u16::from(b.done);
            } else if friends >> b.owner & 1 != 0 {
                if !b.kind.is_wall() {
                    senses.allies.push(b.at);
                }
            } else if enemies >> b.owner & 1 != 0 && b.noticed & friends != 0 {
                standing.push(id);
                // They are kept in the order of their ids, so that each is found quickly.
                if let Err(i) = senses.marks.binary_search_by_key(&id, |m| m.id) {
                    let mark = Mark {
                        id,
                        kind: b.kind,
                        owner: b.owner,
                        at: b.at,
                        seen: 0,
                    };
                    senses.marks.insert(i, mark);
                }
            }
        }
        // It only learns that something is gone when it sees the place.
        standing.sort();
        senses.marks.retain(|m| {
            let hostile = enemies >> m.owner & 1 != 0;
            hostile && (standing.binary_search(&m.id).is_ok() || !sees(m.at))
        });
        for mark in senses.marks.iter_mut().filter(|m| lies_open(m.at)) {
            mark.seen = tick;
        }
        let whole = senses.houses.iter();
        let seat = senses.own(BuildingKind::Headquarters).next();
        let count = whole.len().max(1) as f32;
        senses.home = match seat {
            Some(h) => h.b.at,
            None if senses.houses.is_empty() => senses.home,
            None => whole.map(|h| h.b.at).sum::<Vec2>() / count,
        };
        if self.home == Vec2::ZERO {
            self.home = senses.home;
        }

        senses.men.clear();
        senses.carriers = Carriers::default();
        senses.boats.clear();
        senses.aboard.clear();
        let own = view.passengers.iter().filter(|p| p.1.unit.owner == me);
        senses.aboard.extend(own.map(|p| p.0));
        let mut now: Vec<Foe> = Vec::new();
        let columns = view.units.contiguous_iter().unwrap().next();
        if let Some((id, unit, at, height, health, order, route, gun, seen, work, flight)) = columns
        {
            for row in 0..id.len() {
                let (Unit { kind, owner }, at) = (unit[row], at[row].0);
                if owner == me {
                    if work[row].task == Task::Trade {
                        continue;
                    }
                    if kind.hauls() {
                        if kind.sails() {
                            senses.boats.push((id[row], at));
                        }
                        let count = match kind.def().domain {
                            Domain::Water => &mut senses.carriers.ships,
                            _ if kind.is_person() => &mut senses.carriers.workers,
                            _ => &mut senses.carriers.trucks,
                        };
                        *count += 1;
                        continue;
                    }
                    senses.men.push(Man {
                        id: id[row],
                        kind,
                        at,
                        height: height[row].now,
                        health: health[row].0 as f32 / (kind.def().health as f32 * HEALTH_UNIT),
                        rests: route[row].arrived,
                        fights: gun[row].target().is_some(),
                        prey: gun[row].prey,
                        loaded: air::share_left(kind.def(), &gun[row].rounds).unwrap_or(1.0),
                        homing: matches!(flight[row].duty, air::Duty::Home { .. }),
                        berth: flight[row].home.map(|h| h.id),
                        mode: order[row].mode,
                    });
                } else if enemies >> owner & 1 != 0 {
                    let seen = &seen[row];
                    let noticed = (seen.eyes | seen.found) & friends != 0;
                    let hides = seen.hidden && seen.finders & friends == 0;
                    if noticed && !hides {
                        now.push(Foe {
                            id: id[row],
                            kind,
                            owner,
                            at,
                            tick,
                        });
                    }
                }
            }
        }
        // What it does not see any more it remembers, unless it looks at the place and nobody is there.
        now.sort_by_key(|f| f.id);
        let gone = |f: &Foe| {
            // Nobody sees whether a submarine is still there.
            let looks = !is_sub(f.kind) && sees(f.at);
            tick - f.tick > REMEMBERS
                || enemies >> f.owner & 1 == 0
                || now.binary_search_by_key(&f.id, |n| n.id).is_ok()
                || (tick - f.tick > 60 && looks && !f.kind.is_person())
                || (tick - f.tick > 200 && looks)
        };
        senses.foes.retain(|f| !gone(f));
        let keep = FADES.same_powf(passed as f32 / (60.0 * TICKS));
        let mut met = Mix::default();
        met.join(&senses.met, keep);
        for foe in &now {
            // Somebody who is seen all the time counts as one.
            met.add(&Punch::of_unit(foe.kind), 1.0 - keep);
        }
        senses.met = met;
        senses.foes.extend(now);
        senses.foes.sort_by_key(|f| f.id);
        let armed = |f: &&Foe| f.kind.flies() && f.kind.is_soldier();
        let wings = senses.foes.iter().filter(armed).count() as f32;
        senses.wings = wings.max(senses.wings * 0.5f32.same_powf(passed as f32 / LANDS));
        senses.sum_up();
    }
}
