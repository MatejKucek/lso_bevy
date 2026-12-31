//! Units that players put together themselves: a chassis with weapons and equipment of their choice
//! (`UnitDesign.cs`, `UnitDesignOps.cs`). What it costs, weighs and can do follows from its parts.

use super::units::{Category, Chassis, Class, Domain, Goods, UnitKind};
use super::weapons::{SLOTS, Weapon};
use bevy::prelude::*;

/// Equipment that takes one of the places inside.
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize,
)]
#[repr(u8)]
pub enum Module {
    Cargo,
    Flares,
    Radar,
    /// Sees half as far again as the usual radar of aircraft.
    BigRadar,
    Sonar,
    Jammer,
    /// Repairs vehicles and buildings around it.
    Crane,
}

impl Module {
    pub const ALL: [Module; 7] = [
        Module::Cargo,
        Module::Flares,
        Module::Radar,
        Module::BigRadar,
        Module::Sonar,
        Module::Jammer,
        Module::Crane,
    ];

    pub fn name(self) -> &'static str {
        [
            "Cargo hold",
            "Flares",
            "Radar",
            "AWACS radar",
            "Sonar",
            "Jammer",
            "Repair crane",
        ][self as usize]
    }

    pub fn mass(self) -> f32 {
        [2.0, 2.0, 3.0, 6.0, 5.0, 6.0, 8.0][self as usize]
    }

    /// What it adds to a unit: money and goods, and seconds in the factory.
    pub fn price(self) -> (i32, Goods) {
        [
            (0, [0, 0, 0]),
            (8, [0, 0, 1]),
            (57, [2, 0, 2]),
            (174, [4, 0, 6]),
            (57, [2, 0, 2]),
            (72, [2, 0, 3]),
            (12, [2, 0, 0]),
        ][self as usize]
    }

    pub fn seconds(self) -> f32 {
        [0.0, 1.0, 3.0, 10.0, 3.0, 4.0, 2.0][self as usize]
    }

    pub fn fits(self, chassis: Chassis) -> bool {
        use Class::*;
        let def = chassis.def();
        let (air, class) = (def.domain == Domain::Air, def.class);
        let vehicle = matches!(class, LightVehicle | MediumVehicle | HeavyVehicle);
        match self {
            Module::Cargo => def.carries > 0,
            Module::Flares | Module::BigRadar => air,
            Module::Radar => !class.is_sub(),
            Module::Sonar => {
                matches!(def.domain, Domain::Water | Domain::Deep)
                    || matches!(class, Vtol | LightPlane | HeavyPlane)
            }
            Module::Jammer => true,
            Module::Crane => vehicle,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Design {
    pub chassis: Chassis,
    /// The most important first.
    pub weapons: [Weapon; SLOTS],
    pub modules: [Option<Module>; 2],
}

impl Design {
    pub fn bare(chassis: Chassis) -> Self {
        Self {
            chassis,
            weapons: [Weapon::None; SLOTS],
            modules: [None; 2],
        }
    }

    /// How many weapons and pieces of equipment it has room for.
    pub fn room(&self) -> (usize, usize) {
        let class = self.chassis.def().class;
        (class.mounts().min(SLOTS), class.extras().min(2))
    }

    pub fn armed(&self) -> impl Iterator<Item = Weapon> {
        self.weapons.into_iter().filter(|w| *w != Weapon::None)
    }

    pub fn equipped(&self) -> impl Iterator<Item = Module> {
        self.modules.into_iter().flatten()
    }

    /// Adds a weapon where there is room for one.
    pub fn arm(&mut self, weapon: Weapon) {
        let count = self.armed().count();
        if count < self.room().0 && weapons(self.chassis).contains(&weapon) {
            self.weapons[count] = weapon;
        }
    }

    /// Takes off the last one of these.
    pub fn disarm(&mut self, weapon: Weapon) {
        if let Some(i) = self.weapons.iter().rposition(|w| *w == weapon) {
            self.weapons[i..].rotate_left(1);
            self.weapons[SLOTS - 1] = Weapon::None;
        }
    }

    /// Puts a piece of equipment in, or takes it out again.
    pub fn switch(&mut self, module: Module) {
        let mut all: Vec<Module> = self.equipped().filter(|m| *m != module).collect();
        if all.len() == self.equipped().count() && all.len() < self.room().1 {
            all.push(module);
        }
        // Always in the same order, so that the same parts make the same unit.
        all.sort();
        self.modules = [all.first().copied(), all.get(1).copied()];
    }

    pub fn mass(&self) -> f32 {
        let arms: f32 = self.armed().map(|w| w.def().mass).sum();
        arms + self.equipped().map(Module::mass).sum::<f32>()
    }

    /// Why it cannot be built.
    pub fn fault(&self) -> Option<&'static str> {
        let fit = weapons(self.chassis);
        let count = self.armed().count();
        let (mounts, extras) = self.room();
        let twice = self.modules[0].is_some() && self.modules[0] == self.modules[1];
        if count == 0 && self.modules == [None; 2] {
            Some("Choose a weapon or some equipment")
        } else if self.weapons[..count].contains(&Weapon::None)
            || self.modules[0].is_none() && self.modules[1].is_some()
        {
            Some("There is a gap between its parts")
        } else if count > mounts || self.equipped().count() > extras || twice {
            Some("There is no room for all of it")
        } else if !self.armed().all(|w| fit.contains(&w))
            || !self.equipped().all(|m| m.fits(self.chassis))
        {
            Some("A part does not fit on this chassis")
        } else if count > 0 && self.equipped().any(|m| m == Module::Cargo) {
            Some("Whoever has weapons carries no goods")
        } else {
            None
        }
    }

    pub fn name(&self) -> String {
        let mut name = self.chassis.def().name.to_owned();
        let mut parts: Vec<(&str, usize)> = Vec::new();
        let all = self.armed().map(|w| w.def().name);
        for part in all.chain(self.equipped().map(Module::name)) {
            match parts.iter_mut().find(|p| p.0 == part) {
                Some(p) => p.1 += 1,
                None => parts.push((part, 1)),
            }
        }
        for (i, (part, count)) in parts.into_iter().enumerate() {
            name += if i == 0 { ": " } else { " + " };
            if count > 1 {
                name += &format!("{count} ");
            }
            name += &part.to_lowercase();
        }
        name
    }
}

/// Weapons that can be put on a chassis. The C# version offers all of them everywhere; these are the ones that
/// can be used from there.
pub fn weapons(chassis: Chassis) -> &'static [Weapon] {
    use Weapon::*;
    let def = chassis.def();
    match (chassis, def.domain, def.class) {
        (Chassis::Truck, ..) => &[],
        (Chassis::Worker, ..) => &[Rifle],
        (.., Class::Human) => &[
            Rifle, MachineGun, Sniper, Grenades, AntiTank, Manpads, Mortar, MineLayer,
        ],
        (_, Domain::Land, _) => &[
            MachineGun,
            Autocannon,
            TankGun,
            AntiTank,
            AntiAir,
            Grenades,
            RocketPods,
            RocketArtillery,
            Mortar,
            Howitzer,
            Icbm,
        ],
        (_, Domain::Water, _) => &[
            MachineGun,
            Autocannon,
            NavalGun,
            Howitzer,
            AntiAir,
            AntiShip,
            Torpedo,
            DepthCharge,
            StrikeDrone,
            Cruise,
            Icbm,
        ],
        (_, Domain::Deep, _) => &[Torpedo, DepthCharge, AntiAir, AntiShip, Cruise, Icbm],
        (.., Class::Vtol) => &[
            AirToAir,
            AirToGround,
            AntiTank,
            AntiShip,
            StrafeGun,
            StrafeRockets,
            GlideBomb,
            Bombs,
        ],
        (.., Class::Bomber) => &[
            AirToAir,
            AirToGround,
            AntiShip,
            AntiRadar,
            Cruise,
            GlideBomb,
            Icbm,
        ],
        (.., Class::HeavyPlane) => &[
            AirToAir,
            AirToGround,
            AntiShip,
            AntiRadar,
            Cruise,
            GlideBomb,
            Torpedo,
            DepthCharge,
        ],
        _ => &[
            AirToAir,
            AirToGround,
            AntiShip,
            AntiRadar,
            StrafeGun,
            StrafeRockets,
            GlideBomb,
        ],
    }
}

