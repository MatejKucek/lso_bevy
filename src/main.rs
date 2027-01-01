//! `lso_bevy` starts a match against the machine; `lso_bevy clash [units]` lets two armies march into each
//! other. `lso_bevy bench ...` measures the simulation, `lso_bevy shot ...` the picture, both without a window.

use bevy::app::{AppExit, ScheduleRunnerPlugin};
use bevy::camera::RenderTarget;
use bevy::diagnostic::DiagnosticsStore;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::window::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::window::{ExitCondition, PresentMode, WindowResolution};
use bevy::winit::WinitPlugin;
use lso_bevy::game::camera::{Above, Rig, Start};
use lso_bevy::game::menu::{self, Choice, Options, Over, Page, Plan, Shown};
use lso_bevy::game::nation;
use lso_bevy::game::overlays::{Layer, Layers};
use lso_bevy::game::panel::Grid;
use lso_bevy::game::presets;
use lso_bevy::game::select::{Pointer, Selection};
use lso_bevy::game::{Battle, GamePlugin, me, Stage};
use lso_bevy::game::party::{Party, Role};
use lso_bevy::game::ui::{self, Press, Tap, Taps};
use lso_bevy::net::{self, lobby::Lobby, search::addresses};
use lso_bevy::render::dlss::{self, Dlss};
use lso_bevy::render::{
    PicturePlugin, film::Look, mass::Mass, models::folder, plugin, rays::Rays, weather::Weather,
};
use lso_bevy::sim::base::Rules;
use lso_bevy::sim::buildings::BuildingKind;
use lso_bevy::sim::designs::{self, Design, Module};
use lso_bevy::sim::maps;
use lso_bevy::sim::nation::{Job, advance, perks::Perk, relations::Pact};
use lso_bevy::sim::outcome::{self, Level, Seat, Setup};
use lso_bevy::sim::places;
use lso_bevy::sim::record;
use lso_bevy::sim::states;
use lso_bevy::sim::runner::{self, Runner};
use lso_bevy::sim::scenario::{BASES, SHORES};
use lso_bevy::sim::units::{Category, Chassis, TICKS, UnitKind};
use lso_bevy::sim::weapons::Weapon;
use lso_bevy::sim::{Command, Scenario, Settings, Sim, groups, operations, range, showcase};
use std::net::Ipv4Addr;
use std::path::Path;
use std::time::Duration;

mod compare;
mod controls;
mod drill;
mod exhibit;
mod space;

const USAGE: &str = "lso_bevy                                        play a match
lso_bevy strait                                 play a match with the sea between the bases
lso_bevy map <name> [km] [number] [players] [convoys]   play on another land; with convoys nobody builds trucks for goods
    names: plains, random, quad, strait, islands, highland, valley, metropolis, \"red canyon\",
    \"frozen crown\", \"emerald fjords\", \"crater lake\", \"fire isles\", \"supreme isthmus\", world; km: 2, 4, 8, 16, 32, 64, 128;
    players: up to 64
lso_bevy world [state] [km]                     the 64 greatest states of the world, with diplomacy and trade;
    without a state a map on which to choose one; km: 64 or 128
lso_bevy host [map] [km] [number] [players] [people:2] [port:24024] [here]
    waits for people at other machines and plays with them; machines have the other seats; `here`: only for this machine
lso_bevy host states [state] [km] [people:2] [port:24024] [here]   the same with the 64 states of the world
lso_bevy join <address[:port]>                  play with whoever is the host there
lso_bevy clash [units]                          watch two armies
lso_bevy air [aircraft]                         two airfields fight each other
lso_bevy arms                                   a small battle with all special weapons
lso_bevy showcase                               every unit and building side by side
lso_bevy bench [spiral|goals|clash|war|sea|air] [units ...] [repeatable]
lso_bevy bench match [minutes] [maps:plains,quad] [seeds:1,2] [a:General] [b:Old] [both] [log]
    machines against each other, several matches at the same time, and a table of how they ended
lso_bevy bench duel [money]                     every kind of land unit against every other
lso_bevy bench balance [words ...] [prices]     what each unit is worth in a mixed battle, and what it costs
lso_bevy bench map <name> [km] [units]          armies that cross a map, and how much memory it takes
lso_bevy bench crowd <name> [km] [players] [teams] [minutes]   one match of many machines, and what goes wrong
lso_bevy bench world [minutes] [km]             the 64 states by themselves: tension, wars, trade
lso_bevy record <file> [map ...]                play as above, and write down how the match goes
lso_bevy bench record <file> [map|states] [km] [players] [minutes] [seed:7] [threads:14] [nav:4]
    a match of machines and one player who gives orders at random, written down in the same way
lso_bevy bench replay <file> [threads:14] [nav:4] [until:tick] [nudge:tick]
    plays it again, here or on another machine, and tells whether and where it goes another way
lso_bevy bench host [map|states] [km] [players] [minutes] [people:2] [port:24024] [seed:7] [threads:14] [nav:4] [nudge:tick] [lag:ms]
lso_bevy bench join <address[:port]> [threads:14] [nav:4] [nudge:tick] [lag:ms] [leave:tick]
    a match over the network without a window, on one machine and with orders at random; tells whether all play the same
