//! What can be researched, and the ways a nation can go (`Perks.cs`). Names, prices and numbers are those of the
//! original; what a perk does is told from its numbers, so the words are always right.

use super::super::units::Class;
use bevy::math::{Vec2, vec2};

/// What a perk changes. The first `OF_UNITS` differ from class to class, the others hold for the whole nation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stat {
    Speed,
    Damage,
    Range,
    Rate,
    Health,
    Vision,
    /// Share of the reach of radar and sonar that it takes away, and of the times they do not find it at all.
    Stealth,
    Money,
    People,
    Steel,
    Oil,
    Chips,
    Science,
    /// Money and people for buildings and units.
    Cost,
    /// Of units in factories.
    Time,
    Research,
    /// Takes this much off the stealth of others.
    Detection,
    Haul,
    Fort,
    FortRange,
    Guidance,
    /// Share of the health that comes back in a second.
    Repair,
    Orbital,
}

pub const OF_UNITS: usize = 7;
pub const STATS: usize = 23;

impl Stat {
    pub fn name(self) -> &'static str {
        [
            "speed",
            "damage",
            "range",
            "rate of fire",
            "health",
            "view",
            "stealth",
            "money",
            "people",
            "steel",
            "oil",
            "chips",
            "science",
            "prices",
            "production time",
            "research time",
            "finds hidden units",
            "loads",
            "health of buildings",
            "range of turrets",
            "missiles turn",
            "repair per second",
            "power in orbit",
        ][self as usize]
    }

    /// More of it is worse.
    pub fn is_cost(self) -> bool {
        matches!(self, Stat::Cost | Stat::Time | Stat::Research)
    }
}

/// The units an effect is for: a run of classes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Whom {
    pub name: &'static str,
    first: Class,
    last: Class,
}

impl Whom {
    pub fn has(&self, class: usize) -> bool {
        (self.first as usize..=self.last as usize).contains(&class)
    }
}

const fn whom(name: &'static str, first: Class, last: Class) -> Whom {
    Whom { name, first, last }
}

const ALL: Whom = whom("", Class::Human, Class::DroneShip);
const INFANTRY: Whom = whom("Infantry", Class::Human, Class::Human);
const LIGHT: Whom = whom("Light vehicles", Class::LightVehicle, Class::LightVehicle);
const MEDIUM: Whom = whom(
    "Medium vehicles",
    Class::MediumVehicle,
    Class::MediumVehicle,
);
const HEAVY: Whom = whom("Heavy vehicles", Class::HeavyVehicle, Class::HeavyVehicle);
const VEHICLES: Whom = whom("Vehicles", Class::LightVehicle, Class::HeavyVehicle);
const HELICOPTERS: Whom = whom("Helicopters", Class::Vtol, Class::Vtol);
const FIGHTERS: Whom = whom("Fighters", Class::FighterJet, Class::FighterJet);
const BOMBERS: Whom = whom("Bombers", Class::Bomber, Class::Bomber);
const AIRCRAFT: Whom = whom("Aircraft", Class::Vtol, Class::Bomber);
const CRUISERS: Whom = whom("Cruisers", Class::Cruiser, Class::Cruiser);
const CARRIERS: Whom = whom("Carriers", Class::Carrier, Class::Carrier);
const SUBMARINES: Whom = whom("Submarines", Class::LightSub, Class::HeavySub);
const SHIPS: Whom = whom("Ships", Class::Boat, Class::DroneShip);

pub type Effect = &'static [(Stat, f32)];

/// The middle of the compass and the four ways out of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Regime {
    #[default]
    Idealism,
    Capitalism,
    Communism,
    Dictatorship,
    Anarchy,
}

/// No regime this close to the middle, and all of what it brings this far out.
const MIDDLE: f32 = 0.05;
pub const FULL: f32 = 0.80;

impl Regime {
    pub const ALL: [Self; 5] = [
        Self::Idealism,
        Self::Capitalism,
        Self::Communism,
        Self::Dictatorship,
        Self::Anarchy,
    ];

    /// Where it lies on the compass, y down.
    pub fn way(self) -> Vec2 {
        match self {
            Regime::Idealism => Vec2::ZERO,
            Regime::Capitalism => vec2(-1.0, 0.0),
            Regime::Communism => vec2(1.0, 0.0),
            Regime::Dictatorship => vec2(0.0, -1.0),
            Regime::Anarchy => vec2(0.0, 1.0),
        }
    }

