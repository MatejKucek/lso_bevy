//! Defence against missiles: which of them can be shot down, and flares, smoke and active protection of whoever
//! they are after. Ports `MissileDefenseSystem` and `FlareSystem`.

use super::Owners;
use super::arms::Arms;
use super::fight::half_height;
use super::rounds::{Round, Rounds, Target, roll};
use super::sight::Sight;
use super::smoke::{self, Smoke};
use super::units::{Chassis, DT, Domain, UnitDef};
use super::weapons::{Flight, Seeker, Weapon, WeaponDef};
use super::{Events, Facing, Height, Land, Pos, Relations, Unit, row_of};
use crate::nav::Nav;
use crate::same;
use bevy::ecs::entity::{Entities, EntityHashMap};
use bevy::math::{IVec2, Vec2, Vec3, Vec3Swizzles, vec3};
use bevy::prelude::*;

/// A missile in the air that is worth shooting at.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Threat {
    pub number: u32,
    pub at: Vec3,
    pub velocity: Vec3,
    pub owner: u8,
    /// Owner of what it is going for, if that is known.
    after: Option<u8>,
    /// An ICBM or a space rocket: how well it can be hit depends on how fast it is.
    pub icbm: bool,
    /// On its way up it is faster than anything one could send after it.
    escapes: bool,
}

/// All of them at the start of the shooting, also sorted into cells of 256 m.
#[derive(Resource, Default, serde::Serialize)]
pub struct Threats {
    /// By number.
    pub all: Vec<Threat>,
    cells: Vec<(u32, u32)>,
    lo: Vec2,
    hi: Vec2,
    owners: Owners,
}

const CELL: f32 = 256.0;

fn cell(p: Vec2) -> IVec2 {
    (p / CELL).as_ivec2().clamp(IVec2::ZERO, IVec2::splat(4095))
}

impl Threats {
    pub fn find(&self, number: u32) -> Option<&Threat> {
        let i = self.all.binary_search_by_key(&number, |t| t.number).ok()?;
        Some(&self.all[i])
    }

    /// The missile of `enemies` that is most dangerous for `owner`: one that is after him before others, then the
    /// nearest.
    pub fn worst(
        &self,
        from: Vec3,
        reach: f32,
        enemies: Owners,
        friends: Owners,
    ) -> Option<&Threat> {
        let p = from.xz();
        if self.owners & enemies == 0
            || p.cmplt(self.lo - reach).any()
            || p.cmpgt(self.hi + reach).any()
        {
            return None;
        }
        let (lo, hi) = (cell(p - reach), cell(p + reach));
        let mut best: Option<(bool, f32, &Threat)> = None;
        for y in lo.y..=hi.y {
            let key = |x: i32| (y << 12 | x) as u32;
            let first = self.cells.partition_point(|c| c.0 < key(lo.x));
            let row = self.cells[first..].iter();
            for (_, i) in row.take_while(|c| c.0 <= key(hi.x)) {
                let threat = &self.all[*i as usize];
                let far = threat.at.distance(from);
                let escapes = threat.escapes && threat.velocity.dot(threat.at - from) > 0.0;
                if enemies >> threat.owner & 1 == 0 || far > reach || escapes {
                    continue;
                }
                let elsewhere = threat.after.is_none_or(|o| friends >> o & 1 == 0);
                if best.is_none_or(|b| (elsewhere, far) < (b.0, b.1)) {
                    best = Some((elsewhere, far, threat));
                }
            }
        }
        best.map(|b| b.2)
    }
}

/// Collects them.
pub fn watch(
    mut threats: ResMut<Threats>,
    rounds: Res<Rounds>,
    sight: Res<Sight>,
    entities: &Entities,
    units: Query<(Entity, &Unit)>,
) {
    if rounds.all.is_empty() && threats.all.is_empty() {
        return;
    }
    let threats = &mut *threats;
    threats.all.clear();
    threats.cells.clear();
    threats.owners = 0;
    let (ids, kinds) = units.contiguous_iter().unwrap().next().unwrap_or_default();
    (threats.lo, threats.hi) = (Vec2::MAX, Vec2::MIN);
    // There can be thousands of buildings and hundreds of missiles.
    let at_buildings = |r: &Round| r.is_target() && matches!(r.target, Some(Target::Building(_)));
    let owners: EntityHashMap<u8> = match rounds.all.iter().any(at_buildings) {
        true => sight.standing.iter().map(|b| (b.id, b.owner)).collect(),
        false => EntityHashMap::default(),
    };
    for r in rounds.all.iter().filter(|r| r.is_target()) {
        let after = r.target.and_then(|t| match t {
            Target::Unit(id) => Some(kinds[row_of(entities, ids, id)?].owner),
            Target::Building(id) => owners.get(&id).copied(),
        });
        let p = r.at.xz();
        let c = cell(p);
        let index = threats.all.len() as u32;
        threats.cells.push(((c.y << 12 | c.x) as u32, index));
        threats.owners |= 1 << r.owner;
        (threats.lo, threats.hi) = (threats.lo.min(p), threats.hi.max(p));
        threats.all.push(Threat {
            number: r.number,
            at: r.at,
            velocity: (r.at - r.last) / DT,
            owner: r.owner,
            after,
            icbm: matches!(r.weapon, Weapon::Icbm | Weapon::SpaceRocket),
            escapes: r.weapon == Weapon::Icbm,
        });
    }
    threats.cells.sort_unstable();
}