lso_bevy controls [sea]                         tries keys and mouse, without a window
lso_bevy shot <view> <file.png> [seconds] [units] [minutes before]
    views: showcase, base, pit, build, units, army, front, clash, map, works, gate, bridge, borders, sheets,
    convoys, oil, ore, drill, dig, strait, harbour, sea, air, raid, drop, arms, sky, ranges, supply, danger, signs, ruins, hangar, crossing, stands,
    research, players, menu, escape, settings, stats, end, command, designs, infantry, ships, planes, designer, soldier, warship, fighter, bomber,
    pad, liftoff, release, foe, laser, space; the interface: hover, hover-order, hover-building, off, poor, queue, mixed, flood, factory,
    place, busy, each also on another land: \"busy@frozen crown\"
    anywhere behind it: size:1280x720 for another size, scale:1.25 for larger panels, bare for none,
        yaw:220 and pitch:15 to look another way (degrees), away:200 for the metres to what is looked at,
        look:plain, soft, film or dark, edges:rough for none that are smooth,
        rays:shadows, sky or all to follow rays, dlss:dlaa, quality, balanced or performance for a picture that is
        painted smaller, compare:2 to stop the match and take turns twice with and without rays, compare:2:dlss with
        and without DLSS, compare:2:live to let it go on, pan:0.5 to swing the camera meanwhile (metres per frame)
    with +overcast, +rain, +snow or +fog behind it for other weather
lso_bevy shot <far|near|low>:<name>[:km[:number]] <file.png> [seconds] [units]   a map from above
lso_bevy shot menu:<map|slots|players|people|host>:<name>[:km[:number[:players]]] <file.png>       a page of the first screen
    meet:127.0.0.1 behind it: with host it starts as soon as a guest is ready, and with people it is that guest";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let args = match args.as_slice() {
        // These change the match by hand, which no recording knows of.
        ["record", _, "bench" | "shot" | "controls" | "showcase", ..] => {
            eprintln!("only what somebody plays can be recorded; for a match without a window: bench record <file>");
            std::process::exit(2);
        }
        ["record", file, rest @ ..] => {
            record::record_to(Path::new(file));
            rest
        }
        all => all,
    };
    match args {
        ["bench", rest @ ..] => lso_bevy::bench::run(rest),
        ["shot", view, file, rest @ ..] => shot(view, file, rest),
        ["controls"] => shot("controls", "", &[]),
        ["controls", "sea"] => shot("controls sea", "", &[]),
        [] => play(None),
        ["strait"] => play(Some(Scenario::Strait)),
        ["map", name, rest @ ..] => match named(name, rest) {
            Some(setup) => play(Some(Scenario::Match(setup))),
            None => println!("{USAGE}"),
        },
        ["world", rest @ ..] => match world(rest) {
            Some((setup, true)) => play(Some(Scenario::Match(setup))),
            Some((setup, false)) => choose(setup),
            None => println!("{USAGE}"),
        },
        ["host", rest @ ..] => host(rest),
        ["join", address] => join(address),
        ["clash", rest @ ..] => {
            let units = rest.first().and_then(|n| n.parse().ok()).unwrap_or(20_000);
            play(Some(Scenario::Clash(units / 2)));
        }
        ["air", rest @ ..] => {
            let units = rest.first().and_then(|n| n.parse().ok()).unwrap_or(80);
            play(Some(Scenario::Air(units)));
        }
        ["arms"] => play(Some(Scenario::Arms)),
        ["showcase"] => play(Some(Scenario::Showcase)),
        _ => println!("{USAGE}"),
    }
}

/// Ends the program because no match can come of it.
fn fail(why: impl std::fmt::Display) -> ! {
    eprintln!("{why}");
    std::process::exit(2);
}

