//! What all this research comes to: numbers that others are multiplied with, for each owner and class of units
//! (`PlayerMods`). They are made anew when somebody has finished something, and read by the systems of the battle
//! behind one question, `any`.

use super::super::buildings::BuildingKind;
use super::super::units::UnitKind;
use super::super::works::territory::Territory;
use super::super::{HEALTH_UNIT, Health, OWNERS, Unit};
use super::Nation;
use super::perks::{Effect, OF_UNITS, Perk, Regime, STATS, Stat, Whom};
use bevy::ecs::system::SystemParam;
use bevy::math::Vec2;
use bevy::prelude::*;

/// Classes of units.
const CLASSES: usize = 19;
/// Nothing gets smaller than this, and nobody can hide better than that.
const LEAST: f32 = 0.10;
const HIDDEN: f32 = 0.90;

/// How much better or worse than usual a unit is.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub struct Skill {
    pub speed: f32,
    pub damage: f32,
    pub range: f32,
    pub rate: f32,
    pub health: f32,
    pub vision: f32,
    /// 0 to 1; everything else is a factor.
    pub stealth: f32,
}

/// Neither better nor worse.
pub static USUAL: Skill = Skill {
    speed: 1.0,
    damage: 1.0,
    range: 1.0,
    rate: 1.0,
    health: 1.0,
    vision: 1.0,
    stealth: 0.0,
};

#[derive(Resource, Clone, serde::Serialize)]
pub struct Powers {
    /// Somebody has researched something. As long as nobody has, nothing else is asked.
    pub any: bool,
    /// Somebody has a regime, hides, or repairs in the field.
    home: bool,
    pub stealth: bool,
    pub repair: bool,
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    units: [[Skill; CLASSES]; OWNERS],
    /// The same on the owner's land.
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    at_home: [[Skill; CLASSES]; OWNERS],
    /// By `Stat`: factors, or shares where the usual is nothing.
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    nation: [[f32; STATS]; OWNERS],
}

impl Default for Powers {
    fn default() -> Self {
        Self {
            any: false,
            home: false,
            stealth: false,
            repair: false,
            units: [[USUAL; CLASSES]; OWNERS],
            at_home: [[USUAL; CLASSES]; OWNERS],
            nation: [plain(); OWNERS],
        }
    }
}

/// Stats that are shares and not factors.
fn is_share(stat: usize) -> bool {
    [Stat::Stealth, Stat::Detection, Stat::Guidance, Stat::Repair]
        .iter()
        .any(|s| *s as usize == stat)
}

fn plain() -> [f32; STATS] {
    std::array::from_fn(|stat| if is_share(stat) { 0.0 } else { 1.0 })
}

/// Sums of the effects on each class, and on the nation.
struct Sums {
    units: [[f32; OF_UNITS]; CLASSES],
    nation: [f32; STATS],
}

impl Sums {
    fn add(&mut self, whom: Whom, effect: Effect, share: f32) {
        for (stat, by) in effect {
            let i = *stat as usize;
            if i < OF_UNITS {
                let classes = self.units.iter_mut().enumerate();
                for (_, sums) in classes.filter(|(class, _)| whom.has(*class)) {
                    sums[i] += by * share;
                }
            } else {
                self.nation[i] += by * share;
            }
        }
    }

    fn skill(&self, class: usize, more: &[f32; OF_UNITS]) -> Skill {
        let sum = |stat: Stat| self.units[class][stat as usize] + more[stat as usize];
        let factor = |stat| (1.0 + sum(stat)).max(LEAST);
        Skill {
            speed: factor(Stat::Speed),
            damage: factor(Stat::Damage),
            range: factor(Stat::Range),
            rate: factor(Stat::Rate),
            health: factor(Stat::Health),
            vision: factor(Stat::Vision),
            stealth: sum(Stat::Stealth).clamp(0.0, HIDDEN),
        }
    }
}

