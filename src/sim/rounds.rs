//! Everything that needs time to get to its target: shells and rockets on their arc, missiles that steer,
//! bombs, torpedoes and depth charges. Ports `ProjectileStore`, `MissileOps` and `ProjectileSystem`.
//! They are records of a list, not entities.

use super::Owners;
use super::ammo::Ammo;
use super::arms::{STEADIER, seconds_left};
use super::defence::Threats;
use super::fight::{Fired, half_height};
use super::orbital::{self, ALTITUDE};
use super::sight::Sight;
use super::terrain::Terrain;
use super::units::DT;
use super::weapons::{Armor, Flight, Launch, Pass, Warhead, Weapon, WeaponDef, layer};
use super::{Burst, Events, HEALTH_UNIT, Height, Land, Pos, Prev, Relations, Unit, row_of};
use crate::same::{self, Same};
use bevy::ecs::entity::Entities;
use bevy::math::{Vec2, Vec3, Vec3Swizzles, vec3};
use bevy::prelude::*;
use rayon::prelude::*;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Target {
    Unit(Entity),
    Building(Entity),
}

impl Target {
    pub fn id(self) -> Entity {
        match self {
            Target::Unit(id) | Target::Building(id) => id,
        }
    }
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct Round {
    pub at: Vec3,
    pub last: Vec3,
    velocity: Vec3,
    from: Vec3,
    /// Where it is going: the target as long as there is one.
    pub goal: Vec3,
    pub target: Option<Target>,
    /// Later rounds have higher numbers.
    pub number: u32,
    /// It is there to shoot down a missile, and which one if it is going to hit.
    guards: bool,
    prey: Option<u32>,
    pub weapon: Weapon,
    pub ammo: Ammo,
    /// One of the parts a cluster shell has split into.
    part: bool,
    /// It has lost its target and does no harm.
    astray: bool,
    /// Its target has already tried to shake it off.
    pub tried: bool,
    /// What it takes to shoot it down.
    health: f32,
    pub owner: u8,
    /// Ticks since the launch, and those until it is over.
    pub age: u16,
    pub life: u16,
    pub by: Entity,
    end: End,
    /// Of whoever has fired it: factor for the damage, and by how much better it turns.
    power: f32,
    guided: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
enum End {
    None,
    /// Went off, or came to nothing.
    Burst,
    Fizzled,
    /// Has been shot down.
    Shot,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Rounds {
    pub all: Vec<Round>,
    /// Weapons that have gone off in this tick.
    pub fired: Vec<Fired>,
    pub dice: u32,
    last_number: u32,
}

/// How close a steered round has to come, besides the radius of the target.
const HIT: f32 = 12.0;
const EDGE: f32 = 0.3;
/// Straight up at a vertical launch.
const CLIMB: f32 = 240.0;
const CLIMB_TICKS: u16 = 12;
/// A dropped missile falls this long before its motor starts.
const FALL_TICKS: u16 = 10;
const FALL: f32 = 22.0;
/// Metres above ground or sea of a cruise missile and of one against ships.
const CRUISE: f32 = 35.0;
const SKIM: f32 = 15.0;
/// Seconds a depth charge sinks.
const SINK: f32 = 2.0;
/// Highest point of a ballistic missile.
const APEX: f32 = 5000.0;
/// Damage that brings a missile and an ICBM down.
const HEALTH: f32 = 10.0;
const ICBM_HEALTH: f32 = 100.0;
/// Parts of a cluster shell, how far they spread, and height and speed at which they come down.
const PARTS: u32 = 8;
const PARTS_SPREAD: f32 = 70.0;
const PARTS_HEIGHT: f32 = 30.0;
const PARTS_SPEED: f32 = 180.0;

/// Height of the arc, as a share of the distance.
fn arc(weapon: Weapon) -> f32 {
    match weapon {
        Weapon::Howitzer | Weapon::RocketArtillery => 0.28,
        Weapon::Mortar => 0.5,
        Weapon::Grenades => 0.22,
        Weapon::RocketPods => 0.03,
        Weapon::DepthCharge => 0.2,
        _ => 0.0,
    }
}

/// Whether it follows its target instead of flying to where it was aimed.
fn steers(weapon: Weapon) -> bool {
    matches!(weapon.def().flight, Flight::Missile | Flight::Torpedo)
}

/// The next number from 0 to 1.
pub fn roll(dice: &mut u32) -> f32 {
    *dice = dice.wrapping_mul(1664525).wrapping_add(1013904223);
    (*dice >> 8) as f32 / (1 << 24) as f32
}

impl Rounds {
    fn roll(&mut self) -> f32 {
        roll(&mut self.dice)
    }

    fn find(&mut self, number: u32) -> Option<&mut Round> {
        let i = self.all.binary_search_by_key(&number, |r| r.number).ok()?;
        Some(&mut self.all[i])
    }

    fn next_number(&mut self) -> u32 {
        self.last_number += 1;
        self.last_number
    }

    /// Makes rounds of the weapons that have gone off and do not hit at once.
    pub fn launch(&mut self, land: &Land) {
        let fired = std::mem::take(&mut self.fired);
        for f in &fired {
            let def = f.shot.weapon.def();
            if def.flight != Flight::Instant {
                self.start(land, f);
            } else if let Some(missile) = f.missile.and_then(|n| self.find(n)) {
                missile.health -= def.damage;
                if missile.health <= 0.0 {
                    missile.shoot_down();
                }
            }
        }
        self.fired = fired;
    }

    pub fn start(&mut self, land: &Land, f: &Fired) {
        let shot = &f.shot;
        let def = shot.weapon.with(f.ammo);
        let from = shot.from;
        let mut goal = shot.to;
        let distance = from.distance(goal).max(1.0);
        let ahead = (goal - from) / distance;
        let mut velocity = Vec3::ZERO;
        let mut seconds = distance / def.speed.max(1.0);
        match def.flight {
            Flight::Missile | Flight::Torpedo => {
                let carried = vec3(f.carried.x, 0.0, f.carried.y);
                velocity = match def.launch {
                    Launch::Direct => ahead * def.speed * 0.35 + carried,
                    Launch::Vertical => Vec3::Y * CLIMB + ahead * CLIMB * 0.12,
                    Launch::Drop => carried * 0.55,
                };
                seconds = 2.0 * def.range / def.speed;
            }
            Flight::Bomb if def.pass != Pass::Glide => {
                seconds = ((from.y - goal.y).max(1.0) / 45.0).sqrt() * 2.0;
            }
            Flight::Ballistic => seconds = distance / def.speed + 12.0,
            _ => {}
        }
        if !steers(shot.weapon) {
            // Aims at where the target will be, and misses a little; more in length than in width.
            let lead = f.leads * seconds.min(3.0);
            let far = distance * def.spread * (1.0 - STEADIER * f32::from(f.rank));
            let along = ahead.xz().normalize_or(Vec2::X);
            let miss = along.perp() * (self.roll() * 2.0 - 1.0) * far
                + along * (self.roll() * 2.0 - 1.0) * far * 0.35;
            let place = goal.xz() + lead + miss;
            goal = vec3(place.x, land.terrain.top(place), place.y);
        }
        let number = self.next_number();
        self.all.push(Round {
            at: from,
            last: from,
            velocity,
            from,
            goal,
            target: f.target,
            number,
            guards: f.target.is_none() && def.flight == Flight::Missile,
            prey: f.missile,
            weapon: shot.weapon,
            ammo: f.ammo,
            part: false,
            astray: false,
            tried: false,
            health: if def.flight == Flight::Ballistic {
                ICBM_HEALTH
            } else {
                HEALTH
            },
            owner: shot.owner,
            age: 0,
            life: (seconds / DT).ceil().clamp(2.0, 12000.0) as u16,
            by: f.by,
            end: End::None,
            power: f.power,
            guided: f.guided,
        });
    }

    /// Sends a rocket straight up. It is in the list until whoever has sent it takes it out.
    pub fn lift_off(&mut self, from: Vec3, owner: u8, by: Entity) -> u32 {
        self.throw(Weapon::SpaceRocket, from, from, u16::MAX, (owner, by))
    }

    /// A warhead that a satellite lets go of comes down exactly there.
    pub fn release(&mut self, from: Vec3, goal: Vec3, owner: u8, by: Entity) {
        let seconds = orbital::descent(from.xz().distance(goal.xz()));
        let life = (seconds / DT).ceil() as u16;
        self.throw(Weapon::Icbm, from, goal, life, (owner, by));
    }

    fn throw(
        &mut self,
        weapon: Weapon,
        from: Vec3,
        goal: Vec3,
        life: u16,
        (owner, by): (u8, Entity),
    ) -> u32 {
        let number = self.next_number();
        self.all.push(Round {
            at: from,
            last: from,
            velocity: Vec3::ZERO,
            from,
            goal,
            target: None,
            number,
            guards: false,
            prey: None,
            weapon,
            ammo: Ammo::Usual,
            part: false,
            astray: false,
            tried: false,
            health: ICBM_HEALTH,
            owner,
            age: 0,
            life,
            by,
            end: End::None,
            power: 1.0,
            guided: 0.0,
        });
        number
    }

    /// Where the round with this number is, if it still flies.
    pub fn place(&self, number: u32) -> Option<Vec3> {
        let i = self.all.binary_search_by_key(&number, |r| r.number).ok()?;
        Some(self.all[i].at)
    }

    /// Takes it out of the list.
    pub fn take(&mut self, number: u32) -> Option<Round> {
        let i = self.all.binary_search_by_key(&number, |r| r.number).ok()?;
        Some(self.all.remove(i))
    }

    /// A cluster shell that has arrived becomes many small ones around that place.
    fn split(&mut self, land: &Land, shell: &Round) {
        let from = shell.at + Vec3::Y * PARTS_HEIGHT;
        let phase = (shell.number % 64) as f32 * 0.1;
        for n in 0..PARTS {
            let far = 0.45 + 0.55 * ((n * 37 + shell.number) & 7) as f32 / 7.0;
            let angle = phase + n as f32 * std::f32::consts::TAU / PARTS as f32;
            let p = shell.at.xz() + same::from_angle(angle) * far * PARTS_SPREAD;
            let goal = vec3(p.x, land.terrain.top(p), p.y);
            let number = self.next_number();
            self.all.push(Round {
                at: from,
                last: from,
                from,
                goal,
                number,
                part: true,
                age: 0,
                life: (from.distance(goal) / PARTS_SPEED / DT).ceil() as u16,
                end: End::None,
                ..*shell
            });
        }
    }
}

/// What a round needs to know of its target.
struct Seen<'a> {
    entities: &'a Entities,
    all: &'a [Entity],
    places: &'a [Pos],
    before: &'a [Prev],
    height: &'a [Height],
    units: &'a [Unit],
    sight: &'a Sight,
    land: &'a Land,
    threats: &'a Threats,
}

struct Mark {
    at: Vec3,
    velocity: Vec3,
    radius: f32,
    index: usize,
    armor: Armor,
    owner: u8,
}

impl Seen<'_> {
    /// Row of a unit, if it is there and not aboard another one.
    fn row(&self, id: Entity) -> Option<usize> {
        row_of(self.entities, self.all, id)
    }

    fn mark(&self, target: Target, from: Vec2) -> Option<Mark> {
        match target {
            Target::Unit(id) => {
                let row = self.row(id)?;
                let (p, Unit { kind, owner }) = (self.places[row].0, self.units[row]);
                let y = self.land.terrain.top(p) + self.height[row].now + half_height(kind);
                let v = (p - self.before[row].0) / DT;
                let climb = (self.height[row].now - self.height[row].last) / DT;
                Some(Mark {
                    at: vec3(p.x, y, p.y),
                    velocity: vec3(v.x, climb, v.y),
                    radius: kind.def().radius,
                    index: row,
                    armor: kind.def().armor,
                    owner,
                })
            }
            Target::Building(id) => {
                let index = self.sight.standing.iter().position(|b| b.id == id)?;
                let b = &self.sight.standing[index];
                let near = b.near(from);
                let y = self.land.terrain.top(b.frame.at) + b.kind.def().roof * 0.5;
                Some(Mark {
                    at: vec3(near.x, y, near.y),
                    velocity: Vec3::ZERO,
                    radius: 0.0,
                    index,
                    armor: Armor::Structure,
                    owner: b.owner,
                })
            }
        }
    }
}

/// Moves all rounds by one tick.
pub fn fly(
    mut rounds: ResMut<Rounds>,
    sight: Res<Sight>,
    land: Res<Land>,
    relations: Res<Relations>,
    threats: Res<Threats>,
    mut events: ResMut<Events>,
    entities: &Entities,
    units: Query<(Entity, &Pos, &Prev, &Height, &Unit)>,
) {
    if rounds.all.is_empty() {
        return;
    }
    let columns = units.contiguous_iter().unwrap().next();
    let (all, places, before, height, kinds): (&[_], &[_], &[_], &[_], &[_]) =
        columns.unwrap_or((&[], &[], &[], &[], &[]));
    let seen = Seen {
        entities,
        all,
        places,
        before,
        height,
        units: kinds,
        sight: &sight,
        land: &land,
        threats: &threats,
    };
    rounds.all.par_iter_mut().with_min_len(64).for_each(|r| {
        if r.end != End::None {
            return;
        }
        r.last = r.at;
        r.age += 1;
        let hit = if steers(r.weapon) {
            r.steer(&seen)
        } else {
            r.fall();
            None
        };
        if r.end != End::Burst || r.guards || r.astray || r.splits() {
            return;
        }
        let def = r.def();
        let enemies = relations.enemies(r.owner);
        if let Some(mark) = &hit
            && let Some(target) = r.target
            // They may have made peace while it was flying.
            && enemies >> mark.owner & 1 != 0
        {
            let damage = def.damage * r.power * def.warhead.against(mark.armor);
            sight.hit(target, mark.index, (damage * HEALTH_UNIT) as i32, r.by);
        }
        let blast = def.blast();
        if blast > 0.0 {
            // The target of a direct hit has had its share.
            let spared = hit.and(r.target);
            blow_up(&sight, r, blast, enemies, spared, &seen);
        }
    });
    // Few of them do anything but fly on.
    let mut over: Vec<Round> = Vec::new();
    for i in 0..rounds.all.len() {
        if rounds.all[i].end != End::Burst {
            continue;
        }
        let r = rounds.all[i];
        if let Some(missile) = r.prey.and_then(|n| rounds.find(n))
            && missile.end == End::None
        {
            missile.shoot_down();
        }
        // Nothing else that flies survives an atomic explosion.
        if r.weapon == Weapon::Icbm {
            let near = |o: &&mut Round| o.end == End::None && o.at.distance(r.at) < r.def().blast();
            for other in rounds.all.iter_mut().filter(near) {
                other.end = End::Fizzled;
            }
        }
    }
    for r in &rounds.all {
        let shot = r.end == End::Shot;
        if shot && r.weapon == Weapon::Icbm {
            blow_up(
                &sight,
                r,
                r.def().blast(),
                relations.enemies(r.owner),
                None,
                &seen,
            );
        }
        if r.end == End::Burst && r.splits() {
            over.push(*r);
        } else if (r.end == End::Burst && !r.guards) || shot {
            events.bursts.push(Burst {
                at: r.at,
                weapon: r.weapon,
                ammo: r.ammo,
                shot_down: r.astray || (shot && r.weapon != Weapon::Icbm),
            });
        }
    }
    rounds.all.retain(|r| r.end == End::None);
    for shell in &over {
        rounds.split(&land, shell);
    }
}

impl Round {
    pub fn def(&self) -> &'static WeaponDef {
        self.weapon.with(self.ammo)
    }

