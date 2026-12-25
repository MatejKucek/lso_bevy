//! Which model each kind of unit has, and where its turrets sit. Numbers of the C# version's
//! `VehicleSockets.g.cs`, `TurretSockets.g.cs`, `NavalHullSockets.g.cs` and `NavalTurretSockets.g.cs`.

use crate::sim::units::{Chassis, Class, Domain, UnitDef, UnitKind};
use crate::sim::weapons::{SLOTS, Weapon};
use bevy::math::{Vec3, vec3};

/// A turret on a unit.
#[derive(Clone, Copy)]
pub struct Mount {
    pub model: usize,
    /// On the body, and the muzzle from there.
    pub seat: Vec3,
    pub muzzle: Vec3,
}

pub struct Look {
    pub body: usize,
    /// In the order of its weapons.
    pub mounts: [Option<Mount>; SLOTS],
    /// Half the size of a unit as it looks.
    pub size: f32,
    pub person: bool,
    pub rotors: bool,
}

/// Names of the models, and how each kind of unit is put together from them.
#[derive(Default)]
pub struct Looks {
    pub models: Vec<&'static str>,
    pub looks: Vec<Look>,
}

pub fn is_animated(model: &str) -> bool {
    model.ends_with("Human")
}

pub(super) fn body(def: &UnitDef) -> &'static str {
    use Chassis::*;
    let carrier = def.has(Weapon::Icbm) || def.has(Weapon::RocketArtillery);
    if def.domain == Domain::Land && carrier {
        return "Tel";
    }
    match def.chassis {
        Worker => "UnarmoredHuman",
        LightInfantry => "LightArmorHuman",
        MediumInfantry => "MediumArmorHuman",
        HeavyInfantry => "HeavyArmorHuman",
        StealthInfantry => "StealthHuman",
        Car => "Hammer",
        Truck => "Truck",
        Ifv => "Apc",
        Tank => "Tank",
        Autonomous => "Pickup",
        Corvette => "Boat",
        CargoShip | Destroyer => "Corvette",
        Battleship => "Destroyer",
        LightCarrier => "Cruiser",
        Carrier => "Carrier",
        DroneBoat => "Drone",
        SubDrone => "LightSub",
        Submarine => "MediumSub",
        MissileSub => "HeavySub",
        Drone | CargoDrone => "QuadDrone",
        CargoHelicopter => "TransportHelicopter",
        Vtol => "AttackHelicopter",
        LoiterDrone => "LoiterDrone",
        GlideDrone => "AttackDrone",
        LightFighter => "Air_f5a",
        Jet => "Air_f16a",
        HeavyFighter => "Air_f15c",
        AdvancedFighter => "Air_su47",
        LightAttack => "Air_a7",
        ArmoredAttack => "Air_a10",
        StrikeJet => "Air_f111f",
        HeavyBomber => "Air_b52h",
        StealthBomber => "StealthBomber",
        StrategicRecon => "Air_sr71",
        Awacs => "AWACS",
        CargoPlane => "HeavyPlane",
    }
}

/// Model and muzzle of the turret for a weapon on a vehicle.
fn land_turret(weapon: Weapon) -> Option<(&'static str, Vec3)> {
    use Weapon::*;
    Some(match weapon {
        MachineGun => ("TurretMachineGun", vec3(1.5, 0.51, 0.0)),
        Autocannon => ("TurretGatlingGun", vec3(0.9, 0.51, 0.0)),
        Grenades => ("TurretGrenadeLauncher", vec3(0.88, 0.51, 0.0)),
        RocketPods | RocketArtillery | AntiShip | Cruise => {
            ("TurretRocketLauncher", vec3(0.95, 0.84, 0.0))
        }
        AntiTank => ("TurretAtMissileLauncher", vec3(1.29, 0.84, 0.0)),
        AntiAir | Manpads => ("TurretAaMissileLauncher", vec3(0.536, 1.117, 0.0)),
        Howitzer | Mortar => ("TurretArtillery", vec3(6.562, 2.171, 0.0)),
        TankGun | NavalGun => ("TurretMainShellGun", vec3(6.3, 0.21, 0.0)),
        Icbm => ("TurretIcbmLauncher", vec3(2.801, 4.742, 0.0)),
        _ => return Option::None,
    })
}

