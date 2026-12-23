//! Everything that needs time to get to its target: shells and rockets on their arc, missiles that steer,
//! bombs, torpedoes and depth charges. Ports `ProjectileStore`, `MissileOps` and `ProjectileSystem`.
//! They are records of a list, not entities.

use super::fight::{Fired, half_height};
use super::sight::Sight;
use super::units::DT;
use super::weapons::{Armor, Flight, Launch, Pass, Warhead, Weapon, layer};
use super::{Burst, Events, HEALTH_UNIT, Height, Land, Pos, Prev, Relations, Unit};
use bevy::ecs::entity::Entities;
use bevy::math::{Vec2, Vec3, Vec3Swizzles, vec2, vec3};
use bevy::prelude::*;
use rayon::prelude::*;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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

#[derive(Clone, Copy)]
pub struct Round {
    pub at: Vec3,
    pub last: Vec3,
    velocity: Vec3,
    from: Vec3,
    /// Where it is going: the target as long as there is one.
    pub goal: Vec3,
    pub target: Option<Target>,
    pub weapon: Weapon,
    pub owner: u8,
    /// Ticks since the launch, and those until it is over.
    pub age: u16,
    pub life: u16,
    pub by: Entity,
    end: End,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    None,
    /// Went off, or came to nothing.
    Burst,
    Fizzled,
}

#[derive(Resource, Default)]
pub struct Rounds {
    pub all: Vec<Round>,
    /// Weapons that have gone off in this tick.
    pub fired: Vec<Fired>,
    dice: u32,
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

impl Rounds {
    fn roll(&mut self) -> f32 {
        self.dice = self.dice.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.dice >> 8) as f32 / (1 << 24) as f32
    }

    /// Makes rounds of the weapons that have gone off and do not hit at once.
    pub fn launch(&mut self, land: &Land) {
        let fired = std::mem::take(&mut self.fired);
        for f in &fired {
            if f.shot.weapon.def().flight != Flight::Instant {
                self.start(land, f);
            }
        }
        self.fired = fired;
    }

    pub fn start(&mut self, land: &Land, f: &Fired) {
        let shot = &f.shot;
        let def = shot.weapon.def();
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
            let far = distance * def.spread;
            let along = ahead.xz().normalize_or(Vec2::X);
            let miss = along.perp() * (self.roll() * 2.0 - 1.0) * far
                + along * (self.roll() * 2.0 - 1.0) * far * 0.35;
            let place = goal.xz() + lead + miss;
            goal = vec3(place.x, land.terrain.top(place), place.y);
        }
        self.all.push(Round {
            at: from,
            last: from,
            velocity,
            from,
            goal,
            target: Some(f.target),
            weapon: shot.weapon,
            owner: shot.owner,
            age: 0,
            life: (seconds / DT).ceil().clamp(2.0, 12000.0) as u16,
            by: f.by,
            end: End::None,
        });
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
}

struct Mark {
    at: Vec3,
    velocity: Vec3,
    radius: f32,
    index: usize,
    armor: Armor,
}