/// Waits for the others, and then plays with them.
fn host(args: &[&str]) {
    let number = |name: &str, or: u16| match args.iter().find_map(|a| a.strip_prefix(name)) {
        Some(number) => number.parse().unwrap_or_else(|_| fail(USAGE)),
        None => or,
    };
    let (people, port) = (number("people:", 2), number("port:", net::PORT));
    let here = args.contains(&"here");
    let map = args.iter().copied();
    let map: Vec<&str> = map.filter(|a| !a.contains(':') && *a != "here").collect();
    let (name, rest) = map.split_first().unwrap_or((&"plains", &[]));
    let mut setup = named(name, rest).unwrap_or_else(|| fail(USAGE));
    net::seat_people(&mut setup, people.into()).unwrap_or_else(|why| fail(why));
    let at = if here {
        Ipv4Addr::LOCALHOST
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    let limit = Settings::default().unit_limit;
    let lobby = Lobby::open(at, port, setup, limit, "Host");
    let lobby = lobby.unwrap_or_else(|error| fail(format!("cannot be the host: {error}")));
    let address = addresses().into_iter().next().filter(|_| !here);
    let address = address.unwrap_or(Ipv4Addr::LOCALHOST);
    println!("waiting for {} more. They type: lso_bevy join {address}:{port}", people - 1);
    let (link, setup) = net::gather(lobby, people.into());
    play_with(link, setup, limit);
}

fn join(address: &str) {
    let address = net::with_port(address);
    match net::join(&address, "Guest") {
        Ok(invited) => play_with(invited.link, invited.setup, invited.unit_limit),
        Err(why) => fail(format!("cannot play at {address}: {why}")),
    }
}

/// Opens the window for a match with people at other machines.
fn play_with(link: net::Link, setup: Setup, unit_limit: u32) {
    runner::sit(link.seat());
    let mut app = window();
    app.insert_resource(menu::Plan(setup));
    let settings = Settings {
        repeatable: true,
        unit_limit,
        ..Settings::default()
    };
    let sim = record::start(Scenario::Match(setup), settings);
    app.insert_resource(Battle::new(runner::terrain(&sim)))
        .insert_resource(Runner::start_linked(sim, link))
        .insert_resource(Start(over_home(&setup)))
        .add_systems(Startup, |mut stage: ResMut<NextState<Stage>>| {
            stage.set(Stage::Match);
        });
    app.run();
}

/// Where the camera of the player begins.
fn over_home(setup: &Setup) -> Rig {
    let home = setup.home(me() as usize);
    Rig::new(home + Vec2::new(60.0, -40.0), 420.0, -20.0, 48.0)
}

/// The match of the world, and whether a state has been chosen already: its name can be of several words, and its
/// size comes last.
fn world(rest: &[&str]) -> Option<(Setup, bool)> {
    let size = rest.last().and_then(|n| n.parse::<i32>().ok());
    let words = &rest[..rest.len() - usize::from(size.is_some())];
    let size = size.unwrap_or(outcome::WORLD);
    if words.is_empty() {
        return Some((Setup::of_the_world(&states::ALL[0], size), false));
    }
    let name = words.join(" ");
    let Some(state) = states::find(&name) else {
        let all: Vec<&str> = states::ALL.iter().map(|s| s.name).collect();
        println!("no state is called {name}. There are:\n{}\n", all.join(", "));
        return None;
    };
    Some((Setup::of_the_world(state, size), true))
}

/// A match on the map with this name; `rest` is its size, its number and how many play.
fn named(name: &str, rest: &[&str]) -> Option<Setup> {
    if name == "states" {
        return world(rest).map(|w| w.0);
    }
    let number = |i: usize| rest.get(i).and_then(|n| n.parse::<u32>().ok());
    let mut setup = Setup::default();
    setup.convoys.fill(rest.contains(&"convoys"));
    setup.map = maps::Choice::named(name, number(0).map(|s| s as i32))?;
    setup.seed = number(1).unwrap_or(setup.map.map().seed);
    let players = number(2).unwrap_or(2) as usize;
    let slots = places::enough(players);
    if number(0).is_none() {
        // As large as it has to be for them.
        setup.map = setup.map.with_slots(slots);
    }
    setup.map.slots = slots as u8;
    let room = setup.map.most_players();
    if players > room {
        println!(
            "only {room} of {players} find room on {} km",
            setup.map.size
        );
    }
    setup.seats[2..]
        .iter_mut()
        .take(players.saturating_sub(2))
        .for_each(|seat| {
            *seat = Seat::Machine(Level::Medium);
        });
    setup.fit();
    Some(setup)
}

fn assets() -> AssetPlugin {
    AssetPlugin {
        file_path: folder().into(),
        ..default()
    }
}

/// The ready-made units of the production panel join the showcase.
fn line_up(sim: &mut Sim) {
    showcase::presets(sim, &Category::ALL.map(presets::of));
}

/// Goes straight into this battle, after `prepare` has changed what it wants to.
fn stage(
    app: &mut App,
    scenario: Scenario,
    start: Rig,
    minutes: f32,
    prepare: impl FnOnce(&mut Sim),
) {
    let mut sim = record::start(scenario, Settings::default());
    prepare(&mut sim);
    if minutes > 0.0 {
        let world = &mut sim.world;
        // Who watches the airfields wants to see only those.
        let alone = !matches!(scenario, Scenario::Air(_));
        world.resource_mut::<Rules>().machine[me() as usize] = alone;
        (0..(minutes * 60.0 * TICKS) as u32).for_each(|_| sim.step());
    }
    app.insert_resource(Battle::new(runner::terrain(&sim)))
        .insert_resource(Runner::start(sim))
        .insert_resource(Start(start))
        .add_systems(Startup, |mut stage: ResMut<NextState<Stage>>| {
            stage.set(Stage::Match);
        });
}

/// The first screen with this match on it.
fn choose(setup: Setup) {
    let mut app = window();
    app.insert_resource(menu::Plan(setup));
    app.run();
}

/// Opens the window: with the first screen, or at once with a battle.
fn play(scenario: Option<Scenario>) {
    let mut app = window();
    // So that the same can begin again.
    if let Some(Scenario::Match(setup)) = scenario {
        app.insert_resource(menu::Plan(setup));
    }
    if let Some(scenario) = scenario {
        let start = match scenario {
            Scenario::Match(setup) => over_home(&setup),
            Scenario::Strait => Rig::new(SHORES[0] + Vec2::new(200.0, 0.0), 520.0, 0.0, 48.0),
            Scenario::Air(_) => Rig::new(BASES[0] + Vec2::new(40.0, 280.0), 420.0, -20.0, 48.0),
            Scenario::Arms => Rig::new((BASES[0] + BASES[1]) * 0.5, 560.0, -45.0, 45.0),
            Scenario::Showcase => Rig::new(showcase::VIEW, 620.0, 0.0, 50.0),
            _ => Rig::new((BASES[0] + BASES[1]) * 0.5, 1500.0, 45.0, 50.0),
        };
        stage(&mut app, scenario, start, 0.0, |sim| {
            if scenario == Scenario::Showcase {
                line_up(sim);
            }
        });
    }
    app.run();
}

fn window() -> App {
    let mut app = App::new();
    let window = Window {
        title: "LSO".into(),
        resolution: WindowResolution::new(1920, 1080),
        present_mode: PresentMode::AutoVsync,
        ..default()
    };
    dlss::announce(&mut app);
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(window),
                ..default()
            })
            .set(assets())
            .set(plugin()),
    );
    app.add_plugins((GamePlugin, PicturePlugin))
        .add_systems(Last, quit);
    app
}