    /// The regime at a place of the compass, and how much of it, 0 to 1.
    pub fn at(lean: Vec2) -> (Self, f32) {
        let far = lean.length();
        if far < MIDDLE {
            return (Regime::Idealism, 0.0);
        }
        let regime = if lean.x.abs() >= lean.y.abs() {
            if lean.x > 0.0 {
                Regime::Communism
            } else {
                Regime::Capitalism
            }
        } else if lean.y < 0.0 {
            Regime::Dictatorship
        } else {
            Regime::Anarchy
        };
        (regime, (far / FULL).min(1.0))
    }

    /// What it brings when it is complete.
    pub fn effects(self) -> &'static [(Whom, Effect)] {
        use Stat::*;
        match self {
            Regime::Idealism => &[],
            Regime::Capitalism => &[
                (
                    ALL,
                    &[
                        (Money, 0.25),
                        (Chips, 0.20),
                        (Science, 0.15),
                        (People, -0.20),
                        (Cost, 0.10),
                        (Range, 0.10),
                    ],
                ),
                (AIRCRAFT, &[(Speed, 0.10), (Damage, 0.10)]),
            ],
            Regime::Communism => &[
                (
                    ALL,
                    &[
                        (People, 0.30),
                        (Steel, 0.20),
                        (Time, -0.15),
                        (Science, -0.15),
                        (Money, -0.15),
                        (Health, 0.10),
                        (Vision, -0.10),
                    ],
                ),
                (SHIPS, &[(Health, 0.10), (Damage, 0.10)]),
            ],
            Regime::Dictatorship => &[
                (
                    ALL,
                    &[
                        (Oil, 0.25),
                        (Cost, -0.10),
                        (Money, -0.15),
                        (Science, -0.10),
                        (Speed, 0.05),
                    ],
                ),
                (VEHICLES, &[(Damage, 0.10), (Health, 0.10)]),
                (AIRCRAFT, &[(Health, 0.10)]),
            ],
            Regime::Anarchy => &[
                (
                    ALL,
                    &[
                        (Money, -0.25),
                        (Steel, -0.15),
                        (Vision, 0.15),
                        (Damage, 0.10),
                        (Health, -0.10),
                    ],
                ),
                (INFANTRY, &[(Speed, 0.10), (Health, 0.15)]),
            ],
        }
    }

    /// What it brings to all units on the nation's own land besides. Never health, which would jump at the border.
    pub fn at_home(self) -> Effect {
        use Stat::*;
        match self {
            Regime::Idealism => &[],
            Regime::Capitalism => &[(Vision, 0.20), (Rate, 0.10)],
            Regime::Communism => &[(Speed, 0.15), (Damage, 0.10)],
            Regime::Dictatorship => &[(Damage, 0.15), (Range, 0.10)],
            Regime::Anarchy => &[(Stealth, 0.50), (Speed, 0.10)],
        }
    }
}

/// Columns of the tree.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lane {
    Economy,
    Industry,
    Science,
    Doctrine,
    Infantry,
    Vehicles,
    Air,
    Navy,
}

impl Lane {
    pub const ALL: [Self; 8] = [
        Self::Economy,
        Self::Industry,
        Self::Science,
        Self::Doctrine,
        Self::Infantry,
        Self::Vehicles,
        Self::Air,
        Self::Navy,
    ];
}

pub struct Def {
    pub name: &'static str,
    /// What it allows, if it is not a number.
    pub allows: &'static str,
    pub regime: Regime,
    pub lane: Lane,
    /// How far down in the tree, 0 to 3.
    pub tier: usize,
    pub after: Option<Perk>,
    /// Of the two only one can be had.
    pub rival: Option<Perk>,
    pub price: f32,
    pub ticks: f32,
    /// How far it moves the nation towards its regime.
    pub push: f32,
    pub whom: Whom,
    pub effect: Effect,
}

/// Something to research, by its number in the table.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct Perk(pub u8);

const PUSH: [f32; 4] = [0.18, 0.14, 0.12, 0.12];
const PRICE: [f32; 4] = [60.0, 150.0, 220.0, 280.0];
/// 25 for each second of the table in the original.
const TICKS: [f32; 4] = [200.0, 300.0, 400.0, 450.0];