impl Seen<'_> {
    /// Row of a unit, if it is there and not aboard another one.
    fn row(&self, id: Entity) -> Option<usize> {
        let row = self.entities.get_spawned(id).ok()?.table_row.index();
        (self.all.get(row) == Some(&id)).then_some(row)
    }

    fn mark(&self, target: Target, from: Vec2) -> Option<Mark> {
        match target {
            Target::Unit(id) => {
                let row = self.row(id)?;
                let (p, kind) = (self.places[row].0, self.units[row].kind);
                let y = self.land.terrain.top(p) + self.height[row].now + half_height(kind);
                let v = (p - self.before[row].0) / DT;
                let climb = (self.height[row].now - self.height[row].last) / DT;
                Some(Mark {
                    at: vec3(p.x, y, p.y),
                    velocity: vec3(v.x, climb, v.y),
                    radius: kind.def().radius,
                    index: row,
                    armor: kind.def().armor,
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
    };
    rounds.all.par_iter_mut().with_min_len(64).for_each(|r| {
        r.last = r.at;
        r.age += 1;
        let hit = if steers(r.weapon) {
            r.steer(&seen)
        } else {
            r.fall();
            None
        };
        if r.end != End::Burst {
            return;
        }
        let def = r.weapon.def();
        let enemies = relations.enemies(r.owner);
        if let Some(mark) = &hit
            && let Some(target) = r.target
        {
            let damage = def.damage * def.warhead.against(mark.armor);
            sight.hit(target, mark.index, (damage * HEALTH_UNIT) as i32, r.by);
        }
        let blast = def.blast();
        if blast > 0.0 {
            // The target of a direct hit has had its share.
            let spared = hit.and(r.target);
            blow_up(&sight, r.at, blast, r.weapon, enemies, r.by, spared, &seen);
        }
    });
    for r in &rounds.all {
        if r.end == End::Burst {
            events.bursts.push(Burst {
                at: r.at,
                weapon: r.weapon,
            });
        }
    }
    rounds.all.retain(|r| r.end == End::None);
}

impl Round {
    /// Along the arc from its start to its goal.
    fn fall(&mut self) {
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
            Flight::Ballistic => {
                let apex = (3000.0 + 0.3 * distance).min(APEX);
                self.from.y.lerp(self.goal.y, t) + 4.0 * apex * t * (1.0 - t)
            }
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
        let distance = self.at.distance(self.goal);
        let climbs = def.launch == Launch::Vertical && self.age <= CLIMB_TICKS;
        let falls = def.launch == Launch::Drop && self.age <= FALL_TICKS;
        if falls {
            self.velocity.y -= FALL * DT;
        } else if !climbs {
            let speed = (self.velocity.length() + def.push.max(def.speed) * DT).min(def.speed);
            let lead = mark
                .as_ref()
                .map_or(Vec3::ZERO, |m| m.velocity * (distance / def.speed).min(3.0));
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
            let most = def.turn * DT * (1.0 + 1.0 - speed / def.speed);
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
        if let Some(mark) = mark {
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
            if seen.land.terrain.height(self.at.xz()) > -0.5 {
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

/// Harms all `enemies` around `at`, less towards the edge.
#[expect(clippy::too_many_arguments)]
fn blow_up(
    sight: &Sight,
    at: Vec3,
    radius: f32,
    weapon: Weapon,
    enemies: u8,
    by: Entity,
    spared: Option<Target>,
    seen: &Seen,
) {
    let def = weapon.def();
    let p = vec2(at.x, at.z);
    let effect = def.warhead.effect();
    let share = |distance: f32| {
        if def.warhead == Warhead::Nuclear {
            if distance > radius * 0.5 { 0.5 } else { 1.0 }
        } else {
            1.0 - (1.0 - EDGE) * distance / radius
        }
    };
    let layers = if def.flight == Flight::DepthCharge {
        layer::SUBMERGED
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
        if spared_row == Some(spot.row as usize) {
            return;
        }
        let damage = def.damage * effect[spot.armor as usize] * share(spot.at.distance(p));
        sight.damage[spot.row as usize].fetch_add((damage * HEALTH_UNIT) as i32, Relaxed);
        sight.blame(spot.row as usize, by);
    });
    if layers & layer::GROUND != 0 && sight.any_built(p, radius, enemies) {
        for (b, damage) in sight.standing.iter().zip(&sight.building_damage) {
            let distance = b.near(p).distance(p);
            if enemies >> b.owner & 1 != 0
                && distance < radius
                && spared != Some(Target::Building(b.id))
            {
                let hit = def.damage * effect[Armor::Structure as usize] * share(distance);
                damage.fetch_add((hit * HEALTH_UNIT) as i32, Relaxed);
            }
        }
    }
}

/// A round as the picture needs it.
#[derive(Clone, Copy)]
pub struct RoundView {
    pub last: Vec3,
    pub at: Vec3,
    pub weapon: Weapon,
    pub owner: u8,
}

impl From<&Round> for RoundView {
    fn from(r: &Round) -> Self {
        Self {
            last: r.last,
            at: r.at,
            weapon: r.weapon,
            owner: r.owner,
        }
    }
}
