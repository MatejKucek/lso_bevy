//! Finding targets, aiming, firing and dying. Ports the core of `AcquireSystem`, `FireSystem` and
//! `DamageSystem`. Bullets and shells of guns hit at once; everything else becomes a round of `rounds`.

use super::air;
use super::buildings::Site;
use super::rounds::{Rounds, Target};
use super::sight::{Search, Sight, Spot, Stand};
use super::travel::{Mode, Order, Route, between, turn};
use super::units::{DT, Domain, UnitKind};
use super::weapons::{Armor, Flight, Launch, Weapon, layer};
use super::works::garrison::Shelter;
use super::{
    Building, Death, Events, Facing, HEALTH_UNIT, Health, Height, Land, OWNERS, Pos, Prev,
    Relations, Sea, Seen, Shot, Stats, Unit,
};
use crate::nav::{Nav, NavMap};
use bevy::ecs::entity::Entities;
use bevy::math::{Vec2, vec3};
use bevy::prelude::*;
use rayon::prelude::*;
use std::sync::atomic::Ordering::Relaxed;

/// The weapons of a unit or a building at work.
#[derive(Component, Clone, Copy, Default)]
pub struct Gun {
    /// What each weapon aims at, and which of those are buildings, as bits.
    pub targets: [Option<Entity>; 4],
    built: u8,
    /// Shots left of the salvo that is being fired.
    salvo: u8,
    /// Ticks until each weapon's next shot.
    pub reload: [u16; 4],
    /// What an aircraft has left.
    pub rounds: [u8; 4],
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
#[derive(Clone, Copy)]
pub struct Fired {
    pub shot: Shot,
    pub by: Entity,
    pub target: Target,
    /// Velocity of whoever fired and of the target.
    pub carried: Vec2,
    pub leads: Vec2,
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
    weapons: &'a [Weapon; 4],
    velocity: Vec2,
    /// Radians per second of the turret.
    aim: f32,
    /// It runs out of rounds, and its weapons only fire ahead.
    flies: bool,
}

/// A target as it is now.
struct Aim {
    at: Vec2,
    y: f32,
    index: usize,
    armor: Armor,
    layer: u8,
    seen: u8,
    velocity: Vec2,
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
            seen: b.seen,
            velocity: Vec2::ZERO,
        }
    }

    fn place(&self, target: Target, from: Vec2) -> Option<Aim> {
        match target {
            Target::Unit(id) => {
                let row = self.entities.get_spawned(id).ok()?.table_row.index();
                // Whoever is aboard a ship or a car is not among the units.
                (self.all.get(row) == Some(&id)).then(|| self.unit(row))
            }
            Target::Building(id) => {
                let index = self.sight.standing.iter().position(|b| b.id == id)?;
                Some(self.building(index, from))
            }
        }
    }

    fn free(&self, me: &Shooter, weapon: Weapon, aim: &Aim) -> bool {
        weapon.def().indirect
            || self.land.clear(
                vec3(me.at.x, me.y, me.at.y),
                vec3(aim.at.x, aim.y, aim.at.y),
            )
    }

    /// Whether the weapon could hit it from here.
    fn suits(&self, me: &Shooter, weapon: Weapon, aim: &Aim, slack: f32) -> bool {
        let def = weapon.def();
        let distance = aim.at.distance(me.at);
        let range = if me.flies {
            air::reach(weapon, me.height)
        } else {
            def.range
        };
        aim.seen & self.relations.friends[me.owner as usize] != 0
            && aim.layer & def.hits != 0
            && distance <= range * slack
            && distance >= def.least
            && def.warhead.against(aim.armor) > 0.0
    }

    /// The target that is best for this weapon.
    fn choose(&self, me: &Shooter, gun: &Gun, weapon: Weapon) -> Option<Target> {
        for wanted in [gun.prey, gun.mark].into_iter().flatten() {
            if let Some(aim) = self.place(wanted, me.at)
                && self.suits(me, weapon, &aim, 1.0)
                && self.free(me, weapon, &aim)
            {
                return Some(wanted);
            }
        }
        if gun.hold {
            return None;
        }
        let def = weapon.def();
        let range = if me.flies {
            air::reach(weapon, me.height)
        } else {
            def.range
        };
        let enemies = self.relations.enemies(me.owner);
        let friends = self.relations.friends[me.owner as usize];
        let spot = self.sight.best(&Search {
            from: me.at,
            weapon,
            range,
            enemies,
            friends,
            free: &|spot: &Spot| self.free(me, weapon, &self.unit(spot.row as usize)),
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
                *d <= range && *d >= def.least && self.free(me, weapon, &self.building(*i, me.at))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(.., id)| Target::Building(id))
    }

    /// One tick of the weapons of a unit or building. Only one of them goes off per tick.
    fn serve(&self, me: &Shooter, gun: &mut Gun, turret: &mut f32) -> Option<Fired> {
        let look = (self.tick + me.id.index_u32()).is_multiple_of(LOOK_EVERY);
        let mut fired = None;
        let mut turns = false;
        for (slot, weapon) in me.weapons.iter().enumerate() {
            if *weapon == Weapon::None {
                break;
            }
            gun.reload[slot] = gun.reload[slot].saturating_sub(1);
            if weapon.is_manual() {
                continue;
            }
            if me.flies && gun.rounds[slot] == 0 {
                gun.aim(slot, None);
                continue;
            }
            let def = weapon.def();
            let target = |gun: &Gun| {
                let id = gun.targets[slot]?;
                Some(if gun.aims_at_building(slot) {
                    Target::Building(id)
                } else {
                    Target::Unit(id)
                })
            };
            if look {
                gun.aim(slot, self.choose(me, gun, *weapon));
            }
            let Some(chosen) = target(gun) else { continue };
            let aim = self
                .place(chosen, me.at)
                .filter(|aim| self.suits(me, *weapon, aim, KEEP));
            let Some(aim) = aim else {
                gun.aim(slot, None);
                continue;
            };
            let bearing = (aim.at - me.at).to_angle();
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
                def.reload + (me.id.index_u32().wrapping_mul(2654435761) >> 30) as u16
            };
            if me.flies {
                gun.rounds[slot] -= 1;
            }
            if def.flight == Flight::Instant {
                let hit = (def.damage * def.warhead.against(aim.armor) * HEALTH_UNIT) as i32;
                self.sight.hit(chosen, aim.index, hit, me.id);
            }
            fired = Some(Fired {
                shot: Shot {
                    from: vec3(me.at.x, me.y, me.at.y),
                    to: vec3(aim.at.x, aim.y, aim.at.y),
                    weapon: *weapon,
                    kind: me.kind,
                    slot: slot as u8,
                    owner: me.owner,
                },
                by: me.id,
                target: chosen,
                carried: me.velocity,
                leads: aim.velocity,
            });
        }
        fired
    }
}

