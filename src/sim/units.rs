//! What units can do. A unit is a chassis with weapons or equipment on it; every combination the factories offer
//! is one `UnitKind`. The kinds are those of `Units.cs` and `ProductionCatalog.cs`; how their numbers were found is in
//! `docs/parts/balance.md`.

use super::designs::{self, Design, Module};
use super::weapons::{Armor, SLOTS, Weapon, layer};
use std::sync::{LazyLock, OnceLock};

/// Simulation ticks per second.
pub const TICKS: f32 = 20.0;
pub const DT: f32 = 1.0 / TICKS;

/// What buildings and units are made of. Unlike money it lies somewhere and has to be carried.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Good {
    Steel,
    Oil,
    Chips,
}

impl Good {
    pub const ALL: [Good; 3] = [Good::Steel, Good::Oil, Good::Chips];
}

/// Amounts of steel, oil and chips.
pub type Goods = [i32; 3];

#[derive(Clone, Copy)]
pub struct Cost {
    pub money: i32,
    /// Heads.
    pub people: i32,
    pub goods: Goods,
}

pub const fn cost(money: i32, people: i32, goods: Goods) -> Cost {
    Cost {
        money,
        people,
        goods,
    }
}

/// Where a unit can go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Domain {
    Land,
    Water,
    /// Below the surface.
    Deep,
    Air,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum Class {
    Human,
    LightVehicle,
    MediumVehicle,
    HeavyVehicle,
    Vtol,
    LightPlane,
    HeavyPlane,
    LightJet,
    FighterJet,
    Bomber,
    Boat,
    Corvette,
    Destroyer,
    Cruiser,
    Carrier,
    LightSub,
    MediumSub,
    HeavySub,
    DroneShip,
}

struct ClassDef {
    health: i32,
    armor: Armor,
    /// Share of the range at which radar finds it.
    echo: f32,
    /// Mass it can carry, and the share of its speed the full load costs.
    load: f32,
    drag: f32,
    /// Weapons and pieces of equipment that fit on it.
    mounts: usize,
    extras: usize,
    /// Radians per second the body turns.
    turn: f32,
}

impl Class {
    fn def(self) -> &'static ClassDef {
        const fn def(
            health: i32,
            armor: Armor,
            echo: f32,
            load: f32,
            drag: f32,
            mounts: usize,
            extras: usize,
            turn: f32,
        ) -> ClassDef {
            ClassDef {
                health,
                armor,
                echo,
                load,
                drag,
                mounts,
                extras,
                turn,
            }
        }
        use Armor::*;
        const DEFS: [ClassDef; 19] = [
            def(50, Infantry, 1.0, 8.0, 0.0, 3, 0, 9.0),
            def(120, Light, 1.0, 12.0, 0.35, 2, 1, 3.5),
            def(180, Medium, 1.0, 22.0, 0.22, 4, 1, 2.5),
            def(250, Heavy, 1.0, 85.0, 0.08, 2, 1, 1.8),
            def(150, Airframe, 1.0, 34.0, 0.0, 5, 2, 1.4),
            def(120, Airframe, 1.0, 26.0, 0.0, 3, 1, 0.9),
            def(240, Airframe, 1.0, 42.0, 0.0, 6, 2, 0.5),
            def(100, Airframe, 0.5, 16.0, 0.0, 2, 1, 1.2),
            def(140, Airframe, 0.8, 28.0, 0.0, 4, 2, 1.0),
            def(260, Airframe, 0.35, 80.0, 0.0, 5, 2, 0.45),
            def(300, Hull, 1.0, 35.0, 0.42, 1, 2, 0.5),
            def(600, Hull, 1.0, 65.0, 0.32, 2, 2, 0.35),
            def(1500, Hull, 1.0, 120.0, 0.22, 3, 2, 0.25),
            def(1200, Hull, 1.0, 150.0, 0.16, 4, 2, 0.2),
            def(2000, Hull, 1.0, 45.0, 0.10, 3, 2, 0.12),
            def(120, Pressure, 0.7, 18.0, 0.40, 1, 1, 0.6),
            def(300, Pressure, 1.0, 65.0, 0.28, 3, 1, 0.35),
            def(500, Pressure, 1.0, 90.0, 0.18, 3, 1, 0.25),
            def(100, Hull, 0.45, 14.0, 0.50, 1, 1, 1.0),
        ];
        &DEFS[self as usize]
    }

    /// How many times the usual ordnance an aircraft of this class takes along.
    pub fn stores(self) -> u8 {
        (self.def().load / 28.0).round().clamp(1.0, 3.0) as u8
    }

    /// Weapons and pieces of equipment there is room for.
    pub fn mounts(self) -> usize {
        self.def().mounts
    }

    pub fn extras(self) -> usize {
        self.def().extras
    }

    /// Mass it can carry before it gets a lot slower.
    pub fn load(self) -> f32 {
        self.def().load
    }

    pub fn is_sub(self) -> bool {
        matches!(self, Class::LightSub | Class::MediumSub | Class::HeavySub)
    }
}

/// The bodies units are built on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Chassis {
    Worker,
    LightInfantry,
    MediumInfantry,
    HeavyInfantry,
    StealthInfantry,
    Car,
    Truck,
    Ifv,
    Tank,
    Autonomous,
    CargoShip,
    Corvette,
    Destroyer,
    Battleship,
    LightCarrier,
    Carrier,
    DroneBoat,
    SubDrone,
    Submarine,
    MissileSub,
    Drone,
    CargoDrone,
    CargoHelicopter,
    Vtol,
    LoiterDrone,
    GlideDrone,
    LightFighter,
    Jet,
    HeavyFighter,
    AdvancedFighter,
    LightAttack,
    ArmoredAttack,
    StrikeJet,
    HeavyBomber,
    StealthBomber,
    StrategicRecon,
    Awacs,
    CargoPlane,
}

