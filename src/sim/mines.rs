//! Mines: laying them in rows, stepping on them, finding and clearing them. Ports `Mines.cs` and
//! `MineSystems.cs`. Mines are records of a list, not entities.

use super::Owners;
use super::ammo::Ammo;
use super::arms::{Arms, Tasks};
use super::nation::powers::Skills;
use super::rounds::Rounds;
use super::sight::Sight;
use super::travel::{Mode, Order, Route};
use super::units::Domain;
use super::weapons::{Flight, Warhead, Weapon, layer};
use super::{Burst, Events, HEALTH_UNIT, Land, OWNERS, Pos, Prev, Relations, Unit};
use crate::nav::Nav;
use bevy::math::{Vec2, Vec3Swizzles, vec3};
use bevy::prelude::*;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Clone, Copy, serde::Serialize)]
pub struct Mine {
    pub at: Vec2,
    pub owner: u8,
    /// Bits of the owner and his allies, and of all who know that it is there.
    friends: Owners,
    pub known: Owners,
    by: Entity,
    /// Factor for the damage, from how good its sapper was.
    power: f32,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Mines {
    pub all: Vec<Mine>,
}

/// Mines one side can have on the map.
const MOST: u32 = 1000;
/// Metres between two mines of a row, and ticks it takes to lay one.
pub const SPACING: f32 = 30.0;
const LAYING: u16 = 40;
/// How close to a body it goes off.
const TRIGGER: f32 = 12.0;
const LARGEST_BODY: f32 = 5.0;
/// Damage to whoever steps on it, and to everybody else around.
const DAMAGE: f32 = 180.0;
const SPLASH: f32 = 45.0;
const BLAST: f32 = 40.0;
/// Whoever can lay mines also finds those of others this far away, and takes them out when he gets close.
const FINDS: f32 = 80.0;
const DEFUSES: f32 = 14.0;
/// A shot or shell this close destroys a mine.
const CLEARED: f32 = 12.0;
/// How far from a click a mine may be, and how large the area is that one order clears.
const CLICK: f32 = 60.0;
const FIELD: f32 = 120.0;

impl Mines {
    /// Lays one at once. `friends` are the bits of the owner and his allies.
    pub fn lay(&mut self, at: Vec2, owner: u8, friends: Owners) {
        self.all.push(Mine {
            at,
            owner,
            friends,
            known: friends,
            by: Entity::PLACEHOLDER,
            power: 1.0,
        });
    }

    /// The mine of an enemy that is nearest to `p`, if `owner` knows of one there.
    pub fn known_near(&self, p: Vec2, owner: u8) -> Option<Vec2> {
        self.nearest(p, owner, CLICK)
    }

    fn nearest(&self, p: Vec2, owner: u8, reach: f32) -> Option<Vec2> {
        let bit = 1 << owner;
        let known = self.all.iter().filter(|m| m.known & !m.friends & bit != 0);
        known
            .map(|m| (m.at.distance(p), m.at))
            .filter(|(far, _)| *far < reach)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, at)| at)
    }
}

/// What a sapper has been told to do.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub enum Chore {
    /// So many mines, the next one here and each after that a step farther.
    Lay {
        next: Vec2,
        step: Vec2,
        left: u16,
        busy: u16,
    },
    /// Takes out what there is around this place.
    Clear { at: Vec2 },
}

impl Chore {
    pub fn clear(at: Vec2) -> Self {
        Self::Clear { at }
    }

    /// Splits a row of mines between the sappers so that nobody has to cross the part of another.
    pub fn share_row(
        mut sappers: Vec<(Entity, Vec2)>,
        from: Vec2,
        to: Vec2,
    ) -> Vec<(Entity, Chore)> {
        let way = to - from;
        let count = (way.length() / SPACING) as usize + 1;
        let step = way.normalize_or_zero() * SPACING;
        sappers.sort_by(|a, b| {
            let along = |p: Vec2| (p - from).dot(way);
            along(a.1).total_cmp(&along(b.1)).then(a.0.cmp(&b.0))
        });
        sappers.truncate(count);
        let share = |i: usize| i * count / sappers.len();
        (0..sappers.len())
            .map(|i| {
                let (first, end) = (share(i), share(i + 1));
                let chore = Self::Lay {
                    next: from + step * first as f32,
                    step,
                    left: (end - first) as u16,
                    busy: 0,
                };
                (sappers[i].0, chore)
            })
            .collect()
    }
}

