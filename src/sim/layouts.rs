//! Ready layouts of several buildings (`Blueprints.cs`), placed with one click and paid one by one as money comes.

use super::airfield::Airfields;
use super::base;
use super::buildings::BuildingKind;
use super::economy::Economy;
use super::nation::powers::Powers;
use super::orders::{Command, Inbox};
use super::pit::Pits;
use super::units::{Cost, TICKS, cost};
use super::works::{self, territory::Territory};
use super::{Land, Relations, Sea};
use crate::nav::Nav;
use crate::same;
use bevy::math::Vec2;
use bevy::prelude::*;
use std::sync::LazyLock;

pub struct Layout {
    pub name: &'static str,
    pub about: &'static str,
    /// Buildings in the order they are paid, and where they stand: metres ahead and to the right.
    pub parts: &'static [(BuildingKind, f32, f32)],
}

use BuildingKind::*;

const FORWARD: [(BuildingKind, f32, f32); 8] = [
    (Storage, 0.0, 0.0),
    (Barracks, -50.0, -50.0),
    (Barracks, -50.0, 50.0),
    (VehicleFactory, -100.0, 0.0),
    (Bunker, 60.0, -50.0),
    (Bunker, 60.0, 50.0),
    (AntiAir, 20.0, -70.0),
    (Radar, 20.0, 70.0),
];

pub static LAYOUTS: [Layout; 6] = [
    Layout {
        name: "Picket",
        about: "Bunker, two sentry guns, radar",
        parts: &[
            (Bunker, 0.0, 0.0),
            (SentryGun, 10.0, -36.0),
            (SentryGun, 10.0, 36.0),
            (Radar, -40.0, 0.0),
        ],
    },
    Layout {
        name: "Outpost",
        about: "Two bunkers, sentry gun, anti-air, radar, storage",
        parts: &[
            (Bunker, 30.0, -40.0),
            (Bunker, 30.0, 40.0),
            (SentryGun, 45.0, 0.0),
            (AntiAir, -30.0, -30.0),
            (Radar, -30.0, 30.0),
            (Storage, -70.0, 0.0),
        ],
    },
    Layout {
        name: "Strongpoint",
        about: "Three bunkers, four sentry guns, two anti-air, radar, jammer",
        parts: &[
            (Bunker, 50.0, 0.0),
            (Bunker, 35.0, -60.0),
            (Bunker, 35.0, 60.0),
            (SentryGun, 60.0, -30.0),
            (SentryGun, 60.0, 30.0),
            (SentryGun, 10.0, -90.0),
            (SentryGun, 10.0, 90.0),
            (AntiAir, -40.0, -40.0),
            (AntiAir, -40.0, 40.0),
            (Radar, -60.0, 0.0),
            (Jammer, -85.0, 0.0),
        ],
    },
    Layout {
        name: "Anti-air site",
        about: "Three anti-air turrets, radar, sentry gun",
        parts: &[
            (AntiAir, 0.0, -45.0),
            (AntiAir, 0.0, 45.0),
            (AntiAir, 45.0, 0.0),
            (Radar, -30.0, 0.0),
            (SentryGun, -55.0, 0.0),
        ],
    },
    Layout {
        name: "Forward base",
        about: "Storage, two barracks, vehicle factory, two bunkers, anti-air, radar",
        parts: &FORWARD,
    },
    Layout {
        name: "Forward hub",
        about: "The forward base without its storage, around one that stands",
        parts: FORWARD.split_at(1).1,
    },
];

/// What all buildings of a layout cost together.
static COST: LazyLock<Vec<Cost>> = LazyLock::new(|| {
    let sum = |l: &Layout| {
        let mut all = cost(0, 0, [0; 3]);
        for (kind, ..) in l.parts {
            let cost = &kind.def().cost;
            all.money += cost.money;
            all.people += cost.people;
            (0..3).for_each(|g| all.goods[g] += cost.goods[g]);
        }
        all
    };
    LAYOUTS.iter().map(sum).collect()
});

impl Layout {
    pub fn cost(index: usize) -> &'static Cost {
        &COST[index]
    }

    /// Where its buildings stand when it is placed here and turned this way.
    pub fn places(&self, at: Vec2, angle: f32) -> impl Iterator<Item = (BuildingKind, Vec2)> {
        let ahead = same::from_angle(angle);
        let parts = self.parts.iter();
        parts.map(move |(kind, x, y)| (*kind, at + ahead * *x + ahead.perp() * -*y))
    }
}