    /// Somebody may want to shoot it down.
    pub fn is_threat(&self) -> bool {
        let flight = self.weapon.def().flight;
        !self.guards && !self.astray && matches!(flight, Flight::Missile | Flight::Ballistic)
    }

    /// Large and slow enough to be shot down. The small ones for infantry and between aircraft are not.
    pub fn is_target(&self) -> bool {
        let small = matches!(
            self.weapon,
            Weapon::AntiTank | Weapon::Manpads | Weapon::AirToAir
        );
        !small && self.is_threat()
    }

    pub fn shoot_down(&mut self) {
        self.end = End::Shot;
    }

    /// Makes it fly to this place, where it does no harm.
    pub fn mislead(&mut self, to: Vec3) {
        self.target = None;
        self.goal = to;
        self.astray = true;
    }

    fn splits(&self) -> bool {
        !self.part && self.def().warhead == Warhead::Cluster
    }

    /// Along the arc from its start to its goal.
    fn fall(&mut self) {
        if self.weapon == Weapon::SpaceRocket {
            let y = self.from.y + orbital::climbed(f32::from(self.age) * DT);
            self.at.y = y.min(ALTITUDE);
            return;
        }
        let def = self.weapon.def();
        let sinks = if def.flight == Flight::DepthCharge {
            (SINK / DT) as u16
        } else {
            0
        };
        let t = (f32::from(self.age) / f32::from(self.life)).min(1.0);
        let distance = self.from.xz().distance(self.goal.xz());
        let flat = self.from.xz().lerp(self.goal.xz(), t);
        let y = match def.flight {
            Flight::Bomb if def.pass != Pass::Glide => {
                self.from.y + (self.goal.y - self.from.y) * t * t
            }
            Flight::Ballistic if self.from.y >= ALTITUDE => {
                let left = f32::from(self.life.saturating_sub(self.age)) * DT;
                self.goal.y + (self.from.y - self.goal.y) * orbital::fallen(left)
            }
            Flight::Ballistic => {
                let apex = (3000.0 + 0.3 * distance).min(APEX);
                self.from.y.lerp(self.goal.y, t) + 4.0 * apex * t * (1.0 - t)
            }
            _ if self.part => self.from.y.lerp(self.goal.y, t),
            _ => {
                self.from.y.lerp(self.goal.y, t) + 4.0 * arc(self.weapon) * distance * t * (1.0 - t)
            }
        };
        self.at = vec3(flat.x, y, flat.y);
        if self.age >= self.life + sinks {
            self.end = End::Burst;
        } else if self.age > self.life {
            self.at.y -= f32::from(self.age - self.life) * DT * 10.0;
        }
    }

