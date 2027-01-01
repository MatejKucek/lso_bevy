//! Finding targets, aiming, firing and dying. Ports the core of `AcquireSystem`, `FireSystem` and
//! `DamageSystem`. Bullets and shells of guns hit at once; everything else becomes a round of `rounds`.

use super::Owners;
use super::air;
use super::ammo::Ammo;
use super::arms::{self, Arms, SHARPER, Stance, Strike, Tasks};
use super::buildings::Site;
use super::defence::{self, Threats};
use super::nation::perks::Stat;
use super::nation::powers::{Skill, Skills, USUAL};
use super::rounds::{Rounds, Target, swims};
use super::sight::{Search, Sight, Spot, Stand};
use super::smoke::Smoke;
use super::travel::{Mode, Order, Route, between, turn};
use super::units::{DT, Domain, UnitKind};
use super::weapons::{Armor, Flight, Launch, SLOTS, Weapon, WeaponDef, layer};
use super::works::garrison::Shelter;
use super::{
    Building, Death, Events, Facing, HEALTH_UNIT, Health, Height, Land, OWNERS, Pos, Prev,
    Relations, Sea, Seen, Shot, Stats, Unit, row_of,
};
use crate::nav::{Nav, NavMap};
use crate::same::SameAngle;
use bevy::ecs::entity::Entities;
use bevy::math::{Vec2, Vec3Swizzles, vec3};
use bevy::prelude::*;
use rayon::prelude::*;
use std::sync::atomic::Ordering::Relaxed;

/// The weapons of a unit or a building at work.
#[derive(Component, Clone, Copy, Default, serde::Serialize)]
pub struct Gun {
    /// What each weapon aims at, and which of those are buildings, as bits.
    pub targets: [Option<Entity>; SLOTS],
    built: u8,
    /// Shots left of the salvo that is being fired.
    salvo: u8,
    /// It fires at a place and has to keep its barrel on it.
    pub shells: bool,
    /// Ticks until each weapon's next shot, and what it is loaded with.
    pub reload: [u16; SLOTS],
    pub ammo: [Ammo; SLOTS],
    /// What an aircraft has left.
    pub rounds: [u8; SLOTS],
    /// What it has been told to attack.
    pub prey: Option<Target>,
    /// What an aircraft flies at by itself.
    pub mark: Option<Target>,
    /// Shoots only at its prey.
    pub hold: bool,
}

impl Gun {
    pub fn new(kind: UnitKind) -> Self {
        let def = kind.def();
        let mut gun = Self::default();
        for (rounds, weapon) in gun.rounds.iter_mut().zip(def.armed()) {
            *rounds = weapon.rounds(def.class.stores());
        }
        gun
    }

    /// Forgets what it was to attack.
    pub fn stop(&mut self) {
        self.prey = None;
        self.targets = [None; SLOTS];
    }

    /// Loads all weapons that take this with it, which takes as long as after a shot.
    pub fn load(&mut self, kind: UnitKind, ammo: Ammo) {
        for (slot, weapon) in kind.def().armed().enumerate() {
            if weapon.takes(ammo) && self.ammo[slot] != ammo {
                self.ammo[slot] = ammo;
                self.reload[slot] = self.reload[slot].max(weapon.with(ammo).reload);
            }
        }
    }

    /// What the most important of its weapons that is at work aims at.
    pub fn target(&self) -> Option<Entity> {
        self.targets.iter().find_map(|t| *t)
    }

    fn aims_at_building(&self, slot: usize) -> bool {
        self.built >> slot & 1 != 0
    }

    fn aim(&mut self, slot: usize, target: Option<Target>) {
        let (id, built) = match target {
            None => (None, false),
            Some(Target::Unit(id)) => (Some(id), false),
            Some(Target::Building(id)) => (Some(id), true),
        };
        self.targets[slot] = id;
        self.built = self.built & !(1 << slot) | u8::from(built) << slot;
    }
}

/// Ticks between two looks for a better target.
const LOOK_EVERY: u32 = 10;
/// A target may get this much farther than the range before it is given up.
const KEEP: f32 = 1.05;
/// Buildings are targets where there is ground, and those in the water, too.
const BUILT: u8 = layer::GROUND;

