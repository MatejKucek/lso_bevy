//! What buildings can do. Numbers of `Buildings.cs`.

use super::units::{Category, Class, Cost, Good, Goods, UnitKind, cost};
use super::weapons::Weapon;
use bevy::math::Vec2;
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum BuildingKind {
    /// Stores everything and trains workers. There is no such building in the C# version.
    Headquarters,
    Barracks,
    VehicleFactory,
    Bunker,
    Storage,
    /// Makes steel out of the ore that workers bring from a pit.
    SteelMill,
    Refinery,
    /// Makes chips out of steel.
    ChipFactory,
    /// Brings in money.
    Fundraising,
    /// Brings in people.
    Enlistment,
    ResearchLab,
    AerialFactory,
    SpecialFactory,
    Shipyard,
    Runway,
    Parking,
    Hangar,
    AntiAir,
    SentryGun,
    Radar,
    TradeDepot,
    MissileSilo,
    OilRig,
    Sonar,
    Jammer,
    Sandbags,
    ConcreteWall,
    BoomBarrier,
    IronGate,
    LaunchPad,
}

/// Ground a building needs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Site {
    Land,
    Water,
    /// On land, with water at one side.
    Coast,
}

pub struct BuildingDef {
    pub name: &'static str,
    /// Half the footprint.
    pub half: Vec2,
    pub health: i32,
    /// Money and people are paid at once, goods have to be carried to the site.
    pub cost: Cost,
    /// Most it can hold of each good.
    pub room: Goods,
    /// Height of the roof, over which nobody sees; 0 if one can look across.
    pub roof: f32,
    pub site: Site,
    pub makes: &'static [Category],
    pub weapon: Weapon,
    pub radar: f32,
    pub sonar: f32,
    pub jams: f32,
}

/// How far everybody sees from a building.
pub const VISION: f32 = 700.0;

const fn def(
    name: &'static str,
    half: (f32, f32),
    health: i32,
    cost: Cost,
    room: Goods,
    roof: f32,
) -> BuildingDef {
    BuildingDef {
        name,
        half: Vec2::new(half.0, half.1),
        health,
        cost,
        room,
        roof,
        site: Site::Land,
        makes: &[],
        weapon: Weapon::None,
        radar: 0.0,
        sonar: 0.0,
        jams: 0.0,
    }
}

const fn makes(makes: &'static [Category], def: BuildingDef) -> BuildingDef {
    BuildingDef { makes, ..def }
}

const fn armed(weapon: Weapon, def: BuildingDef) -> BuildingDef {
    BuildingDef { weapon, ..def }
}

const fn on(site: Site, def: BuildingDef) -> BuildingDef {
    BuildingDef { site, ..def }
}

const NOTHING: Goods = [0; 3];

