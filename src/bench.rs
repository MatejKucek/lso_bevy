//! `lso_bevy bench [spiral|goals|clash|war|sea|air] [units ...]`: how long a tick takes, without a picture.
//! `lso_bevy bench match [minutes]`: how two machines get on against each other.
//!
//! `spiral` and `goals` are the C# version's `SpiralPush` and `NavGoals` on the same course: 60 ticks to warm
//! up, 300 measured, budget 50 ms.

use crate::nav::Nav;
use crate::sim::base::Rules;
use crate::sim::economy::Economy;
use crate::sim::maps;
use crate::sim::outcome::Setup;
use crate::sim::pit::Pits;
use crate::sim::travel::Route;
use crate::sim::units::TICKS;
use crate::sim::{Building, Scenario, Settings, Stats, Timing};
use std::collections::BTreeMap;
use std::time::Instant;

const BUDGET: f32 = 50.0;

pub fn run(args: &[&str]) {
    if args.contains(&"match") {
        let minutes = args.iter().find_map(|a| a.parse().ok()).unwrap_or(20);
        return play(minutes);
    }
    if let Some(at) = args.iter().position(|a| *a == "map") {
        return map(&args[at + 1..]);
    }
    let counts: Vec<usize> = args.iter().filter_map(|a| a.parse().ok()).collect();
    let all = ["spiral", "goals", "clash", "war", "sea", "air"];
    let chosen: Vec<&str> = all.into_iter().filter(|a| args.contains(a)).collect();
    let settings = Settings {
        repeatable: args.contains(&"repeatable"),
        ..Settings::default()
    };
    println!(
        "{} sim threads, {} nav threads, budget {BUDGET} ms per tick",
        settings.threads, settings.nav_threads
    );
    println!(
        "scenario    units   avg ms     p50     p95     p99     max   moving  arrived  waiting"
    );
    for name in if chosen.is_empty() {
        all.to_vec()
    } else {
        chosen
    } {
        let counts = match (counts.as_slice(), name) {
            ([], "sea") => vec![200, 500, 1000],
            ([], _) => vec![20_000, 50_000, 100_000],
            _ => counts.clone(),
        };
        for count in counts {
            let (scenario, warmup, ticks) = match name {
                "spiral" => (Scenario::Spiral(count), 60, 300),
                "goals" => (Scenario::Goals(count), 60, 300),
                "war" => (Scenario::War(count / 2), 600, 600),
                "sea" => (Scenario::Fleets(count / 2), 200, 600),
                "air" => (Scenario::Air(count), 600, 1200),
                // The armies need a while until they meet.
                _ => (Scenario::Clash(count / 2), 600, 600),
            };
            measure(name, count, scenario, warmup, ticks, settings);
        }
    }
}

/// Two armies that cross a map: how long the land takes to make, a tick, and how much memory there is.
fn map(args: &[&str]) {
    let number = |i: usize, or: usize| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    let Some(map) = args.first().and_then(|name| maps::find(name)) else {
        return println!("which map?");
    };
    let mut setup = Setup::default();
    setup.map.map = map;
    setup.map.size = number(1, 4) as i32;
    let count = number(2, 20_000);
    println!(
        "{} of {} km, {count} units",
        maps::LIST[map].name,
        setup.map.size
    );
    let start = Instant::now();
    let land = setup
        .map
        .terrain(setup.seed, &[setup.home(0), setup.home(1)]);
    println!("  land {:.2} s", start.elapsed().as_secs_f32());
    drop(land);
    let start = Instant::now();
    measure(
        "map",
        count,
        Scenario::March(setup, count / 2),
        400,
        600,
        Settings::default(),
    );
    println!(
        "  all {:.1} s, {} MB at most",
        start.elapsed().as_secs_f32(),
        memory()
    );
}

/// The most memory this process has had, in megabytes.
fn memory() -> u64 {
    let id = std::process::id().to_string();
    let ask = format!("(Get-Process -Id {id}).PeakWorkingSet64");
    let answer = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &ask])
        .output();
    let bytes = answer
        .ok()
        .and_then(|a| String::from_utf8(a.stdout).ok()?.trim().parse::<u64>().ok());
    bytes.unwrap_or(0) >> 20
}