/// A weapon has gone off.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Fired {
    pub shot: Shot,
    pub by: Entity,
    /// Nobody, if it goes to a place.
    pub target: Option<Target>,
    /// The number of the round it is to shoot down.
    pub missile: Option<u32>,
    pub ammo: Ammo,
    pub rank: u8,
    /// Velocity of whoever fired and of the target.
    pub carried: Vec2,
    pub leads: Vec2,
    /// Factor for the damage, and by how much better a missile turns.
    pub power: f32,
    pub guided: f32,
}

struct Shooter<'a> {
    id: Entity,
    kind: Option<UnitKind>,
    owner: u8,
    at: Vec2,
    /// Of the muzzle, above the sea.
    y: f32,
    /// Of an aircraft, above the ground.
    height: f32,
    weapons: &'a [Weapon; SLOTS],
    velocity: Vec2,
    /// Radians per second of the turret.
    aim: f32,
    /// It runs out of rounds, and its weapons only fire ahead.
    flies: bool,
    /// Its anti-air missiles also go for missiles.
    launches: bool,
    stance: Stance,
    /// Who has harmed it, if that is a reason to shoot.
    revenge: Option<Target>,
    /// The place it shells.
    strike: Option<Strike>,
    rank: u8,
    /// How good it is, and by how much better its missiles turn.
    skill: &'a Skill,
    guided: f32,
}

impl Shooter<'_> {
    /// How far a weapon reaches from where it is.
    fn range(&self, def: &WeaponDef) -> f32 {
        let range = if self.flies {
            air::reach(def, self.height)
        } else {
            def.range
        };
        range * self.skill.range
    }

    /// Uses a shot up and starts to load the next one.
    fn go_off(&self, gun: &mut Gun, slot: usize, def: &WeaponDef) {
        if def.salvo > 1 {
            gun.salvo = if gun.salvo == 0 {
                def.salvo - 1
            } else {
                gun.salvo - 1
            };
        }
        gun.reload[slot] = if def.salvo > 1 && gun.salvo > 0 {
            u16::from(def.gap)
        } else {
            // Not everybody of a crowd fires in the same tick.
            (f32::from(def.reload) / self.skill.rate) as u16
                + (self.id.index_u32().wrapping_mul(2654435761) >> 30) as u16
        };
        if self.flies {
            gun.rounds[slot] -= 1;
        }
    }

    /// A shot at a place.
    fn shot(&self, gun: &Gun, slot: usize, to: Vec3) -> Fired {
        Fired {
            shot: Shot {
                from: self.muzzle(),
                to,
                weapon: self.weapons[slot],
                kind: self.kind,
                slot: slot as u8,
                by: Some(self.id),
                owner: self.owner,
            },
            by: self.id,
            target: None,
            missile: None,
            ammo: gun.ammo[slot],
            rank: self.rank,
            carried: self.velocity,
            leads: Vec2::ZERO,
            power: self.skill.damage,
            guided: self.guided,
        }
    }

    fn muzzle(&self) -> Vec3 {
        vec3(self.at.x, self.y, self.at.y)
    }
}

/// A target as it is now.
struct Aim {
    at: Vec2,
    y: f32,
    index: usize,
    armor: Armor,
    layer: u8,
    owner: u8,
    seen: Owners,
    velocity: Vec2,
}

impl Aim {
    fn middle(&self) -> Vec3 {
        vec3(self.at.x, self.y, self.at.y)
    }
}

/// All that the shooters look at.
struct Field<'a> {
    tick: u32,
    sight: &'a Sight,
    land: &'a Land,
    relations: &'a Relations,
    entities: &'a Entities,
    all: &'a [Entity],
    places: &'a [Pos],
    before: &'a [Prev],
    height: &'a [Height],
    units: &'a [Unit],
    seen: &'a [Seen],
    shelter: &'a [Shelter],
    arms: &'a [Arms],
    smoke: &'a Smoke,
    threats: &'a Threats,
    tasks: &'a Tasks,
}

/// Height of the middle of a body above what it stands on.
pub fn half_height(kind: UnitKind) -> f32 {
    let def = kind.def();
    match def.domain {
        _ if kind.is_person() => 1.0,
        Domain::Water => 4.0,
        Domain::Deep => 0.0,
        _ => 1.6,
    }
}

