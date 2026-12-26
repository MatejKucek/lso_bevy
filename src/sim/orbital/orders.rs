//! What the players order. Whatever cannot be done is refused with a reason, and nothing is changed then.

use super::super::Owners;
use super::super::economy::Economy;
use super::super::nation::{Nations, powers::Powers};
use super::super::rounds::Rounds;
use super::super::weapons::Weapon;
use super::super::{Building, Events, Land, Relations, Shot};
use super::*;
use bevy::math::Vec3;

/// What orders have to do with besides the satellites.
pub(super) struct Desk<'a> {
    pub nations: &'a Nations,
    pub powers: &'a Powers,
    pub relations: &'a Relations,
    pub economy: &'a mut Economy,
    pub rounds: &'a mut Rounds,
    pub events: &'a mut Events,
    pub land: &'a Land,
    /// Size of the map.
    pub map: Vec2,
}

impl Job {
    pub fn owner(&self) -> u8 {
        match *self {
            Job::Build { owner, .. }
            | Job::Cancel { owner, .. }
            | Job::Launch { owner, .. }
            | Job::LaunchAt { owner, .. }
            | Job::Track { owner, .. }
            | Job::Burn { owner, .. }
            | Job::Strike { owner, .. }
            | Job::Attack { owner, .. }
            | Job::Auto { owner, .. }
            | Job::Forget { owner, .. } => owner,
        }
    }
}

/// Whether this rocket can be sent to that satellite.
pub fn suits(payload: Payload, target: &Sat, owner: u8, enemies: Owners) -> bool {
    match payload {
        Payload::Sat(_) => false,
        Payload::Ammo(kind) => target.owner == owner && target.kind == kind && target.is_up(),
        // It only reaches what is over the map, or climbs there.
        Payload::Interceptor => {
            enemies >> target.owner & 1 != 0 && !matches!(target.phase, Phase::Away(_))
        }
    }
}

impl Orbit {
    pub(super) fn obey(
        &mut self,
        job: Job,
        desk: &mut Desk,
        buildings: &mut Query<(Entity, &mut Building)>,
    ) -> Result<(), No> {
        let owner = job.owner();
        match job {
            Job::Build { pad, payload, .. } => {
                let mut b = own_pad(buildings, pad, owner)?;
                if !desk.nations.may_launch(owner) {
                    return Err(No::Research);
                }
                if self.pad(pad).is_some() {
                    return Err(No::Busy);
                }
                let price = payload.price();
                let (money, _) = desk.powers.price(owner, price.money, 0);
                if !desk.economy.side[owner as usize].pay(money, 0) {
                    return Err(No::Money);
                }
                b.owes = price.goods;
                self.pads.push(Pad {
                    id: pad,
                    owner,
                    payload,
                    share: 0.0,
                    used: [0; 3],
                    paid: money,
                });
            }
            Job::Cancel { pad, .. } => {
                let mut b = own_pad(buildings, pad, owner)?;
                let place = self.pads.iter().position(|p| p.id == pad).ok_or(No::Pad)?;
                // What has been built in is lost.
                b.owes = [0; 3];
                desk.economy.side[owner as usize].money += f64::from(self.pads.remove(place).paid);
            }
            Job::Launch { pad, from, to, .. } => {
                let at = own_pad(buildings, pad, owner)?.at;
                let ready = self.pad(pad).filter(|p| p.is_ready()).map(|p| p.payload);
                let Some(Payload::Sat(kind)) = ready else {
                    return Err(No::Pad);
                };
                let line = line(from, to, desk.map).ok_or(No::Line)?;
                let number = self.lift_off(desk, pad, owner, at);
                self.add(kind, owner, line, Phase::Climbs(number));
            }
            Job::LaunchAt { pad, target, .. } => {
                let at = own_pad(buildings, pad, owner)?.at;
                let ready = self.pad(pad).filter(|p| p.is_ready());
                let payload = ready.ok_or(No::Pad)?.payload;
                let enemies = desk.relations.enemies(owner);
                let fits = self
                    .sat(target)
                    .is_some_and(|s| suits(payload, s, owner, enemies));
                if !fits {
                    return Err(No::Target);
                }
                let number = self.lift_off(desk, pad, owner, at);
                self.climbs.push(Climb {
                    number,
                    payload,
                    owner,
                    target,
                });
            }
            Job::Track { sat, from, to, .. } => {
                let sat = self.own(sat, owner)?;
                sat.next = Some(line(from, to, desk.map).ok_or(No::Line)?);
            }
            Job::Burn { sat, at, to, .. } => {
                let sat = self.own(sat, owner)?;
                if sat.kind != SatKind::Laser {
                    return Err(No::Target);
                }
                if let Some(to) = to {
                    sat.next = Some(line(at, to, desk.map).ok_or(No::Line)?);
                }
                sat.task = Some(Task::Burn(at));
            }
            Job::Strike { sat, at, .. } => {
                let sat = self.own(sat, owner)?;
                if sat.kind != SatKind::Platform {
                    return Err(No::Target);
                }
                if sat.ammo == 0 {
                    return Err(No::Ammo);
                }
                sat.task = Some(Task::Strike(at));
            }
            Job::Attack { sat, target, .. } => {
                let enemies = desk.relations.enemies(owner);
                let foe = self.sat(target).ok_or(No::Target)?.owner;
                let sat = self.own(sat, owner)?;
                if sat.kind != SatKind::Hunter || !sat.is_up() || enemies >> foe & 1 == 0 {
                    return Err(No::Target);
                }
                sat.attack(target)?;
            }
            Job::Auto { sat, on, .. } => {
                let sat = self.own(sat, owner)?;
                if sat.kind != SatKind::Hunter {
                    return Err(No::Target);
                }
                sat.auto = on;
            }
            Job::Forget { sat, .. } => self.own(sat, owner)?.task = None,
        }
        Ok(())
    }