pub struct ChassisDef {
    pub name: &'static str,
    pub class: Class,
    pub domain: Domain,
    pub cost: Cost,
    /// Seconds a factory needs.
    pub build: f32,
    pub radius: f32,
    /// Half the width of a long hull; 0 for round bodies.
    pub beam: f32,
    pub speed: f32,
    pub vision: f32,
    /// Goods it can carry if it has no weapons, and people it can take along.
    pub carries: i32,
    pub seats: u8,
    /// Times the health of its class, its armour if not that of the class, and its radar echo likewise.
    tough: f32,
    armor: Option<Armor>,
    echo: Option<f32>,
}

impl Chassis {
    pub const COUNT: usize = 38;

    pub fn def(self) -> &'static ChassisDef {
        &CHASSIS[self as usize]
    }
}

const fn body(
    name: &'static str,
    class: Class,
    domain: Domain,
    cost: Cost,
    build: f32,
    radius: f32,
    speed: f32,
    vision: f32,
) -> ChassisDef {
    ChassisDef {
        name,
        class,
        domain,
        cost,
        build,
        radius,
        beam: 0.0,
        speed,
        vision,
        carries: 0,
        seats: 0,
        tough: 1.0,
        armor: None,
        echo: None,
    }
}

const fn tough(tough: f32, def: ChassisDef) -> ChassisDef {
    ChassisDef { tough, ..def }
}

const fn carries(carries: i32, seats: u8, def: ChassisDef) -> ChassisDef {
    ChassisDef {
        carries,
        seats,
        ..def
    }
}

const fn hull(beam: f32, def: ChassisDef) -> ChassisDef {
    ChassisDef { beam, ..def }
}

const fn echo(echo: f32, def: ChassisDef) -> ChassisDef {
    ChassisDef {
        echo: Some(echo),
        ..def
    }
}

const MAN: f32 = 0.25;

#[rustfmt::skip]
const CHASSIS: [ChassisDef; Chassis::COUNT] = {
    use Class::*;
    use Domain::*;
    [
        carries(6, 0, tough(0.7, body("Worker", Human, Land, cost(9, 1, [0; 3]), 1.5, MAN, 3.0, 360.0))),
        body("Light infantry", Human, Land, cost(15, 1, [1, 0, 0]), 3.0, MAN, 2.5, 360.0),
        tough(1.5, body("Medium infantry", Human, Land, cost(22, 1, [2, 0, 0]), 4.0, MAN, 2.5, 360.0)),
        ChassisDef {
            armor: Some(Armor::Light),
            ..tough(2.2, body("Heavy infantry", Human, Land, cost(29, 2, [2, 0, 0]), 4.0, MAN, 2.5, 360.0))
        },
        tough(1.2, body("Stealth infantry", Human, Land, cost(181, 1, [9, 0, 2]), 13.0, MAN, 2.5, 550.0)),
        carries(10, 4, tough(0.8, body("Car", LightVehicle, Land, cost(49, 1, [5, 1, 0]), 6.0, 2.67, 35.0, 340.0))),
        carries(40, 12, body("Truck", LightVehicle, Land, cost(42, 1, [4, 1, 0]), 5.5, 4.0, 30.0, 360.0)),
        carries(0, 8, body("IFV", MediumVehicle, Land, cost(82, 3, [10, 3, 0]), 10.0, 3.85, 25.0, 370.0)),
        body("Tank", HeavyVehicle, Land, cost(96, 3, [16, 5, 0]), 12.5, 3.66, 20.0, 380.0),
        tough(0.9, body("Autonomous vehicle", MediumVehicle, Land, cost(106, 0, [14, 8, 2]), 14.0, 2.73, 25.0, 420.0)),
        carries(350, 60, hull(5.0, body("Cargo ship", Corvette, Water, cost(111, 8, [14, 4, 0]), 13.5, 25.0, 12.0, 460.0))),
        hull(5.0, body("Corvette", Boat, Water, cost(50, 6, [5, 2, 0]), 8.0, 15.0, 19.0, 430.0)),
        hull(5.0, body("Destroyer", Corvette, Water, cost(131, 12, [19, 7, 1]), 17.5, 25.0, 16.0, 480.0)),
        hull(5.8, body("Battleship", Destroyer, Water, cost(336, 25, [52, 17, 2]), 33.5, 37.5, 16.0, 560.0)),
        hull(7.3, body("Light carrier", Cruiser, Water, cost(332, 30, [52, 18, 2]), 34.5, 55.0, 12.5, 540.0)),
        hull(29.6, body("Carrier", Carrier, Water, cost(600, 40, [98, 34, 4]), 52.5, 93.0, 15.5, 580.0)),
        hull(0.77, body("Drone boat", DroneShip, Water, cost(18, 0, [3, 2, 1]), 5.0, 2.98, 21.0, 380.0)),
        hull(0.45, body("Sub drone", LightSub, Deep, cost(43, 0, [7, 4, 1]), 8.0, 4.0, 6.0, 320.0)),
        hull(0.8, body("Submarine", MediumSub, Deep, cost(279, 12, [39, 15, 4]), 28.5, 8.0, 9.0, 480.0)),
        hull(1.2, body("Missile submarine", HeavySub, Deep, cost(327, 18, [47, 19, 5]), 33.0, 12.0, 13.0, 520.0)),
        tough(0.4, body("Drone", Vtol, Air, cost(14, 0, [2, 0, 1]), 3.5, 1.71, 60.0, 400.0)),
        carries(4, 0, tough(0.4, body("Cargo drone", Vtol, Air, cost(19, 0, [2, 2, 0]), 3.5, 1.71, 50.0, 560.0))),
        carries(32, 30, body("Cargo helicopter", Vtol, Air, cost(63, 2, [6, 5, 1]), 9.0, 15.16, 80.0, 650.0)),
        body("Helicopter", Vtol, Air, cost(71, 2, [6, 5, 1]), 9.5, 10.12, 90.0, 700.0),
        tough(0.4, body("Loiter drone", LightJet, Air, cost(9, 0, [2, 0, 1]), 3.0, 1.68, 160.0, 650.0)),
        tough(0.7, body("Glide drone", LightPlane, Air, cost(48, 0, [4, 4, 1]), 7.0, 10.05, 160.0, 700.0)),
        echo(0.8, body("Light fighter", LightJet, Air, cost(64, 1, [4, 8, 1]), 9.5, 7.4, 400.0, 800.0)),
        body("Jet", FighterJet, Air, cost(102, 1, [6, 12, 1]), 12.5, 7.49, 420.0, 900.0),
        tough(1.4, body("Heavy fighter", FighterJet, Air, cost(105, 2, [6, 12, 1]), 12.5, 9.74, 440.0, 950.0)),
        echo(0.45, tough(1.25, body("Advanced fighter", FighterJet, Air, cost(147, 1, [9, 16, 3]), 16.5, 12.33, 480.0, 1000.0))),
        body("Light attack plane", LightPlane, Air, cost(88, 1, [6, 8, 1]), 11.0, 6.91, 250.0, 800.0),
        tough(2.2, body("Armoured attack plane", LightPlane, Air, cost(77, 1, [9, 9, 1]), 11.5, 8.75, 200.0, 750.0)),
        tough(1.3, body("Strike jet", FighterJet, Air, cost(99, 2, [6, 11, 1]), 12.0, 12.06, 400.0, 850.0)),
        echo(1.0, body("Heavy bomber", Bomber, Air, cost(171, 5, [10, 16, 1]), 17.5, 17.49, 240.0, 850.0)),
        body("Stealth bomber", Bomber, Air, cost(288, 2, [14, 24, 6]), 25.0, 17.9, 260.0, 850.0),
        echo(0.6, tough(0.6, body("Recon plane", HeavyPlane, Air, cost(174, 2, [10, 18, 3]), 18.5, 16.34, 640.0, 1800.0))),
        body("AWACS", HeavyPlane, Air, cost(129, 10, [8, 13, 1]), 16.0, 15.97, 240.0, 900.0),
        carries(80, 60, body("Cargo plane", HeavyPlane, Air, cost(117, 3, [8, 12, 1]), 14.0, 10.02, 230.0, 820.0)),
    ]
};