#[rustfmt::skip]
const DEFS: [BuildingDef; BuildingKind::COUNT] = [
    def("Headquarters", (12.0, 12.0), 6000, cost(200, 10, [40, 10, 5]), [480; 3], 12.0),
    makes(&[Category::Infantry], def("Barracks", (4.0, 8.0), 600, cost(6, 4, [2, 0, 0]), [200; 3], 4.5)),
    makes(&[Category::Vehicles], def("Vehicle factory", (20.0, 20.0), 1800, cost(40, 10, [25, 8, 3]), [250; 3], 11.5)),
    armed(Weapon::MachineGun, def("Bunker", (8.0, 8.0), 2500, cost(6, 3, [6, 2, 0]), NOTHING, 4.0)),
    def("Storage", (12.0, 12.0), 2000, cost(0, 2, NOTHING), [480; 3], 6.0),
    def("Steel mill", (20.0, 20.0), 2400, cost(20, 8, [12, 5, 2]), [200, 0, 0], 12.5),
    def("Refinery", (20.0, 20.0), 1200, cost(20, 8, [12, 3, 0]), [0, 200, 0], 8.5),
    def("Chip factory", (40.0, 16.0), 1600, cost(40, 10, [20, 0, 3]), [200, 0, 200], 15.0),
    def("Fundraising centre", (12.0, 12.0), 1000, cost(15, 4, [5, 0, 0]), NOTHING, 15.5),
    def("Enlistment office", (20.0, 12.0), 800, cost(10, 0, [4, 0, 0]), NOTHING, 8.5),
    def("Research lab", (12.0, 12.0), 1000, cost(20, 6, [5, 1, 5]), [0, 0, 20], 22.0),
    makes(
        &[Category::Vtol, Category::TacticalAir, Category::HeavyAir],
        def("Aerial factory", (20.0, 20.0), 1800, cost(60, 12, [25, 10, 5]), [250; 3], 15.0),
    ),
    makes(&[Category::Naval], def("Special factory", (20.0, 20.0), 2000, cost(100, 12, [25, 10, 12]), [250; 3], 24.0)),
    makes(
        &[Category::Naval],
        // 32 m wide in the original; a square leaves room to turn it to the water.
        on(Site::Coast, def("Shipyard", (30.0, 30.0), 2000, cost(80, 14, [30, 10, 8]), [400; 3], 10.0)),
    ),
    def("Runway", (90.0, 16.0), 600, cost(0, 0, NOTHING), NOTHING, 0.0),
    def("Aircraft parking", (8.0, 8.0), 600, cost(0, 0, NOTHING), NOTHING, 0.0),
    def("Hangar", (10.0, 10.0), 800, cost(30, 3, [10, 3, 3]), NOTHING, 5.5),
    armed(Weapon::AntiAir, def("Anti-air turret", (2.0, 2.0), 1000, cost(40, 2, [3, 1, 3]), NOTHING, 4.0)),
    armed(Weapon::MachineGun, def("Sentry gun", (2.0, 2.0), 800, cost(20, 1, [3, 1, 2]), NOTHING, 3.0)),
    BuildingDef {
        radar: 2500.0,
        ..def("Radar", (2.0, 2.0), 800, cost(10, 2, [2, 0, 2]), NOTHING, 4.5)
    },
    def("Trade depot", (14.0, 14.0), 1200, cost(30, 4, [8, 2, 0]), [360; 3], 6.5),
    armed(Weapon::Icbm, def("Missile silo", (10.0, 10.0), 2500, cost(60, 8, [15, 6, 10]), NOTHING, 4.0)),
    on(Site::Water, def("Oil rig", (12.0, 12.0), 1400, cost(40, 6, [20, 6, 0]), [0, 200, 0], 14.5)),
    BuildingDef {
        sonar: 900.0,
        ..on(Site::Coast, def("Sonar", (3.0, 3.0), 800, cost(15, 2, [3, 0, 3]), NOTHING, 4.5))
    },
    BuildingDef {
        jams: 1200.0,
        ..def("Jammer", (3.0, 3.0), 900, cost(20, 2, [3, 0, 4]), NOTHING, 3.0)
    },
    def("Sandbags", (4.0, 1.0), 400, cost(2, 0, NOTHING), NOTHING, 0.0),
    def("Concrete wall", (4.0, 1.0), 1600, cost(4, 0, [1, 0, 0]), NOTHING, 3.0),
    def("Boom barrier", (16.0, 1.0), 800, cost(10, 0, NOTHING), NOTHING, 0.0),
    def("Iron gate", (16.0, 1.0), 2400, cost(20, 2, NOTHING), NOTHING, 3.0),
    def("Launch pad", (16.0, 14.0), 3000, cost(500, 20, [120, 40, 80]), [160; 3], 15.5),
];

/// The most of each good that one unit of a category takes.
static DEAREST: LazyLock<[Goods; 6]> = LazyLock::new(|| {
    let mut most = [NOTHING; 6];
    for def in UnitKind::all().map(UnitKind::def) {
        let most = &mut most[def.category as usize];
        (0..3).for_each(|g| most[g] = most[g].max(def.cost.goods[g]));
    }
    most
});

