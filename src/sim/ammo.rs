//! What weapons can be loaded with besides their usual rounds. Their kinds are those of `AmmoDefs` in `Weapons.cs`.

use super::weapons::{DEFS, Warhead, Weapon, WeaponDef};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Ammo {
    #[default]
    Usual,
    /// Splits into eight small charges above the target.
    Cluster,
    Smoke,
    Precision,
    Thermobaric,
    HighExplosive,
    ArmorPiercing,
    BunkerBuster,
    Emp,
}

impl Ammo {
    pub const ALL: [Ammo; 9] = [
        Ammo::Usual,
        Ammo::Cluster,
        Ammo::Smoke,
        Ammo::Precision,
        Ammo::Thermobaric,
        Ammo::HighExplosive,
        Ammo::ArmorPiercing,
        Ammo::BunkerBuster,
        Ammo::Emp,
    ];

    pub fn name(self) -> &'static str {
        [
            "Usual",
            "Cluster",
            "Smoke",
            "Precision",
            "Thermobaric",
            "Explosive",
            "Piercing",
            "Bunker",
            "EMP",
        ][self as usize]
    }
}

struct Load {
    weapon: Weapon,
    ammo: Ammo,
    def: WeaponDef,
}

const fn load(weapon: Weapon, ammo: Ammo, damage: f32, warhead: Warhead, spread: f32) -> Load {
    Load {
        weapon,
        ammo,
        def: WeaponDef {
            damage,
            warhead,
            spread,
            ..DEFS[weapon as usize]
        },
    }
}

static LOADS: [Load; 16] = {
    use Ammo::{ArmorPiercing, HighExplosive, Precision};
    use Warhead::{Blast, BunkerBuster, Cluster, Emp, Heavy, Smoke, Thermobaric};
    use Weapon::*;
    let precise = load(Howitzer, Precision, 90.0, Blast, 0.001);
    [
        load(Howitzer, Ammo::Cluster, 90.0, Cluster, 0.022),
        load(Howitzer, Ammo::Smoke, 0.0, Smoke, 0.020),
        Load {
            def: WeaponDef {
                reload: 240,
                ..precise.def
            },
            ..precise
        },
        load(Howitzer, Ammo::Thermobaric, 70.0, Thermobaric, 0.018),
        load(TankGun, HighExplosive, 220.0, Blast, 0.0),
        load(NavalGun, ArmorPiercing, 65.0, Heavy, 0.0),
        load(RocketArtillery, Ammo::Cluster, 60.0, Cluster, 0.040),
        load(RocketArtillery, Ammo::Smoke, 0.0, Smoke, 0.038),
        load(Mortar, Ammo::Smoke, 0.0, Smoke, 0.014),
        load(Bombs, Ammo::Thermobaric, 220.0, Thermobaric, 0.0),
        load(Bombs, Ammo::BunkerBuster, 220.0, BunkerBuster, 0.0),
        load(Bombs, Ammo::Emp, 0.0, Emp, 0.0),
        load(GlideBomb, Ammo::Thermobaric, 240.0, Thermobaric, 0.0),
        load(GlideBomb, Ammo::BunkerBuster, 240.0, BunkerBuster, 0.0),
        load(GlideBomb, Ammo::Emp, 0.0, Emp, 0.0),
        load(Cruise, Ammo::Emp, 0.0, Emp, 0.0),
    ]
};

impl Weapon {
    /// The weapon as it is when it fires this.
    pub fn with(self, ammo: Ammo) -> &'static WeaponDef {
        if ammo == Ammo::Usual {
            return self.def();
        }
        let load = LOADS.iter().find(|l| l.weapon == self && l.ammo == ammo);
        load.map_or(self.def(), |l| &l.def)
    }

    /// Whether it has rounds of this kind.
    pub fn takes(self, ammo: Ammo) -> bool {
        ammo == Ammo::Usual || LOADS.iter().any(|l| l.weapon == self && l.ammo == ammo)
    }

    /// There is something to choose.
    pub fn has_choice(self) -> bool {
        LOADS.iter().any(|l| l.weapon == self)
    }
}