/// Offscreen run: how long it lasts and where the picture goes.
#[derive(Resource)]
struct Shot {
    file: String,
    target: Handle<Image>,
    seconds: f32,
    since: f32,
    /// Frames so far.
    passed: u32,
    frames: Vec<f32>,
    ticks: Vec<f32>,
    lists: Vec<f32>,
    last_tick: u32,
    done: bool,
}

fn shot(view: &str, file: &str, rest: &[&str]) {
    let flag = |name: &str| rest.iter().find_map(|word| word.strip_prefix(name));
    let size = flag("size:").and_then(|size| {
        let (wide, high) = size.split_once('x')?;
        Some(UVec2::new(wide.parse().ok()?, high.parse().ok()?))
    });
    let size = size.unwrap_or(UVec2::new(1920, 1080));
    let larger: Option<f32> = flag("scale:").and_then(|n| n.parse().ok());
    let bare = rest.contains(&"bare");
    let rest: Vec<&str> = rest
        .iter()
        .copied()
        .filter(|word| *word != "bare" && !word.contains(':'))
        .collect();
    let number = |i: usize, or: f32| rest.get(i).and_then(|n| n.parse().ok()).unwrap_or(or);
    let some = if matches!(view, "air" | "raid" | "drop" | "hangar" | "stands") {
        80.0
    } else {
        20_000.0
    };
    let units = number(1, some) as usize;
    let (view, sky) = view.split_once('+').unwrap_or((view, "clear"));
    let weather = Weather::ALL.into_iter().find(|w| w.name() == sky);
    // Which page of the first screen is to be seen, and which map on it.
    let hosts = view.starts_with("menu:host");
    let plan = view.strip_prefix("menu:").and_then(|rest| {
        let parts: Vec<&str> = rest.split(':').collect();
        let page = match parts[0] {
            "players" => Page::Players,
            "people" | "host" => Page::People,
            _ => Page::Map,
        };
        let setup = named(parts.get(1)?, &parts[2..])?;
        Some((setup, page, parts[0] == "slots"))
    });
    // The states to choose from, or a match among them.
    let plan = match view {
        "states" => Some((
            Setup::of_the_world(&states::ALL[0], outcome::WORLD),
            Page::Map,
            false,
        )),
        _ => plan,
    };
    let view = if plan.is_some() { "menu" } else { view };
    // States of the interface are to be seen on any land.
    let (view, other) = match view.split_once('@') {
        Some((view, land)) => (view, named(land, &[])),
        None => (view, None),
    };
    let home = other
        .as_ref()
        .map_or(BASES[0], |setup| setup.home(me() as usize));
    let middle = (BASES[0] + BASES[1]) * 0.5;
    let front = (BASES[1] - BASES[0]).normalize();
    let land = view.split_once(':').and_then(|(from, land)| {
        let parts: Vec<&str> = land.split(':').collect();
        let mut setup = named(parts[0], &parts[1..])?;
        setup.fit();
        let (home, side) = (setup.home(me() as usize), setup.map.side());
        let middle = setup.map.extent() * 0.5;
        let start = match from {
            "far" => Rig::new(middle, side * 1.22, 0.0, 70.0),
            "near" => Rig::new(home + Vec2::new(60.0, -40.0), 1100.0, -20.0, 42.0),
            "low" => Rig::new(middle + (home - middle) * 0.3, 700.0, 35.0, 22.0),
            _ => return None,
        };
        let units = rest.get(1).map_or(0, |_| units / 2);
        Some((Scenario::March(setup, units), start))
    });
    let (scenario, start) = match view {
        _ if land.is_some() => land.expect("a map"),
        "showcase" => (
            Scenario::Showcase,
            Rig::new(showcase::VIEW, 1100.0, 0.0, 55.0),
        ),
        _ if space::view(view).is_some() => space::view(view).expect("a view"),
        _ if drill::is(view) => (
            other.map_or(Scenario::Skirmish, Scenario::Match),
            drill::start(home),
        ),
        "base" | "menu" | "escape" | "settings" | "stats" | "end" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + Vec2::new(20.0, -30.0), 330.0, -25.0, 42.0),
        ),
        "controls" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + Vec2::new(40.0, 20.0), 420.0, 0.0, 60.0),
        ),
        "controls sea" => (
            Scenario::Strait,
            Rig::new(SHORES[0] + Vec2::new(460.0, 0.0), 760.0, 0.0, 62.0),
        ),
        "command" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + front * 260.0, 640.0, 10.0, 55.0),
        ),
        "research" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + Vec2::new(20.0, -30.0), 330.0, -25.0, 42.0),
        ),
        "world" | "trade" => {
            let setup = Setup::of_the_world(&states::ALL[0], outcome::WORLD);
            let home = setup.home(me() as usize);
            (
                Scenario::Match(setup),
                Rig::new(home + Vec2::new(60.0, -40.0), 420.0, -20.0, 48.0),
            )
        }
        "players" => (
            Scenario::Match(four()),
            Rig::new(BASES[0] + Vec2::new(20.0, -30.0), 330.0, -25.0, 42.0),
        ),
        "build" | "units" | "designs" | "infantry" | "ships" | "planes" | "designer"
        | "soldier" | "warship" | "fighter" | "bomber" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + Vec2::new(-10.0, 20.0), 230.0, 10.0, 48.0),
        ),
        "sky" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + front * 150.0, 420.0, -45.0, 20.0),
        ),
        "pit" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + Vec2::new(-150.0, 15.0), 190.0, -35.0, 38.0),
        ),
        "ranges" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + front * 150.0, 2300.0, -45.0, 55.0),
        ),
        "supply" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + Vec2::new(-20.0, 0.0), 480.0, -25.0, 50.0),
        ),
        "convoys" => {
            let mut setup = Setup::default();
            setup.convoys.fill(true);
            let home = setup.home(me() as usize);
            (
                Scenario::Match(setup),
                Rig::new(home + Vec2::new(-20.0, 0.0), 420.0, -25.0, 50.0),
            )
        }
        "oil" | "ore" | "drill" | "dig" => {
            let mut setup = Setup::default();
            setup.convoys.fill(true);
            let home = setup.home(me() as usize);
            let near = matches!(view, "drill" | "dig");
            let (middle, far) = if near { (home, 900.0) } else { (middle, 4300.0) };
            (Scenario::Match(setup), Rig::new(middle, far, 0.0, 62.0))
        }
        "danger" => (
            Scenario::Clash(units / 2),
            Rig::new(middle, 1900.0, 45.0, 52.0),
        ),
        "army" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + front * 235.0, 75.0, -70.0, 30.0),
        ),
        "hangar" => (
            Scenario::Air(units),
            Rig::new(BASES[0] + Vec2::new(-62.0, 370.0), 110.0, 25.0, 22.0),
        ),
        "crossing" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + exhibit::CROSSING, 150.0, 20.0, 42.0),
        ),
        "stands" => (
            Scenario::Air(units),
            Rig::new(BASES[0] + Vec2::new(-20.0, 235.0), 85.0, -15.0, 45.0),
        ),
        "signs" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + front * 330.0, 62.0, -45.0, 32.0),
        ),
        "ruins" => (
            Scenario::Skirmish,
            Rig::new(BASES[0] + Vec2::new(-20.0, 0.0), 250.0, -25.0, 32.0),
        ),
        "front" => (
            Scenario::Clash(units / 2),
            Rig::new(middle, 330.0, 30.0, 27.0),
        ),
        "works" | "sheets" => (
            Scenario::Works,
            Rig::new(BASES[0] + Vec2::new(30.0, -110.0), 260.0, -15.0, 40.0),
        ),
        "borders" => (
            Scenario::Works,
            Rig::new(BASES[0] + Vec2::new(250.0, -350.0), 2600.0, -20.0, 60.0),
        ),
        "bridge" => (
            Scenario::Works,
            Rig::new(BASES[0] + Vec2::new(576.0, 288.0), 220.0, 30.0, 25.0),
        ),
        "gate" => (
            Scenario::Works,
            Rig::new(BASES[0] + Vec2::new(-20.0, -160.0), 90.0, -35.0, 30.0),
        ),
        "clash" => (
            Scenario::Clash(units / 2),
            Rig::new(middle, 1700.0, 45.0, 48.0),
        ),
        "strait" => (
            Scenario::Strait,
            Rig::new(Vec2::splat(2048.0), 3300.0, 0.0, 55.0),
        ),
        "harbour" => (
            Scenario::Strait,
            Rig::new(SHORES[0] + Vec2::new(560.0, -20.0), 330.0, 40.0, 33.0),
        ),
        "sea" => (
            Scenario::Fleets(number(1, 200.0) as usize / 2),
            Rig::new(Vec2::splat(2048.0), 620.0, 25.0, 32.0),
        ),
        "map" => (
            Scenario::Clash(units / 2),
            Rig::new(Vec2::splat(2048.0), 4300.0, 0.0, 62.0),
        ),
        "air" => (
            Scenario::Air(units),
            Rig::new(BASES[0] + Vec2::new(10.0, 280.0), 230.0, -25.0, 35.0),
        ),
        "drop" => (
            Scenario::Air(units),
            Rig::new(BASES[1].lerp(BASES[0], 0.12), 260.0, 15.0, 30.0),
        ),
        "raid" => (
            Scenario::Air(units),
            Rig::new(BASES[1] + Vec2::new(-20.0, 60.0), 520.0, 15.0, 40.0),
        ),
        // Three more numbers: how far away the camera is, and where it looks from the middle.
        "arms" => (
            Scenario::Arms,
            Rig::new(
                range::place(number(4, 20.0), number(5, -10.0)),
                number(3, 330.0),
                -45.0,
                number(6, 38.0),
            ),
        ),
        _ => {
            println!("{USAGE}");
            return;
        }
    };
    let mut start = start;
    for (name, angle) in [("yaw:", &mut start.yaw), ("pitch:", &mut start.pitch)] {
        if let Some(degrees) = flag(name).and_then(|n| n.parse::<f32>().ok()) {
            *angle = degrees.to_radians();
        }
    }
    if let Some(metres) = flag("away:").and_then(|n| n.parse::<f32>().ok()) {
        (start.distance, start.wanted) = (metres, metres);
    }
    let look = flag("look:").and_then(|name| Look::ALL.into_iter().find(|l| l.name() == name));
    let mut app = App::new();
    let controls = view.starts_with("controls");
    // A window that is never opened, only there to have a mouse pointer.
    let pretended = Window {
        resolution: WindowResolution::new(size.x, size.y),
        ..default()
    };
    let window = WindowPlugin {
        primary_window: (controls || drill::is(view)).then_some(pretended),
        exit_condition: ExitCondition::DontExit,
        ..default()
    };
    dlss::announce(&mut app);
    app.add_plugins(
        DefaultPlugins
            .set(window)
            .set(assets())
            // On a busy computer the picture would be taken before there is anything to draw with.
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..plugin()
            })
            .disable::<WinitPlugin>(),
    )
    .add_plugins((
        ScheduleRunnerPlugin::run_loop(Duration::ZERO),
        RenderDiagnosticsPlugin,
    ));
    let target = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    let target = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    app.insert_resource(Shot {
        file: file.into(),
        target,
        seconds: number(0, 6.0),
        since: 0.0,
        passed: 0,
        frames: Vec::new(),
        ticks: Vec::new(),
        lists: Vec::new(),
        last_tick: 0,
        done: false,
    });
    app.add_plugins((GamePlugin, PicturePlugin))
        .add_systems(Last, quit);
    let mut options = app.world_mut().resource_mut::<Options>();
    let rays = flag("rays:").and_then(Rays::find);
    options.rays = rays.unwrap_or_default();
    options.dlss = flag("dlss:").and_then(Dlss::find).unwrap_or_default();
    options.weather = weather.unwrap_or_default();
    options.scale = larger.unwrap_or(options.scale);
    options.look = look.unwrap_or_default();
    options.smooth = flag("edges:") != Some("rough");
    if let Some((mut setup, page, slots)) = plan {
        if hosts {
            // Only for programs on this machine.
            let mut party = Party::default();
            party.open(Ipv4Addr::LOCALHOST, &mut setup);
            app.insert_resource(party);
        }
        app.insert_resource(Plan(setup)).insert_resource(Shown {
            page,
            slots,
            ..default()
        });
    }
    if let Some(whom) = flag("meet:") {
        let meet = Meet(whom.into());
        app.insert_resource(meet).add_systems(
            Update,
            meets
                .after(ui::touch)
                .before(menu::set_up)
                .run_if(in_state(Stage::Menu)),
        );
    }
    if view != "menu" {
        let known: &[Perk] = match view {
            "research" => &[
                Perk::FREE_MARKET,
                Perk::CHIP_FOUNDRIES,
                Perk::HEAVY_AIRFRAMES,
                Perk::MARTIAL_LAW,
            ],
            "controls" => &[Perk::ORBITAL_PROGRAM],
            _ => &[],
        };
        stage(&mut app, scenario, start, number(2, 0.0), |sim| {
            if view == "showcase" {
                line_up(sim);
            }
            advance(sim, me(), known);
            space::prepare(sim, view);
            drill::prepare(sim, view, home);
            if view == "controls" {
                controls::prepare(sim);
            }
            if view == "signs" {
                exhibit::signs(sim);
            }
            if view == "crossing" {
                exhibit::crossing(sim);
            }
            if view == "hangar" {
                exhibit::hangar(sim);
            }
        });
    }
    let grid = match view {
        "build" => Some(Grid::Buildings),
        "units" | "designs" | "infantry" | "ships" | "planes" => Some(Grid::Units),
        view if designed(view).is_some() => Some(Grid::Units),
        view => drill::grid(view),
    };
    // The match begins with everything closed.
    let open = move |mut pointer: ResMut<Pointer>, mut done: Local<bool>| {
        if !std::mem::replace(&mut *done, true) {
            pointer.grid = grid;
        }
    };
    app.add_systems(Update, open.run_if(in_state(Stage::Match)));
    app.add_systems(PostStartup, aim_at_image);
    if controls {
        controls::add(&mut app, view.ends_with("sea"));
    } else if let Some(turns) = flag("compare:") {
        let pan = flag("pan:").and_then(|n| n.parse().ok()).unwrap_or(0.0);
        compare::add(&mut app, turns, pan, number(0, 6.0));
    } else {
        app.add_systems(Last, take);
    }
    app.insert_resource(View(view.into()))
        .add_systems(Update, open_screen);
    let mut layers = Layers::default();
    let on: &[Layer] = match view {
        "ranges" => &[Layer::Sensors],
        "supply" | "convoys" => &[Layer::Supply],
        "danger" => &[Layer::Danger, Layer::Front],
        "oil" | "drill" => &[Layer::Oil],
        "ore" | "dig" => &[Layer::Ore],
        _ => &[],
    };
    on.iter().for_each(|layer| layers.flip(*layer));
    app.insert_resource(layers);
    if matches!(view, "army" | "air" | "ranges" | "arms") {
        app.add_systems(Update, select_some);
    }
    if view == "ruins" {
        app.add_systems(Update, exhibit::ruins);
    }
    if matches!(
        view,
        "command" | "designs" | "infantry" | "ships" | "planes"
    ) || designed(view).is_some()
    {
        app.add_systems(Update, give_orders);
    }
    space::add(&mut app, view);
    drill::add(&mut app, view, home);
    if bare {
        drill::undress(&mut app);
    }
    if matches!(view, "sheets" | "trade" | "convoys") {
        app.add_systems(Update, open_sheets);
    }
    if matches!(view, "research" | "players" | "world") {
        app.add_systems(Update, open_nation);
    }
    app.run();
}

