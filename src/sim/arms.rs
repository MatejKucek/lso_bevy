//! What units do with their weapons besides shooting at the nearest enemy: stances and ambushes, ammunition,
//! shelling a place, launching ICBMs, and what they learn. Ports `Stance`, `GroundFire.cs`, `Veterancy.cs`,
//! `Conceal`, `IcbmLaunchSystem` and the EMP of `ProjectileSystem`.

use super::Owners;
use super::ammo::Ammo;
use super::defence::Guards;
use super::fight::{Fired, Gun, half_height, offshore};
use super::frame::Frame;
use super::mines::{Chore, Mine, Mines};
use super::nation::powers::Skills;
use super::orders::Ordered;
use super::rounds::{Rounds, Target};
use super::sight::Sight;
use super::smoke::{self, Cloud, Smoke};
use super::travel::{Mode, Order, Route};
use super::units::{Class, DT, Domain, UnitKind};
use super::weapons::{Flight, Pass, SLOTS, Warhead, Weapon, WeaponDef, layer};
use super::{Building, Events, Health, Height, Land, Pos, Relations, Sea, Seen, Shot, Unit, Vel};
use crate::nav::Nav;
use crate::same;
use bevy::ecs::system::SystemParam;
use bevy::math::{Vec2, Vec3Swizzles, vec3};
use bevy::prelude::*;
use rayon::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// When a unit shoots by itself. What it has been told to attack it always attacks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Stance {
    /// At every enemy.
    #[default]
    Free,
    /// Only at whoever has harmed it lately.
    Return,
    Hold,
    /// Only at what comes close, and people who lie still cannot be seen.
    Ambush,
}

impl Stance {
    pub const ALL: [Stance; 4] = [Stance::Free, Stance::Return, Stance::Hold, Stance::Ambush];

    /// As it stands on the button.
    pub fn name(self) -> &'static str {
        ["At will", "Return", "No fire", "Ambush"][self as usize]
    }

    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % 4]
    }
}

/// A place that is to be shelled until another order comes.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub struct Strike {
    pub at: Vec2,
    pub radius: f32,
    /// It is about the mines there, so that guns may fire at it, too.
    pub mines: bool,
}

impl Strike {
    /// Where shot number `n` goes; one after the other they cover the whole circle evenly.
    pub fn spot(&self, n: u32) -> Vec2 {
        let far = (n as f32 * 0.618_034).fract().sqrt() * self.radius;
        self.at + same::from_angle((n % 4096) as f32 * 2.399_963) * far
    }
}

/// What a unit has besides its weapons. Times are numbers of ticks.
#[derive(Component, Clone, Copy, Default, serde::Serialize)]
pub struct Arms {
    pub stance: Stance,
    /// Points for what it has destroyed.
    pub skill: u16,
    pub strike: Option<Strike>,
    pub chore: Option<Chore>,
    /// Who has harmed it last, and when.
    pub foe: Option<Target>,
    pub harmed: u32,
    /// Where an ambusher lies and since when, and until when he shows because he has fired.
    lies_at: Vec2,
    lies_since: u32,
    shows_until: u32,
    pub guards: Guards,
}

/// Points for the ranks.
const RANKS: [u16; 3] = [10, 30, 70];
/// What a rank adds to health and accuracy and takes off the spread.
pub const TOUGHER: f32 = 0.10;
pub const SHARPER: f32 = 0.05;
pub const STEADIER: f32 = 0.15;
pub const SKILL_OF_BUILDING: u16 = 4;
/// An ambusher waits until somebody is this close.
pub const AMBUSH: f32 = 80.0;
/// Ticks for which a unit remembers who has harmed it.
const MEMORY: u32 = 100;
/// Ticks until somebody who lies still is hidden, for which he shows after a shot, and how close one has to come
/// to find him.
const HIDES_AFTER: u32 = 40;
const SHOWS: u32 = 100;
const FOUND: f32 = 50.0;
/// Ticks for which an EMP switches everything electric off.
const STUNNED: u32 = 600;
/// Ticks until a carrier has its next ICBM, which nobody pays for, and the closest it likes to launch at.
pub const RESTOCK: u16 = 3600;
const NEAR: f32 = 3000.0;
/// Aircraft below this height are on the ground, and their weapons rest.
pub const AIRBORNE: f32 = 2.0;
/// A crater of an ICBM.
const CRATER: (f32, f32) = (90.0, 14.0);