/// Weapons and equipment of a unit.
#[derive(Clone, Copy)]
struct Fit {
    role: &'static str,
    /// Classes it is for; none for all that have the mounts.
    classes: &'static [Class],
    weapons: [Weapon; SLOTS],
    /// Mount of the first weapon that needs one so far back; decides whether the class has enough.
    mounts: usize,
    radar: f32,
    sonar: f32,
    jams: f32,
    flares: bool,
    cargo: bool,
    repairs: bool,
}

/// Nothing in the catalog has more than four.
const fn six(w: [Weapon; 4]) -> [Weapon; SLOTS] {
    [w[0], w[1], w[2], w[3], Weapon::None, Weapon::None]
}

const NO_FIT: Fit = Fit {
    role: "",
    classes: &[],
    weapons: [Weapon::None; SLOTS],
    mounts: 0,
    radar: 0.0,
    sonar: 0.0,
    jams: 0.0,
    flares: false,
    cargo: false,
    repairs: false,
};

impl Fit {
    fn suits(&self, class: Class) -> bool {
        let extras = [
            self.radar > 0.0,
            self.sonar > 0.0,
            self.jams > 0.0,
            self.flares,
        ];
        (self.classes.is_empty() || self.classes.contains(&class))
            && self.mounts <= class.def().mounts
            && extras.iter().filter(|e| **e).count() <= class.def().extras
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Category {
    Infantry,
    Vehicles,
    Naval,
    Vtol,
    TacticalAir,
    HeavyAir,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::Infantry,
        Category::Vehicles,
        Category::Naval,
        Category::Vtol,
        Category::TacticalAir,
        Category::HeavyAir,
    ];

    pub fn name(self) -> &'static str {
        [
            "Infantry",
            "Vehicles",
            "Naval",
            "VTOL",
            "Tactical air",
            "Heavy air",
        ][self as usize]
    }