impl Field<'_> {
    fn unit(&self, row: usize) -> Aim {
        let (at, unit) = (self.places[row].0, self.units[row]);
        let def = unit.kind.def();
        let height = self.height[row].now;
        let layer = if self.shelter[row].inside {
            0
        } else {
            def.layer_at(height)
        };
        Aim {
            at,
            y: self.land.terrain.top(at) + height + half_height(unit.kind),
            index: row,
            armor: def.armor,
            layer,
            owner: unit.owner,
            seen: self.seen[row].eyes | self.seen[row].found,
            velocity: (at - self.before[row].0) / DT,
        }
    }

    fn building(&self, index: usize, from: Vec2) -> Aim {
        let b = &self.sight.standing[index];
        Aim {
            at: b.near(from),
            y: self.land.terrain.top(b.frame.at) + b.kind.def().roof.max(3.0) * 0.6,
            index,
            armor: Armor::Structure,
            layer: BUILT,
            owner: b.owner,
            seen: b.seen,
            velocity: Vec2::ZERO,
        }
    }

    fn place(&self, target: Target, from: Vec2) -> Option<Aim> {
        match target {
            Target::Unit(id) => {
                let row = row_of(self.entities, self.all, id)?;
                Some(self.unit(row))
            }
            Target::Building(id) => {
                let index = self.sight.standing.iter().position(|b| b.id == id)?;
                Some(self.building(index, from))
            }
        }
    }

    fn free(&self, me: &Shooter, def: &WeaponDef, to: Vec3) -> bool {
        let smoky = !self.smoke.clouds.is_empty()
            && matches!(def.flight, Flight::Instant | Flight::Missile);
        let clear = match def.flight {
            Flight::Torpedo => swims(&self.land.terrain, me.at, to.xz()),
            _ => def.indirect || self.land.clear(me.muzzle(), to),
        };
        clear && !(smoky && self.smoke.blocks(me.at, to.xz()))
    }

    /// Whether the weapon could hit it from here.
    fn suits(&self, me: &Shooter, def: &WeaponDef, aim: &Aim, slack: f32) -> bool {
        let distance = aim.at.distance(me.at);
        aim.seen & self.relations.friends[me.owner as usize] != 0
            && aim.layer & def.hits != 0
            && distance <= me.range(def) * slack
            && distance >= def.least
            && def.warhead.worth()[aim.armor as usize] > 0.0
    }

    /// The target that is best for this weapon.
    fn choose(&self, me: &Shooter, gun: &Gun, def: &WeaponDef) -> Option<Target> {
        let enemies = self.relations.enemies(me.owner);
        for wanted in [gun.prey, me.revenge, gun.mark].into_iter().flatten() {
            if let Some(aim) = self.place(wanted, me.at)
                && enemies >> aim.owner & 1 != 0
                && self.suits(me, def, &aim, 1.0)
                && self.free(me, def, aim.middle())
            {
                return Some(wanted);
            }
        }
        if gun.hold {
            return None;
        }
        let range = if me.stance == Stance::Ambush {
            me.range(def).min(arms::AMBUSH)
        } else {
            me.range(def)
        };
        let friends = self.relations.friends[me.owner as usize];
        let spot = self.sight.best(&Search {
            from: me.at,
            def,
            range,
            enemies,
            friends,
            free: &|spot: &Spot| self.free(me, def, self.unit(spot.row as usize).middle()),
        });
        if let Some(spot) = spot {
            return Some(Target::Unit(self.all[spot.row as usize]));
        }
        if def.hits & BUILT == 0 || !self.sight.any_built(me.at, range, enemies) {
            return None;
        }
        let suits = |b: &Stand| enemies >> b.owner & 1 != 0 && b.seen & friends != 0;
        let standing = self.sight.standing[..self.sight.houses].iter().enumerate();
        standing
            .filter(|(_, b)| suits(b))
            .map(|(i, b)| (b.near(me.at).distance(me.at), i, b.id))
            .filter(|(d, i, _)| {
                *d <= range
                    && *d >= def.least
                    && self.free(me, def, self.building(*i, me.at).middle())
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(.., id)| Target::Building(id))
    }

    /// One tick of the weapons of a unit or building. Only one of them goes off per tick.
    fn serve(&self, me: &Shooter, gun: &mut Gun, turret: &mut f32) -> Option<Fired> {
        let look = (self.tick + me.id.index_u32()).is_multiple_of(LOOK_EVERY);
        for left in &mut gun.reload {
            *left = left.saturating_sub(1);
        }
        gun.shells = false;
        let mut fired = self.guard(me, gun, turret);
        if let Some(strike) = &me.strike {
            return fired.or_else(|| self.shell(me, gun, turret, strike));
        }
        let mut turns = false;
        for (slot, weapon) in me.weapons.iter().enumerate() {
            if *weapon == Weapon::None {
                break;
            }
            if weapon.is_manual() {
                if *weapon == Weapon::Icbm && !(me.flies && gun.rounds[slot] == 0) {
                    arms::count_icbm(self.tasks, me.owner, gun.reload[slot]);
                }
                continue;
            }
            if me.flies && gun.rounds[slot] == 0 {
                gun.aim(slot, None);
                continue;
            }
            let def = weapon.with(gun.ammo[slot]);
            let target = |gun: &Gun| {
                let id = gun.targets[slot]?;
                Some(if gun.aims_at_building(slot) {
                    Target::Building(id)
                } else {
                    Target::Unit(id)
                })
            };
            if look {
                gun.aim(slot, self.choose(me, gun, def));
            }
            let Some(chosen) = target(gun) else { continue };
            let aim = self
                .place(chosen, me.at)
                .filter(|aim| self.suits(me, def, aim, KEEP))
                .filter(|aim| self.relations.enemies(me.owner) >> aim.owner & 1 != 0);
            let Some(aim) = aim else {
                gun.aim(slot, None);
                continue;
            };
            let bearing = (aim.at - me.at).same_to_angle();
            // The turret follows the most important weapon that has something to do.
            if !turns {
                *turret = turn(*turret, bearing, me.aim * DT);
            }
            let off = between(*turret, bearing);
            let aligned = match def.launch {
                _ if me.flies => off.abs() < 0.35,
                Launch::Vertical => true,
                _ => turns || off.abs() < 0.12,
            };
            turns = true;
            if gun.reload[slot] > 0 || !aligned || fired.is_some() {
                continue;
            }
            me.go_off(gun, slot, def);
            let mut to = aim.middle();
            if def.flight == Flight::Instant {
                if self.misses(me, chosen, &aim) {
                    to.y += 3.0;
                } else {
                    let damage = def.damage * me.skill.damage;
                    let hit = (damage * def.warhead.against(aim.armor) * HEALTH_UNIT) as i32;
                    self.sight.hit(chosen, aim.index, hit, me.id);
                }
            }
            fired = Some(Fired {
                target: Some(chosen),
                leads: aim.velocity,
                ..me.shot(gun, slot, to)
            });
        }
        fired
    }

    /// Whether a target with experience gets away from a bullet.
    fn misses(&self, me: &Shooter, target: Target, aim: &Aim) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let evades = self.arms[aim.index].evades(aim.layer == layer::AIR);
        let chance = evades - SHARPER * f32::from(me.rank);
        chance > 0.0 && arms::chance(self.tick, me.id, id.to_bits()) < chance
    }

    /// Shoots at missiles, which are more urgent than anything else.
    fn guard(&self, me: &Shooter, gun: &mut Gun, turret: &mut f32) -> Option<Fired> {
        if self.threats.all.is_empty() {
            return None;
        }
        let enemies = self.relations.enemies(me.owner);
        let friends = self.relations.friends[me.owner as usize];
        for (slot, weapon) in me.weapons.iter().enumerate() {
            let def = weapon.def();
            if gun.reload[slot] > 0 || (me.flies && gun.rounds[slot] == 0) {
                continue;
            }
            let threat = defence::screens(def, *weapon, me.launches)
                .and_then(|reach| self.threats.worst(me.muzzle(), reach, enemies, friends));
            let Some(threat) = threat else { continue };
            me.go_off(gun, slot, def);
            *turret = turn(
                *turret,
                (threat.at.xz() - me.at).same_to_angle(),
                me.aim * DT,
            );
            let roll = || arms::chance(self.tick, me.id, u64::from(threat.number));
            let hits = roll() < defence::catches(def, threat);
            return Some(Fired {
                missile: hits.then_some(threat.number),
                ..me.shot(gun, slot, threat.at)
            });
        }
        None
    }

    /// Fires at a place, whether anybody is to be seen there or not.
    fn shell(
        &self,
        me: &Shooter,
        gun: &mut Gun,
        turret: &mut f32,
        strike: &Strike,
    ) -> Option<Fired> {
        for (slot, weapon) in me.weapons.iter().enumerate() {
            let def = weapon.with(gun.ammo[slot]);
            if !arms::shells(def, strike.mines) {
                continue;
            }
            // Every shot has the next number, and everybody begins with another one.
            let pause = if def.salvo > 1 {
                u16::from(def.gap)
            } else {
                def.reload
            };
            let at = strike.spot(self.tick / u32::from(pause.max(1)) + me.id.index_u32() * 7);
            let to = vec3(at.x, self.land.terrain.top(at), at.y);
            let distance = at.distance(me.at);
            if distance > def.range || distance < def.least {
                continue;
            }
            gun.shells = true;
            let bearing = (at - me.at).same_to_angle();
            *turret = turn(*turret, bearing, me.aim * DT);
            let off = between(*turret, bearing);
            if gun.reload[slot] > 0 || off.abs() > 0.12 || !self.free(me, def, to + Vec3::Y) {
                return None;
            }
            me.go_off(gun, slot, def);
            return Some(me.shot(gun, slot, to));
        }
        None
    }
}