/// A match of two machines, one line per side every other minute.
fn play(minutes: u32) {
    let settings = Settings {
        repeatable: true,
        ..Settings::default()
    };
    let mut sim = Scenario::Skirmish.start(settings);
    sim.world.resource_mut::<Rules>().machine[0] = true;
    println!(
        "min side  money   +/s  men   +/s  steel  oil chips | made: steel  oil chips | dig haul idle | buildings sites pits deepest | units lost | tick ms avg  max"
    );
    for minute in 1..=minutes {
        let mut times = Vec::new();
        let mut worst = (0.0, "");
        for _ in 0..(60.0 * TICKS) as u32 {
            sim.step();
            let timing = sim.world.resource::<Timing>();
            times.push(timing.total());
            for (part, ms) in &timing.parts {
                if *ms > worst.0 {
                    worst = (*ms, part);
                }
            }
        }
        if minute % 2 != 0 {
            continue;
        }
        let average = times.iter().sum::<f32>() / times.len() as f32;
        let mut query = sim.world.query::<&Building>();
        let buildings: Vec<Building> = query.iter(&sim.world).copied().collect();
        let stats = sim.world.resource::<Stats>();
        let pits = &sim.world.resource::<Pits>().0;
        for (owner, side) in sim.world.resource::<Economy>().side[..2].iter().enumerate() {
            let own = || buildings.iter().filter(|b| b.owner as usize == owner);
            let own_pits = || pits.iter().filter(|p| p.owner as usize == owner);
            println!(
                "{minute:>3} {owner:>4} {:>6.0} {:>5.1} {:>4.0} {:>5.1} {:>6} {:>4} {:>5} | {:>11} {:>4} {:>5} | {:>3} {:>4} {:>4} | {:>9} {:>5} {:>4} {:>7.1} | {:>5} {:>4} | {average:>11.2} {:>4.1} {}",
                side.money,
                side.income[0],
                side.people,
                side.income[1],
                side.stock[0],
                side.stock[1],
                side.stock[2],
                side.made[0],
                side.made[1],
                side.made[2],
                side.crew.digging,
                side.crew.hauling,
                side.crew.idle,
                own().filter(|b| b.done).count(),
                own().filter(|b| !b.done).count(),
                own_pits().count(),
                own_pits().map(|p| p.depth).fold(0.0, f32::max),
                stats.units[owner],
                stats.lost[owner],
                worst.0,
                worst.1,
            );
        }
    }
}

fn measure(
    name: &str,
    count: usize,
    scenario: Scenario,
    warmup: u32,
    ticks: u32,
    settings: Settings,
) {
    let mut sim = scenario.start(settings);
    for _ in 0..warmup {
        sim.step();
    }
    let mut times = Vec::new();
    let mut parts: BTreeMap<&str, f32> = BTreeMap::new();
    for _ in 0..ticks {
        let start = Instant::now();
        sim.step();
        times.push(start.elapsed().as_secs_f32() * 1000.0);
        for (part, ms) in &sim.world.resource::<Timing>().parts {
            *parts.entry(part).or_default() += ms / ticks as f32;
        }
    }
    let average = times.iter().sum::<f32>() / times.len() as f32;
    times.sort_by(f32::total_cmp);
    let at = |share: f32| times[((times.len() - 1) as f32 * share) as usize];
    let arrived = sim
        .world
        .query::<&Route>()
        .iter(&sim.world)
        .filter(|r| r.arrived)
        .count();
    let stats = sim.world.resource::<Stats>();
    let nav = sim.world.resource::<Nav>();
    println!(
        "{name:<8} {count:>8} {average:>8.2} {:>7.2} {:>7.2} {:>7.2} {:>7.2} {:>8} {arrived:>8} {:>8}  {}",
        at(0.5),
        at(0.95),
        at(0.99),
        at(1.0),
        stats.moving,
        nav.waiting(),
        if at(0.95) <= BUDGET { "OK" } else { "SLOW" },
    );
    let mut parts: Vec<_> = parts.into_iter().collect();
    parts.sort_by(|a, b| b.1.total_cmp(&a.1));
    let list: Vec<String> = parts.iter().map(|(p, ms)| format!("{p} {ms:.2}")).collect();
    println!(
        "         {}  |  awake {}  routes {}  fields {}  left {:?}",
        list.join("  "),
        stats.awake,
        nav.paths_made,
        nav.flows_made,
        &stats.units[..2],
    );
}