    /// The chassis it offers.
    pub fn rows(self) -> &'static [Chassis] {
        use Chassis::*;
        match self {
            Category::Infantry => &[
                Worker,
                LightInfantry,
                MediumInfantry,
                HeavyInfantry,
                StealthInfantry,
            ],
            Category::Vehicles => &[Car, Truck, Ifv, Tank, Autonomous],
            Category::Naval => &[
                CargoShip,
                Corvette,
                Destroyer,
                Battleship,
                LightCarrier,
                Carrier,
                DroneBoat,
                SubDrone,
                Submarine,
                MissileSub,
            ],
            Category::Vtol => &[Drone, CargoDrone, CargoHelicopter, Vtol],
            Category::TacticalAir => &[
                LoiterDrone,
                GlideDrone,
                LightFighter,
                Jet,
                HeavyFighter,
                AdvancedFighter,
                LightAttack,
                ArmoredAttack,
            ],
            Category::HeavyAir => &[
                StrikeJet,
                HeavyBomber,
                StealthBomber,
                StrategicRecon,
                Awacs,
                CargoPlane,
            ],
        }
    }

    /// Names of the roles it offers for them.
    pub fn columns(self) -> &'static [&'static str] {
        match self {
            Category::Infantry => &[
                "Worker", "Rifle", "MG", "Sniper", "Grenades", "AT", "AA", "Mortar", "Mines",
                "Engineer",
            ],
            Category::Vehicles => &[
                "Cargo", "Cannon", "Tank gun", "AT", "AA", "Rockets", "Howitzer", "ICBM", "Radar",
                "Jammer",
            ],
            Category::Naval => &["Scout", "AA", "ASW", "Shore", "Multi", "Cargo"],
            Category::Vtol => &["Cargo", "Scout", "AA", "AG", "Strike", "Multi"],
            Category::TacticalAir => &["Scout", "AA", "AG", "Multi"],
            Category::HeavyAir => &["Scout", "AA", "AG", "Strike", "Multi"],
        }
    }

    /// What a chassis carries in a column, if there is something that fits.
    fn fit(self, chassis: Chassis, column: usize) -> Option<Fit> {
        let class = chassis.def().class;
        let one = |weapon| Fit {
            weapons: six([weapon, Weapon::None, Weapon::None, Weapon::None]),
            mounts: 1,
            ..NO_FIT
        };
        const CARGO: Fit = Fit {
            cargo: true,
            ..NO_FIT
        };
        let role = self.columns()[column];
        let fit = match self {
            Category::Infantry => {
                const WEAPONS: [Weapon; 8] = [
                    Weapon::Rifle,
                    Weapon::MachineGun,
                    Weapon::Sniper,
                    Weapon::Grenades,
                    Weapon::AntiTank,
                    Weapon::Manpads,
                    Weapon::Mortar,
                    Weapon::MineLayer,
                ];
                match (chassis == Chassis::Worker, column) {
                    (true, 0) => CARGO,
                    (true, 1) => one(Weapon::Rifle),
                    (true, _) | (false, 0) => return None,
                    (false, 9) if chassis == Chassis::LightInfantry => Fit {
                        repairs: true,
                        ..one(Weapon::Rifle)
                    },
                    (false, 9) => return None,
                    (false, _) => one(WEAPONS[column - 1]),
                }
            }
            Category::Vehicles => {
                const WEAPONS: [Weapon; 7] = [
                    Weapon::Autocannon,
                    Weapon::TankGun,
                    Weapon::AntiTank,
                    Weapon::AntiAir,
                    Weapon::RocketArtillery,
                    Weapon::Howitzer,
                    Weapon::Icbm,
                ];
                match column {
                    0 if chassis.def().carries > 0 => CARGO,
                    0 => return None,
                    // A truck has no place for a turret.
                    1.. if chassis == Chassis::Truck => return None,
                    1..=7 => one(WEAPONS[column - 1]),
                    8 => Fit {
                        radar: RADAR,
                        ..NO_FIT
                    },
                    _ => Fit {
                        jams: 800.0,
                        ..NO_FIT
                    },
                }
            }
            _ if chassis == Chassis::StrategicRecon && column > 0 => return None,
            _ => {
                let list: &[Fit] = match (self, column) {
                    (Category::Naval, 0) => &[presets::NAVAL_EW, presets::DRONE_BOAT],
                    (Category::Naval, 1) => {
                        &[presets::NAVAL_AA, presets::CARRIER_DEFENCE, presets::SAM]
                    }
                    (Category::Naval, 2) => &[
                        presets::NAVAL_ASW,
                        presets::SUB_ATTACK,
                        presets::CORVETTE_ASW,
                        presets::TORPEDO,
                    ],
                    (Category::Naval, 3) => &[
                        presets::BOMBARDMENT,
                        presets::SUB_MISSILE,
                        presets::NAVAL_GUN,
                    ],
                    (Category::Naval, 5) => &[CARGO],
                    (Category::Naval, _) => &[
                        presets::NAVAL_MULTI,
                        presets::SUB_STRATEGIC,
                        presets::NAVAL_STRATEGIC,
                        presets::DRONE_STRIKE,
                    ],
                    (Category::Vtol, 0) => &[CARGO],
                    (Category::Vtol, 1) => &[presets::DRONE_EW],
                    (Category::Vtol, 2) => &[presets::AIR_TO_AIR],
                    (Category::Vtol, 3) => &[presets::BOMBS],
                    (Category::Vtol, 4) => &[presets::DRONE_AT],
                    (Category::Vtol, _) => &[presets::GUNSHIP],
                    (_, 0) => {
                        if self == Category::HeavyAir {
                            &[CARGO, presets::AWACS, presets::JET_EW, presets::JET_RECON]
                        } else {
                            &[presets::AWACS, presets::JET_RECON, presets::JET_EW]
                        }
                    }
                    (_, 1) => &[presets::AIR_TO_AIR],
                    (_, 2) => &[presets::AIR_TO_GROUND],
                    (Category::HeavyAir, 3) => &[presets::BOMBER_ICBM, presets::HEAVY_STRIKE],
                    _ => &[
                        presets::JET_MULTI,
                        presets::ATTACK_PLANE,
                        presets::SEA_PATROL,
                    ],
                };
                // Cargo is for what can carry some.
                *list
                    .iter()
                    .find(|f| f.suits(class) && (!f.cargo || chassis.def().carries > 0))?
            }
        };
        Some(Fit { role, ..fit })
    }

    /// The unit in this cell of the production grid.
    pub fn cell(self, row: usize, column: usize) -> Option<UnitKind> {
        let chassis = *self.rows().get(row)?;
        let kind = (*CATALOG.cells[self as usize].get(row * COLUMNS + column)?)?;
        debug_assert!(kind.def().chassis == chassis);
        Some(kind)
    }
}