/// Sappers go to where they have something to do, and do it.
pub fn work(
    nav: Res<Nav>,
    relations: Res<Relations>,
    skills: Skills,
    mut tasks: ResMut<Tasks>,
    mut mines: ResMut<Mines>,
    mut units: Query<(&Pos, &Unit, &mut Arms, &mut Order, &mut Route)>,
) {
    if tasks.sappers.is_empty() {
        return;
    }
    tasks.sappers.sort_unstable();
    tasks.sappers.dedup();
    let map = &nav.map;
    let mut laid_by = [0; OWNERS];
    mines
        .all
        .iter()
        .for_each(|m| laid_by[m.owner as usize] += 1);
    tasks.sappers.retain(|id| {
        let Ok((at, unit, mut arms, mut order, mut route)) = units.get_mut(*id) else {
            return false;
        };
        let at = at.0;
        let mut go = |to: Vec2| {
            if order.goal.distance(to) > 0.5 || route.arrived {
                *order = Order {
                    mode: Mode::Move,
                    goal: to,
                    reach: 3.0,
                };
                *route = Route::NEW;
            }
            route.no_way
        };
        match &mut arms.chore {
            None => return false,
            Some(Chore::Lay {
                next,
                step,
                left,
                busy,
            }) => {
                let place = map.nearest_free(*next, map.region(at), 6);
                let count = &mut laid_by[unit.owner as usize];
                let done = if let Some(place) = place.filter(|_| *count < MOST) {
                    if at.distance(place) < 2.0 {
                        *busy += 1;
                        let laid = *busy >= LAYING;
                        if laid {
                            *count += 1;
                            let friends = relations.friends[unit.owner as usize];
                            mines.all.push(Mine {
                                at: place,
                                owner: unit.owner,
                                friends,
                                known: friends,
                                by: *id,
                                power: skills.at(*unit, place).damage,
                            });
                        }
                        laid
                    } else {
                        go(place)
                    }
                } else {
                    // Nothing can be laid into a wall or a lake.
                    true
                };
                if done {
                    (*busy, *left) = (0, *left - 1);
                    *next += *step;
                    if *left == 0 {
                        arms.chore = None;
                        return false;
                    }
                }
            }
            Some(Chore::Clear { at: middle }) => {
                let mine = mines.nearest(*middle, unit.owner, FIELD);
                let to = mine.unwrap_or(*middle);
                let to = map.nearest_free(to, map.region(at), 12).unwrap_or(to);
                let there = at.distance(to) < DEFUSES * 0.6;
                if (!there && go(to)) || (there && mine.is_none()) {
                    arms.chore = None;
                    return false;
                }
            }
        }
        true
    });
}

/// Mines go off under enemies on the move, are found by enemy sappers and destroyed by shots.
pub fn trigger(
    nav: Res<Nav>,
    land: Res<Land>,
    relations: Res<Relations>,
    sight: Res<Sight>,
    rounds: Res<Rounds>,
    mut mines: ResMut<Mines>,
    mut events: ResMut<Events>,
    units: Query<(&Pos, &Prev, &Unit)>,
) {
    if mines.all.is_empty() {
        return;
    }
    let Some((at, before, unit)) = units.contiguous_iter().unwrap().next() else {
        return;
    };
    let bursts = events.bursts.iter().filter(|b| {
        let near = b.at.y < land.terrain.top(b.at.xz()) + 10.0;
        let def = b.weapon.with(b.ammo);
        near && !b.shot_down && def.blast() > 0.0 && def.damage > 0.0
    });
    let shots = rounds.fired.iter().filter(|f| {
        let direct = f.shot.weapon.def().flight == Flight::Instant;
        let low = f.shot.to.y < land.terrain.top(f.shot.to.xz()) + 10.0;
        direct && low && f.target.is_none()
    });
    let hits: Vec<(Vec2, f32)> = bursts
        .map(|b| {
            let atom = b.weapon == Weapon::Icbm;
            let reach = if atom {
                b.weapon.def().blast()
            } else {
                CLEARED
            };
            (b.at.xz(), reach)
        })
        .chain(shots.map(|f| (f.shot.to.xz(), CLEARED)))
        .collect();
    let effect = |armor: u8, damage: f32| {
        let share = Warhead::BigBlast.effect()[armor as usize];
        (damage * share * HEALTH_UNIT) as i32
    };
    let mut number = 0;
    mines.all.retain_mut(|m| {
        number += 1;
        // Alliances may have changed.
        m.friends = relations.friends[m.owner as usize];
        m.known |= m.friends;
        let enemies = relations.enemies(m.owner);
        let mut victim: Option<(f32, u32)> = None;
        sight.around(
            m.at,
            TRIGGER + LARGEST_BODY,
            enemies,
            layer::GROUND,
            |spot| {
                let row = spot.row as usize;
                let def = unit[row].kind.def();
                let gap = spot.at.distance(m.at) - def.radius;
                let moves = at[row].0.distance_squared(before[row].0) > 1e-4;
                let first = victim.is_none_or(|v| (gap, spot.row) < v);
                if gap <= TRIGGER && moves && def.domain == Domain::Land && first {
                    victim = Some((gap, spot.row));
                }
            },
        );
        let shot = hits.iter().any(|(p, reach)| p.distance(m.at) < *reach);
        if victim.is_some() || shot {
            events.bursts.push(Burst {
                at: vec3(m.at.x, land.terrain.top(m.at), m.at.y),
                weapon: Weapon::MineLayer,
                ammo: Ammo::Usual,
                shot_down: victim.is_none(),
            });
        }
        if let Some((_, stepped)) = victim {
            sight.around(m.at, BLAST, enemies, layer::GROUND, |spot| {
                let damage = if spot.row == stepped { DAMAGE } else { SPLASH };
                let hit = effect(spot.armor, damage * m.power);
                sight.damage[spot.row as usize].fetch_add(hit, Relaxed);
                sight.blame(spot.row as usize, m.by);
            });
        }
        let mut gone = victim.is_some() || shot;
        if !gone && (nav.tick + number).is_multiple_of(10) {
            sight.around(m.at, FINDS, enemies, layer::GROUND, |spot| {
                if unit[spot.row as usize].kind.def().has(Weapon::MineLayer) {
                    m.known |= relations.friends[spot.owner as usize];
                    gone |= spot.at.distance(m.at) < DEFUSES;
                }
            });
        }
        !gone
    });
}