impl Arms {
    pub fn rank(&self) -> u8 {
        RANKS.iter().filter(|r| self.skill >= **r).count() as u8
    }

    /// Chance that a shot of somebody without experience misses it.
    pub fn evades(&self, flies: bool) -> f32 {
        f32::from(self.rank()) * if flies { 0.10 } else { 0.04 }
    }

    /// Health compared with that of a recruit.
    pub fn toughness(&self) -> f32 {
        1.0 + TOUGHER * f32::from(self.rank())
    }

    /// Health of which nothing is missing; `usual` is that of somebody without experience.
    pub fn full_health(&self, usual: i32) -> i32 {
        (usual as f32 * self.toughness()) as i32
    }

    /// Whom it may shoot at although it is not to begin.
    pub fn revenge(&self, tick: u32) -> Option<Target> {
        let answers = matches!(self.stance, Stance::Return | Stance::Ambush);
        self.foe.filter(|_| answers && tick - self.harmed <= MEMORY)
    }
}

/// What it teaches to destroy such a unit.
pub fn lesson(kind: UnitKind) -> u16 {
    match kind.def().class {
        Class::Human => 1,
        Class::LightVehicle | Class::DroneShip => 3,
        Class::MediumVehicle => 5,
        _ if kind.def().domain == Domain::Air => 6,
        _ => 8,
    }
}

/// A number from 0 to 1 that depends on nothing but these.
pub fn chance(tick: u32, a: Entity, b: u64) -> f32 {
    let mut h = a.to_bits() ^ b.rotate_left(29) ^ u64::from(tick) << 32;
    h = (h ^ h >> 33).wrapping_mul(0xff51_afd7_ed55_8ccd);
    h = (h ^ h >> 33).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Lists of the few who have something special to do, so that nobody has to look for them.
#[derive(Resource, Default, serde::Serialize)]
pub struct Tasks {
    /// Units that shell a place, and those that lay or clear mines.
    pub shelling: Vec<Entity>,
    pub sappers: Vec<Entity>,
    launches: Vec<(u8, Vec2)>,
    /// Somebody has been told to lie in ambush.
    ambushes: bool,
    /// Units and buildings an EMP has switched off, and until when.
    pub stunned: Vec<(Entity, u32)>,
    /// ICBMs of each side that are ready, and ticks until its next one is.
    pub ready: super::Each<AtomicU32>,
    pub loading: super::Each<AtomicU32>,
}

impl Tasks {
    pub fn is_stunned(&self, id: Entity) -> bool {
        self.stunned.iter().any(|s| s.0 == id)
    }
}

/// What the picture needs to know of all this.
#[derive(Default)]
pub struct View {
    pub clouds: Vec<Cloud>,
    pub mines: Vec<Mine>,
    pub strikes: Vec<(Entity, Strike)>,
    /// Places of what an EMP has switched off.
    pub stunned: Vec<Vec3>,
    /// ICBMs of each side that are ready, and ticks until the next one is.
    pub icbms: super::Each<(u32, u32)>,
}

impl View {
    pub fn fill(&mut self, world: &World) {
        self.clouds.clone_from(&world.resource::<Smoke>().clouds);
        self.mines.clone_from(&world.resource::<Mines>().all);
        let tasks = world.resource::<Tasks>();
        self.strikes.clear();
        self.strikes.extend(tasks.shelling.iter().filter_map(|id| {
            let strike = world.get::<Arms>(*id)?.strike?;
            Some((*id, strike))
        }));
        self.stunned.clear();
        let terrain = &world.resource::<Land>().terrain;
        self.stunned
            .extend(tasks.stunned.iter().filter_map(|(id, _)| {
                let (p, up) = match world.get::<Building>(*id) {
                    Some(b) => (b.at, b.kind.def().roof),
                    None => (world.get::<Pos>(*id)?.0, world.get::<Height>(*id)?.now),
                };
                Some(vec3(p.x, terrain.top(p) + up + 1.0, p.y))
            }));
        for (i, icbms) in self.icbms.iter_mut().enumerate() {
            *icbms = (tasks.ready[i].load(Relaxed), tasks.loading[i].load(Relaxed));
        }
    }
}

/// What units can be told to do with their weapons.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub enum Act {
    Stance(Stance),
    /// Loads this; weapons that do not have it keep what they have.
    Load(Ammo),
    /// Shells a place, or all of a circle.
    Shell {
        at: Vec2,
        radius: f32,
    },
    /// Lays a row of mines.
    LayMines {
        from: Vec2,
        to: Vec2,
    },
    ClearMines(Vec2),
}