const fn step(
    name: &'static str,
    regime: Regime,
    tier: usize,
    after: Option<Perk>,
    lane: Lane,
    whom: Whom,
    effect: Effect,
) -> Def {
    Def {
        name,
        allows: "",
        regime,
        lane,
        tier,
        after,
        rival: None,
        price: PRICE[tier],
        ticks: TICKS[tier],
        push: if matches!(regime, Regime::Idealism) {
            0.0
        } else {
            PUSH[tier]
        },
        whom,
        effect,
    }
}

/// One of two that exclude each other. It is open from the start, and dearer than its neighbours for it.
const fn either(
    name: &'static str,
    regime: Regime,
    tier: usize,
    rival: Perk,
    lane: Lane,
    whom: Whom,
    effect: Effect,
) -> Def {
    let dear = if tier < 3 { tier + 1 } else { 3 };
    Def {
        rival: Some(rival),
        price: PRICE[dear],
        ticks: TICKS[dear],
        ..step(name, regime, tier, None, lane, whom, effect)
    }
}

/// Something with a price of its own that moves the nation nowhere.
const fn open(
    name: &'static str,
    allows: &'static str,
    tier: usize,
    after: Option<Perk>,
    lane: Lane,
    [price, ticks]: [f32; 2],
    effect: Effect,
) -> Def {
    Def {
        allows,
        price,
        ticks,
        ..step(name, Regime::Idealism, tier, after, lane, ALL, effect)
    }
}

impl Perk {
    pub const COUNT: usize = 66;
    pub const FREE_MARKET: Perk = Perk(0);
    pub const CHIP_FOUNDRIES: Perk = Perk(2);
    pub const AUTOMATION: Perk = Perk(3);
    pub const AIR_SUPREMACY: Perk = Perk(5);
    pub const FIVE_YEAR_PLAN: Perk = Perk(7);
    pub const COLLECTIVISM: Perk = Perk(8);
    pub const HEAVY_INDUSTRY: Perk = Perk(9);
    pub const CONSCRIPTION: Perk = Perk(10);
    pub const RED_FLEET: Perk = Perk(12);
    pub const MARTIAL_LAW: Perk = Perk(14);
    pub const WAR_ECONOMY: Perk = Perk(15);
    pub const MOTORIZATION: Perk = Perk(16);
    pub const ARMORED_CORPS: Perk = Perk(17);
    pub const AIR_FORCE: Perk = Perk(18);
    pub const UNDERGROUND: Perk = Perk(21);
    pub const GUERRILLA_CELLS: Perk = Perk(22);
    pub const MILITIA: Perk = Perk(23);
    pub const ORBITAL_PROGRAM: Perk = Perk(28);
    pub const HEAVY_AIRFRAMES: Perk = Perk(29);
    pub const CLOSE_AIR_SUPPORT: Perk = Perk(30);
    pub const STEALTH_AIRFRAMES: Perk = Perk(31);
    pub const STRATEGIC_RECON: Perk = Perk(32);
    pub const QUANTITY: Perk = Perk(33);
    pub const QUALITY: Perk = Perk(34);
    pub const FORTIFICATION: Perk = Perk(62);
    pub const FIELD_REPAIR: Perk = Perk(64);

    pub fn def(self) -> &'static Def {
        &PERKS[self.0 as usize]
    }

    pub fn all() -> impl Iterator<Item = Perk> {
        (0..Self::COUNT as u8).map(Perk)
    }

    pub fn bit(self) -> u128 {
        1 << self.0
    }

    /// Everything that has to come before it, the first first.
    pub fn before(self) -> Vec<Perk> {
        let mut list: Vec<Perk> =
            std::iter::successors(self.def().after, |p| p.def().after).collect();
        list.reverse();
        list
    }

    /// What it does, in one line.
    pub fn words(self) -> String {
        let def = self.def();
        if !def.allows.is_empty() {
            return def.allows.into();
        }
        let line = describe(def.effect, 1.0);
        if def.whom.name.is_empty() {
            line
        } else {
            format!("{}: {line}", def.whom.name)
        }
    }
}

/// `money +20 %, science -10 %`, with a share of the whole.
pub fn describe(effect: Effect, share: f32) -> String {
    let words = |(stat, by): &(Stat, f32)| {
        let by = by * share * 100.0;
        format!("{} {by:+.0} %", stat.name())
    };
    effect.iter().map(words).collect::<Vec<_>>().join(", ")
}

