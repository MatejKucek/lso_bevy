//! Units that are ready to be ordered: the first row of the production panel. The second has those a player has put
//! together (`designer.rs`).

use crate::sim::designs::{self, Design, Module};
use crate::sim::units::{Category, Chassis, UnitKind};
use crate::sim::weapons::Weapon;
use std::sync::LazyLock;

/// Without a name it is called like its chassis.
type Preset = (&'static str, Chassis, &'static [Weapon], &'static [Module]);

const INFANTRY: &[Preset] = {
    use Chassis::*;
    use Weapon::*;
    &[
        ("Machine gunner", LightInfantry, &[MachineGun], &[]),
        ("Sniper", StealthInfantry, &[Sniper], &[]),
        ("Grenadier", LightInfantry, &[Grenades], &[]),
        ("Anti-tank", MediumInfantry, &[AntiTank], &[]),
        ("Anti-air", MediumInfantry, &[Manpads], &[]),
        ("Mortar", MediumInfantry, &[Mortar], &[]),
        ("Mine layer", MediumInfantry, &[MineLayer], &[]),
    ]
};

const VEHICLES: &[Preset] = {
    use Chassis::*;
    use Module::{Crane, Radar};
    use Weapon::*;
    &[
        ("Repair truck", Truck, &[], &[Crane]),
        ("Radar car", Car, &[MachineGun], &[Radar]),
        ("Scout car", Car, &[Autocannon], &[]),
        ("IFV", Ifv, &[Autocannon, AntiTank], &[]),
        ("Tank", Tank, &[TankGun, MachineGun], &[]),
        ("Tank hunter", Ifv, &[AntiTank, AntiTank], &[]),
        ("Anti-air", Ifv, &[AntiAir, AntiAir], &[Radar]),
        ("Rocket artillery", Ifv, &[RocketArtillery], &[]),
        ("Howitzer", Tank, &[Howitzer, MachineGun], &[]),
    ]
};

const NAVAL: &[Preset] = {
    use Chassis::*;
    use Module::{Cargo, Radar, Sonar};
    use Weapon::*;
    &[
        ("", CargoShip, &[], &[Cargo, Radar]),
        ("", Corvette, &[Autocannon], &[Radar, Sonar]),
        ("", Destroyer, &[NavalGun, AntiAir], &[Radar, Sonar]),
        (
            "",
            Battleship,
            &[NavalGun, AntiAir, Howitzer],
            &[Radar, Sonar],
        ),
        (
            "",
            LightCarrier,
            &[NavalGun, StrikeDrone, AntiShip, Autocannon],
            &[Radar],
        ),
        ("", Carrier, &[Autocannon, AntiAir, Autocannon], &[Radar]),
        ("", DroneBoat, &[Autocannon], &[Radar]),
        ("", SubDrone, &[Torpedo], &[]),
        ("", Submarine, &[Torpedo, DepthCharge, AntiAir], &[Sonar]),
        (
            "Missile sub",
            MissileSub,
            &[Torpedo, Cruise, Cruise],
            &[Sonar],
        ),
    ]
};

const HOVERING: &[Preset] = {
    use Module::{Cargo, Flares, Radar};
    use Weapon::*;
    &[
        ("", Chassis::Drone, &[AntiTank], &[Flares]),
        ("", Chassis::CargoDrone, &[], &[Cargo]),
        ("", Chassis::CargoHelicopter, &[], &[Cargo, Flares]),
        (
            "",
            Chassis::Vtol,
            &[AntiTank, AntiTank, StrafeRockets, StrafeRockets, StrafeGun],
            &[Flares, Radar],
        ),
    ]
};

const TACTICAL: &[Preset] = {
    use Chassis::*;
    use Module::{Flares, Radar};
    use Weapon::*;
    &[
        ("", LoiterDrone, &[AirToGround, AirToGround], &[]),
        (
            "",
            GlideDrone,
            &[AirToGround, AirToGround, StrafeGun],
            &[Radar],
        ),
        ("", LightFighter, &[AirToAir, AirToAir], &[Radar]),
        (
            "",
            Jet,
            &[AirToGround, AirToGround, AirToAir, AirToAir],
            &[Radar],
        ),
        (
            "",
            HeavyFighter,
            &[AirToAir, AirToAir, AirToAir, AirToAir],
            &[Flares, Radar],
        ),
        (
            "",
            AdvancedFighter,
            &[AirToAir, AirToAir, AirToGround, AirToGround],
            &[Radar],
        ),
        (
            "Light attack",
            LightAttack,
            &[StrafeRockets, StrafeRockets, GlideBomb],
            &[Radar],
        ),
        (
            "Armoured attack",
            ArmoredAttack,
            &[AirToGround, AirToGround, StrafeGun],
            &[Flares],
        ),
    ]
};

const HEAVY: &[Preset] = {
    use Chassis::*;
    use Module::{BigRadar, Cargo, Flares, Jammer, Radar};
    use Weapon::*;
    &[
        ("", StrikeJet, &[GlideBomb, GlideBomb, AirToAir], &[Radar]),
        (
            "",
            HeavyBomber,
            &[GlideBomb, GlideBomb, GlideBomb, GlideBomb, GlideBomb],
            &[Flares, Radar],
        ),
        ("", StealthBomber, &[Cruise, Cruise, GlideBomb], &[Flares]),
        ("", StrategicRecon, &[], &[BigRadar, Jammer]),
        ("", Awacs, &[], &[Flares, BigRadar]),
        ("", CargoPlane, &[], &[Cargo, Flares]),
    ]
};

fn made((name, chassis, weapons, modules): &Preset) -> UnitKind {
    let mut design = Design::bare(*chassis);
    weapons.iter().for_each(|w| design.arm(*w));
    modules.iter().for_each(|m| design.switch(*m));
    let name = if name.is_empty() {
        chassis.def().name
    } else {
        name
    };
    UnitKind::named(&design, name).unwrap_or_else(|| panic!("{name}: {:?}", design.fault()))
}

static ALL: LazyLock<[Vec<UnitKind>; 6]> = LazyLock::new(|| {
    Category::ALL.map(|category| {
        // What a match begins with keeps its place in the catalog, and nobody can put an engineer together.
        let (first, list, last): (&[UnitKind], _, &[UnitKind]) = match category {
            Category::Infantry => (
                &[UnitKind::WORKER, UnitKind::RIFLEMAN],
                INFANTRY,
                &[UnitKind::ENGINEER],
            ),
            Category::Vehicles => (&[UnitKind::TRUCK], VEHICLES, &[]),
            Category::Naval => (&[], NAVAL, &[]),
            Category::Vtol => (&[], HOVERING, &[]),
            Category::TacticalAir => (&[], TACTICAL, &[]),
            Category::HeavyAir => (&[], HEAVY, &[]),
        };
        let first = first.iter().copied();
        first
            .chain(list.iter().map(made))
            .chain(last.iter().copied())
            .collect()
    })
});

/// The ready-made units of a category, at most ten.
pub fn of(category: Category) -> &'static [UnitKind] {
    &ALL[category as usize]
}