pub fn aim_and_fire(
    sight: Res<Sight>,
    nav: Res<Nav>,
    land: Res<Land>,
    relations: Res<Relations>,
    mut events: ResMut<Events>,
    mut rounds: ResMut<Rounds>,
    entities: &Entities,
    mut units: Query<(
        Entity,
        &Pos,
        &Prev,
        &Height,
        &Unit,
        &Seen,
        &Shelter,
        &mut Gun,
        &mut Facing,
    )>,
    mut buildings: Query<(Entity, &Building, &mut Gun), Without<Unit>>,
) {
    let fired = &mut rounds.fired;
    fired.clear();
    let columns = units.contiguous_iter_mut().unwrap().next();
    let (mut no_gun, mut no_facing) = (None, None);
    let (all, places, before, height, kinds, seen, shelter): (
        &[_],
        &[_],
        &[_],
        &[_],
        &[_],
        &[_],
        &[_],
    ) = match columns {
        Some((a, b, c, d, e, f, g, gun, facing)) => {
            (no_gun, no_facing) = (Some(gun), Some(facing));
            (a, b, c, d, e, f, g)
        }
        None => (&[], &[], &[], &[], &[], &[], &[]),
    };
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
    };
    if let (Some(gun), Some(facing)) = (&mut no_gun, &mut no_facing) {
        let shots = (
            all,
            places,
            before,
            height,
            kinds,
            gun.bypass_change_detection(),
            facing.bypass_change_detection(),
        )
            .into_par_iter()
            .with_min_len(256)
            .filter_map(|(id, at, before, height, unit, gun, facing)| {
                let def = unit.kind.def();
                if def.weapons[0] == Weapon::None {
                    return None;
                }
                // Neither aircraft on the ground nor men on their parachutes fight.
                let idle = match def.domain {
                    Domain::Air => height.now < 2.0,
                    Domain::Land => height.now > 0.0,
                    _ => false,
                };
                if idle {
                    gun.targets = [None; 4];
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
                };
                if plane {
                    facing.turret = facing.body;
                }
                let fired = field.serve(&me, gun, &mut facing.turret);
                if person && gun.target().is_some() {
                    facing.body = facing.turret;
                }
                fired
            });
        fired.par_extend(shots);
    }
    for (id, b, mut gun) in &mut buildings {
        let def = b.kind.def();
        if def.weapon == Weapon::None || !b.done {
            continue;
        }
        let gun = gun.bypass_change_detection();
        let me = Shooter {
            id,
            kind: None,
            owner: b.owner,
            at: b.at,
            y: land.terrain.top(b.at) + def.roof + 1.0,
            height: 0.0,
            weapons: &[def.weapon, Weapon::None, Weapon::None, Weapon::None],
            velocity: Vec2::ZERO,
            aim: 100.0,
            flies: false,
        };
        let mut turret = 0.0;
        fired.extend(field.serve(&me, gun, &mut turret));
    }
    events.shots.extend(fired.iter().map(|f| f.shot));
    rounds.launch(&land);
}

