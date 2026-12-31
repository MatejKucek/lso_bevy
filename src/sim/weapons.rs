//! Weapons, warheads and what they do to which armour. How the numbers were found is in `docs/parts/balance.md`.

use super::units::Goods;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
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
            [1.0, 1.0, 0.3, 0.05, 0.01, 0.02, 0.0, 0.2, 0.05],
            [1.0, 1.0, 1.0, 0.6, 0.12, 0.2, 0.0, 0.8, 0.25],
            [1.0, 1.0, 1.0, 0.85, 0.55, 0.5, 0.0, 0.2, 0.7],
            [1.0, 0.8, 1.0, 1.0, 1.0, 0.6, 0.0, 1.0, 0.6],
            [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            [1.0, 0.8, 0.7, 0.4, 0.2, 0.5, 0.0, 0.3, 1.0],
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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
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
    /// Of the explosion; 0 for rounds that only harm what they hit.
    pub radius: f32,
    pub mass: f32,
    pub money: i32,
    pub goods: Goods,
    pub seconds: f32,
}

pub const NUCLEAR_RADIUS: f32 = 300.0;

impl WeaponDef {
    /// Radius of the explosion, 0 for rounds that only harm what they hit.
    pub fn blast(&self) -> f32 {
        match self.warhead {
            Warhead::Nuclear => NUCLEAR_RADIUS,
            Warhead::Emp => 250.0,
            // Each of the small charges.
            Warhead::Cluster => 35.0,
            _ => self.radius,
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
    radius: 0.0,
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

// How far each weapon reaches follows from how far its model reaches in the world: 27.3 times the metres there to the
// power of 0.4. That keeps the order and most of the difference, and an army still fits on a map of 4 km. Rates of
// fire are real ones. Damage is made so that it takes as many hits as in the world: a tank is lost after two of a tank
// gun or an anti-tank missile, an aircraft after one of a large missile, a frigate after two missiles or one torpedo.
// Prices are what keeps all of this in balance: see `docs/parts/balance.md` and `lso_bevy bench balance`.
pub(super) const DEFS: [WeaponDef; 31] = {
    use Launch::*;
    use Warhead::*;
    use layer::{AIR as A, GROUND as G, SUBMERGED as U, SURFACE as S};
    [
        NOTHING,
        // Assault rifle, 400 m.
        costs(gun("Rifle", 300.0, 15, 8.0, Small, G), 1.0, 0, [0; 3], 1.0),
        // 7.62 mm, 1.1 km.
        costs(
            gun("Machine gun", 450.0, 6, 7.0, Small, G | A),
            1.5,
            15,
            [1, 0, 0],
            1.5,
        ),
        // 30 mm, 2.5 km.
        costs(
            gun("Autocannon", 620.0, 8, 14.0, Medium, G | A),
            4.0,
            31,
            [3, 0, 1],
            2.5,
        ),
        // 120 mm, 3.4 km.
        costs(
            gun("Tank cannon", 700.0, 120, 240.0, Heavy, G),
            14.0,
            178,
            [19, 0, 1],
            8.0,
        ),
        // Javelin, 4 km.
        costs(
            missile(
                gun("Anti-tank missile", 750.0, 160, 260.0, Heat, G | A),
                300.0,
                3.0,
                600.0,
                Seeker::Heat,
            ),
            6.0,
            46,
            [2, 0, 1],
            2.5,
        ),
        // NASAMS, Buk: 30 km.
        WeaponDef {
            launch: Vertical,
            indirect: true,
            ..costs(
                missile(
                    gun("Anti-air missile", 1700.0, 100, 150.0, Frag, A),
                    500.0,
                    4.5,
                    450.0,
                    Seeker::Heat,
                ),
                7.0,
                52,
                [5, 4, 2],
                4.5,
            )
        },
        // 70 mm rockets from the ground, 1.8 km.
        WeaponDef {
            indirect: false,
            radius: 15.0,
            ..costs(
                thrown(
                    gun("Rocket pods", 550.0, 30, 40.0, Blast, G),
                    Flight::Shell,
                    250.0,
                    0.012,
                ),
                5.0,
                17,
                [2, 1, 0],
                1.5,
            )
        },
        // 155 mm, 24 km.
        WeaponDef {
            radius: 45.0,
            ..costs(
                thrown(
                    gun("Howitzer", 1550.0, 160, 70.0, Blast, G),
                    Flight::Shell,
                    220.0,
                    0.018,
                ),
                18.0,
                36,
                [4, 0, 0],
                2.5,
            )
        },
        // 250 kg, let go of above the target.
        WeaponDef {
            radius: 50.0,
            ..costs(
                thrown(
                    gun("Bombs", 220.0, 80, 220.0, BigBlast, G | S),
                    Flight::Bomb,
                    0.0,
                    0.0,
                ),
                12.0,
                41,
                [4, 1, 0],
                2.5,
            )
        },
        // 127 mm, 22 km.
        costs(
            gun("Naval gun", 1500.0, 30, 50.0, Blast, S | G),
            16.0,
            304,
            [32, 0, 2],
            11.5,
        ),
        // Between a light one, 11 km, and a heavy one, 38 km.
        WeaponDef {
            turn: 1.5,
            ..costs(
                thrown(
                    gun("Torpedo", 1300.0, 300, 450.0, Torpedo, S | U),
                    Flight::Torpedo,
                    120.0,
                    0.0,
                ),
                14.0,
                202,
                [16, 10, 3],
                10.0,
            )
        },
        WeaponDef {
            radius: 60.0,
            ..costs(
                thrown(
                    gun("Depth charges", 300.0, 100, 200.0, Depth, U),
                    Flight::DepthCharge,
                    80.0,
                    0.0,
                ),
                8.0,
                25,
                [2, 1, 0],
                2.0,
            )
        },
        // AMRAAM and its like, 45 km.
        WeaponDef {
            launch: Drop,
            indirect: true,
            ..costs(
                missile(
                    gun("Air-to-air missile", 2000.0, 80, 150.0, Frag, A),
                    600.0,
                    5.0,
                    500.0,
                    Seeker::Heat,
                ),
                5.0,
                19,
                [1, 1, 1],
                2.0,
            )
        },
        // Maverick, 22 km.
        WeaponDef {
            launch: Drop,
            ..costs(
                missile(
                    gun("Air-to-ground missile", 1500.0, 80, 260.0, Heat, G | S),
                    380.0,
                    2.5,
                    350.0,
                    Seeker::Radar,
                ),
                7.0,
                19,
                [1, 1, 1],
                2.0,
            )
        },
        // 30 mm, 1.1 km.
        WeaponDef {
            pass: Pass::Strafe,
            ..costs(
                gun("Strafing gun", 450.0, 2, 10.0, Medium, G | A),
                3.0,
                38,
                [2, 0, 0],
                2.0,
            )
        },
        // 70 mm, 2.8 km.
        WeaponDef {
            pass: Pass::Strafe,
            indirect: false,
            radius: 15.0,
            ..costs(
                thrown(
                    gun("Strafing rockets", 650.0, 10, 40.0, Blast, G | S),
                    Flight::Shell,
                    340.0,
                    0.01,
                ),
                4.0,
                25,
                [1, 1, 0],
                2.0,
            )
        },
        // 250 kg with wings, 46 km from as high as it can be dropped.
        WeaponDef {
            pass: Pass::Glide,
            radius: 50.0,
            ..costs(
                thrown(
                    gun("Glide bomb", 2000.0, 120, 240.0, BigBlast, G | S),
                    Flight::Bomb,
                    260.0,
                    0.0,
                ),
                10.0,
                71,
                [6, 4, 2],
                5.0,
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
                243,
                [34, 25, 8],
                16.0,
            )
        },
        // HARM, 100 km: farther than what it is after.
        WeaponDef {
            launch: Drop,
            indirect: true,
            ..costs(
                missile(
                    gun("Anti-radar missile", 2700.0, 100, 160.0, Blast, G | A | S),
                    420.0,
                    3.5,
                    400.0,
                    Seeker::Radar,
                ),
                8.0,
                43,
                [4, 4, 1],
                4.0,
            )
        },
        // 227 mm, 75 km. A launcher needs minutes for the next salvo.
        WeaponDef {
            salvo: 8,
            gap: 5,
            radius: 45.0,
            ..costs(
                thrown(
                    gun("Rocket artillery", 2400.0, 1200, 60.0, Blast, G),
                    Flight::Shell,
                    300.0,
                    0.035,
                ),
                22.0,
                97,
                [9, 4, 1],
                5.5,
            )
        },
        // 81 mm, 5.6 km.
        WeaponDef {
            least: 100.0,
            radius: 30.0,
            ..costs(
                thrown(
                    gun("Mortar", 860.0, 80, 35.0, Blast, G),
                    Flight::Shell,
                    150.0,
                    0.012,
                ),
                6.0,
                36,
                [3, 0, 0],
                2.0,
            )
        },
        // Stinger, 4.8 km.
        WeaponDef {
            indirect: true,
            ..costs(
                missile(
                    gun("Shoulder missile", 810.0, 200, 100.0, Frag, A),
                    420.0,
                    1.5,
                    300.0,
                    Seeker::Heat,
                ),
                4.0,
                17,
                [1, 0, 1],
                2.0,
            )
        },
        // 8.6 mm, 1.5 km.
        costs(
            gun("Sniper rifle", 510.0, 80, 60.0, Small, G),
            2.0,
            20,
            [1, 0, 0],
            2.0,
        ),
        // 40 mm, 400 m.
        WeaponDef {
            radius: 12.0,
            ..costs(
                thrown(
                    gun("Grenade launcher", 300.0, 40, 30.0, Blast, G),
                    Flight::Shell,
                    140.0,
                    0.01,
                ),
                3.0,
                10,
                [0; 3],
                2.0,
            )
        },
        // Harpoon, 130 km.
        WeaponDef {
            launch: Vertical,
            indirect: true,
            ..costs(
                missile(
                    gun("Anti-ship missile", 3000.0, 400, 350.0, AntiShip, S),
                    420.0,
                    2.2,
                    220.0,
                    Seeker::Radar,
                ),
                16.0,
                157,
                [13, 11, 4],
                9.5,
            )
        },
        // Tomahawk, 1500 km.
        WeaponDef {
            launch: Vertical,
            indirect: true,
            radius: 60.0,
            ..costs(
                missile(
                    gun("Cruise missile", 8000.0, 600, 500.0, BigBlast, G | S),
                    250.0,
                    1.7,
                    140.0,
                    Seeker::Radar,
                ),
                22.0,
                119,
                [10, 9, 3],
                8.0,
            )
        },
        costs(
            gun("Mine layer", 0.0, 0, 0.0, None, 0),
            6.0,
            15,
            [1, 0, 0],
            3.0,
        ),
        // Harop, 250 km.
        WeaponDef {
            indirect: true,
            radius: 20.0,
            ..costs(
                missile(
                    gun("Strike drone", 4000.0, 300, 160.0, Blast, G | S),
                    180.0,
                    2.6,
                    90.0,
                    Seeker::Radar,
                ),
                14.0,
                45,
                [5, 5, 2],
                4.5,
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
        WeaponDef {
            radius: 40.0,
            ..thrown(
                gun("Laser beam", 0.0, 0, 400.0, Blast, G | S),
                Flight::Shell,
                0.0,
                0.0,
            )
        },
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