/// Whether this weapon can be fired at a place where nobody is to be seen.
pub fn shells(def: &WeaponDef, mines: bool) -> bool {
    let kind = match def.flight {
        Flight::Shell => def.pass == Pass::Standoff,
        Flight::Instant => mines && def.pass == Pass::Standoff,
        _ => false,
    };
    kind && def.hits & layer::GROUND != 0
}

/// How far a unit can shell.
pub fn shells_to(kind: UnitKind, mines: bool) -> Option<f32> {
    let def = kind.def();
    if def.domain == Domain::Air {
        return None;
    }
    let ranges = def.armed().map(Weapon::def).filter(|d| shells(d, mines));
    ranges.map(|d| d.range).reduce(f32::max)
}

/// All that `obey` needs for these orders.
#[derive(SystemParam)]
pub struct Arsenal<'w, 's> {
    arms: Query<'w, 's, &'static mut Arms>,
    tasks: ResMut<'w, Tasks>,
    mines: Res<'w, Mines>,
}

impl Arsenal<'_, '_> {
    /// Whoever gets another order stops shelling and leaves the mines alone.
    pub fn forget(&mut self, who: &[Entity]) {
        for id in who {
            if let Ok(mut arms) = self.arms.get_mut(*id) {
                arms.strike = None;
                arms.chore = None;
            }
        }
    }

    pub fn launch(&mut self, owner: u8, at: Vec2) {
        self.tasks.launches.push((owner, at));
    }