fn aim_at_image(
    mut commands: Commands,
    shot: Res<Shot>,
    cameras: Query<Entity, Or<(With<Rig>, With<Above>)>>,
) {
    for camera in &cameras {
        commands
            .entity(camera)
            .insert(RenderTarget::Image(shot.target.clone().into()));
    }
}

/// Shows what a selection looks like.
fn select_some(battle: Res<Battle>, mut selection: ResMut<Selection>) {
    if selection.units.is_empty() {
        let own = battle
            .snapshot
            .units
            .iter()
            .filter(|u| u.unit.owner == me());
        selection.units.extend(own.step_by(3).map(|u| u.id));
    }
}

/// Opens the screen over the match that is to be seen.
fn open_screen(view: Res<View>, time: Res<Time<Real>>, mut over: ResMut<Over>) {
    let wanted = match view.0.as_str() {
        "escape" => Over::Menu,
        "settings" => Over::Settings,
        "end" => Over::End,
        "stats" => Over::Stats,
        _ => return,
    };
    if time.elapsed_secs() > 2.0 {
        over.set_if_neq(wanted);
    }
}

#[derive(Resource)]
struct View(String);

/// The unit that is on the designer's sheet in this view.
fn designed(view: &str) -> Option<UnitKind> {
    let (category, i) = match view {
        "designer" => (Category::Vehicles, 5),
        "soldier" => (Category::Infantry, 5),
        "warship" => (Category::Naval, 3),
        "fighter" => (Category::TacticalAir, 4),
        "bomber" => (Category::HeavyAir, 1),
        _ => return None,
    };
    Some(presets::of(category)[i])
}

