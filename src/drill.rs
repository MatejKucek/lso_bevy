//! States of the interface that a match reaches only now and then, for pictures of them: `lso_bevy shot hover|off|poor|
//! queue|mixed|flood|factory|place|busy`. After an `@` comes another land: `busy@frozen crown`.

use bevy::prelude::*;
use bevy::ui::{UiGlobalTransform, UiSystems};
use bevy::window::PrimaryWindow;
use lso_bevy::game::alerts::Alerts;
use lso_bevy::game::camera::Rig;
use lso_bevy::game::keys::Order;
use lso_bevy::game::panel::{Act, Grid, Shown};
use lso_bevy::game::presets;
use lso_bevy::game::select::{Pointer, Selection};
use lso_bevy::game::ui::{Button, Press};
use lso_bevy::game::{Battle, PLAYER};
use lso_bevy::sim::buildings::BuildingKind;
use lso_bevy::sim::economy::Economy;
use lso_bevy::sim::groups::{GROUPS, Job};
use lso_bevy::sim::runner::Runner;
use lso_bevy::sim::units::{Category, UnitKind};
use lso_bevy::sim::{Command, Sim, base};

/// All of them, for the pictures of every state.
pub const VIEWS: [&str; 11] = [
    "hover",
    "hover-order",
    "hover-building",
    "off",
    "poor",
    "queue",
    "mixed",
    "flood",
    "factory",
    "place",
    "busy",
];

/// Seen from the own base.
const VIEW: Vec2 = Vec2::new(40.0, 40.0);
/// Where the additional units stand.
const FIELD: Vec2 = Vec2::new(150.0, 60.0);

pub fn is(view: &str) -> bool {
    VIEWS.contains(&view)
}

pub fn start(home: Vec2) -> Rig {
    Rig::new(home + VIEW, 330.0, -25.0, 46.0)
}

pub fn grid(view: &str) -> Option<Grid> {
    Some(match view {
        "hover" | "poor" | "queue" | "busy" => Grid::Units,
        "hover-building" | "off" | "place" => Grid::Buildings,
        _ => return None,
    })
}

/// Some of everything that a barracks and a vehicle factory can make, and an empty purse.
pub fn prepare(sim: &mut Sim, view: &str, home: Vec2) {
    if matches!(view, "mixed" | "busy") {
        let all = [Category::Infantry, Category::Vehicles, Category::Vtol];
        let kinds = all.into_iter().flat_map(|c| presets::of(c).iter().copied());
        for (i, kind) in kinds.enumerate() {
            for k in 0..2 + i % 3 {
                let at = home + FIELD + Vec2::new(k as f32 * 9.0, i as f32 * 8.0 - 90.0);
                sim.world.spawn(base::unit(kind, PLAYER, at, 0.0));
            }
        }
    }
    let mut economy = sim.world.resource_mut::<Economy>();
    let side = &mut economy.side[PLAYER as usize];
    match view {
        "poor" => (side.money, side.people) = (12.0, 1.0),
        "queue" | "busy" | "factory" => (side.money, side.people) = (48_250.0, 1_240.0),
        _ => {}
    }
}

/// The view, and where the base is.
#[derive(Resource)]
struct Drill {
    view: String,
    home: Vec2,
}

pub fn add(app: &mut App, view: &str, home: Vec2) {
    if !is(view) {
        return;
    }
    app.insert_resource(Drill {
        view: view.into(),
        home,
    })
    .add_systems(First, point)
    .add_systems(Update, act);
}

/// The mouse lies on one of the buttons.
fn point(
    drill: Res<Drill>,
    buttons: Query<(&Button, &ComputedNode, &UiGlobalTransform)>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
) {
    let on = match drill.view.as_str() {
        "hover" => Press::Panel(Act::Unit(false, 5)),
        "hover-order" => Press::Order(Order::Patrol),
        "hover-building" => Press::Panel(Act::Place(BuildingKind::Refinery)),
        "place" => {
            let middle = window.resolution.size() * Vec2::new(0.62, 0.42);
            window.set_cursor_position(Some(middle));
            return;
        }
        _ => return,
    };
    let mut shown = buttons.iter();
    let there = shown.find(|b| b.0.press == on && b.1.size().x > 0.0);
    if let Some((.., place)) = there {
        let at = place.translation;
        window.set_physical_cursor_position(Some(at.as_dvec2()));
    }
}

