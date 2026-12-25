//! Weapons, warheads and what they do to which armour. Numbers of `Weapons.cs` and `Combat.cs`.

use super::units::Goods;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Armor {
    None,
    Infantry,
    Light,
    Medium,
    Heavy,
    Hull,
    /// Of submarines.
    Pressure,
    Airframe,
    Structure,
}

impl Armor {
    pub const COUNT: usize = 9;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Warhead {
    None,
    Small,
    Medium,
    Heavy,
    Heat,
    Frag,
    Blast,
    BigBlast,
    Torpedo,
    Depth,
    Cluster,
    Smoke,
    AntiShip,
    Nuclear,
    Thermobaric,
    BunkerBuster,
    /// Switches radars and jammers off for a while.
    Emp,
}

impl Warhead {
    /// Share of the damage that gets through, by armour.
    pub fn effect(self) -> &'static [f32; Armor::COUNT] {
        const TABLE: [[f32; Armor::COUNT]; 17] = [
            [0.0; 9],
            [1.0, 1.0, 0.3, 0.15, 0.05, 0.1, 0.0, 0.2, 0.1],
            [1.0, 1.0, 0.8, 0.6, 0.3, 0.3, 0.0, 0.6, 0.3],
            [1.0, 1.0, 1.0, 0.85, 0.55, 0.5, 0.0, 0.2, 0.7],
            [1.0, 0.8, 1.0, 1.0, 1.0, 0.6, 0.0, 1.0, 0.8],
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            [1.0, 0.8, 0.7, 0.5, 0.4, 0.6, 0.0, 0.3, 1.0],
            [1.0, 0.85, 1.0, 0.9, 0.8, 0.8, 0.0, 0.2, 1.0],
            [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [0.0, 1.0, 0.9, 0.7, 0.15, 0.12, 0.0, 0.1, 0.15],
            [0.0; 9],
            [0.0, 0.0, 0.0, 0.0, 0.0, 1.2, 0.0, 0.0, 0.0],
            [1.0; 9],
            [1.0, 1.5, 1.0, 0.6, 0.05, 0.05, 0.02, 0.05, 1.2],
            [0.2, 0.2, 0.2, 0.2, 0.5, 0.2, 0.2, 0.2, 2.0],
            [0.0; 9],
        ];
        &TABLE[self as usize]
    }

    pub fn against(self, armor: Armor) -> f32 {
        self.effect()[armor as usize]
    }

    /// How much it is worth to fire it at an armour. Smoke and EMP do no harm, but are fired all the same.
    pub fn worth(self) -> &'static [f32; Armor::COUNT] {
        match self {
            Warhead::Smoke | Warhead::Emp => &[1.0; Armor::COUNT],
            _ => self.effect(),
        }
    }
}

/// Where a target is, as bits: what a weapon can reach is a sum of them.
pub mod layer {
    pub const GROUND: u8 = 1;
    pub const AIR: u8 = 2;
    pub const SURFACE: u8 = 4;
    pub const SUBMERGED: u8 = 8;
}

/// How a round gets to its target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Flight {
    /// Is there at once.
    Instant,
    /// Unguided, in an arc.
    Shell,
    Missile,
    Bomb,
    Torpedo,
    DepthCharge,
    Ballistic,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Launch {
    Direct,
    /// Straight up first.
    Vertical,
    /// Falls off an aircraft, then lights its motor.
    Drop,
}

/// What a missile homes on, which decides what can lead it astray.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Seeker {
    None,
    Heat,
    Radar,
}

/// How an aircraft brings the weapon to its target.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pass {
    Standoff,
    Strafe,
    Glide,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum Weapon {
    None,
    Rifle,
    MachineGun,
    Autocannon,
    TankGun,
    AntiTank,
    AntiAir,
    RocketPods,
    Howitzer,
    Bombs,
    NavalGun,
    Torpedo,
    DepthCharge,
    AirToAir,
    AirToGround,
    StrafeGun,
    StrafeRockets,
    GlideBomb,
    Icbm,
    AntiRadar,
    RocketArtillery,
    Mortar,
    Manpads,
    Sniper,
    Grenades,
    AntiShip,
    Cruise,
    /// Lays mines, never shoots.
    MineLayer,
    StrikeDrone,
    /// Takes something into orbit. Not a weapon, but it can be shot down like one.
    SpaceRocket,
    /// The beam of a satellite, for one tick.
    Beam,
}