use Lane as L;
use Regime::{
    Anarchy as ANA, Capitalism as CAP, Communism as COM, Dictatorship as DIC, Idealism as IDE,
};
use Stat::*;

#[rustfmt::skip]
static PERKS: [Def; Perk::COUNT] = [
    step("Free market", CAP, 0, None, L::Economy, ALL, &[(Money, 0.20)]),
    step("Global trade", CAP, 1, Some(Perk::FREE_MARKET), L::Economy, ALL, &[(Money, 0.25)]),
    step("Chip foundries", CAP, 1, Some(Perk::FREE_MARKET), L::Economy, ALL, &[(Chips, 0.25)]),
    step("Automation", CAP, 1, Some(Perk::FREE_MARKET), L::Science, ALL, &[(Science, 0.15), (Research, -0.25)]),
    step("Precision optics", CAP, 2, Some(Perk::AUTOMATION), L::Doctrine, ALL, &[(Range, 0.10)]),
    step("Air supremacy", CAP, 2, Some(Perk::CHIP_FOUNDRIES), L::Air, AIRCRAFT, &[(Speed, 0.15), (Damage, 0.15)]),
    step("Advanced avionics", CAP, 3, Some(Perk::AIR_SUPREMACY), L::Air, AIRCRAFT, &[(Range, 0.15), (Vision, 0.20)]),

    step("Five-year plan", COM, 0, None, L::Economy, ALL, &[(People, 0.25)]),
    step("Collectivism", COM, 1, Some(Perk::FIVE_YEAR_PLAN), L::Industry, ALL, &[(Cost, -0.20)]),
    step("Heavy industry", COM, 1, Some(Perk::FIVE_YEAR_PLAN), L::Economy, ALL, &[(Steel, 0.20)]),
    step("Conscription", COM, 2, Some(Perk::COLLECTIVISM), L::Infantry, INFANTRY, &[(Health, 0.15), (Speed, 0.10)]),
    step("Tank mass", COM, 2, Some(Perk::HEAVY_INDUSTRY), L::Vehicles, HEAVY, &[(Health, 0.20), (Damage, 0.15)]),
    step("Red fleet", COM, 2, Some(Perk::HEAVY_INDUSTRY), L::Navy, SHIPS, &[(Health, 0.15), (Damage, 0.10)]),
    step("Mass production", COM, 3, Some(Perk::COLLECTIVISM), L::Industry, ALL, &[(Time, -0.20)]),

    step("Martial law", DIC, 0, None, L::Economy, ALL, &[(Oil, 0.25)]),
    step("War economy", DIC, 1, Some(Perk::MARTIAL_LAW), L::Industry, ALL, &[(Oil, 0.10), (Time, -0.15)]),
    step("Motorization", DIC, 1, Some(Perk::MARTIAL_LAW), L::Vehicles, VEHICLES, &[(Speed, 0.15)]),
    step("Armored corps", DIC, 2, Some(Perk::MOTORIZATION), L::Vehicles, VEHICLES, &[(Damage, 0.10), (Health, 0.15)]),
    step("Air force", DIC, 2, Some(Perk::MARTIAL_LAW), L::Air, AIRCRAFT, &[(Health, 0.15), (Damage, 0.10)]),
    step("Coastal command", DIC, 2, Some(Perk::MARTIAL_LAW), L::Navy, SHIPS, &[(Range, 0.15), (Rate, 0.10)]),
    step("Blitzkrieg", DIC, 3, Some(Perk::ARMORED_CORPS), L::Doctrine, ALL, &[(Speed, 0.10)]),

    step("Underground", ANA, 0, None, L::Doctrine, ALL, &[(Vision, 0.20)]),
    step("Guerrilla cells", ANA, 1, Some(Perk::UNDERGROUND), L::Doctrine, ALL, &[(Stealth, 0.15)]),
    step("Militia", ANA, 1, Some(Perk::UNDERGROUND), L::Infantry, INFANTRY, &[(Speed, 0.10), (Health, 0.10)]),
    step("Saboteurs", ANA, 2, Some(Perk::MILITIA), L::Infantry, INFANTRY, &[(Damage, 0.15)]),
    step("Long rifles", ANA, 2, Some(Perk::MILITIA), L::Infantry, INFANTRY, &[(Range, 0.15)]),
    step("Phantom network", ANA, 3, Some(Perk::GUERRILLA_CELLS), L::Infantry, INFANTRY, &[(Stealth, 0.25), (Speed, 0.10)]),
    step("Ambush doctrine", ANA, 3, Some(Perk::GUERRILLA_CELLS), L::Doctrine, ALL, &[(Damage, 0.10)]),

    open("Orbital program", "Launch pads", 3, None, L::Science, [600.0, 1500.0], &[]),
    open("Heavy airframes", "Heavy fighters, heavy bombers", 1, None, L::Air, [200.0, 400.0], &[]),
    open("Close air support", "Armored attack planes", 1, None, L::Air, [160.0, 300.0], &[]),
    open("Stealth airframes", "Advanced fighters, stealth bombers", 2, Some(Perk::HEAVY_AIRFRAMES), L::Air, [320.0, 600.0], &[]),
    open("Strategic recon", "Strategic recon planes", 2, Some(Perk::HEAVY_AIRFRAMES), L::Air, [260.0, 450.0], &[]),

    either("Quantity", COM, 2, Perk::QUALITY, L::Doctrine, ALL, &[(Cost, -0.20), (Health, -0.10)]),
    either("Quality", CAP, 2, Perk::QUANTITY, L::Doctrine, ALL, &[(Health, 0.20), (Cost, 0.10)]),
    either("Heavy plating", DIC, 3, Perk(36), L::Vehicles, VEHICLES, &[(Health, 0.25), (Speed, -0.10)]),
    either("Flying column", ANA, 3, Perk(35), L::Infantry, INFANTRY, &[(Speed, 0.20), (Health, -0.10)]),
    either("Private labs", CAP, 1, Perk(38), L::Science, ALL, &[(Science, 0.30), (Money, -0.10)]),
    either("State academy", COM, 1, Perk(37), L::Science, ALL, &[(Research, -0.30), (Science, -0.10)]),
    either("Forced labor", DIC, 0, Perk(40), L::Industry, ALL, &[(Time, -0.25), (Cost, 0.10)]),
    either("Salvage yards", ANA, 0, Perk(39), L::Industry, ALL, &[(Cost, -0.20), (Time, 0.10)]),

    step("Petro state", DIC, 2, Some(Perk::MARTIAL_LAW), L::Economy, ALL, &[(Oil, 0.20), (Chips, 0.10)]),
    step("National service", IDE, 2, None, L::Economy, ALL, &[(Money, 0.10), (People, 0.10)]),
    step("Scientific method", IDE, 2, None, L::Science, ALL, &[(Science, 0.10)]),
    step("Light cavalry", ANA, 1, Some(Perk::UNDERGROUND), L::Vehicles, LIGHT, &[(Speed, 0.20), (Stealth, 0.10)]),
    step("Autoloaders", DIC, 3, Some(Perk::MOTORIZATION), L::Vehicles, MEDIUM, &[(Rate, 0.15)]),
    step("Gunships", DIC, 3, Some(Perk::AIR_FORCE), L::Air, HELICOPTERS, &[(Health, 0.15), (Rate, 0.15)]),
    step("Interceptors", CAP, 3, Some(Perk::AIR_SUPREMACY), L::Air, FIGHTERS, &[(Speed, 0.20), (Range, 0.10)]),
    step("Carpet bombing", COM, 2, Some(Perk::HEAVY_INDUSTRY), L::Air, BOMBERS, &[(Damage, 0.20), (Speed, -0.10)]),
    step("Wolfpacks", ANA, 2, Some(Perk::GUERRILLA_CELLS), L::Navy, SUBMARINES, &[(Stealth, 0.25), (Damage, 0.10)]),
    step("Carrier doctrine", CAP, 3, Some(Perk::AIR_SUPREMACY), L::Navy, CARRIERS, &[(Health, 0.20), (Vision, 0.25)]),
    step("Dreadnoughts", COM, 3, Some(Perk::RED_FLEET), L::Navy, CRUISERS, &[(Health, 0.25), (Speed, -0.10)]),

    either("Blue-water navy", CAP, 1, Perk(53), L::Navy, SHIPS, &[(Range, 0.20), (Health, -0.10)]),
    either("Littoral fleet", COM, 1, Perk(52), L::Navy, SHIPS, &[(Health, 0.20), (Range, -0.10)]),
    either("Shock and awe", DIC, 1, Perk(55), L::Doctrine, ALL, &[(Damage, 0.20), (Range, -0.10)]),
    either("Attrition", COM, 1, Perk(54), L::Doctrine, ALL, &[(Health, 0.20), (Damage, -0.10)]),
    either("Open source", CAP, 0, Perk(57), L::Doctrine, ALL, &[(Vision, 0.25), (Science, -0.10)]),
    either("Dark ops", ANA, 0, Perk(56), L::Doctrine, ALL, &[(Stealth, 0.20), (Vision, -0.10)]),
    either("Air superiority", CAP, 1, Perk(59), L::Air, AIRCRAFT, &[(Damage, 0.20), (Health, -0.10)]),
    either("Strategic bombing", DIC, 1, Perk(58), L::Air, AIRCRAFT, &[(Health, 0.20), (Speed, -0.10)]),

    step("Signals intelligence", CAP, 2, Some(Perk::AUTOMATION), L::Science, ALL, &[(Detection, 0.25)]),
    step("Logistics corps", COM, 2, Some(Perk::HEAVY_INDUSTRY), L::Economy, ALL, &[(Haul, 0.30)]),
    step("Fortification", DIC, 2, Some(Perk::WAR_ECONOMY), L::Industry, ALL, &[(Fort, 0.25), (FortRange, 0.10)]),
    step("Missile guidance", CAP, 3, Some(Perk::AIR_SUPREMACY), L::Air, ALL, &[(Guidance, 0.25)]),
    step("Field repair", COM, 3, Some(Perk::CONSCRIPTION), L::Doctrine, ALL, &[(Repair, 0.02)]),
    open("Orbital supremacy", "", 3, Some(Perk::ORBITAL_PROGRAM), L::Science, [400.0, 750.0], &[(Orbital, 0.30)]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_hangs_together() {
        let names = [
            (Perk::FREE_MARKET, "Free market"),
            (Perk::CHIP_FOUNDRIES, "Chip foundries"),
            (Perk::AUTOMATION, "Automation"),
            (Perk::AIR_SUPREMACY, "Air supremacy"),
            (Perk::FIVE_YEAR_PLAN, "Five-year plan"),
            (Perk::COLLECTIVISM, "Collectivism"),
            (Perk::HEAVY_INDUSTRY, "Heavy industry"),
            (Perk::CONSCRIPTION, "Conscription"),
            (Perk::RED_FLEET, "Red fleet"),
            (Perk::MARTIAL_LAW, "Martial law"),
            (Perk::WAR_ECONOMY, "War economy"),
            (Perk::MOTORIZATION, "Motorization"),
            (Perk::ARMORED_CORPS, "Armored corps"),
            (Perk::AIR_FORCE, "Air force"),
            (Perk::UNDERGROUND, "Underground"),
            (Perk::GUERRILLA_CELLS, "Guerrilla cells"),
            (Perk::MILITIA, "Militia"),
            (Perk::ORBITAL_PROGRAM, "Orbital program"),
            (Perk::HEAVY_AIRFRAMES, "Heavy airframes"),
            (Perk::CLOSE_AIR_SUPPORT, "Close air support"),
            (Perk::STEALTH_AIRFRAMES, "Stealth airframes"),
            (Perk::STRATEGIC_RECON, "Strategic recon"),
            (Perk::QUANTITY, "Quantity"),
            (Perk::QUALITY, "Quality"),
            (Perk::FORTIFICATION, "Fortification"),
            (Perk::FIELD_REPAIR, "Field repair"),
        ];
        for (perk, name) in names {
            assert_eq!(perk.def().name, name);
        }
        for perk in Perk::all() {
            let def = perk.def();
            if let Some(rival) = def.rival {
                assert_eq!(rival.def().rival, Some(perk), "{}", def.name);
                assert_ne!(rival.def().regime, def.regime);
            }
            if let Some(after) = def.after {
                let before = after.def();
                assert!(before.tier < def.tier || !def.allows.is_empty() || perk.0 == 65);
                assert!(before.regime == def.regime, "{}", def.name);
            }
            assert!(!perk.words().is_empty() && def.price >= 60.0 && def.ticks >= 200.0);
        }
    }

    #[test]
    fn the_compass_has_four_ways_and_a_middle() {
        assert_eq!(Regime::at(vec2(0.03, -0.03)), (Regime::Idealism, 0.0));
        for regime in Regime::ALL.into_iter().skip(1) {
            assert_eq!(Regime::at(regime.way() * 0.4), (regime, 0.5));
            assert_eq!(Regime::at(regime.way() * 3.0), (regime, 1.0));
        }
    }
}