    /// Turns towards its target as fast as it can, and tells what it has hit.
    fn steer(&mut self, seen: &Seen) -> Option<Mark> {
        let def = self.weapon.def();
        let mark = self.target.and_then(|t| seen.mark(t, self.at.xz()));
        if let Some(mark) = &mark {
            self.goal = mark.at;
        } else {
            self.target = None;
        }
        // An interceptor only looks after its missile.
        let prey = self.prey.and_then(|n| seen.threats.find(n));
        if let Some(prey) = prey {
            self.goal = prey.at;
        }
        let distance = self.at.distance(self.goal);
        let climbs = def.launch == Launch::Vertical && self.age <= CLIMB_TICKS;
        let falls = def.launch == Launch::Drop && self.age <= FALL_TICKS;
        if falls {
            self.velocity.y -= FALL * DT;
        } else if !climbs {
            let speed = (self.velocity.length() + def.push.max(def.speed) * DT).min(def.speed);
            let lead = match (&mark, prey) {
                (Some(mark), _) => mark.velocity * (distance / def.speed).min(3.0),
                (_, Some(prey)) => {
                    // They fly towards each other, mostly.
                    let way = (prey.at - self.at).normalize_or_zero();
                    let closing = (def.speed - prey.velocity.dot(way)).max(def.speed * 0.3);
                    prey.velocity * (distance / closing).min(3.0)
                }
                _ => Vec3::ZERO,
            };
            let mut to = self.goal + lead;
            let away = self.at.xz().distance(to.xz());
            let keeps = match self.weapon {
                Weapon::Cruise | Weapon::StrikeDrone => Some((CRUISE, 300.0)),
                Weapon::AntiShip => Some((SKIM, 200.0)),
                _ => None,
            };
            if let Some((height, dive)) = keeps
                && away > dive
            {
                // Low over the land, looking a little ahead, until it is close.
                let way = (to.xz() - self.at.xz()) / away;
                let ground = |far: f32| seen.land.terrain.top(self.at.xz() + way * far);
                let ground = ground(0.0)
                    .max(ground(speed * 0.6))
                    .max(ground(speed * 1.2));
                let near = self.at.xz() + way * speed.min(away);
                to = vec3(near.x, ground + height, near.y);
            }
            if def.flight == Flight::Torpedo {
                to.y = -1.0;
                self.at.y = self.at.y.min(-1.0);
            }
            let ahead = self.velocity.normalize_or(Vec3::Y);
            let wish = (to - self.at).normalize_or(ahead);
            // Steers better the slower it is, so that it does not circle its target.
            let most = def.turn * (1.0 + self.guided) * DT * (1.0 + 1.0 - speed / def.speed);
            let angle = ahead.angle_between(wish);
            let way = if angle <= most {
                wish
            } else {
                ahead.lerp(wish, most / angle).normalize_or(wish)
            };
            self.velocity = way * speed;
        }
        let from = self.at;
        let step = self.velocity * DT;
        self.at += step;
        if let Some(prey) = prey {
            // It comes so close within this tick that its splinters reach the missile.
            let way = step - prey.velocity * DT;
            let gap = prey.at - from;
            let share = (gap.dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
            if (gap - way * share).length() < HIT * 2.0 {
                self.at = from + step * share;
                self.end = End::Burst;
                return None;
            }
        } else if let Some(mark) = mark {
            // Its closest point to the target within this tick, as that moves on, too.
            let way = step - mark.velocity * DT;
            let gap = mark.at - from;
            let share = (gap.dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
            if (gap - way * share).length() < HIT.min(def.speed * DT) + mark.radius {
                self.at = from + step * share;
                self.end = End::Burst;
                return Some(mark);
            }
        } else if distance < def.speed * DT * 1.5 {
            self.end = End::Burst;
        }
        let ground = if def.flight == Flight::Torpedo {
            // It runs aground where the water ends.
            if seen.land.terrain.height(self.at.xz()) > AGROUND {
                self.end = End::Fizzled;
            }
            f32::MIN
        } else {
            seen.land.terrain.top(self.at.xz())
        };
        if self.at.y < ground && !climbs {
            self.at.y = ground;
            self.end = End::Burst;
        } else if self.age >= self.life {
            self.end = End::Fizzled;
        }
        None
    }
}

/// A torpedo stops where the ground is higher than this.
const AGROUND: f32 = -0.5;

/// Whether there is water for a torpedo all the way.
pub(super) fn swims(terrain: &Terrain, from: Vec2, to: Vec2) -> bool {
    const STRIDE: f32 = 12.0;
    let steps = (from.distance(to) / STRIDE).ceil();
    let mut way = (1..steps as u32).map(|i| from.lerp(to, i as f32 / steps));
    way.all(|p| terrain.height(p) <= AGROUND)
}

/// Harms all `enemies` around the round, less towards the edge.
fn blow_up(
    sight: &Sight,
    round: &Round,
    radius: f32,
    enemies: Owners,
    spared: Option<Target>,
    seen: &Seen,
) {
    let (def, at, p) = (round.def(), round.at, round.at.xz());
    if radius == 0.0 || def.damage == 0.0 {
        return;
    }
    let full = if round.part {
        (def.damage / PARTS as f32).max(1.0)
    } else {
        def.damage
    };
    let full = full * round.power;
    let effect = def.warhead.effect();
    let nuclear = def.warhead == Warhead::Nuclear;
    let share = |distance: f32| {
        if !nuclear {
            1.0 - (1.0 - EDGE) * distance / radius
        } else if distance > radius * 0.5 {
            0.5
        } else {
            1.0
        }
    };
    let layers = if def.flight == Flight::DepthCharge {
        layer::SUBMERGED
    } else if nuclear {
        layer::AIR | layer::GROUND | layer::SURFACE
    } else if at.y > seen.land.terrain.top(p) + 30.0 {
        layer::AIR
    } else {
        layer::GROUND | layer::SURFACE
    };
    let spared_row = spared.and_then(|t| match t {
        Target::Unit(id) => seen.row(id),
        Target::Building(_) => None,
    });
    sight.around(p, radius, enemies, layers, |spot| {
        let row = spot.row as usize;
        if spared_row == Some(row) {
            return;
        }
        let mut distance = spot.at.distance(p);
        if nuclear {
            // It may be far above them, or they above it.
            let y = seen.land.terrain.top(spot.at) + seen.height[row].now;
            distance = distance.same_hypot(y - at.y);
            if distance > radius {
                return;
            }
        }
        let damage = full * effect[spot.armor as usize] * share(distance);
        sight.damage[row].fetch_add((damage * HEALTH_UNIT) as i32, Relaxed);
        sight.blame(row, round.by);
    });
    if layers & layer::GROUND != 0 && sight.any_built(p, radius, enemies) {
        for (i, b) in sight.standing.iter().enumerate() {
            let mut distance = b.near(p).distance(p);
            if nuclear {
                distance = distance.same_hypot(at.y - seen.land.terrain.top(b.frame.at));
            }
            if enemies >> b.owner & 1 != 0
                && distance < radius
                && spared != Some(Target::Building(b.id))
            {
                let hit = full * effect[Armor::Structure as usize] * share(distance);
                let hit = (hit * HEALTH_UNIT) as i32;
                sight.hit(Target::Building(b.id), i, hit, round.by);
            }
        }
    }
}

/// A round as the picture needs it.
#[derive(Clone, Copy)]
pub struct RoundView {
    pub number: u32,
    pub last: Vec3,
    pub at: Vec3,
    pub weapon: Weapon,
    pub owner: u8,
    /// Where an ICBM comes down, and in how many seconds.
    pub goal: Vec2,
    pub left: f32,
}

impl From<&Round> for RoundView {
    fn from(r: &Round) -> Self {
        Self {
            number: r.number,
            last: r.last,
            at: r.at,
            weapon: r.weapon,
            owner: r.owner,
            goal: r.goal.xz(),
            left: seconds_left(r.age, r.life),
        }
    }
}