/// The equipment of a design; how far it reaches depends on what it is on.
fn fit_of(design: &Design) -> Fit {
    let class = design.chassis.def().class;
    let domain = design.chassis.def().domain;
    let has = |module| design.modules.contains(&Some(module));
    let given = |has: bool, reach: f32| if has { reach } else { 0.0 };
    let radar = match domain {
        Domain::Land => RADAR,
        Domain::Air => AIR_RADAR,
        Domain::Water | Domain::Deep => SHIP_RADAR,
    };
    let sonar = match domain {
        Domain::Air => 400.0,
        Domain::Deep => 900.0,
        Domain::Land | Domain::Water => 900.0,
    };
    let jams = match (domain, class) {
        (_, Class::Vtol) => 500.0,
        (Domain::Air, _) => 900.0,
        (Domain::Land, _) => 800.0,
        _ => 1000.0,
    };
    Fit {
        role: "Own design",
        weapons: design.weapons,
        radar: if has(Module::BigRadar) {
            AWACS_RADAR
        } else {
            given(has(Module::Radar), radar)
        },
        sonar: given(has(Module::Sonar), sonar),
        jams: given(has(Module::Jammer), jams),
        flares: has(Module::Flares),
        cargo: has(Module::Cargo),
        repairs: has(Module::Crane),
        ..NO_FIT
    }
}

// By the same rule as the ranges of weapons: 80 km on the ground and at sea, and 45 km in the nose of a fighter.
const RADAR: f32 = 2500.0;
const SHIP_RADAR: f32 = 2500.0;
const AIR_RADAR: f32 = 2000.0;
/// At sea level; every metre higher adds five (`vision::scan`).
pub const AWACS_RADAR: f32 = 2600.0;

/// Loadouts of `LoadoutDefs`.
mod presets {
    use super::{AIR_RADAR, AWACS_RADAR, Class, Class::*, Fit, NO_FIT, SHIP_RADAR, Weapon::*, six};
    use crate::sim::weapons::Weapon;

    const fn fit(classes: &'static [Class], weapons: [Weapon; 4], mounts: usize) -> Fit {
        Fit {
            classes,
            weapons: six(weapons),
            mounts,
            ..NO_FIT
        }
    }

    const fn sees(radar: f32, sonar: f32, fit: Fit) -> Fit {
        Fit {
            radar,
            sonar,
            ..fit
        }
    }

    const fn flares(fit: Fit) -> Fit {
        Fit {
            flares: true,
            ..fit
        }
    }

    pub const NAVAL_EW: Fit = Fit {
        jams: 1000.0,
        ..fit(&[Boat, Corvette, Destroyer, Cruiser, Carrier], [None; 4], 0)
    };
    pub const DRONE_BOAT: Fit = sees(
        SHIP_RADAR,
        0.0,
        fit(&[DroneShip], [Autocannon, None, None, None], 1),
    );
    pub const NAVAL_AA: Fit = sees(
        SHIP_RADAR,
        0.0,
        fit(&[Corvette, Destroyer], [AntiAir, Autocannon, None, None], 2),
    );
    pub const CARRIER_DEFENCE: Fit = sees(
        SHIP_RADAR,
        0.0,
        fit(&[Cruiser, Carrier], [Autocannon, AntiAir, None, None], 2),
    );
    pub const SAM: Fit = fit(&[MediumSub, HeavySub], [AntiAir, None, None, None], 1);
    pub const NAVAL_ASW: Fit = sees(
        SHIP_RADAR,
        900.0,
        fit(
            &[Corvette, Destroyer],
            [Torpedo, DepthCharge, None, None],
            2,
        ),
    );
    pub const SUB_ATTACK: Fit = sees(
        0.0,
        900.0,
        fit(&[MediumSub], [Torpedo, DepthCharge, None, None], 2),
    );
    pub const CORVETTE_ASW: Fit = sees(
        SHIP_RADAR,
        900.0,
        fit(&[Boat], [DepthCharge, None, None, None], 1),
    );
    pub const TORPEDO: Fit = fit(
        &[
            LightSub, MediumSub, HeavySub, Boat, Corvette, Destroyer, Cruiser,
        ],
        [Torpedo, None, None, None],
        1,
    );
    pub const BOMBARDMENT: Fit = sees(
        SHIP_RADAR,
        0.0,
        fit(&[Destroyer], [Howitzer, NavalGun, Autocannon, None], 3),
    );
    pub const SUB_MISSILE: Fit = sees(
        0.0,
        900.0,
        fit(&[MediumSub], [Torpedo, AntiAir, None, None], 3),
    );
    pub const NAVAL_GUN: Fit = fit(&[Corvette, Destroyer], [NavalGun, None, None, None], 1);
    pub const NAVAL_MULTI: Fit = sees(
        SHIP_RADAR,
        0.0,
        fit(&[Corvette, Destroyer], [NavalGun, AntiAir, None, None], 2),
    );
    pub const SUB_STRATEGIC: Fit =
        sees(0.0, 900.0, fit(&[HeavySub], [Torpedo, Icbm, None, None], 2));
    pub const NAVAL_STRATEGIC: Fit = sees(
        SHIP_RADAR,
        0.0,
        fit(&[Destroyer], [Icbm, AntiAir, Autocannon, None], 3),
    );
    pub const DRONE_STRIKE: Fit = sees(
        SHIP_RADAR,
        0.0,
        fit(&[Cruiser], [NavalGun, StrikeDrone, AntiShip, Autocannon], 4),
    );
    pub const DRONE_EW: Fit = Fit {
        jams: 500.0,
        ..fit(&[Vtol, LightJet], [None; 4], 0)
    };
    pub const AIR_TO_AIR: Fit = fit(
        &[Vtol, LightPlane, HeavyPlane, LightJet, FighterJet, Bomber],
        [AirToAir, None, None, None],
        1,
    );
    pub const BOMBS: Fit = fit(&[Vtol], [Bombs, None, None, None], 1);
    pub const DRONE_AT: Fit = fit(&[Vtol], [AntiTank, None, None, None], 1);
    pub const GUNSHIP: Fit = flares(sees(
        AIR_RADAR,
        0.0,
        fit(&[Vtol], [StrafeGun, AntiTank, GlideBomb, None], 3),
    ));
    pub const AWACS: Fit = flares(sees(AWACS_RADAR, 0.0, fit(&[HeavyPlane], [None; 4], 0)));
    pub const JET_RECON: Fit = flares(sees(AWACS_RADAR, 0.0, fit(&[FighterJet], [None; 4], 0)));
    pub const JET_EW: Fit = flares(Fit {
        jams: 900.0,
        ..fit(&[HeavyPlane, FighterJet], [None; 4], 0)
    });
    pub const AIR_TO_GROUND: Fit = fit(
        &[LightPlane, HeavyPlane, LightJet, FighterJet, Bomber],
        [AirToGround, None, None, None],
        1,
    );
    pub const BOMBER_ICBM: Fit = flares(fit(&[Bomber], [AirToAir, Icbm, None, None], 5));
    pub const HEAVY_STRIKE: Fit =
        flares(fit(&[HeavyPlane], [GlideBomb, AirToGround, None, None], 2));
    pub const JET_MULTI: Fit = flares(sees(
        AIR_RADAR,
        0.0,
        fit(
            &[FighterJet],
            [AirToAir, StrafeGun, StrafeRockets, AirToGround],
            4,
        ),
    ));
    pub const ATTACK_PLANE: Fit = flares(fit(
        &[LightPlane],
        [StrafeGun, GlideBomb, AirToGround, None],
        3,
    ));
    pub const SEA_PATROL: Fit = sees(
        AIR_RADAR,
        400.0,
        fit(&[HeavyPlane], [Torpedo, DepthCharge, None, None], 6),
    );
}