pub fn aim_and_fire(
    sight: Res<Sight>,
    nav: Res<Nav>,
    land: Res<Land>,
    relations: Res<Relations>,
    mut events: ResMut<Events>,
    mut rounds: ResMut<Rounds>,
    skills: Skills,
    entities: &Entities,
    (smoke, threats, tasks): (Res<Smoke>, Res<Threats>, Res<Tasks>),
    mut units: Query<(
        Entity,
        &Pos,
        &Prev,
        &Height,
        &Unit,
        &Seen,
        &Shelter,
        &Arms,
        &mut Gun,
        &mut Facing,
    )>,
    mut buildings: Query<(Entity, &Building, &mut Gun), Without<Unit>>,
) {
    let fired = &mut rounds.fired;
    fired.clear();
    let columns = units.contiguous_iter_mut().unwrap().next();
    let (mut no_gun, mut no_facing) = (None, None);
    let (all, places, before, height, kinds, seen, shelter, drill): (
        &[_],
        &[_],
        &[_],
        &[_],
        &[_],
        &[_],
        &[_],
        &[Arms],
    ) = match columns {
        Some((a, b, c, d, e, f, g, h, gun, facing)) => {
            (no_gun, no_facing) = (Some(gun), Some(facing));
            (a, b, c, d, e, f, g, h)
        }
        None => (&[], &[], &[], &[], &[], &[], &[], &[]),
    };
    for (ready, loading) in tasks.ready.iter().zip(tasks.loading.iter()) {
        ready.store(0, Relaxed);
        loading.store(u32::MAX, Relaxed);
    }
    let field = Field {
        tick: nav.tick,
        sight: &sight,
        land: &land,
        relations: &relations,
        entities,
        all,
        places,
        before,
        height,
        units: kinds,
        seen,
        shelter,
        arms: drill,
        smoke: &smoke,
        threats: &threats,
        tasks: &tasks,
    };
    if let (Some(gun), Some(facing)) = (&mut no_gun, &mut no_facing) {
        let shots = (
            all,
            places,
            before,
            height,
            kinds,
            shelter,
            drill,
            gun.bypass_change_detection(),
            facing.bypass_change_detection(),
        )
            .into_par_iter()
            .with_min_len(256)
            .filter_map(
                |(id, at, before, height, unit, shelter, arms, gun, facing)| {
                    let def = unit.kind.def();
                    if def.weapons[0] == Weapon::None {
                        return None;
                    }
                    // Neither aircraft on the ground nor men on their parachutes fight.
                    let idle = match def.domain {
                        Domain::Air => height.now < arms::AIRBORNE,
                        Domain::Land => height.now > 0.0 && !shelter.inside,
                        _ => false,
                    };
                    if idle {
                        gun.targets = [None; SLOTS];
                        gun.shells = false;
                        return None;
                    }
                    let person = unit.kind.is_person();
                    let plane = def.domain == Domain::Air && !def.hovers();
                    let me = Shooter {
                        id: *id,
                        kind: Some(unit.kind),
                        owner: unit.owner,
                        at: at.0,
                        y: land.terrain.top(at.0) + height.now + 1.4 * half_height(unit.kind),
                        height: height.now,
                        weapons: &def.weapons,
                        velocity: (at.0 - before.0) / DT,
                        aim: if plane { 0.0 } else { def.aim },
                        flies: def.domain == Domain::Air,
                        launches: def.domain == Domain::Water,
                        stance: arms.stance,
                        revenge: arms.revenge(nav.tick),
                        strike: arms.strike,
                        rank: arms.rank(),
                        skill: skills.at(*unit, at.0),
                        guided: skills.powers.of(unit.owner, Stat::Guidance),
                    };
                    if plane {
                        facing.turret = facing.body;
                    }
                    let fired = field.serve(&me, gun, &mut facing.turret);
                    if person && (gun.target().is_some() || gun.shells) {
                        facing.body = facing.turret;
                    }
                    fired
                },
            );
        fired.par_extend(shots);
    }
    for (id, b, mut gun) in &mut buildings {
        let def = b.kind.def();
        if def.weapon == Weapon::None || !b.done {
            continue;
        }
        let mut weapons = [Weapon::None; SLOTS];
        weapons[0] = def.weapon;
        let gun = gun.bypass_change_detection();
        let skill = Skill {
            range: skills.powers.of(b.owner, Stat::FortRange),
            ..USUAL
        };
        let me = Shooter {
            id,
            kind: None,
            owner: b.owner,
            at: b.at,
            y: land.terrain.top(b.at) + def.roof + 1.0,
            height: 0.0,
            weapons: &weapons,
            velocity: Vec2::ZERO,
            aim: 100.0,
            flies: false,
            launches: true,
            stance: Stance::Free,
            revenge: None,
            strike: None,
            rank: 0,
            skill: &skill,
            guided: skills.powers.of(b.owner, Stat::Guidance),
        };
        let mut turret = 0.0;
        fired.extend(field.serve(&me, gun, &mut turret));
    }
    events.shots.extend(fired.iter().map(|f| f.shot));
    rounds.launch(&land);
}