pub struct WeaponDef {
    pub name: &'static str,
    pub range: f32,
    /// Closest it can hit.
    pub least: f32,
    /// Ticks between two shots or salvos.
    pub reload: u16,
    /// Shots of a salvo and ticks between them.
    pub salvo: u8,
    pub gap: u8,
    pub flight: Flight,
    pub launch: Launch,
    pub seeker: Seeker,
    pub pass: Pass,
    pub speed: f32,
    /// Radians per second and metres per second² of a guided round.
    pub turn: f32,
    pub push: f32,
    pub damage: f32,
    pub warhead: Warhead,
    /// Layers it can hit.
    pub hits: u8,
    /// How far shots stray, as a share of the distance.
    pub spread: f32,
    /// Hills and houses in between do not matter.
    pub indirect: bool,
    pub mass: f32,
    pub money: i32,
    pub goods: Goods,
    pub seconds: f32,
}

pub const NUCLEAR_RADIUS: f32 = 300.0;

impl WeaponDef {
    /// Radius of the explosion, 0 for rounds that only harm what they hit.
    pub fn blast(&self) -> f32 {
        match (self.flight, self.warhead) {
            (_, Warhead::Nuclear) => NUCLEAR_RADIUS,
            (_, Warhead::Emp) => 250.0,
            (Flight::DepthCharge, _) => 60.0,
            (Flight::Shell | Flight::Bomb, _) => 40.0,
            _ => 0.0,
        }
    }
}

const NOTHING: WeaponDef = WeaponDef {
    name: "",
    range: 0.0,
    least: 0.0,
    reload: 0,
    salvo: 1,
    gap: 0,
    flight: Flight::Instant,
    launch: Launch::Direct,
    seeker: Seeker::None,
    pass: Pass::Standoff,
    speed: 0.0,
    turn: 0.0,
    push: 0.0,
    damage: 0.0,
    warhead: Warhead::None,
    hits: 0,
    spread: 0.0,
    indirect: false,
    mass: 0.0,
    money: 0,
    goods: [0; 3],
    seconds: 0.0,
};

const fn gun(
    name: &'static str,
    range: f32,
    reload: u16,
    damage: f32,
    warhead: Warhead,
    hits: u8,
) -> WeaponDef {
    WeaponDef {
        name,
        range,
        reload,
        damage,
        warhead,
        hits,
        ..NOTHING
    }
}

/// What a weapon adds to a unit: mass, money, goods, seconds.
const fn costs(weapon: WeaponDef, mass: f32, money: i32, goods: Goods, seconds: f32) -> WeaponDef {
    WeaponDef {
        mass,
        money,
        goods,
        seconds,
        ..weapon
    }
}

const fn missile(weapon: WeaponDef, speed: f32, turn: f32, push: f32, seeker: Seeker) -> WeaponDef {
    WeaponDef {
        flight: Flight::Missile,
        speed,
        turn,
        push,
        seeker,
        ..weapon
    }
}

const fn thrown(weapon: WeaponDef, flight: Flight, speed: f32, spread: f32) -> WeaponDef {
    WeaponDef {
        flight,
        speed,
        spread,
        indirect: true,
        ..weapon
    }
}

const SHORT: f32 = 280.0;
const MEDIUM: f32 = 450.0;
const LONG: f32 = 700.0;
const SIEGE: f32 = 1400.0;
const STRATEGIC: f32 = 2200.0;
const AIR_SHORT: f32 = 700.0;
const AIR_LONG: f32 = 1400.0;
const SEA_GUN: f32 = 900.0;