/// One combination of chassis and equipment: its place in the catalog.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct UnitKind(u16);

/// How a kind is written down. Which number a player's own design gets depends on what this program has seen before,
/// so for others only the design itself tells which one is meant.
#[derive(serde::Serialize, serde::Deserialize)]
enum Written {
    Listed(u16),
    Own(Design),
}

impl serde::Serialize for UnitKind {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self.design() {
            Some(design) => Written::Own(*design),
            None => Written::Listed(self.0),
        }
        .serialize(to)
    }
}

impl<'de> serde::Deserialize<'de> for UnitKind {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let kind = match Written::deserialize(from)? {
            Written::Listed(number) => {
                (usize::from(number) < Self::count()).then_some(UnitKind(number))
            }
            Written::Own(design) => Self::own(&design),
        };
        kind.ok_or_else(|| serde::de::Error::custom("no such unit"))
    }
}

pub struct UnitDef {
    pub name: &'static str,
    pub role: &'static str,
    pub chassis: Chassis,
    pub class: Class,
    pub domain: Domain,
    pub category: Category,
    pub radius: f32,
    pub beam: f32,
    /// Metres per second, with everything it carries.
    pub speed: f32,
    pub vision: f32,
    pub health: i32,
    pub armor: Armor,
    /// The most important first; those that are missing at the end.
    pub weapons: [Weapon; SLOTS],
    /// Longest range of the weapons that fire by themselves, and the layers they reach together.
    pub range: f32,
    pub hits: u8,
    /// Radians per second the body and the turret turn.
    pub turn: f32,
    pub aim: f32,
    /// Seconds a factory needs.
    pub build: f32,
    /// Of the unit together with its weapons.
    pub cost: Cost,
    /// Goods it can carry; whoever has weapons carries nothing.
    pub carries: i32,
    pub seats: u8,
    pub radar: f32,
    pub sonar: f32,
    pub jams: f32,
    pub flares: bool,
    /// Repairs vehicles and buildings around it.
    pub repairs: bool,
    pub echo: f32,
}

/// Whoever is deeper than this is under water.
pub const SUBMERGED: f32 = -1.0;

const COLUMNS: usize = 10;

struct Catalog {
    units: Vec<UnitDef>,
    cells: [Vec<Option<UnitKind>>; 6],
}

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let mut units = Vec::new();
    let mut cells: [Vec<Option<UnitKind>>; 6] = Default::default();
    for category in Category::ALL {
        let grid = &mut cells[category as usize];
        for chassis in category.rows() {
            for column in 0..COLUMNS {
                let fit = (column < category.columns().len())
                    .then(|| category.fit(*chassis, column))
                    .flatten();
                grid.push(fit.map(|fit| {
                    units.push(UnitDef::new(category, *chassis, fit));
                    UnitKind(units.len() as u16 - 1)
                }));
            }
        }
    }
    Catalog { units, cells }
});

/// What players have put together comes after the units of the catalog. Entries are only ever added, so whoever
/// has a kind can look it up at any time without waiting for others. There is room for more than anybody ever makes:
/// once it is full, a machine that has seen other matches before would drop an order that the others carry out.
static OWN: [OnceLock<(Design, UnitDef)>; 32_768] = [const { OnceLock::new() }; 32_768];

impl UnitDef {
    /// What a design is like. It says what it is called itself.
    pub fn of(design: &Design, name: &'static str) -> Self {
        let category = designs::category(design.chassis);
        Self {
            name,
            ..Self::new(category, design.chassis, fit_of(design))
        }
    }