    /// Returns those who have got something else to do than before.
    pub fn carry_out(
        &mut self,
        who: &[Entity],
        act: Act,
        units: &mut Query<Ordered>,
    ) -> Vec<Entity> {
        let mut sappers: Vec<(Entity, Vec2)> = Vec::new();
        let mut busy = Vec::new();
        for id in who {
            let (Ok(mut arms), Ok((at, unit, mut order, mut route, mut gun))) =
                (self.arms.get_mut(*id), units.get_mut(*id))
            else {
                continue;
            };
            let mut halt = |gun: &mut Gun| {
                gun.stop();
                *order = Order {
                    mode: Mode::Move,
                    goal: at.0,
                    reach: 0.0,
                };
                *route = Route::REST;
                busy.push(*id);
            };
            match act {
                Act::Stance(stance) => {
                    arms.stance = stance;
                    gun.hold = matches!(stance, Stance::Return | Stance::Hold);
                    if stance != Stance::Free {
                        gun.targets = [None; SLOTS];
                    }
                    self.tasks.ambushes |= stance == Stance::Ambush;
                }
                Act::Load(ammo) => gun.load(unit.kind, ammo),
                Act::Shell { at, radius } => {
                    if shells_to(unit.kind, false).is_some() {
                        arms.chore = None;
                        arms.strike = Some(Strike {
                            at,
                            radius: radius.clamp(0.0, 1200.0),
                            mines: false,
                        });
                        self.tasks.shelling.push(*id);
                        halt(&mut gun);
                    }
                }
                Act::ClearMines(place) => {
                    if unit.kind.def().has(Weapon::MineLayer) {
                        arms.strike = None;
                        arms.chore = Some(Chore::clear(place));
                        self.tasks.sappers.push(*id);
                        halt(&mut gun);
                    } else if shells_to(unit.kind, true).is_some()
                        && let Some(mine) = self.mines.known_near(place, unit.owner)
                    {
                        arms.strike = Some(Strike {
                            at: mine,
                            radius: 0.0,
                            mines: true,
                        });
                        self.tasks.shelling.push(*id);
                        halt(&mut gun);
                    }
                }
                Act::LayMines { .. } => {
                    if unit.kind.def().has(Weapon::MineLayer) {
                        sappers.push((*id, at.0));
                        halt(&mut gun);
                    }
                }
            }
        }
        if let Act::LayMines { from, to } = act {
            for (id, chore) in Chore::share_row(sappers, from, to) {
                if let Ok(mut arms) = self.arms.get_mut(id) {
                    arms.strike = None;
                    arms.chore = Some(chore);
                    self.tasks.sappers.push(id);
                }
            }
        }
        busy
    }
}

/// Whoever is to shell a place goes there until it is in range, and stands still as soon as it is.
pub fn close_in(
    nav: Res<Nav>,
    sea: Res<Sea>,
    mut tasks: ResMut<Tasks>,
    mines: Res<Mines>,
    mut units: Query<(&Pos, &Unit, &mut Arms, &mut Order, &mut Route)>,
) {
    if tasks.shelling.is_empty() || !nav.tick.is_multiple_of(5) {
        return;
    }
    tasks.shelling.sort_unstable();
    tasks.shelling.dedup();
    tasks.shelling.retain(|id| {
        let Ok((at, unit, mut arms, mut order, mut route)) = units.get_mut(*id) else {
            return false;
        };
        let Some(strike) = arms.strike else {
            return false;
        };
        if strike.mines && mines.known_near(strike.at, unit.owner).is_none() {
            arms.strike = None;
            return false;
        }
        let range = shells_to(unit.kind, strike.mines).unwrap_or(0.0);
        let reach = (0.92 * range - strike.radius).max(0.5 * range);
        let away = at.0.distance(strike.at);
        if away <= reach {
            if !route.arrived {
                order.goal = at.0;
                *route = Route::REST;
            }
        } else if route.arrived && !route.no_way && away > reach + 0.04 * range {
            let goal = if unit.kind.sails() {
                offshore(&sea.0.map, at.0, strike.at)
            } else {
                let region = nav.map.region(at.0);
                nav.map
                    .nearest_free(strike.at, region, 60)
                    .unwrap_or(strike.at)
            };
            *order = Order {
                mode: Mode::Move,
                goal,
                reach: 20.0,
            };
            *route = Route::NEW;
        }
        true
    });
}

/// Vehicles that an EMP has hit stay where they are.
pub fn halt(tasks: Res<Tasks>, mut units: Query<(&Unit, &mut Vel)>) {
    for (id, _) in &tasks.stunned {
        if let Ok((unit, mut velocity)) = units.get_mut(*id)
            && unit.kind.walks()
        {
            velocity.0 = Vec2::ZERO;
        }
    }
}