impl Powers {
    /// Adds up everything a nation has.
    pub fn renew(&mut self, owner: usize, nation: &Nation) {
        let mut sums = Sums {
            units: [[0.0; OF_UNITS]; CLASSES],
            nation: [0.0; STATS],
        };
        for def in Perk::all().filter(|p| nation.has(*p)).map(Perk::def) {
            sums.add(def.whom, def.effect, 1.0);
        }
        let (regime, share) = nation.regime();
        for (whom, effect) in regime.effects() {
            sums.add(*whom, effect, share);
        }
        let mut more = [0.0; OF_UNITS];
        for (stat, by) in regime.at_home() {
            more[*stat as usize] = by * share;
        }
        for class in 0..CLASSES {
            self.units[owner][class] = sums.skill(class, &[0.0; OF_UNITS]);
            self.at_home[owner][class] = sums.skill(class, &more);
        }
        self.nation[owner] = std::array::from_fn(|stat| {
            if is_share(stat) {
                sums.nation[stat].clamp(0.0, HIDDEN)
            } else {
                (1.0 + sums.nation[stat]).max(LEAST)
            }
        });
        self.any = true;
        self.home |= regime != Regime::Idealism;
        let hides = |s: &Skill| s.stealth > 0.0;
        self.stealth |=
            self.units[owner].iter().any(hides) || self.at_home[owner].iter().any(hides);
        self.repair |= self.of(owner as u8, Stat::Repair) > 0.0;
    }

    /// Something that holds for the whole nation.
    pub fn of(&self, owner: u8, stat: Stat) -> f32 {
        self.nation[owner as usize][stat as usize]
    }

    /// How good a unit is wherever it is.
    pub fn skill(&self, unit: Unit) -> &Skill {
        &self.units[unit.owner as usize][unit.kind.def().class as usize]
    }

    /// Health of a unit of which nothing is missing.
    pub fn health(&self, unit: Unit) -> i32 {
        (unit.kind.def().health as f32 * HEALTH_UNIT * self.skill(unit).health) as i32
    }

    pub fn full(&self, kind: UnitKind, owner: u8) -> Health {
        Health(self.health(Unit { kind, owner }))
    }

    /// The same of a building.
    pub fn walls(&self, kind: BuildingKind, owner: u8) -> i32 {
        (kind.def().health as f32 * HEALTH_UNIT * self.of(owner, Stat::Fort)) as i32
    }

    /// Money and people that something costs this owner.
    pub fn price(&self, owner: u8, money: i32, people: i32) -> (i32, i32) {
        if !self.any {
            return (money, people);
        }
        let by = |n: i32| (n as f32 * self.of(owner, Stat::Cost)).round() as i32;
        (by(money), by(people))
    }
}

/// Ticks for which a unit stays unnoticed when it has been lucky.
const LUCK: u32 = 40;

/// A number from 0 to 1 for this unit, another one every two seconds: below the share that it hides, it is not
/// noticed.
pub fn luck(id: Entity, tick: u32) -> f32 {
    let turn = (tick + id.index_u32() % LUCK) / LUCK;
    let mix = (id.index_u32() ^ turn.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA6B);
    let mix = (mix ^ mix >> 15).wrapping_mul(0xC2B2_AE35);
    (mix >> 8) as f32 / (1 << 24) as f32
}

/// For systems that ask how good units are where they stand.
#[derive(SystemParam)]
pub struct Skills<'w> {
    pub powers: Res<'w, Powers>,
    land: Res<'w, Territory>,
}

impl Skills<'_> {
    /// One question, as long as nobody has researched anything.
    pub fn at(&self, unit: Unit, at: Vec2) -> &Skill {
        let powers = &*self.powers;
        if !powers.any {
            return &USUAL;
        }
        if powers.home && self.land.at(at) == unit.owner {
            return &powers.at_home[unit.owner as usize][unit.kind.def().class as usize];
        }
        powers.skill(unit)
    }

    /// How well a unit hides from this owner. Only worth asking if `powers.stealth`.
    pub fn hidden(&self, unit: Unit, at: Vec2, from: u8) -> f32 {
        (self.at(unit, at).stealth - self.powers.of(from, Stat::Detection)).max(0.0)
    }
}