/// A front, an operation of two groups, a layout, and units of the player's own.
fn give_orders(
    battle: Res<Battle>,
    runner: Res<Runner>,
    view: Res<View>,
    mut shown: ResMut<lso_bevy::game::panel::Shown>,
    mut bench: ResMut<lso_bevy::game::designer::Bench>,
    mut selection: ResMut<Selection>,
    mut given: Local<bool>,
) {
    let state = &battle.snapshot;
    if *given || state.units.is_empty() {
        return;
    }
    *given = true;
    let owner = me();
    let army: Vec<_> = state
        .units
        .iter()
        .filter(|u| u.unit.owner == owner && u.unit.kind.fights())
        .map(|u| u.id)
        .collect();
    if view.0 != "command" {
        let mut design = Design::bare(Chassis::Ifv);
        for (name, weapon, module) in [
            ("Fox", Weapon::AntiAir, Module::Radar),
            ("Quiet one", Weapon::AntiTank, Module::Jammer),
            ("Helper", Weapon::MachineGun, Module::Crane),
        ] {
            design.arm(weapon);
            design.modules = [Some(module), None];
            runner.send(Command::Design(designs::Job::Keep {
                owner,
                design,
                name: name.into(),
                instead: None,
            }));
        }
        let kind = presets::of(Category::Vehicles)[5];
        for (kind, count) in [(kind, 5), (UnitKind::TRUCK, 3)] {
            runner.send(Command::Make { owner, kind, count });
        }
        let category = match view.0.as_str() {
            "infantry" => Category::Infantry,
            "ships" => Category::Naval,
            "planes" => Category::TacticalAir,
            _ => Category::Vehicles,
        };
        shown.pick(presets::of(category)[4]);
        if let Some(kind) = designed(&view.0) {
            shown.pick(kind);
            bench.change(state, kind);
        }
        return;
    }
    let front = (BASES[1] - BASES[0]).normalize();
    let place = |ahead: f32, aside: f32| BASES[0] + front * ahead + front.perp() * aside;
    let third = army.len() / 3;
    for (i, units) in army.chunks(third.max(1)).take(3).enumerate() {
        runner.send(Command::Group(groups::Job::Form {
            owner,
            number: i as u8 + 1,
            units: units.to_vec(),
            add: false,
        }));
        let units = units.to_vec();
        runner.send(match i {
            0 => {
                let line = vec![place(330.0, -130.0), place(370.0, 0.0), place(330.0, 120.0)];
                Command::Front { owner, units, line }
            }
            _ => {
                let side = if i == 1 { 1.0 } else { -1.0 };
                Command::Operation(operations::Job::Draw {
                    owner,
                    operation: (i == 2).then_some(1),
                    units,
                    places: vec![
                        place(250.0, side * 90.0),
                        place(400.0, side * 230.0),
                        place(560.0, side * 60.0),
                    ],
                })
            }
        });
    }
    runner.send(Command::Layout {
        owner,
        layout: 1,
        at: place(200.0, 170.0),
        angle: front.to_angle(),
    });
    selection.units.extend(army.iter().take(third));
}