/// The water nearest to `to` that a ship at `from` can get to, on the straight line between them.
pub(super) fn offshore(sea: &NavMap, from: Vec2, to: Vec2) -> Vec2 {
    const STRIDE: f32 = 12.0;
    let own = sea.region(from);
    let steps = (from.distance(to) / STRIDE).ceil().max(1.0);
    (0..steps as u32)
        .map(|i| to.lerp(from, i as f32 / steps))
        .find(|p| sea.region(*p) == own)
        .unwrap_or(from)
}

/// Whoever is after somebody goes on until his weapons reach, and gives up when the prey is gone, or no enemy
/// any more.
pub fn chase(
    nav: Res<Nav>,
    sea: Res<Sea>,
    entities: &Entities,
    relations: Res<Relations>,
    places: Query<(&Pos, &Unit)>,
    buildings: Query<&Building>,
    mut hunters: Query<(Entity, &Pos, &Unit, &mut Gun, &mut Order, &mut Route)>,
) {
    const EVERY: u32 = 10;
    for (id, at, unit, mut gun, mut order, mut route) in &mut hunters {
        let Some(prey) = gun.prey else { continue };
        if !(nav.tick + id.index_u32()).is_multiple_of(EVERY) {
            continue;
        }
        let place = match prey {
            Target::Unit(id) => places.get(id).ok().map(|(p, u)| (p.0, u.owner)),
            Target::Building(id) => {
                let b = buildings.get(id).ok();
                b.map(|b| (b.frame().grown(2.0).near(at.0), b.owner))
            }
        };
        let enemies = relations.enemies(unit.owner);
        let place = place.filter(|p| enemies >> p.1 & 1 != 0).map(|p| p.0);
        let gone = place.is_none() || !entities.contains(prey.id());
        let Some(place) = place.filter(|_| !gone) else {
            gun.prey = None;
            if order.mode == Mode::Hunt {
                order.mode = Mode::Attack;
                order.goal = at.0;
                *route = Route::REST;
            }
            continue;
        };
        // Aircraft find their own way.
        if order.mode != Mode::Hunt || unit.kind.def().domain == Domain::Air {
            continue;
        }
        let far = order.goal.distance(place) > (at.0.distance(place) * 0.1).max(8.0);
        if far || (route.arrived && gun.target() != Some(prey.id())) {
            order.goal = if unit.kind.sails() {
                offshore(&sea.0.map, at.0, place)
            } else {
                nav.map
                    .nearest_free(place, nav.map.region(at.0), 60)
                    .unwrap_or(place)
            };
            *route = Route::NEW;
        }
    }
}