/// What a chassis looks like: the ready-made unit on it, or with its first weapon.
pub fn hull(chassis: Chassis) -> Design {
    let all = of(designs::category(chassis)).iter();
    if let Some(kind) = all.copied().find(|k| k.def().chassis == chassis) {
        return parts(kind);
    }
    let mut design = Design::bare(chassis);
    let first = designs::weapons(chassis).iter().take(1);
    first.for_each(|w| design.arm(*w));
    design
}

/// The parts a kind of unit consists of, whether of the catalog or put together.
pub fn parts(kind: UnitKind) -> Design {
    if let Some(design) = kind.design() {
        return *design;
    }
    let def = kind.def();
    let mut design = Design::bare(def.chassis);
    design.weapons = def.weapons;
    let has = [
        (Module::Cargo, def.carries > 0),
        (Module::Flares, def.flares),
        (Module::Radar, def.radar > 0.0),
        (Module::Sonar, def.sonar > 0.0),
        (Module::Jammer, def.jams > 0.0),
    ];
    for (module, _) in has.into_iter().filter(|h| h.1) {
        design.switch(module);
    }
    design
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_made_units_have_all_their_parts() {
        let lists = [INFANTRY, VEHICLES, NAVAL, HOVERING, TACTICAL, HEAVY];
        for (name, chassis, weapons, modules) in lists.iter().copied().flatten() {
            let design = parts(made(&(name, *chassis, weapons, modules)));
            assert_eq!(design.armed().count(), weapons.len(), "{name} {chassis:?}");
            assert_eq!(
                design.equipped().count(),
                modules.len(),
                "{name} {chassis:?}"
            );
        }
        for category in Category::ALL {
            let all = of(category);
            assert!((1..=10).contains(&all.len()));
            for kind in all {
                assert_eq!(kind.def().category, category, "{}", kind.def().name);
                assert!(kind.def().name.len() <= 16, "{}", kind.def().name);
                assert!(kind.def().speed > 0.4 * kind.def().chassis.def().speed);
            }
        }
    }
}