/// The market, and the card of a store.
fn open_sheets(
    view: Res<View>,
    battle: Res<Battle>,
    mut selection: ResMut<Selection>,
    mut open: ResMut<lso_bevy::game::works::Open>,
) {
    open.0 = true;
    let kind = match view.0.as_str() {
        "convoys" => BuildingKind::VehicleFactory,
        _ => BuildingKind::Storage,
    };
    let mut all = battle.snapshot.buildings.iter();
    selection.building = all
        .find(|(_, b, _)| b.owner == me() && b.kind == kind)
        .map(|b| b.0);
}

/// A match of four, for the sheet with all players.
fn four() -> Setup {
    let mut setup = Setup::default();
    setup.seats[1..4].fill(Seat::Machine(Level::Medium));
    (setup.teams[0], setup.teams[2]) = (1, 1);
    setup
}

/// Research with something in the plan, or the players with an offer.
fn open_nation(
    view: Res<View>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    mut open: ResMut<nation::Open>,
    mut sent: Local<bool>,
) {
    let owner = me();
    let jobs = if view.0 == "research" {
        open.0 = nation::Page::Research;
        [Perk::AIR_SUPREMACY, Perk::QUALITY].map(|perk| Job::Research { owner, perk })
    } else if view.0 == "world" {
        open.0 = nation::Page::Players;
        [
            Job::Give {
                owner,
                to: 2,
                money: 300,
                people: 0,
            },
            Job::Offer {
                owner: 1,
                to: owner,
                pact: Pact::Alliance,
            },
        ]
    } else {
        open.0 = nation::Page::Players;
        let pact = Pact::Peace;
        [
            Job::Offer { owner, to: 3, pact },
            Job::Offer {
                owner: 1,
                to: owner,
                pact,
            },
        ]
    };
    if battle.snapshot.tick > 40 && !std::mem::replace(&mut *sent, true) {
        for job in jobs {
            runner.send(Command::Nation(job));
        }
    }
}

