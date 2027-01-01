//! How strong units are against each other, worked out from their weapons and their armour.

use super::super::buildings::BuildingKind;
use super::super::units::{Domain, TICKS, UnitDef, UnitKind};
use super::super::weapons::{Armor, Flight, Weapon, layer};
use crate::same::Same;
use std::sync::OnceLock;

const ARMORS: usize = Armor::COUNT;

// These are chosen so that the result says who wins in `lso_bevy bench duel`, which it does for nine of ten pairs.
/// Seconds in which a fight is decided: what a weapon does at once counts for more than what it does all day.
const DECIDES: f32 = 15.0;
/// How many others an explosion of `WIDE` metres usually harms besides the one it was meant for, how that grows with
/// its radius, and how much of the harm is lost with each second in which they can get away.
const CROWD: f32 = 6.0;
const WIDE: f32 = 45.0;
const WIDER: f32 = 1.2;
const LATE: f32 = 0.95;
/// What is left of missiles against units on the ground: several go for the same one, and all but the first are lost.
const ALONE: f32 = 0.45;
/// Seconds in which an aircraft gets to its target and is back with new ammunition.
const SORTIE: f32 = 45.0;
/// Range that counts as the usual one, how much more helps, and what people who cannot run get done with a shorter one.
const USUAL: f32 = 450.0;
const FAR: f32 = 0.23;
const SHORT: f32 = 0.15;
/// Metres per second at which vehicles usually drive, and how much it helps to be faster.
const PACE: f32 = 15.0;
const FASTER: f32 = 0.63;

/// Health of what usually has each armour: more than that is wasted on one of them.
const FULL: [f32; ARMORS] = [1e9, 60.0, 120.0, 180.0, 250.0, 900.0, 300.0, 150.0, 1e9];

/// What something does to each kind of armour in a second, and how much it takes.
#[derive(Clone, Copy, Debug)]
pub struct Punch {
    pub health: f32,
    pub armor: Armor,
    pub bite: [f32; ARMORS],
    /// How much of the bite it owes to its speed.
    faster: f32,
}

/// Where a body with this armour is to be found.
fn layer_of(armor: usize) -> u8 {
    match armor {
        a if a == Armor::Hull as usize => layer::SURFACE,
        a if a == Armor::Pressure as usize => layer::SUBMERGED,
        a if a == Armor::Airframe as usize => layer::AIR,
        _ => layer::GROUND,
    }
}

fn bite(weapon: Weapon, stores: Option<u8>) -> [f32; ARMORS] {
    let mut bite = [0.0; ARMORS];
    let def = weapon.def();
    if weapon.is_manual() || def.reload == 0 {
        return bite;
    }
    // The first shot is there at once.
    let mut often = f32::from(def.salvo) * (1.0 / DECIDES + TICKS / f32::from(def.reload));
    // An aircraft has few rounds and spends most of its time on the way.
    if let Some(stores) = stores {
        often = often.min(f32::from(weapon.rounds(stores)) / SORTIE);
    }
    let reach = (def.range / USUAL).same_powf(FAR);
    let blast = matches!(def.flight, Flight::Shell | Flight::Bomb);
    let missile = def.flight == Flight::Missile;
    let late = if def.speed > 0.0 && def.flight != Flight::Missile {
        1.0 / (1.0 + LATE * def.range.min(USUAL) / def.speed)
    } else {
        1.0
    };
    for (armor, bite) in bite.iter_mut().enumerate() {
        if def.hits & layer_of(armor) != 0 {
            // Houses stand apart.
            let crowd = match blast {
                true if armor != Armor::Structure as usize => {
                    1.0 + CROWD * (def.blast() / WIDE).same_powf(WIDER).min(2.0)
                }
                true if def.blast() > 30.0 => 2.0,
                _ => 1.0,
            };
            let effect = def.warhead.effect()[armor];
            let alone = match layer_of(armor) {
                layer::GROUND if armor != Armor::Structure as usize && missile => ALONE,
                _ => 1.0,
            };
            let harm = (def.damage * effect).min(FULL[armor]) * alone;
            *bite = harm * often * reach * crowd * late;
        }
    }
    bite
}

/// Everybody asks for these all the time, so they are worked out only once for each kind of unit and building.
static UNITS: [OnceLock<Punch>; 2048] = [const { OnceLock::new() }; 2048];
static WALLS: [OnceLock<Punch>; BuildingKind::COUNT] =
    [const { OnceLock::new() }; BuildingKind::COUNT];

impl Punch {
    pub fn of_unit(kind: UnitKind) -> Self {
        let work_out = || Self::of(kind.def());
        let known = UNITS.get(kind.index());
        known.map_or_else(work_out, |known| *known.get_or_init(work_out))
    }

    pub fn of(def: &UnitDef) -> Self {
        let mut all = [0.0; ARMORS];
        let stores = (def.domain == Domain::Air).then(|| def.class.stores());
        for weapon in def.armed() {
            let one = bite(weapon, stores);
            all.iter_mut().zip(one).for_each(|(a, b)| *a += b);
        }
        if def.speed < 5.0 && def.range < 500.0 {
            all.iter_mut().for_each(|b| *b *= SHORT);
        }
        // Whoever is fast chooses where to fight, and does not come one after the other.
        let faster = match def.domain {
            Domain::Land => (def.speed / PACE).same_powf(FASTER),
            _ => 1.0,
        };
        all.iter_mut().for_each(|b| *b *= faster);
        Self {
            health: def.health as f32,
            armor: def.armor,
            bite: all,
            faster,
        }
    }