/// The water nearest to `to` that a ship at `from` can get to, on the straight line between them.
fn offshore(sea: &NavMap, from: Vec2, to: Vec2) -> Vec2 {
    const STRIDE: f32 = 12.0;
    let own = sea.region(from);
    let steps = (from.distance(to) / STRIDE).ceil().max(1.0);
    (0..steps as u32)
        .map(|i| to.lerp(from, i as f32 / steps))
        .find(|p| sea.region(*p) == own)
        .unwrap_or(from)
}

/// Whoever is after somebody goes on until his weapons reach, and gives up when the prey is gone.
pub fn chase(
    nav: Res<Nav>,
    sea: Res<Sea>,
    entities: &Entities,
    places: Query<&Pos, With<Unit>>,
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
            Target::Unit(id) => places.get(id).ok().map(|p| p.0),
            Target::Building(id) => {
                let b = buildings.get(id).ok();
                b.map(|b| b.frame().grown(2.0).near(at.0))
            }
        };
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

/// Takes the damage of this tick off, and removes the dead, and buildings from the map.
pub fn bury(
    mut commands: Commands,
    mut sight: ResMut<Sight>,
    mut events: ResMut<Events>,
    mut stats: ResMut<Stats>,
    mut land: ResMut<Land>,
    mut nav: ResMut<Nav>,
    mut sea: ResMut<Sea>,
    mut units: Query<(Entity, &Pos, &Unit, &mut Health, &Facing, &Height, &Shelter)>,
    mut buildings: Query<(&mut Building, &mut Health), Without<Unit>>,
) {
    let sight = &mut *sight;
    let mut count = [0; OWNERS];
    if let Some((all, at, unit, mut health, facing, height, shelter)) =
        units.contiguous_iter_mut().unwrap().next()
    {
        let health = health.bypass_change_detection();
        for row in 0..all.len() {
            let left = &mut health[row].0;
            *left -= shelter[row].soften(sight.damage[row].swap(0, Relaxed), nav.tick);
            let owner = unit[row].owner as usize;
            if *left > 0 {
                count[owner] += 1;
                continue;
            }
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
    stats.units = count;
    for (stand, damage) in sight.standing.iter().zip(&sight.building_damage) {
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
        let (min, max) = building.frame().bounds();
        land.changed(&mut nav, min, max);
        if building.kind.def().site != Site::Land {
            land.sea_changed(&mut sea, min, max);
        }
    }
}