/// How far a weapon can shoot missiles down: launchers as far as they reach, fast guns half as far.
pub fn screens(def: &WeaponDef, weapon: Weapon, launches: bool) -> Option<f32> {
    use super::weapons::layer::AIR;
    if def.hits & AIR == 0 {
        None
    } else if weapon == Weapon::AntiAir {
        launches.then_some(def.range)
    } else {
        (def.flight == Flight::Instant && def.reload <= 10).then_some(def.range * 0.5)
    }
}

/// Chance that a shot of this weapon at a missile hits. An ICBM is easy while it is slow, and hardly to be hit on its
/// way down.
pub fn catches(def: &WeaponDef, threat: &Threat) -> f32 {
    if threat.icbm {
        let speed = threat.velocity.length();
        return 0.65 - 0.60 * ((speed - 300.0) / 1500.0).clamp(0.0, 1.0);
    }
    match def.flight {
        Flight::Instant => 0.25,
        _ => 0.75,
    }
}

/// What a unit has left against missiles. Times are the ticks at which something is ready again.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Guards {
    flares: u8,
    /// When the last one was refilled.
    refilled: u32,
    flare: u32,
    smoke: u32,
    shield: u32,
}

const FLARES: u8 = 6;
const FLARE_PAUSE: u32 = 25;
const FLARE_REFILL: u32 = 250;
/// Share of the missiles that follow a flare.
const FOOLED: f32 = 0.6;
/// How close a missile has to be for flares and smoke, and for the active protection.
const ALARM: f32 = 160.0;
const SHIELD: f32 = 60.0;
const SHIELD_PAUSE: u32 = 400;
const SHAKES_OFF: f32 = 150.0;
const SMOKE_PAUSE: u32 = 600;

impl Default for Guards {
    fn default() -> Self {
        Self {
            flares: FLARES,
            refilled: 0,
            flare: 0,
            smoke: 0,
            shield: 0,
        }
    }
}

impl Guards {
    /// Drops a flare if there is one and it is time for it.
    fn drop_flare(&mut self, tick: u32) -> bool {
        let new = (tick - self.refilled) / FLARE_REFILL;
        self.flares = (u32::from(self.flares) + new).min(u32::from(FLARES)) as u8;
        self.refilled += new * FLARE_REFILL;
        if self.flares == 0 || tick < self.flare {
            return false;
        }
        if self.flares == FLARES {
            self.refilled = tick;
        }
        self.flares -= 1;
        self.flare = tick + FLARE_PAUSE;
        true
    }
}

/// Tanks shoot a missile down just before it hits.
pub fn has_shield(def: &UnitDef) -> bool {
    def.chassis == Chassis::Tank
}

/// Infantry fighting and autonomous vehicles hide in smoke.
pub fn has_smoke(def: &UnitDef) -> bool {
    matches!(def.chassis, Chassis::Ifv | Chassis::Autonomous)
}

/// Whoever a missile is after does something against it.
pub fn dodge(
    nav: Res<Nav>,
    land: Res<Land>,
    entities: &Entities,
    relations: Res<Relations>,
    mut rounds: ResMut<Rounds>,
    mut smoke: ResMut<Smoke>,
    mut events: ResMut<Events>,
    mut units: Query<(Entity, &Pos, &Height, &Unit, &Facing, &mut Arms)>,
) {
    if rounds.all.is_empty() {
        return;
    }
    let Some((ids, at, height, unit, facing, mut arms)) =
        units.contiguous_iter_mut().unwrap().next()
    else {
        return;
    };
    let arms = arms.bypass_change_detection();
    let tick = nav.tick;
    let Rounds { all, dice, .. } = &mut *rounds;
    for r in all.iter_mut() {
        let Some(Target::Unit(id)) = r.target else {
            continue;
        };
        if !r.is_threat() {
            continue;
        }
        let Some(row) = row_of(entities, ids, id) else {
            continue;
        };
        let def = unit[row].kind.def();
        let seeker = r.weapon.def().seeker;
        let seeks = seeker != Seeker::None;
        let smoky = seeks && !smoke.clouds.is_empty();
        // Experienced pilots shake a missile off now and then.
        let pilot = def.domain == Domain::Air && arms[row].skill > 0 && !r.tried;
        if !(smoky || pilot || def.flares || has_shield(def) || has_smoke(def))
            || relations.enemies(r.owner) >> unit[row].owner & 1 == 0
        {
            continue;
        }
        let p = at[row].0;
        let y = land.terrain.top(p) + height[row].now + half_height(unit[row].kind);
        let here = vec3(p.x, y, p.y);
        let far = r.at.distance(here);
        let astern = same::from_angle(facing[row].body) * -40.0;
        let astern = here + vec3(astern.x, -10.0, astern.y);
        let evades = arms[row].evades(true);
        let guards = &mut arms[row].guards;
        if pilot && far <= SHAKES_OFF {
            r.tried = true;
            if roll(dice) < evades {
                r.mislead(astern);
                continue;
            }
        }
        if has_shield(def) && far <= SHIELD && tick >= guards.shield {
            guards.shield = tick + SHIELD_PAUSE;
            r.shoot_down();
        } else if smoky && smoke.blocks(r.at.xz(), p) {
            r.mislead(here);
        } else if seeks && has_smoke(def) && far <= ALARM && tick >= guards.smoke {
            guards.smoke = tick + SMOKE_PAUSE;
            smoke.add(p, smoke::DISCHARGER, tick);
            r.mislead(here);
        } else if seeker == Seeker::Heat && def.flares && far <= ALARM {
            if guards.drop_flare(tick) {
                events.flares.push(astern);
            } else if guards.flare != tick + FLARE_PAUSE {
                continue;
            }
            if roll(dice) < FOOLED {
                r.mislead(astern);
            }
        }
    }
}