    pub fn of_building(kind: BuildingKind) -> Self {
        *WALLS[kind as usize].get_or_init(|| Self {
            health: kind.def().health as f32,
            armor: Armor::Structure,
            bite: bite(kind.def().weapon, None),
            faster: 1.0,
        })
    }
}

/// Many of them together.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct Mix {
    pub health: [f32; ARMORS],
    pub bite: [f32; ARMORS],
}

impl Mix {
    /// `share` is how much of it is left, or how much it counts.
    pub fn add(&mut self, punch: &Punch, share: f32) {
        self.health[punch.armor as usize] += punch.health * share;
        for (sum, bite) in self.bite.iter_mut().zip(punch.bite) {
            *sum += bite * share;
        }
    }

    pub fn join(&mut self, other: &Mix, share: f32) {
        for a in 0..ARMORS {
            self.health[a] += other.health[a] * share;
            self.bite[a] += other.bite[a] * share;
        }
    }

    /// These shoot as well, but cannot be shot at.
    pub fn threaten(&mut self, others: &Mix) {
        for a in 0..ARMORS {
            self.bite[a] += others.bite[a];
        }
    }

    pub fn is_empty(&self) -> bool {
        self.health.iter().all(|h| *h <= 0.0)
    }

    /// How much there is of it, whoever it is against: twice as many are twice as strong.
    pub fn strength(&self) -> f32 {
        let health: f32 = self.health.iter().sum();
        let bite: f32 = self.bite.iter().sum();
        (health * bite).sqrt()
    }

    /// Seconds they need to destroy the others, if those stood still. What they cannot hit does not count, but
    /// makes it look worse.
    fn seconds_for(&self, other: &Mix) -> f32 {
        let mut seconds = 0.0;
        for a in 0..ARMORS {
            if other.health[a] > 0.0 {
                seconds += other.health[a] / self.bite[a].max(1.0);
            }
        }
        seconds
    }

    /// The others have nothing that hits any of these, such as guns against aircraft when these are on foot.
    pub fn is_safe_from(&self, other: &Mix) -> bool {
        (0..ARMORS).all(|a| self.health[a] <= 0.0 || other.bite[a] <= 0.0)
    }

    /// How a fight between the two ends: above 1 these win, and with twice as many of the same it is 4.
    pub fn against(&self, other: &Mix) -> f32 {
        if other.is_empty() {
            return 1e6;
        }
        if self.is_empty() {
            return 0.0;
        }
        other.seconds_for(self) / self.seconds_for(other).max(1e-3)
    }
}

/// What money, steel, oil, chips and people are worth.
pub type Rates = [f32; 5];

/// As on the market in quiet times.
pub const USUALLY: Rates = [1.0, 8.0, 9.0, 20.0, 7.0];

/// What a unit costs, with everything it takes.
pub fn price(def: &UnitDef, rates: &Rates) -> f32 {
    let [steel, oil, chips] = def.cost.goods;
    [def.cost.money, steel, oil, chips, def.cost.people]
        .iter()
        .zip(rates)
        .map(|(n, r)| *n as f32 * r)
        .sum()
}

/// How much one gets for the money when one sends this kind against such an enemy: what it does to him times how
/// long it lasts, for the square of its price, as with twice as many of them both get twice as much. In an army of many
/// kinds it does not help to be faster than the others.
pub fn value(kind: UnitKind, enemy: &Mix, price: f32) -> f32 {
    worth(&Punch::of_unit(kind), enemy, price)
}

pub fn worth(punch: &Punch, enemy: &Mix, price: f32) -> f32 {
    let all: f32 = enemy.health.iter().sum();
    if all <= 0.0 {
        return 0.0;
    }
    let does: f32 = (0..ARMORS)
        .map(|a| punch.bite[a] * enemy.health[a] / all)
        .sum();
    let gets = enemy.bite[punch.armor as usize] / enemy.bite.iter().sum::<f32>().max(1.0);
    does / punch.faster * punch.health / (gets + 0.03) / (price * price)
}

#[cfg(test)]
mod tests {
    use super::super::super::units::Chassis;
    use super::*;

    fn many(kind: UnitKind, count: f32) -> Mix {
        let mut mix = Mix::default();
        mix.add(&Punch::of_unit(kind), count);
        mix
    }

    #[test]
    fn numbers_and_armour_decide() {
        let men = many(UnitKind::RIFLEMAN, 40.0);
        let tanks = many(UnitKind::TANK, 10.0);
        assert!((men.against(&men) - 1.0).abs() < 1e-3);
        assert!((many(UnitKind::TANK, 20.0).against(&tanks) - 4.0).abs() < 1e-3);
        assert!(tanks.against(&men) > 10.0, "rifles do nothing to tanks");
        assert_eq!(Mix::default().against(&men), 0.0);
        assert!(men.against(&Mix::default()) > 1e3);
    }

    #[test]
    fn answers_differ() {
        let find = |chassis, role| UnitKind::find(chassis, role).unwrap();
        let worth = |kind: UnitKind, enemy: &Mix| value(kind, enemy, price(kind.def(), &USUALLY));
        let (anti_tank, sniper) = (
            find(Chassis::MediumInfantry, "AT"),
            find(Chassis::MediumInfantry, "Sniper"),
        );
        let tanks = many(UnitKind::TANK, 10.0);
        let men = many(UnitKind::RIFLEMAN, 40.0);
        assert!(worth(anti_tank, &tanks) > 3.0 * worth(sniper, &tanks));
        assert!(worth(sniper, &men) > worth(anti_tank, &men));
        let planes = many(find(Chassis::Jet, "AG"), 5.0);
        let flak = find(Chassis::Tank, "AA");
        assert!(worth(flak, &planes) > worth(UnitKind::TANK, &planes));
    }
}