fn act(
    drill: Res<Drill>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    mut selection: ResMut<Selection>,
    mut pointer: ResMut<Pointer>,
    mut shown: ResMut<Shown>,
    mut alerts: ResMut<Alerts>,
    mut done: Local<bool>,
) {
    let state = &battle.snapshot;
    if *done || state.units.is_empty() || state.tick < 5 {
        return;
    }
    *done = true;
    let owner = PLAYER;
    let view = drill.view.as_str();
    let own = || state.units.iter().filter(|u| u.unit.owner == owner);
    let of = |category: Category, i: usize| presets::of(category)[i];
    let factory = |kind: BuildingKind| {
        let mut all = state.buildings.iter();
        all.find(|b| b.1.owner == owner && b.1.kind == kind)
            .map(|b| b.0)
    };
    match view {
        "hover" => shown.pick(of(Category::Vehicles, 1)),
        "hover-order" => selection
            .units
            .extend(own().filter(|u| u.unit.kind.fights()).map(|u| u.id)),
        // Workers cannot attack, and a launch pad has to be researched.
        "off" => {
            shown.open(Grid::Buildings, 1);
            let workers = own().filter(|u| u.unit.kind == UnitKind::WORKER);
            selection.units.extend(workers.map(|u| u.id));
        }
        "poor" => {
            shown.pick(of(Category::Vehicles, 5));
            for i in [5, 9] {
                let kind = of(Category::Vehicles, i);
                runner.send(Command::Make {
                    owner,
                    kind,
                    count: 3,
                });
            }
        }
        "factory" => {
            selection.building = factory(BuildingKind::VehicleFactory);
            let kind = of(Category::Vehicles, 5);
            runner.send(Command::Make {
                owner,
                kind,
                count: 4,
            });
        }
        "place" => pointer.building = Some(BuildingKind::Refinery),
        _ => {}
    }
    if matches!(view, "queue" | "busy") {
        shown.pick(of(Category::Vehicles, 5));
        for (i, count) in [(5, 12), (4, 5), (9, 3), (7, 20), (8, 2), (0, 4), (2, 6)] {
            let kind = of(Category::Vehicles, i);
            runner.send(Command::Make { owner, kind, count });
        }
        for (i, count) in [(1, 40), (6, 8)] {
            let kind = of(Category::Infantry, i);
            runner.send(Command::Make { owner, kind, count });
        }
        runner.send(Command::Repeat { owner, on: true });
    }
    if matches!(view, "mixed" | "busy") {
        selection.units.extend(own().map(|u| u.id));
    }
    if view == "busy" {
        let units: Vec<Entity> = own().map(|u| u.id).collect();
        let part = units.len().div_ceil(GROUPS);
        for (i, units) in units.chunks(part).enumerate() {
            runner.send(Command::Group(Job::Form {
                owner,
                number: i as u8,
                units: units.to_vec(),
                add: false,
            }));
        }
    }
    if matches!(view, "flood" | "busy") {
        let news = [
            ("Refinery under attack", true),
            ("Vehicle factory finished", false),
            ("Units lost", true),
            ("Unit ready", false),
            ("Fundraising centre under attack", true),
            ("Steel mill lost", true),
            ("Storage finished", false),
            ("Units lost", true),
        ];
        for (i, (words, bad)) in news.into_iter().enumerate() {
            let at = drill.home + Vec2::new(i as f32 * 400.0, 0.0);
            // Some of them many times.
            (0..1 + i * 3 % 14).for_each(|_| alerts.tell(words, at, bad));
        }
    }
}

/// Takes the whole interface away, for a picture of the land alone.
pub fn undress(app: &mut App) {
    let hide = |mut roots: Query<&mut Node, Without<ChildOf>>| {
        for mut node in &mut roots {
            node.display = Display::None;
        }
    };
    app.add_systems(PostUpdate, hide.before(UiSystems::Layout));
}
