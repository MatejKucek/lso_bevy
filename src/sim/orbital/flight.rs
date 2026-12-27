//! What happens in orbit in each tick: rockets arrive, satellites come and go, burn, drop and hunt.

use super::super::Owners;
use super::super::ammo::Ammo;
use super::super::economy::Economy;
use super::super::nation::{Nations, perks::Stat, powers::Powers};
use super::super::rounds::{Rounds, Target};
use super::super::sight::Sight;
use super::super::weapons::{Weapon, layer};
use super::super::{Building, Burst, Events, HEALTH_UNIT, Land, Relations};
use super::orders::Desk;
use super::*;
use crate::nav::Nav;
use bevy::math::{Vec3, Vec3Swizzles, vec3};
use std::sync::atomic::Ordering::Relaxed;

pub fn run(
    nav: Res<Nav>,
    mut orbit: ResMut<Orbit>,
    mut rounds: ResMut<Rounds>,
    mut economy: ResMut<Economy>,
    mut events: ResMut<Events>,
    sight: Res<Sight>,
    land: Res<Land>,
    (nations, powers, relations): (Res<Nations>, Res<Powers>, Res<Relations>),
    mut buildings: Query<(Entity, &mut Building)>,
) {
    let orbit = &mut *orbit;
    if orbit.is_idle() {
        orbit.awake = false;
        return;
    }
    orbit.listen(uplinks(buildings.iter()));
    let mut desk = Desk {
        nations: &nations,
        powers: &powers,
        relations: &relations,
        economy: &mut economy,
        rounds: &mut rounds,
        events: &mut events,
        land: &land,
        map: nav.map.size(),
    };
    for job in std::mem::take(&mut orbit.jobs) {
        if let Err(no) = orbit.obey(job, &mut desk, &mut buildings) {
            orbit.tell(job.owner(), News::Refused(no), None);
        }
    }
    pads::build(orbit, &powers, &mut buildings);
    let mut space = Space {
        rounds: &mut rounds,
        events: &mut events,
        sight: &sight,
        land: &land,
        powers: &powers,
        relations: &relations,
    };
    let ids: Vec<u32> = orbit.sats.iter().map(|s| s.id).collect();
    for id in ids {
        orbit.fly(id, &mut space);
    }
    for climb in std::mem::take(&mut orbit.climbs) {
        orbit.climb(climb, &mut space);
    }
}

/// What satellites have to do with.
struct Space<'a> {
    rounds: &'a mut Rounds,
    events: &'a mut Events,
    sight: &'a Sight,
    land: &'a Land,
    powers: &'a Powers,
    relations: &'a Relations,
}

impl Space<'_> {
    fn flash(&mut self, at: Vec3) {
        self.events.bursts.push(Burst {
            at,
            weapon: Weapon::SpaceRocket,
            ammo: Ammo::Usual,
            shot_down: true,
        });
    }
}

impl Orbit {
    /// Tells everybody with satellites when he can or can no longer talk to them.
    fn listen(&mut self, link: [Option<Entity>; OWNERS]) {
        let awake = std::mem::replace(&mut self.awake, true);
        for owner in (0..OWNERS as u8).filter(|_| awake) {
            let now = link[owner as usize].is_some();
            let has = self.sats.iter().any(|s| s.owner == owner);
            if now != self.is_linked(owner) && has {
                self.tell(owner, News::Uplink(now), None);
            }
        }
        self.link.0 = link;
    }

    fn place(&self, id: u32) -> Option<usize> {
        self.sats.iter().position(|s| s.id == id)
    }

    /// One tick of one satellite. It may have been destroyed by another one in this very tick.
    fn fly(&mut self, id: u32, space: &mut Space) {
        let Some(i) = self.place(id) else {
            return;
        };
        let owner = self.sats[i].owner;
        let linked = self.link[owner as usize];
        let sat = &mut self.sats[i];
        sat.phase = match sat.phase {
            Phase::Climbs(number) => match space.rounds.place(number) {
                Some(at) if at.y >= ALTITUDE => {
                    space.rounds.take(number);
                    sat.phase = Phase::Away(AWAY - FIRST);
                    let kind = sat.kind;
                    self.tell(owner, News::InOrbit(kind), Some(at.xz()));
                    return;
                }
                Some(_) => return,
                None => {
                    let kind = self.sats.remove(i).kind;
                    self.tell(owner, News::Lost(kind), None);
                    return;
                }
            },
            Phase::Away(ticks) if ticks + 1 >= AWAY => {
                sat.line = sat.next.take().unwrap_or(sat.line);
                sat.spent = false;
                Phase::Pass(0)
            }
            Phase::Away(ticks) => Phase::Away(ticks + 1),
            Phase::Pass(ticks) if ticks + 1 >= PASS => Phase::Away(0),
            Phase::Pass(ticks) => Phase::Pass(ticks + 1),
        };
        sat.reload = sat.reload.saturating_sub(1);
        if linked.is_some() && sat.auto && sat.task.is_none() && sat.ammo > 0 {
            let enemies = space.relations.enemies(owner);
            if let Some(target) = self.prey(owner, enemies) {
                self.sats[i].attack(target).ok();
            }
        }
        // Without an uplink it gets no orders, and what it has been told waits.
        if let (Some(pad), Some(task)) = (linked, self.sats[i].task) {
            self.carry_on(i, task, pad, space);
        }
        // A laser that burns goes on until it is done, whatever happens.
        if let Some(sat) = self.place(id).map(|i| &mut self.sats[i])
            && let Some((at, left)) = sat.beam
        {
            sat.beam = (left > 1).then_some((at, left - 1));
            let by = linked.unwrap_or(Entity::PLACEHOLDER);
            burn(space, at, owner, by);
        }
    }