pub fn category(chassis: Chassis) -> Category {
    let mut all = Category::ALL.into_iter();
    let has = |c: &Category| c.rows().contains(&chassis);
    all.find(has).expect("every chassis is in a category")
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Job {
    /// Adds it to the list under a name, or puts it in the place of another one.
    Keep {
        owner: u8,
        design: Design,
        name: String,
        instead: Option<UnitKind>,
    },
    Drop {
        owner: u8,
        kind: UnitKind,
    },
}

/// What each side has put together, oldest first.
#[derive(Resource, Default, Clone, serde::Serialize)]
pub struct Designs {
    pub own: super::Each<Vec<UnitKind>>,
    /// What the side calls them, in the same order.
    names: super::Each<Vec<String>>,
}

/// Designs a side can have.
pub const MOST: usize = 54;
/// Goods a factory has room for.
const ROOM: Goods = [200; 3];

impl Designs {
    /// What this side calls a kind of unit.
    pub fn name(&self, owner: u8, kind: UnitKind) -> &str {
        let own = self.own[owner as usize].iter().position(|k| *k == kind);
        own.map_or(kind.def().name, |i| &self.names[owner as usize][i])
    }

    pub fn carry_out(&mut self, job: Job) {
        match job {
            Job::Keep {
                owner,
                design,
                name,
                instead,
            } => {
                let own = &mut self.own[owner as usize];
                let names = &mut self.names[owner as usize];
                let Some(kind) = UnitKind::own(&design) else {
                    return;
                };
                if !kind.def().cost.goods.iter().zip(ROOM).all(|(n, r)| *n <= r) {
                    return;
                }
                let place = |k| own.iter().position(|o| *o == k);
                match (place(kind), instead.and_then(place)) {
                    // The same parts again: only the name is new.
                    (Some(i), _) => names[i] = name,
                    (_, Some(i)) => (own[i], names[i]) = (kind, name),
                    _ if own.len() < MOST => {
                        own.push(kind);
                        names.push(name);
                    }
                    _ => {}
                }
            }
            // Those that have been made or ordered stay what they are.
            Job::Drop { owner, kind } => {
                if let Some(i) = self.own[owner as usize].iter().position(|k| *k == kind) {
                    self.own[owner as usize].remove(i);
                    self.names[owner as usize].remove(i);
                }
            }
        }
    }
}