impl BuildingKind {
    pub const COUNT: usize = 30;
    pub const ALL: [BuildingKind; Self::COUNT] = {
        use BuildingKind::*;
        [
            Headquarters,
            Barracks,
            VehicleFactory,
            Bunker,
            Storage,
            SteelMill,
            Refinery,
            ChipFactory,
            Fundraising,
            Enlistment,
            ResearchLab,
            AerialFactory,
            SpecialFactory,
            Shipyard,
            Runway,
            Parking,
            Hangar,
            AntiAir,
            SentryGun,
            Radar,
            TradeDepot,
            MissileSilo,
            OilRig,
            Sonar,
            Jammer,
            Sandbags,
            ConcreteWall,
            BoomBarrier,
            IronGate,
            LaunchPad,
        ]
    };

    pub fn def(self) -> &'static BuildingDef {
        &DEFS[self as usize]
    }

    /// Makes units.
    pub fn is_factory(self) -> bool {
        self == BuildingKind::Headquarters || !self.def().makes.is_empty()
    }

    pub fn can_make(self, kind: UnitKind) -> bool {
        if self == BuildingKind::Headquarters {
            return kind == UnitKind::WORKER;
        }
        self.def().makes.contains(&kind.def().category)
    }

    /// Holds any good for others to fetch.
    pub fn stores(self) -> bool {
        matches!(
            self,
            BuildingKind::Headquarters | BuildingKind::Storage | BuildingKind::TradeDepot
        )
    }

    /// The good it brings forth.
    pub fn gives(self) -> Option<Good> {
        match self {
            BuildingKind::SteelMill => Some(Good::Steel),
            BuildingKind::Refinery | BuildingKind::OilRig => Some(Good::Oil),
            BuildingKind::ChipFactory => Some(Good::Chips),
            _ => None,
        }
    }

    /// Stock of a good it wants to have at hand: enough for a few of the usual things it makes, and for the
    /// dearest one.
    pub fn wants(self, good: Good) -> i32 {
        let g = good as usize;
        let usual: Goods = match self {
            BuildingKind::ChipFactory => return [10, 0, 0][g],
            BuildingKind::ResearchLab => return [0, 0, 10][g],
            BuildingKind::Barracks => [8, 2, 4],
            BuildingKind::VehicleFactory => [30, 18, 8],
            BuildingKind::AerialFactory => [24, 50, 12],
            BuildingKind::SpecialFactory | BuildingKind::Shipyard => [40, 50, 10],
            _ => return 0,
        };
        let dearest = self.def().makes.iter().map(|c| DEAREST[*c as usize][g]);
        usual[g].max(dearest.max().unwrap_or(0))
    }

    pub fn is_wall(self) -> bool {
        matches!(
            self,
            BuildingKind::Sandbags
                | BuildingKind::ConcreteWall
                | BuildingKind::BoomBarrier
                | BuildingKind::IronGate
        )
    }

    /// Infantry can go inside.
    pub fn is_post(self) -> bool {
        self == BuildingKind::Bunker
    }

    /// Opens for its owner and his friends.
    pub fn is_gate(self) -> bool {
        matches!(self, BuildingKind::BoomBarrier | BuildingKind::IronGate)
    }

    /// Units drive or roll over it.
    pub fn is_flat(self) -> bool {
        matches!(self, BuildingKind::Runway | BuildingKind::Parking)
    }

    /// Radar echoes and heat aside, whether aircraft of this class can live here.
    pub fn houses(self, class: Class) -> bool {
        match self {
            BuildingKind::Parking => class != Class::Bomber,
            BuildingKind::Hangar => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factories_have_room_for_what_they_make() {
        for building in BuildingKind::ALL {
            for unit in UnitKind::all().filter(|u| building.can_make(*u)) {
                for good in Good::ALL {
                    let bill = unit.def().cost.goods[good as usize];
                    if building != BuildingKind::Headquarters {
                        assert!(building.wants(good) >= bill);
                    }
                    assert!(building.def().room[good as usize] >= building.wants(good));
                }
            }
        }
    }
}