type Mortal = (
    Entity,
    &'static Pos,
    &'static Unit,
    &'static mut Health,
    &'static Facing,
    &'static Height,
    &'static Shelter,
    &'static mut Arms,
);

/// Takes the damage of this tick off, and removes the dead, and buildings from the map.
pub fn bury(
    mut commands: Commands,
    mut sight: ResMut<Sight>,
    mut events: ResMut<Events>,
    mut stats: ResMut<Stats>,
    mut land: ResMut<Land>,
    mut nav: ResMut<Nav>,
    mut sea: ResMut<Sea>,
    mut units: Query<Mortal>,
    mut buildings: Query<(&mut Building, &mut Health), Without<Unit>>,
    mut lessons: Local<Vec<(u64, u16)>>,
) {
    let sight = &mut *sight;
    let mut count = [0; OWNERS];
    if let Some((all, at, unit, mut health, facing, height, shelter, mut arms)) =
        units.contiguous_iter_mut().unwrap().next()
    {
        let health = health.bypass_change_detection();
        let arms = arms.bypass_change_detection();
        for row in 0..all.len() {
            let left = &mut health[row].0;
            let damage = shelter[row].soften(sight.damage[row].swap(0, Relaxed), nav.tick);
            *left -= damage;
            let owner = unit[row].owner as usize;
            if *left > 0 {
                count[owner] += 1;
                if damage > 0 && arms[row].stance != Stance::Free {
                    let by = sight.killer[row].load(Relaxed);
                    let built = sight.standing.iter().find(|b| b.id.to_bits() == by);
                    arms[row].foe = built
                        .map(|b| Target::Building(b.id))
                        .or(Entity::try_from_bits(by).map(Target::Unit));
                    arms[row].harmed = nav.tick;
                }
                continue;
            }
            lessons.push((
                sight.killer[row].load(Relaxed),
                arms::lesson(unit[row].kind),
            ));
            stats.lost[owner] += 1;
            events.deaths.push(Death {
                at: at[row].0,
                height: height[row].now,
                yaw: facing[row].body,
                kind: unit[row].kind,
                owner: unit[row].owner,
            });
            commands.entity(all[row]).despawn();
        }
    }
    stats.units.0 = count;
    let killers = sight.building_killer.iter();
    let damages = sight.building_damage.iter().zip(killers);
    let (mut opened, mut opened_at_sea) = (Vec::new(), Vec::new());
    for (stand, (damage, killer)) in sight.standing.iter().zip(damages) {
        let damage = damage.swap(0, Relaxed);
        let Ok((mut building, mut health)) = buildings.get_mut(stand.id) else {
            continue;
        };
        if damage > 0 {
            building.care.hurt = nav.tick;
        }
        health.0 -= damage;
        if health.0 > 0 {
            continue;
        }
        lessons.push((killer.load(Relaxed), arms::SKILL_OF_BUILDING));
        events.collapses.push(*building);
        commands.entity(stand.id).despawn();
        if building.kind.is_flat() {
            land.flat.retain(|b| b.0 != stand.id);
            continue;
        }
        land.take_away(stand.id);
        if building.roofed {
            land.roof(&building, false);
        }
        let bounds = building.frame().bounds();
        opened.push(bounds);
        if building.kind.def().site != Site::Land {
            opened_at_sea.push(bounds);
        }
    }
    land.changed_at(&mut nav, &opened);
    land.sea_changed_at(&mut sea, &opened_at_sea);
    for (killer, points) in lessons.drain(..) {
        if let Some(id) = Entity::try_from_bits(killer)
            && let Ok((.., mut health, _, _, _, mut arms)) = units.get_mut(id)
        {
            // Whoever rises in rank endures more, and is as well as before.
            let before = arms.toughness();
            arms.skill = arms.skill.saturating_add(points);
            health.0 = (health.0 as f32 * arms.toughness() / before) as i32;
        }
    }
}