pub(super) const DEFS: [WeaponDef; 31] = {
    use Launch::*;
    use Warhead::*;
    use layer::{AIR as A, GROUND as G, SUBMERGED as U, SURFACE as S};
    [
        NOTHING,
        costs(gun("Rifle", SHORT, 15, 8.0, Small, G), 1.0, 0, [0; 3], 1.0),
        costs(
            gun("Machine gun", MEDIUM, 6, 5.0, Small, G | A),
            1.5,
            31,
            [1, 0, 0],
            1.5,
        ),
        costs(
            gun("Autocannon", MEDIUM, 8, 12.0, Medium, G | A),
            4.0,
            4,
            [0; 3],
            2.0,
        ),
        costs(
            gun("Tank cannon", LONG, 40, 60.0, Heavy, G),
            14.0,
            16,
            [2, 0, 0],
            4.0,
        ),
        costs(
            missile(
                gun("Anti-tank missile", LONG, 60, 80.0, Heat, G | A),
                300.0,
                3.0,
                600.0,
                Seeker::Heat,
            ),
            6.0,
            21,
            [3, 1, 2],
            3.0,
        ),
        WeaponDef {
            launch: Vertical,
            indirect: true,
            ..costs(
                missile(
                    gun("Anti-air missile", AIR_LONG, 50, 70.0, Frag, A),
                    500.0,
                    4.5,
                    450.0,
                    Seeker::Heat,
                ),
                7.0,
                1,
                [0, 1, 0],
                3.0,
            )
        },
        WeaponDef {
            indirect: false,
            ..costs(
                thrown(
                    gun("Rocket pods", MEDIUM, 30, 40.0, Blast, G),
                    Flight::Shell,
                    250.0,
                    0.012,
                ),
                5.0,
                10,
                [2, 1, 0],
                2.0,
            )
        },
        costs(
            thrown(
                gun("Howitzer", SIEGE, 90, 50.0, Blast, G),
                Flight::Shell,
                200.0,
                0.018,
            ),
            18.0,
            18,
            [4, 0, 1],
            5.0,
        ),
        WeaponDef {
            ..costs(
                thrown(
                    gun("Bombs", 220.0, 80, 120.0, BigBlast, G | S),
                    Flight::Bomb,
                    0.0,
                    0.0,
                ),
                12.0,
                27,
                [3, 1, 0],
                3.0,
            )
        },
        costs(
            gun("Naval gun", SEA_GUN, 30, 50.0, Blast, S | G),
            16.0,
            25,
            [3, 0, 0],
            4.0,
        ),
        WeaponDef {
            turn: 1.5,
            ..costs(
                thrown(
                    gun("Torpedo", SEA_GUN, 70, 100.0, Torpedo, S | U),
                    Flight::Torpedo,
                    120.0,
                    0.0,
                ),
                14.0,
                28,
                [3, 1, 0],
                4.0,
            )
        },
        WeaponDef {
            ..costs(
                thrown(
                    gun("Depth charges", 300.0, 40, 90.0, Depth, U),
                    Flight::DepthCharge,
                    80.0,
                    0.0,
                ),
                8.0,
                12,
                [1, 1, 0],
                2.0,
            )
        },
        WeaponDef {
            launch: Drop,
            indirect: true,
            ..costs(
                missile(
                    gun("Air-to-air missile", AIR_LONG, 70, 60.0, Frag, A),
                    550.0,
                    5.0,
                    500.0,
                    Seeker::Heat,
                ),
                5.0,
                16,
                [2, 1, 1],
                3.0,
            )
        },
        WeaponDef {
            launch: Drop,
            ..costs(
                missile(
                    gun("Air-to-ground missile", AIR_LONG, 80, 90.0, Heat, G | S),
                    380.0,
                    2.5,
                    350.0,
                    Seeker::Radar,
                ),
                7.0,
                9,
                [1, 1, 1],
                3.0,
            )
        },
        WeaponDef {
            pass: Pass::Strafe,
            ..costs(
                gun("Strafing gun", SHORT, 2, 9.0, Medium, G | A),
                3.0,
                8,
                [2, 0, 0],
                2.0,
            )
        },
        WeaponDef {
            pass: Pass::Strafe,
            indirect: false,
            ..costs(
                thrown(
                    gun("Strafing rockets", MEDIUM, 10, 45.0, Blast, G | S),
                    Flight::Shell,
                    340.0,
                    0.01,
                ),
                4.0,
                6,
                [0, 1, 0],
                2.0,
            )
        },
        WeaponDef {
            pass: Pass::Glide,
            ..costs(
                thrown(
                    gun("Glide bomb", 2000.0, 120, 160.0, BigBlast, G | S),
                    Flight::Bomb,
                    260.0,
                    0.0,
                ),
                10.0,
                12,
                [1, 1, 0],
                4.0,
            )
        },
        WeaponDef {
            launch: Vertical,
            ..costs(
                thrown(
                    gun("ICBM", 90000.0, 400, 2000.0, Nuclear, G | S),
                    Flight::Ballistic,
                    2000.0,
                    0.0,
                ),
                60.0,
                98,
                [15, 5, 2],
                12.0,
            )
        },
        WeaponDef {
            launch: Drop,
            indirect: true,
            ..costs(
                missile(
                    gun("Anti-radar missile", 1600.0, 100, 100.0, Blast, G | A | S),
                    420.0,
                    3.5,
                    400.0,
                    Seeker::Radar,
                ),
                8.0,
                23,
                [3, 1, 3],
                4.0,
            )
        },
        WeaponDef {
            salvo: 8,
            gap: 5,
            ..costs(
                thrown(
                    gun("Rocket artillery", STRATEGIC, 600, 25.0, Blast, G),
                    Flight::Shell,
                    300.0,
                    0.035,
                ),
                22.0,
                31,
                [6, 2, 1],
                6.0,
            )
        },
        WeaponDef {
            least: 100.0,
            ..costs(
                thrown(
                    gun("Mortar", LONG, 70, 30.0, Blast, G),
                    Flight::Shell,
                    150.0,
                    0.012,
                ),
                6.0,
                9,
                [1, 0, 0],
                3.0,
            )
        },
        WeaponDef {
            indirect: true,
            ..costs(
                missile(
                    gun("Shoulder missile", AIR_SHORT, 70, 45.0, Frag, A),
                    420.0,
                    1.5,
                    300.0,
                    Seeker::Heat,
                ),
                4.0,
                19,
                [2, 0, 2],
                3.0,
            )
        },
        costs(
            gun("Sniper rifle", LONG, 80, 60.0, Small, G),
            2.0,
            7,
            [1, 0, 0],
            2.0,
        ),
        costs(
            thrown(
                gun("Grenade launcher", SHORT, 35, 28.0, Blast, G),
                Flight::Shell,
                140.0,
                0.01,
            ),
            3.0,
            3,
            [0; 3],
            2.0,
        ),
        WeaponDef {
            launch: Vertical,
            indirect: true,
            ..costs(
                missile(
                    gun("Anti-ship missile", 2400.0, 120, 160.0, AntiShip, S),
                    420.0,
                    2.2,
                    220.0,
                    Seeker::Radar,
                ),
                16.0,
                27,
                [3, 2, 3],
                6.0,
            )
        },
        WeaponDef {
            launch: Vertical,
            indirect: true,
            ..costs(
                missile(
                    gun("Cruise missile", 8000.0, 240, 160.0, BigBlast, G | S),
                    250.0,
                    1.7,
                    140.0,
                    Seeker::Radar,
                ),
                22.0,
                58,
                [8, 3, 6],
                8.0,
            )
        },
        costs(
            gun("Mine layer", 0.0, 0, 0.0, None, 0),
            6.0,
            12,
            [1, 0, 0],
            3.0,
        ),
        WeaponDef {
            indirect: true,
            ..costs(
                missile(
                    gun("Strike drone", 4000.0, 200, 110.0, Blast, G | S),
                    180.0,
                    2.6,
                    90.0,
                    Seeker::Radar,
                ),
                14.0,
                26,
                [3, 2, 2],
                6.0,
            )
        },
        WeaponDef {
            launch: Vertical,
            ..thrown(
                gun("Space rocket", 0.0, 0, 0.0, None, 0),
                Flight::Ballistic,
                600.0,
                0.0,
            )
        },
        thrown(
            gun("Laser beam", 0.0, 0, 400.0, Blast, G | S),
            Flight::Shell,
            0.0,
            0.0,
        ),
    ]
};