    fn new(category: Category, chassis: Chassis, fit: Fit) -> Self {
        let body = chassis.def();
        let class = body.class.def();
        let weapons = || fit.weapons.iter().map(|w| w.def());
        let far = fit.radar == AWACS_RADAR;
        let equipment = [
            (fit.radar > 0.0 && !far, Module::Radar),
            (far, Module::BigRadar),
            (fit.sonar > 0.0, Module::Sonar),
            (fit.jams > 0.0, Module::Jammer),
            (fit.flares, Module::Flares),
            (fit.cargo, Module::Cargo),
            (fit.repairs, Module::Crane),
        ];
        let modules = || equipment.iter().filter(|e| e.0).map(|e| e.1);
        // An engineer has his tools with him and no crane on his back.
        let carried = |m: &Module| *m != Module::Crane || body.class != Class::Human;
        let mass = weapons().map(|w| w.mass).sum::<f32>()
            + modules().filter(carried).map(Module::mass).sum::<f32>();
        let mut cost = body.cost;
        let bills = weapons().map(|w| (w.money, w.goods));
        for (money, goods) in bills.chain(modules().map(Module::price)) {
            cost.money += money;
            (0..3).for_each(|g| cost.goods[g] += goods[g]);
        }
        let automatic = || {
            fit.weapons
                .iter()
                .filter(|w| !w.is_manual())
                .map(|w| w.def())
        };
        let name = match (fit.cargo, category) {
            (true, _) => body.name.to_owned(),
            _ if fit.repairs => fit.role.to_owned(),
            (_, Category::Infantry) if fit.weapons[0] == Weapon::Rifle => {
                if chassis == Chassis::LightInfantry {
                    "Rifleman".to_owned()
                } else {
                    format!("{}, rifle", body.name)
                }
            }
            _ => format!("{}, {}", body.name, fit.role.to_lowercase()),
        };
        let person = body.class == Class::Human;
        Self {
            name: name.leak(),
            role: fit.role,
            chassis,
            class: body.class,
            domain: body.domain,
            category,
            radius: body.radius,
            beam: body.beam,
            speed: body.speed * pace(mass / class.load, class.drag),
            vision: body.vision,
            health: (class.health as f32 * body.tough).round() as i32,
            armor: body.armor.unwrap_or(class.armor),
            weapons: fit.weapons,
            range: automatic().map(|w| w.range).fold(0.0, f32::max),
            hits: automatic().fold(0, |hits, w| hits | w.hits),
            turn: class.turn,
            aim: if person {
                9.0
            } else {
                traverse(fit.weapons[0])
            },
            build: body.build
                + weapons().map(|w| w.seconds).sum::<f32>()
                + modules().map(Module::seconds).sum::<f32>(),
            cost,
            carries: if fit.cargo { body.carries } else { 0 },
            seats: body.seats,
            radar: fit.radar,
            sonar: fit.sonar,
            jams: fit.jams,
            flares: fit.flares,
            repairs: fit.repairs,
            echo: body.echo.unwrap_or(class.echo),
        }
    }

    /// Where it can be hit when it is at home in its domain.
    pub fn layer(&self) -> u8 {
        match self.domain {
            Domain::Land => layer::GROUND,
            Domain::Water => layer::SURFACE,
            Domain::Deep => layer::SUBMERGED,
            Domain::Air => layer::AIR,
        }
    }

    /// Where it can be hit at this height: aircraft on the ground are ground targets, men under their parachutes
    /// are in the air, and a submarine that has come up is a ship.
    pub fn layer_at(&self, height: f32) -> u8 {
        match self.domain {
            Domain::Air if height < 2.0 => layer::GROUND,
            Domain::Land if height > 0.0 => layer::AIR,
            Domain::Deep if height > SUBMERGED => layer::SURFACE,
            _ => self.layer(),
        }
    }

    pub fn armed(&self) -> impl Iterator<Item = Weapon> {
        self.weapons.into_iter().take_while(|w| *w != Weapon::None)
    }

    /// Flies without having to go on.
    pub fn hovers(&self) -> bool {
        self.class == Class::Vtol
    }

    pub fn has(&self, weapon: Weapon) -> bool {
        self.weapons.contains(&weapon)
    }
}

/// Share of the speed that is left with this load, as a share of what the chassis is made for (`MassTuning`).
fn pace(load: f32, drag: f32) -> f32 {
    let full = 1.0 - drag;
    if load <= 1.0 {
        1.0 - drag * load
    } else {
        full / (1.0 + (load - 1.0) * 1.5)
    }
    .max(0.2)
}

/// Radians per second the turret with this weapon turns.
fn traverse(weapon: Weapon) -> f32 {
    use Weapon::*;
    match weapon {
        MachineGun | Autocannon => 2.6,
        AntiTank => 1.3,
        AntiAir | Manpads => 1.6,
        RocketArtillery | RocketPods => 1.1,
        Howitzer | NavalGun => 0.7,
        TankGun => 0.9,
        Icbm => 0.35,
        _ => 1.5,
    }
}

impl UnitKind {
    // Rows and columns of the production grid, in the order in which the catalog lists them.
    pub const WORKER: UnitKind = UnitKind(0);
    pub const RIFLEMAN: UnitKind = UnitKind(2);
    pub const ENGINEER: UnitKind = UnitKind(10);
    pub const CAR: UnitKind = UnitKind(36);
    pub const TRUCK: UnitKind = UnitKind(45);
    pub const IFV: UnitKind = UnitKind(46);
    pub const TANK: UnitKind = UnitKind(56);