    /// An own satellite that can hear him.
    fn own(&mut self, id: u32, owner: u8) -> Result<&mut Sat, No> {
        let linked = self.is_linked(owner);
        let mut sats = self.sats.iter_mut();
        let sat = sats.find(|s| s.id == id && s.owner == owner);
        let sat = sat.ok_or(No::Target)?;
        if linked { Ok(sat) } else { Err(No::Uplink) }
    }

    /// Empties the pad and starts a rocket from it.
    fn lift_off(&mut self, desk: &mut Desk, pad: Entity, owner: u8, at: Vec2) -> u32 {
        self.pads.retain(|p| p.id != pad);
        let from = Vec3::new(at.x, desk.land.terrain.top(at) + PAD_HEIGHT, at.y);
        desk.events.shots.push(Shot {
            from,
            to: from.with_y(ALTITUDE),
            weapon: Weapon::SpaceRocket,
            kind: None,
            slot: 0,
            by: None,
            owner,
        });
        // Only those who can follow it learn of it.
        for other in (0..OWNERS as u8).filter(|o| *o != owner) {
            if self.is_linked(other) {
                self.tell(other, News::Launch, Some(at));
            }
        }
        desk.rounds.lift_off(from, owner, pad)
    }
}

impl Sat {
    /// Sends a missile there, or goes itself if it has none left.
    pub(super) fn attack(&mut self, target: u32) -> Result<(), No> {
        if matches!(self.task, Some(Task::Attack { .. })) {
            return Err(No::Busy);
        }
        let ram = self.ammo == 0;
        self.ammo -= u8::from(!ram);
        let left = if ram { RAM } else { MISSILE };
        self.task = Some(Task::Attack { target, left, ram });
        Ok(())
    }
}

fn own_pad<'a>(
    buildings: &'a mut Query<(Entity, &mut Building)>,
    id: Entity,
    owner: u8,
) -> Result<Mut<'a, Building>, No> {
    let (_, b) = buildings.get_mut(id).map_err(|_| No::Pad)?;
    let fits = b.owner == owner && b.kind == BuildingKind::LaunchPad && b.done;
    if fits { Ok(b) } else { Err(No::Pad) }
}