    fn carry_on(&mut self, i: usize, task: Task, pad: Entity, space: &mut Space) {
        let owner = self.sats[i].owner;
        let here = self.sats[i].at(1.0);
        match (task, here) {
            (Task::Burn(at), Some(here)) => {
                let sat = &mut self.sats[i];
                if !sat.spent && sat.beam.is_none() && here.distance(at) <= REACH {
                    (sat.beam, sat.spent, sat.task) = (Some((at, BURN)), true, None);
                }
            }
            (Task::Strike(at), Some(here)) => {
                let sat = &mut self.sats[i];
                if sat.ammo > 0 && sat.reload == 0 {
                    sat.ammo -= 1;
                    sat.reload =
                        (RELOAD as f32 / space.powers.of(owner, Stat::Orbital)).round() as u32;
                    sat.task = None;
                    let from = vec3(here.x, ALTITUDE, here.y);
                    let goal = vec3(at.x, space.land.terrain.top(at), at.y);
                    space.rounds.release(from, goal, owner, pad);
                }
            }
            (Task::Attack { target, left, ram }, _) => {
                let enemies = space.relations.enemies(owner);
                let there = self
                    .sat(target)
                    .is_some_and(|t| enemies >> t.owner & 1 != 0);
                let left = left - 1;
                self.sats[i].task =
                    (there && left > 0).then_some(Task::Attack { target, left, ram });
                if !there || left > 0 {
                    return;
                }
                let own = self.sats[i].id;
                self.destroy(target, owner, space);
                if ram {
                    self.lose(own, space);
                }
            }
            _ => {}
        }
    }

    /// The most dangerous enemy satellite nobody has been sent for yet.
    fn prey(&self, owner: u8, enemies: Owners) -> Option<u32> {
        let hunted = |id: u32| {
            let after = |s: &Sat| {
                matches!(s.task, Some(Task::Attack { target, .. }) if target == id)
                    && s.owner == owner
            };
            let sent =
                |c: &Climb| c.owner == owner && c.target == id && c.payload == Payload::Interceptor;
            self.sats.iter().any(after) || self.climbs.iter().any(sent)
        };
        let foes = self.sats.iter().filter(|s| enemies >> s.owner & 1 != 0);
        let foes = foes.filter(|s| !hunted(s.id));
        // The oldest of those that are equally dangerous.
        let worst = foes.max_by_key(|s| (s.kind.danger(), std::cmp::Reverse(s.id)));
        worst.map(|s| s.id)
    }

    fn destroy(&mut self, id: u32, by: u8, space: &mut Space) {
        if let Some((kind, at)) = self.lose(id, space) {
            self.tell(by, News::Destroyed(kind), at);
        }
    }

    /// A satellite is gone, and its rocket with it if it is still climbing.
    fn lose(&mut self, id: u32, space: &mut Space) -> Option<(SatKind, Option<Vec2>)> {
        let sat = self.sats.remove(self.place(id)?);
        let at = match sat.phase {
            Phase::Climbs(number) => space.rounds.take(number).map(|r| r.at),
            _ => sat.at(1.0).map(|p| vec3(p.x, ALTITUDE, p.y)),
        };
        if let Some(at) = at {
            space.flash(at);
        }
        let at = at.map(|p| p.xz());
        self.tell(sat.owner, News::Lost(sat.kind), at);
        Some((sat.kind, at))
    }

    /// A rocket that is sent to a satellite is there as soon as it is high enough, wherever that is by then.
    fn climb(&mut self, climb: Climb, space: &mut Space) {
        let owner = climb.owner;
        match space.rounds.place(climb.number) {
            Some(at) if at.y < ALTITUDE => return self.climbs.push(climb),
            Some(_) => space.rounds.take(climb.number),
            None => return self.tell(owner, News::RocketLost, None),
        };
        let target = self.sats.iter_mut().find(|s| s.id == climb.target);
        match (climb.payload, target) {
            (Payload::Interceptor, target) => {
                let enemies = space.relations.enemies(owner);
                if target.is_some_and(|t| enemies >> t.owner & 1 != 0) {
                    self.destroy(climb.target, owner, space);
                }
            }
            (_, Some(target)) => {
                target.ammo = target.kind.ammo();
                let (kind, at) = (target.kind, target.at(1.0));
                self.tell(owner, News::Supplied(kind), at);
            }
            (_, None) => self.tell(owner, News::Refused(No::Target), None),
        }
    }
}

/// Burns everything of enemies around this place for one tick. No armour helps against it.
fn burn(space: &mut Space, at: Vec2, owner: u8, by: Entity) {
    let sight = space.sight;
    let enemies = space.relations.enemies(owner);
    let hit = (HEAT * space.powers.of(owner, Stat::Orbital) * HEALTH_UNIT) as i32;
    sight.around(at, SPOT, enemies, layer::GROUND | layer::SURFACE, |spot| {
        sight.damage[spot.row as usize].fetch_add(hit, Relaxed);
        sight.blame(spot.row as usize, by);
    });
    for (i, b) in sight.standing.iter().enumerate() {
        if enemies >> b.owner & 1 != 0 && b.near(at).distance(at) <= SPOT {
            sight.hit(Target::Building(b.id), i, hit, by);
        }
    }
    // Houses of towns and mines go by explosions.
    space.events.bursts.push(Burst {
        at: vec3(at.x, space.land.terrain.top(at), at.y),
        weapon: Weapon::Beam,
        ammo: Ammo::Usual,
        shot_down: false,
    });
}