fn naval_turret(weapon: Weapon, heavy: bool) -> Option<(&'static str, Vec3)> {
    use Weapon::*;
    Some(match weapon {
        Howitzer => ("NavalTurretCannon", vec3(21.5, 1.6, 0.0)),
        NavalGun if heavy => ("NavalTurretCannon", vec3(21.5, 1.6, 0.0)),
        NavalGun | MachineGun | Rifle => ("NavalTurretLightGun", vec3(7.2, 1.2, 0.0)),
        Autocannon => ("NavalTurretGatling", vec3(4.6, 1.55, 0.0)),
        AntiAir | Manpads => ("NavalTurretAaMissile", vec3(1.53, 1.71, 0.0)),
        AntiShip | AntiTank | RocketPods => ("NavalTurretAntiShipMissile", vec3(3.292, 3.689, 0.0)),
        Cruise | AntiRadar => ("NavalTurretCruiseMissile", vec3(1.5, 2.11, 0.0)),
        Icbm => ("NavalTurretIcbm", vec3(0.2, 5.62, 0.0)),
        Torpedo => ("NavalTurretTorpedo", vec3(4.2, 1.82, 0.0)),
        DepthCharge => ("NavalTurretDepthCharge", vec3(2.054, 2.989, 0.0)),
        StrikeDrone => ("NavalTurretDroneStrike", vec3(5.31, 3.272, 0.0)),
        _ => return Option::None,
    })
}

/// Places for turrets on a body.
pub(super) fn seats(model: &str) -> Vec<Vec3> {
    match model {
        "Hammer" => vec![vec3(-0.42, 2.261, 0.0)],
        "Apc" => vec![vec3(-0.859, 2.789, 0.0)],
        "Tank" => vec![vec3(0.15, 1.483, 0.0)],
        "Pickup" => vec![vec3(-1.74, 1.54, 0.0)],
        "Tel" => vec![vec3(-1.95, 2.46, 0.0)],
        "Boat" => vec![vec3(4.4, 3.447, 0.0)],
        "Corvette" => vec![vec3(13.0, 4.796, 0.0), vec3(-18.8, 3.776, 0.0)],
        "Destroyer" => vec![
            vec3(24.0, 6.365, 0.0),
            vec3(-18.4, 5.793, 0.0),
            vec3(-30.0, 4.781, 0.0),
        ],
        "Cruiser" => vec![
            vec3(38.6, 7.61, 0.0),
            vec3(22.4, 5.81, 0.0),
            vec3(-30.0, 5.314, 0.0),
            vec3(-48.5, 4.108, 0.0),
        ],
        "Carrier" => vec![
            vec3(52.0, 12.43, -24.4),
            vec3(52.0, 12.43, 24.4),
            vec3(-52.0, 12.43, -24.4),
        ],
        _ => vec![],
    }
}

impl Looks {
    pub fn new() -> Self {
        let mut looks = Self::default();
        // Players may put anything on a chassis, so all turrets are there from the start.
        for weapon in Weapon::ALL {
            let naval = [false, true].map(|heavy| naval_turret(weapon, heavy));
            for (name, _) in naval.into_iter().chain([land_turret(weapon)]).flatten() {
                looks.model(name);
            }
        }
        for kind in UnitKind::all() {
            let look = looks.put_together(kind.def());
            looks.looks.push(look);
        }
        looks
    }

    fn model(&mut self, name: &'static str) -> usize {
        self.models
            .iter()
            .position(|m| *m == name)
            .unwrap_or_else(|| {
                self.models.push(name);
                self.models.len() - 1
            })
    }

    pub fn put_together(&mut self, def: &UnitDef) -> Look {
        let name = body(def);
        let body = self.model(name);
        let mut mounts = [None; SLOTS];
        let naval = matches!(def.domain, Domain::Water);
        let mut seats = seats(name).into_iter();
        for (mount, weapon) in mounts.iter_mut().zip(def.armed()) {
            let heavy = matches!(def.class, Class::Destroyer | Class::Cruiser);
            let turret = if naval {
                naval_turret(weapon, heavy)
            } else {
                land_turret(weapon)
            };
            if let Some((model, muzzle)) = turret
                && let Some(seat) = seats.next()
            {
                *mount = Some(Mount {
                    model: self.model(model),
                    seat,
                    muzzle,
                });
            }
        }
        let person = def.class == Class::Human;
        let size = match name {
            _ if person => 0.9,
            "Tel" => 5.21,
            _ => def.radius,
        };
        Look {
            body,
            mounts,
            size,
            person,
            rotors: !super::rotors::of(name).is_empty(),
        }
    }
}