/// People in ambush who lie still disappear from sight, except for whoever comes close.
pub fn hide(
    nav: Res<Nav>,
    tasks: Res<Tasks>,
    relations: Res<Relations>,
    sight: Res<Sight>,
    mut units: Query<(&Pos, &Unit, &mut Arms, &mut Seen)>,
) {
    if !tasks.ambushes {
        return;
    }
    let Some((at, unit, mut arms, mut seen)) = units.contiguous_iter_mut().unwrap().next() else {
        return;
    };
    let tick = nav.tick;
    (
        at,
        unit,
        arms.bypass_change_detection(),
        seen.bypass_change_detection(),
    )
        .into_par_iter()
        .with_min_len(1024)
        .enumerate()
        .for_each(|(row, (at, unit, arms, seen))| {
            if arms.stance != Stance::Ambush || !unit.kind.is_person() {
                seen.hidden = false;
                return;
            }
            if at.0.distance(arms.lies_at) > 1.0 {
                (arms.lies_at, arms.lies_since) = (at.0, tick);
            }
            let hidden = tick >= arms.lies_since + HIDES_AFTER && tick >= arms.shows_until;
            if hidden && (!seen.hidden || (row as u32 + tick).is_multiple_of(5)) {
                seen.finders = 0;
                let enemies = relations.enemies(unit.owner);
                sight.around(at.0, FOUND, enemies, layer::GROUND, |spot| {
                    seen.finders |= 1 << spot.owner;
                });
            }
            seen.hidden = hidden;
        });
}

/// Whoever fires from an ambush shows himself.
pub fn give_away(
    nav: Res<Nav>,
    tasks: Res<Tasks>,
    rounds: Res<Rounds>,
    mut units: Query<&mut Arms>,
) {
    if !tasks.ambushes {
        return;
    }
    for fired in &rounds.fired {
        if let Ok(mut arms) = units.get_mut(fired.by) {
            arms.shows_until = nav.tick + SHOWS;
        }
    }
}

/// Launches the ICBMs that have been asked for, each from the nearest carrier that has one ready and is not too
/// close to its target.
pub fn launch(
    land: Res<Land>,
    mut tasks: ResMut<Tasks>,
    mut rounds: ResMut<Rounds>,
    mut events: ResMut<Events>,
    skills: Skills,
    mut units: Query<(Entity, &Pos, &Height, &Unit, &mut Gun)>,
    mut buildings: Query<(Entity, &Building, &mut Gun), Without<Unit>>,
) {
    for (owner, at) in std::mem::take(&mut tasks.launches) {
        let slot = |kind: UnitKind| kind.def().armed().position(|w| w == Weapon::Icbm);
        let on_units = units
            .iter()
            .filter(|(_, _, _, unit, _)| unit.owner == owner)
            .filter(|(_, _, height, unit, gun)| {
                // Bombers have to be in the air, and have as many as they have taken along.
                slot(unit.kind).is_some_and(|slot| match unit.kind.flies() {
                    true => height.now >= AIRBORNE && gun.rounds[slot] > 0,
                    false => gun.reload[slot] == 0,
                })
            })
            .map(|(id, place, ..)| (place.0.distance(at), id));
        let in_silos = buildings
            .iter()
            .filter(|(_, b, gun)| {
                let silo = b.kind.def().weapon == Weapon::Icbm;
                b.owner == owner && b.done && silo && gun.reload[0] == 0
            })
            .map(|(id, b, _)| (b.at.distance(at), id));
        let best = on_units.chain(in_silos).min_by(|a, b| {
            (a.0 < NEAR, a.0, a.1)
                .partial_cmp(&(b.0 < NEAR, b.0, b.1))
                .unwrap()
        });
        let Some((_, by)) = best else { continue };
        let top = |p: Vec2| land.terrain.top(p);
        let mut power = 1.0;
        let (from, kind, slot) = if let Ok((_, place, height, unit, mut gun)) = units.get_mut(by) {
            let slot = slot(unit.kind).unwrap_or(0);
            if unit.kind.flies() {
                gun.rounds[slot] -= 1;
            } else {
                gun.reload[slot] = RESTOCK;
            }
            power = skills.at(*unit, place.0).damage;
            let y = top(place.0) + height.now + 2.0 * half_height(unit.kind);
            (vec3(place.0.x, y, place.0.y), Some(unit.kind), slot)
        } else if let Ok((_, b, mut gun)) = buildings.get_mut(by) {
            gun.reload[0] = RESTOCK;
            (vec3(b.at.x, top(b.at) + 2.0, b.at.y), None, 0)
        } else {
            continue;
        };
        let shot = Shot {
            from,
            to: vec3(at.x, top(at), at.y),
            weapon: Weapon::Icbm,
            kind,
            slot: slot as u8,
            by: Some(by),
            owner,
        };
        rounds.start(
            &land,
            &Fired {
                shot,
                by,
                target: None,
                missile: None,
                ammo: Ammo::Usual,
                rank: 0,
                carried: Vec2::ZERO,
                leads: Vec2::ZERO,
                power,
                guided: 0.0,
            },
        );
        events.shots.push(shot);
    }
}

