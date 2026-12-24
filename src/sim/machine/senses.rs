//! What a side knows. Its own units and buildings, the enemies it or its friends see at this moment, and those it
//! has seen: units for a while, buildings until it has looked again and found them gone. Nothing else in `machine`
//! may ask about things of others.

use super::power::{Mix, Punch};
use super::{Mind, View};
use crate::sim::air;
use crate::sim::buildings::BuildingKind;
use crate::sim::rounds::Target;
use crate::sim::travel::Mode;
use crate::sim::units::{Domain, TICKS, UnitKind};
use crate::sim::work::Task;
use crate::sim::{Building, HEALTH_UNIT, OWNERS, Unit};
use bevy::math::Vec2;
use bevy::prelude::Entity;

/// Ticks for which it remembers a unit that it does not see any more.
const REMEMBERS: u32 = (60.0 * TICKS) as u32;
/// Share of what it has met that still counts after a minute.
const FADES: f32 = 0.75;

/// An own unit that does no work.
#[derive(Clone, Copy)]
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
    pub mode: Mode,
}

/// An own building.
#[derive(Clone, Copy)]
pub struct House {
    pub id: Entity,
    pub b: Building,
    pub health: f32,
}

/// A unit of an enemy, as it was when it was last seen.
#[derive(Clone, Copy)]
pub struct Foe {
    pub id: Entity,
    pub kind: UnitKind,
    pub owner: u8,
    pub at: Vec2,
    pub tick: u32,
}

/// A building of an enemy.
#[derive(Clone, Copy)]
pub struct Mark {
    pub id: Entity,
    pub kind: BuildingKind,
    pub owner: u8,
    pub at: Vec2,
}

/// Own things that carry something, by what they can do.
#[derive(Clone, Copy, Default, Debug)]
pub struct Carriers {
    pub workers: u32,
    pub trucks: u32,
    pub ships: u32,
}

#[derive(Default)]
pub struct Senses {
    /// Tick of the last look; 0 before the first.
    pub tick: u32,
    pub men: Vec<Man>,
    pub houses: Vec<House>,
    pub carriers: Carriers,
    /// Cargo ships, and who is aboard of something.
    pub boats: Vec<Entity>,
    pub aboard: Vec<Entity>,
    /// By their numbers.
    pub foes: Vec<Foe>,
    pub marks: Vec<Mark>,
    /// Finished buildings and all, by kind.
    pub done: [u16; BuildingKind::COUNT],
    pub have: [u16; BuildingKind::COUNT],
    /// What it has met lately, for choosing what to build.
    pub met: Mix,
    /// Its base: the headquarters, or the middle of what is left.
    pub home: Vec2,
    /// The most it has seen of each side at once, in units and eights of buildings.
    pub peak: [f32; OWNERS],
    /// Enemies that still take part.
    pub enemies: u8,
    /// Enemies summed up by region, those on the ground and those in the air apart.
    clumps: Vec<Clump>,
}

/// Enemies that are close to each other.
#[derive(Clone, Copy)]
struct Clump {
    /// Their middle.
    at: Vec2,
    count: f32,
    flies: bool,
    mix: Mix,
    /// What they have cost.
    money: f32,
}

/// Side of the squares in which enemies are summed up.
const CELL: f32 = 160.0;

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
        let mut mix = Mix::default();
        for clump in &self.clumps {
            if clump.flies == flying && clump.at.distance(p) < reach {
                mix.join(&clump.mix, 1.0);
            }
        }
        if !flying {
            let armed = |m: &&Mark| m.kind.def().weapon.def().range > 0.0 && !m.kind.is_wall();
            for mark in self.marks.iter().filter(armed) {
                if mark.kind != BuildingKind::MissileSilo && mark.at.distance(p) < reach {
                    mix.add(&Punch::of_building(mark.kind), 1.0);
                }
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

    fn sum_up(&mut self, size: Vec2) {
        self.clumps.clear();
        let across = (size.x / CELL).ceil() as usize + 1;
        let down = (size.y / CELL).ceil() as usize + 1;
        let mut place = vec![u16::MAX; across * down * 2];
        for foe in &self.foes {
            let flies = foe.kind.flies();
            let cell = (foe.at / CELL).as_uvec2();
            let i = (cell.y as usize * across + cell.x as usize) * 2 + usize::from(flies);
            let Some(place) = place.get_mut(i) else {
                continue;
            };
            if *place == u16::MAX {
                *place = self.clumps.len() as u16;
                self.clumps.push(Clump {
                    at: Vec2::ZERO,
                    count: 0.0,
                    flies,
                    mix: Mix::default(),
                    money: 0.0,
                });
            }
            let clump = &mut self.clumps[*place as usize];
            // Who has not been seen for a while may be somewhere else by now.
            let age = (self.tick - foe.tick) as f32 / REMEMBERS as f32;
            clump.mix.add(&Punch::of_unit(foe.kind), 1.0 - 0.6 * age);
            clump.at += foe.at;
            clump.count += 1.0;
            clump.money += foe.kind.def().cost.money as f32;
        }
        for clump in &mut self.clumps {
            clump.at /= clump.count;
        }
    }

    /// The building of an enemy it knows of that is nearest to this place.
    pub fn nearest_mark(&self, p: Vec2) -> Option<&Mark> {
        let far = |m: &Mark| m.at.distance_squared(p);
        let marks = self.marks.iter().filter(|m| !m.kind.is_wall());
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

        senses.houses.clear();
        (senses.done, senses.have) = ([0; _], [0; _]);
        let mut standing: Vec<Entity> = Vec::new();
        for (id, b, health) in &view.buildings {
            if b.owner == me {
                let full = view.powers.walls(b.kind, me).max(1) as f32;
                senses.houses.push(House {
                    id,
                    b: *b,
                    health: health.0 as f32 / full,
                });
                senses.have[b.kind as usize] += 1;
                senses.done[b.kind as usize] += u16::from(b.done);
            } else if enemies >> b.owner & 1 != 0 && b.noticed & friends != 0 {
                standing.push(id);
                // They are kept in the order of their ids, so that each is found quickly.
                if let Err(i) = senses.marks.binary_search_by_key(&id, |m| m.id) {
                    let mark = Mark {
                        id,
                        kind: b.kind,
                        owner: b.owner,
                        at: b.at,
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
        let whole = senses.houses.iter().filter(|h| !h.b.kind.is_wall());
        let seat = senses.own(BuildingKind::Headquarters).next();
        let count = whole.clone().count().max(1) as f32;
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
                            senses.boats.push(id[row]);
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
            tick - f.tick > REMEMBERS
                || enemies >> f.owner & 1 == 0
                || now.binary_search_by_key(&f.id, |n| n.id).is_ok()
                || (tick - f.tick > 60 && sees(f.at) && !f.kind.is_person())
                || (tick - f.tick > 200 && sees(f.at))
        };
        senses.foes.retain(|f| !gone(f));
        let keep = FADES.powf(passed as f32 / (60.0 * TICKS));
        let mut met = Mix::default();
        met.join(&senses.met, keep);
        for foe in &now {
            // Somebody who is seen all the time counts as one.
            met.add(&Punch::of_unit(foe.kind), 1.0 - keep);
        }
        senses.met = met;
        senses.foes.extend(now);
        senses.foes.sort_by_key(|f| f.id);
        senses.sum_up(view.nav.map.size());
    }
}