/// A building that is still to come.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Part {
    pub kind: BuildingKind,
    pub at: Vec2,
    tries: u8,
    /// Tick from which it is tried again.
    due: u32,
}

/// A layout that has been ordered.
#[derive(Clone, serde::Serialize)]
pub struct Ordered {
    pub owner: u8,
    pub layout: u8,
    pub angle: f32,
    pub left: Vec<Part>,
}

#[derive(Resource, Default, Clone, serde::Serialize)]
pub struct Layouts {
    pub open: Vec<Ordered>,
}

/// Layouts a player can have on order.
const MOST: usize = 16;
/// Places around its own that are tried for a building, and metres from one to the next.
const NUDGES: i32 = 6;
const NUDGE: f32 = 8.0;
const PATIENCE: u32 = 5 * TICKS as u32;
const TRIES: u8 = 3;

impl Layouts {
    pub fn order(&mut self, owner: u8, layout: u8, at: Vec2, angle: f32) {
        let own = self.open.iter().filter(|o| o.owner == owner).count();
        let Some(plan) = LAYOUTS.get(layout as usize).filter(|_| own < MOST) else {
            return;
        };
        let part = |(kind, at)| Part {
            kind,
            at,
            tries: 0,
            due: 0,
        };
        self.open.push(Ordered {
            owner,
            layout,
            angle,
            left: plan.places(at, angle).map(part).collect(),
        });
    }

    /// Takes back what is still to come of the last one of its kind.
    pub fn cancel(&mut self, owner: u8, layout: u8) {
        let mut all = self.open.iter();
        if let Some(i) = all.rposition(|o| (o.owner, o.layout) == (owner, layout)) {
            self.open.remove(i);
        }
    }
}

/// Orders the next building that can be paid and has room: one in each tick.
pub fn put_up(
    mut layouts: ResMut<Layouts>,
    mut inbox: ResMut<Inbox>,
    (economy, powers): (Res<Economy>, Res<Powers>),
    (nav, sea, land): (Res<Nav>, Res<Sea>, Res<Land>),
    (pits, fields): (Res<Pits>, Res<Airfields>),
    (territory, relations): (Res<Territory>, Res<Relations>),
) {
    if layouts.open.is_empty() {
        return;
    }
    let now = nav.tick;
    let fits = |owner: u8, kind: BuildingKind, at: Vec2, angle: f32| {
        let paved = land.flat.iter().map(|f| f.1);
        let paved = paved.chain(fields.ways.iter().copied());
        let ground = (&*nav.map, &*sea.0.map);
        let frame = base::site(kind, at, angle);
        works::may_build(&land.terrain, &territory, &relations, kind, owner, at)
            && base::fits_turned(ground, &land.terrain, &pits.0, paved, kind, frame)
    };
    for order in &mut layouts.open {
        let Some(i) = order.left.iter().position(|p| p.due <= now) else {
            continue;
        };
        let (part, owner, angle) = (order.left[i], order.owner, order.angle);
        let cost = &part.kind.def().cost;
        // Those behind it wait, too, or the dear ones would never get their turn.
        let (money, people) = powers.price(owner, cost.money, cost.people);
        if !economy.side[owner as usize].can_pay(money, people) {
            continue;
        }
        let near = (0..=NUDGES).map(|k| {
            let way = same::from_angle((137.5 * k as f32).to_radians());
            part.at + way * (k as f32 * NUDGE)
        });
        let Some(at) = near
            .into_iter()
            .find(|at| fits(owner, part.kind, *at, angle))
        else {
            // Somebody may be in the way.
            order.left[i].tries += 1;
            order.left[i].due = now + PATIENCE;
            if order.left[i].tries > TRIES {
                order.left.remove(i);
            }
            continue;
        };
        order.left.remove(i);
        let build = Command::Build {
            kind: part.kind,
            owner,
            at,
            angle,
        };
        // Before all others, so that nobody takes its money or its place.
        inbox.0.insert(0, build);
        break;
    }
    layouts.open.retain(|o| !o.left.is_empty());
}