/// What explosions leave behind: smoke, silence, craters.
pub fn aftermath(
    mut nav: ResMut<Nav>,
    mut land: ResMut<Land>,
    mut events: ResMut<Events>,
    mut smoke: ResMut<Smoke>,
    mut tasks: ResMut<Tasks>,
    sight: Res<Sight>,
    units: Query<(Entity, &Unit)>,
    health: Query<&Health>,
) {
    let tick = nav.tick;
    if !tasks.stunned.is_empty() {
        tasks.stunned.retain(|s| s.1 > tick);
    }
    let events = &mut *events;
    for burst in &events.bursts {
        let def = burst.weapon.with(burst.ammo);
        let p = burst.at.xz();
        match def.warhead {
            _ if burst.shot_down => {}
            Warhead::Smoke => smoke.add(p, smoke::SHELL, tick),
            Warhead::Emp => {
                let reach = def.blast();
                let mut stun = |id: Entity| {
                    tasks.stunned.retain(|s| s.0 != id);
                    tasks.stunned.push((id, tick + STUNNED));
                };
                if let Some((all, unit)) = units.contiguous_iter().unwrap().next() {
                    sight.around(p, reach, Owners::MAX, u8::MAX, |spot| {
                        let row = spot.row as usize;
                        if !unit[row].kind.is_person() {
                            stun(all[row]);
                        }
                    });
                }
                for b in &sight.standing {
                    if b.near(p).distance(p) <= reach {
                        stun(b.id);
                    }
                }
            }
            Warhead::Nuclear if burst.at.y < land.terrain.top(p) + 5.0 => {
                let (radius, depth) = CRATER;
                // What survives the explosion keeps the ground under it.
                let hits = sight.standing.iter().zip(&sight.building_damage);
                let left = hits
                    .filter(|(b, _)| b.near(p).distance(p) < radius)
                    .filter(|(b, hit)| health.get(b.id).is_ok_and(|h| h.0 > hit.load(Relaxed)));
                let left: Vec<Frame> = left.map(|(b, _)| b.frame).collect();
                let stands = |p: Vec2| left.iter().any(|b| b.near(p).distance(p) < 5.0);
                if Arc::make_mut(&mut land.terrain).crater(p, radius, depth, stands) {
                    let (min, max) = (p - radius - 4.0, p + radius + 4.0);
                    land.changed(&mut nav, min, max);
                    events.dug.push((min, max));
                }
            }
            _ => {}
        }
    }
}

/// Ticks an ICBM still flies, for whoever has to be warned.
pub fn seconds_left(age: u16, life: u16) -> f32 {
    f32::from(life.saturating_sub(age)) * DT
}

/// Counts an ICBM carrier while its weapons are served.
pub fn count_icbm(tasks: &Tasks, owner: u8, reload: u16) {
    let owner = owner as usize;
    if reload == 0 {
        tasks.ready[owner].fetch_add(1, Relaxed);
    } else {
        tasks.loading[owner].fetch_min(u32::from(reload), Relaxed);
    }
}