    pub fn def(self) -> &'static UnitDef {
        let i = self.0 as usize;
        match CATALOG.units.get(i) {
            Some(def) => def,
            None => &OWN[i - CATALOG.units.len()].get().expect("a design").1,
        }
    }

    /// The kind that a design makes, if it can be built.
    pub fn own(design: &Design) -> Option<UnitKind> {
        Self::named(design, "")
    }

    /// The same, called like this if nobody has made it before.
    pub fn named(design: &Design, name: &'static str) -> Option<UnitKind> {
        if design.fault().is_some() {
            return None;
        }
        let name = || match name {
            "" => design.name().leak(),
            _ => name,
        };
        let known = |entry: &OnceLock<(Design, UnitDef)>| {
            let new = || (*design, UnitDef::of(design, name()));
            entry.get_or_init(new).0 == *design
        };
        let i = OWN.iter().position(known)?;
        Some(UnitKind((CATALOG.units.len() + i) as u16))
    }

    /// The design of a kind that a player has put together.
    pub fn design(self) -> Option<&'static Design> {
        let i = (self.0 as usize).checked_sub(CATALOG.units.len())?;
        OWN[i].get().map(|own| &own.0)
    }

    /// The kind with this number, whether of the catalog or a player's own.
    pub fn at(index: usize) -> Option<UnitKind> {
        let own = index.checked_sub(CATALOG.units.len());
        let known = own.is_none_or(|i| OWN.get(i).is_some_and(|e| e.get().is_some()));
        known.then_some(UnitKind(index as u16))
    }

    pub fn count() -> usize {
        CATALOG.units.len()
    }

    /// Finds its own way on the ground.
    pub fn walks(self) -> bool {
        self.def().domain == Domain::Land
    }

    /// Goes over or under the water.
    pub fn sails(self) -> bool {
        matches!(self.def().domain, Domain::Water | Domain::Deep)
    }

    /// Where it can be hit at this height.
    pub fn layer_at(self, height: f32) -> u8 {
        self.def().layer_at(height)
    }

    pub fn all() -> impl Iterator<Item = UnitKind> {
        (0..CATALOG.units.len() as u16).map(UnitKind)
    }

    pub fn index(self) -> usize {
        self.0 as usize
    }

    pub fn is_person(self) -> bool {
        self.def().class == Class::Human
    }

    pub fn fights(self) -> bool {
        self.def().range > 0.0
    }

    /// Has a weapon, if only one that is used by order, and so does no work.
    pub fn is_soldier(self) -> bool {
        self.def().weapons[0] != Weapon::None
    }

    pub fn flies(self) -> bool {
        self.def().domain == Domain::Air
    }

    /// Flies, but cannot hover.
    pub fn needs_runway(self) -> bool {
        self.flies() && !self.def().hovers()
    }

    /// Carries goods from one building to another when nobody tells it anything else.
    pub fn hauls(self) -> bool {
        let def = self.def();
        def.carries > 0 && !self.is_soldier() && (def.domain != Domain::Air || def.hovers())
    }

    /// The kind with this chassis and role.
    pub fn find(chassis: Chassis, role: &str) -> Option<UnitKind> {
        Self::all().find(|k| k.def().chassis == chassis && k.def().role == role)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_kinds_are_what_they_say() {
        let is = |kind: UnitKind, chassis, role| {
            assert_eq!((kind.def().chassis, kind.def().role), (chassis, role));
        };
        is(UnitKind::WORKER, Chassis::Worker, "Worker");
        is(UnitKind::RIFLEMAN, Chassis::LightInfantry, "Rifle");
        is(UnitKind::ENGINEER, Chassis::LightInfantry, "Engineer");
        is(UnitKind::CAR, Chassis::Car, "Cannon");
        is(UnitKind::TRUCK, Chassis::Truck, "Cargo");
        is(UnitKind::IFV, Chassis::Ifv, "Cannon");
        is(UnitKind::TANK, Chassis::Tank, "Tank gun");
    }

    #[test]
    fn every_chassis_can_be_built() {
        for category in Category::ALL {
            for (row, chassis) in category.rows().iter().enumerate() {
                let kinds = (0..category.columns().len()).filter_map(|c| category.cell(row, c));
                assert!(kinds.count() > 0, "{chassis:?}");
            }
        }
        for kind in UnitKind::all() {
            let def = kind.def();
            let useful = def.range > 0.0
                || def.carries > 0
                || def.radar > 0.0
                || def.jams > 0.0
                || def.weapons[0] != Weapon::None;
            assert!(useful && def.speed > 0.0 && def.build > 0.0, "{}", def.name);
        }
    }

    #[test]
    fn weight_slows_down() {
        let tank = UnitKind::TANK.def();
        assert!((tank.speed - 20.0 * (1.0 - 0.08 * 14.0 / 85.0)).abs() < 1e-3);
        // Too heavy for a car: it can hardly move.
        let car = UnitKind::find(Chassis::Car, "ICBM").unwrap().def();
        assert!((car.speed - 7.0).abs() < 1e-3);
    }

    #[test]
    fn prices_and_ranges_are_in_the_order_of_reality() {
        use crate::sim::machine::power::{USUALLY, price};
        use Weapon::*;
        let find = |chassis, role| UnitKind::find(chassis, role).unwrap();
        let units = [
            UnitKind::WORKER,
            UnitKind::RIFLEMAN,
            find(Chassis::MediumInfantry, "AT"),
            find(Chassis::Car, "Cannon"),
            find(Chassis::Ifv, "Cannon"),
            UnitKind::TANK,
            // A simple jet is a little cheaper than a tank here, because it is worth less in a battle.
            find(Chassis::AdvancedFighter, "Multi"),
            find(Chassis::Destroyer, "Multi"),
            find(Chassis::Battleship, "Multi"),
        ];
        for pair in units.windows(2) {
            let [a, b] = [pair[0].def(), pair[1].def()];
            assert!(
                price(a, &USUALLY) < price(b, &USUALLY),
                "{} {}",
                a.name,
                b.name
            );
            assert!(a.build <= b.build, "{} {}", a.name, b.name);
        }
        let weapons = [
            Rifle,
            MachineGun,
            Sniper,
            Autocannon,
            TankGun,
            AntiTank,
            Mortar,
            Howitzer,
            AntiAir,
            RocketArtillery,
            AntiShip,
            Cruise,
        ];
        for pair in weapons.windows(2) {
            assert!(pair[0].def().range < pair[1].def().range, "{pair:?}");
        }
        // Everything has a price, whatever it is made of.
        for def in UnitKind::all().map(UnitKind::def) {
            let [steel, oil, chips] = def.cost.goods;
            let all = [def.cost.money, def.cost.people, steel, oil, chips];
            assert!(
                def.cost.money > 0 && all.iter().all(|n| *n >= 0),
                "{}",
                def.name
            );
        }
    }
}