/// Most weapons a unit can have.
pub const SLOTS: usize = 6;

impl Weapon {
    pub const ALL: [Weapon; 28] = {
        use Weapon::*;
        [
            Rifle,
            MachineGun,
            Autocannon,
            TankGun,
            AntiTank,
            AntiAir,
            RocketPods,
            Howitzer,
            Bombs,
            NavalGun,
            Torpedo,
            DepthCharge,
            AirToAir,
            AirToGround,
            StrafeGun,
            StrafeRockets,
            GlideBomb,
            Icbm,
            AntiRadar,
            RocketArtillery,
            Mortar,
            Manpads,
            Sniper,
            Grenades,
            AntiShip,
            Cruise,
            MineLayer,
            StrikeDrone,
        ]
    };

    pub fn def(self) -> &'static WeaponDef {
        &DEFS[self as usize]
    }

    /// Rounds an aircraft takes along, if one of its stations holds that many times the usual (`AircraftAmmo.cs`).
    pub fn rounds(self, scale: u8) -> u8 {
        let station = match self.def().flight {
            Flight::Instant => 40,
            Flight::Shell => 14,
            Flight::Missile | Flight::Bomb | Flight::Torpedo => 2,
            Flight::DepthCharge => 4,
            Flight::Ballistic => return 1,
        };
        station * scale
    }

    /// Only fires when told to.
    pub fn is_manual(self) -> bool {
        matches!(self, Weapon::None | Weapon::Icbm | Weapon::MineLayer)
    }
}