/// The address of the host to go to, for a picture of a match that begins on the first screen.
#[derive(Resource)]
struct Meet(String);

/// Presses what people press until the match begins: a guest joins and is ready, and the host starts.
fn meets(meet: Res<Meet>, mut party: ResMut<Party>, mut taps: ResMut<Taps>) {
    let press = match party.role {
        Role::Alone if party.before.is_none() => {
            party.bypass_change_detection().address = meet.0.clone();
            Choice::Join
        }
        Role::Guest if !party.is_ready() => Choice::Ready,
        Role::Host if party.room.as_ref().is_some_and(|r| r.people.len() > 1) && party.all_ready() => {
            Choice::Begin
        }
        _ => return,
    };
    taps.list.push(Tap {
        press: Press::Menu(press),
        right: false,
    });
}

fn take(
    mut commands: Commands,
    time: Res<Time<Real>>,
    battle: Option<Res<Battle>>,
    mass: Res<Mass>,
    passes: Res<DiagnosticsStore>,
    mut shot: ResMut<Shot>,
) {
    shot.since += time.delta_secs();
    shot.passed += 1;
    // The first seconds go to compiling shaders, on a busy computer one frame of two seconds after the other.
    let warm = (shot.seconds * 0.5).min(4.0);
    if shot.since > warm && shot.passed > 30 && !shot.done {
        shot.frames.push(time.delta_secs() * 1000.0);
        shot.lists.push(mass.took);
        if let Some(battle) = &battle
            && battle.snapshot.tick != shot.last_tick
        {
            shot.last_tick = battle.snapshot.tick;
            shot.ticks.push(battle.snapshot.timing.total());
        }
    }
    // On a busy computer a few seconds are not enough to get everything into the picture.
    const FRAMES: usize = 40;
    let ready = shot.frames.len() >= FRAMES || shot.since > shot.seconds + 60.0;
    if shot.done || shot.since < shot.seconds || !ready {
        return;
    }
    shot.done = true;
    let list = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        let at = |share: f32| {
            v.get(((v.len().max(1) - 1) as f32 * share) as usize)
                .copied()
                .unwrap_or(0.0)
        };
        format!(
            "p50 {:.2}  p95 {:.2}  p99 {:.2}  max {:.2} ms",
            at(0.5),
            at(0.95),
            at(0.99),
            at(1.0)
        )
    };
    let stats = battle.map_or_else(default, |b| b.snapshot.stats.clone());
    println!(
        "{} frames: {}\n{} ticks: {}\nunits {:?}  lost {:?}",
        shot.frames.len(),
        list(std::mem::take(&mut shot.frames)),
        shot.ticks.len(),
        list(std::mem::take(&mut shot.ticks)),
        &stats.units[..2],
        &stats.lost[..2],
    );
    println!(
        "lists: {}  drawn {}",
        list(std::mem::take(&mut shot.lists)),
        mass.drawn
    );
    let mut passes: Vec<(f64, &str)> = passes
        .iter()
        // Not those that have stopped, like the light of the sky.
        .filter(|d| {
            d.measurement()
                .is_some_and(|m| m.time.elapsed().as_secs_f32() < 0.5)
        })
        .filter_map(|d| {
            Some((
                d.average()?,
                d.path().as_str().strip_suffix("/elapsed_gpu")?,
            ))
        })
        .collect();
    passes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let all: f64 = passes.iter().map(|p| p.0).sum();
    print!("GPU {all:.2} ms:");
    for (ms, name) in passes.iter().take(9) {
        print!("  {} {ms:.2}", name.strip_prefix("render/").unwrap_or(name));
    }
    println!();
    commands
        .spawn(Screenshot::image(shot.target.clone()))
        .observe(save_to_disk(shot.file.clone()))
        .observe(
            |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            },
        );
}

/// Ends the process as soon as the game wants to quit: taking the renderer apart in order can wait for the
/// graphics driver without end, and the system frees everything anyway.
fn quit(mut exits: MessageReader<AppExit>) {
    if let Some(exit) = exits.read().next() {
        use std::io::Write;
        std::io::stdout().flush().ok();
        std::process::exit(match exit {
            AppExit::Success => 0,
            AppExit::Error(code) => i32::from(code.get()),
        });
    }
}
