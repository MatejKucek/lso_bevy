//! `lso_bevy bench [spiral|goals|clash|war|sea|air] [units ...]`: how long a tick takes, without a picture.
//! `lso_bevy bench match [minutes] ...`: machines against each other, in `matches`.
//! `lso_bevy bench crowd <map> [km] [players] [teams] [minutes]`: one match of many machines, minute by minute: what
//! takes the time, how everybody gets on, and whether anything has got into a state it must not be in.
//!
//! `spiral` and `goals` are the C# version's `SpiralPush` and `NavGoals` on the same course: 60 ticks to warm
//! up, 300 measured, budget 50 ms.

use crate::nav::Nav;
use crate::sim::economy::Economy;
use crate::sim::maps::Choice;
use crate::sim::outcome::{Character, Level, Outcome, Seat, Setup};
use crate::sim::places;
use crate::sim::runner::{self, Snapshot};
use crate::sim::score::Score;
use crate::sim::travel::Route;
use crate::sim::units::{Domain, TICKS};
use crate::sim::{Building, Health, Height, Land, OWNERS, Pos, Unit};
use crate::sim::{Scenario, Settings, Sim, Stats, Timing};
use bevy::math::Vec2;
use bevy::prelude::Entity;
use std::collections::BTreeMap;
use std::time::Instant;

const BUDGET: f32 = 50.0;

pub fn run(args: &[&str]) {
    if args.contains(&"duel") {
        return crate::matches::duels(args);
    }
    if args.contains(&"balance") {
        return crate::balance::run(args);
    }
    if args.contains(&"match") {
        return crate::matches::run(args);
    }
    if let Some(at) = args.iter().position(|a| *a == "map") {
        return map(&args[at + 1..]);
    }
    if let Some(at) = args.iter().position(|a| *a == "crowd") {
        return crowd(&args[at + 1..]);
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
    let size = number(1, 4) as i32;
    let Some(map) = args.first().and_then(|n| Choice::named(n, Some(size))) else {
        return println!("which map?");
    };
    let setup = Setup {
        map,
        seed: map.map().seed,
        ..Setup::default()
    };
    let count = number(2, 20_000);
    println!("{} of {} km, {count} units", map.map().name, setup.map.size);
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

fn crowd(args: &[&str]) {
    let number = |i: usize, or: usize| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    let size = number(1, 128) as i32;
    let Some(map) = args.first().and_then(|n| Choice::named(n, Some(size))) else {
        return println!("which map?");
    };
    let (players, teams, minutes) = (number(2, 64), number(3, 1), number(4, 10));
    let mut setup = Setup {
        map,
        seed: map.map().seed,
        ..Setup::default()
    };
    setup.map.slots = places::enough(players) as u8;
    for seat in 0..players.min(OWNERS) {
        setup.seats[seat] = Seat::Machine(Level::ALL[seat % 4]);
        setup.characters[seat] = Character::ALL[seat % 4];
        setup.teams[seat] = if teams > 1 {
            (seat % teams + 1) as u8
        } else {
            0
        };
    }
    setup.fit();
    let start = Instant::now();
    let mut sim = Scenario::Match(setup).start(Settings {
        repeatable: args.contains(&"repeatable"),
        ..Settings::default()
    });
    println!(
        "{} of {} km, {} players, made in {:.1} s, {} MB",
        map.map().name,
        setup.map.size,
        setup.owners().count(),
        start.elapsed().as_secs_f32(),
        memory()
    );
    // What the picture gets after each tick, which holds on to a part of the state.
    let mut views = [Snapshot::default(), Snapshot::default()];
    println!(
        "minute  avg ms    p99    max | units buildings in |  waiting MB | parts, average/most"
    );
    let mut inside = Vec::new();
    for minute in 1..=minutes {
        let mut times = Vec::new();
        let mut parts: BTreeMap<&str, [f32; 2]> = BTreeMap::new();
        for _ in 0..(60.0 * TICKS) as u32 {
            let start = Instant::now();
            sim.step();
            times.push(start.elapsed().as_secs_f32() * 1000.0);
            for (part, ms) in &sim.world.resource::<Timing>().parts {
                let entry = parts.entry(part).or_default();
                *entry = [entry[0] + ms, entry[1].max(*ms)];
            }
            let start = Instant::now();
            views.swap(0, 1);
            runner::look(&mut sim, &mut views[0]);
            let ms = start.elapsed().as_secs_f32() * 1000.0;
            for (part, ms) in views[0].filling.parts.iter().chain([&("(view)", ms)]) {
                let entry = parts.entry(part).or_default();
                *entry = [entry[0] + ms, entry[1].max(*ms)];
            }
        }
        let count = times.len() as f32;
        let average = times.iter().sum::<f32>() / count;
        times.sort_by(f32::total_cmp);
        let mut parts: Vec<_> = parts.into_iter().collect();
        parts.sort_by(|a, b| b.1[1].total_cmp(&a.1[1]));
        let parts: Vec<String> = parts
            .iter()
            .filter(|(_, ms)| ms[0] / count > 0.2 || ms[1] > 4.0)
            .map(|(p, ms)| format!("{p} {:.1}/{:.0}", ms[0] / count, ms[1]))
            .collect();
        let buildings = sim.world.query::<&Building>().iter(&sim.world).count();
        let stats = sim.world.resource::<Stats>();
        let outcome = sim.world.resource::<Outcome>();
        println!(
            "{minute:>6} {average:>7.2} {:>6.1} {:>6.1} | {:>5} {buildings:>9} {:>2} | {:>8} {} | {}",
            times[(times.len() - 1) * 99 / 100],
            times[times.len() - 1],
            stats.units.iter().sum::<u32>(),
            (outcome.played & !outcome.out).count_ones(),
            sim.world.resource::<Nav>().waiting(),
            memory(),
            parts.join("  "),
        );
        for wrong in faults(&mut sim, &mut inside) {
            println!("        !! {wrong}");
        }
        if outcome_is_clear(&sim) {
            break;
        }
    }
    let stats = sim.world.resource::<Stats>();
    let line = |name: &str, list: &[u32]| {
        let list: Vec<String> = list.iter().map(u32::to_string).collect();
        println!("{name}: {}", list.join(" "));
    };
    line("units", &*stats.units);
    line("lost ", &*stats.lost);
    let mut built = vec![0; OWNERS];
    for b in sim.world.query::<&Building>().iter(&sim.world) {
        built[b.owner as usize] += 1;
    }
    line("built", &built);
    let score = sim.world.resource::<Score>();
    let earned: Vec<u32> = score.total.iter().map(|t| t.earned as u32).collect();
    line("earned", &earned);
}

fn outcome_is_clear(sim: &Sim) -> bool {
    sim.world.resource::<Outcome>().winners != 0
}

/// What must never be, whoever plays. `inside` are those who stood in what blocks them the last time.
fn faults(sim: &mut Sim, inside: &mut Vec<Entity>) -> Vec<String> {
    let before = std::mem::take(inside);
    let mut list = Vec::new();
    let nav = sim.world.resource::<Nav>().map.clone();
    let size = sim.world.resource::<Land>().terrain.size();
    let world = &mut sim.world;
    let mut lost = [0; 4];
    let mut units = world.query::<(Entity, &Unit, &Pos, &Health, &Height)>();
    let mut count = [0u32; OWNERS];
    for (id, unit, at, health, height) in units.iter(world) {
        count[unit.owner as usize] += 1;
        lost[0] += usize::from(!at.0.is_finite() || !height.now.is_finite());
        lost[1] += usize::from(at.0.cmplt(Vec2::ZERO).any() || at.0.cmpgt(size).any());
        lost[2] += usize::from(health.0 <= 0);
        let walks = unit.kind.def().domain == Domain::Land;
        // Whoever has a house built around him walks out of it, which takes a while.
        if walks && height.now < 0.1 && nav.blocked(at.0) {
            inside.push(id);
            lost[3] += usize::from(before.contains(&id));
        }
    }
    let names = [
        "without a place",
        "outside of the map",
        "dead",
        "in what blocks them",
    ];
    for (name, n) in names.iter().zip(lost) {
        if n > 0 {
            list.push(format!("{n} units {name}"));
        }
    }
    let stats = world.resource::<Stats>();
    for owner in 0..OWNERS {
        // Those aboard others are not in the table.
        if count[owner] > stats.units[owner] {
            list.push(format!(
                "player {owner} has {} units, and {} are counted",
                count[owner], stats.units[owner]
            ));
        }
    }
    for (owner, side) in world.resource::<Economy>().side.iter().enumerate() {
        if !side.money.is_finite() || side.money < -1.0 || side.people < -1.0 {
            list.push(format!(
                "player {owner} has ${} and {} people",
                side.money, side.people
            ));
        }
        if side.stock.iter().any(|s| *s < 0) {
            list.push(format!("player {owner} has goods {:?}", side.stock));
        }
    }
    list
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
    let mut parts: BTreeMap<&str, Vec<f32>> = BTreeMap::new();
    // What the picture gets after each tick. It holds on to a part of the state, so the next tick has to copy that.
    let mut views = [Snapshot::default(), Snapshot::default()];
    let mut filled = Vec::new();
    for _ in 0..ticks {
        let start = Instant::now();
        sim.step();
        times.push(start.elapsed().as_secs_f32() * 1000.0);
        for (part, ms) in &sim.world.resource::<Timing>().parts {
            parts.entry(part).or_default().push(*ms);
        }
        views.swap(0, 1);
        runner::look(&mut sim, &mut views[0]);
        for (part, ms) in &views[0].filling.parts {
            parts.entry(part).or_default().push(*ms);
        }
        filled.push(views[0].filling.total());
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
    // Medians: what other programs do in between does not count.
    let median = |mut ms: Vec<f32>| {
        ms.sort_by(f32::total_cmp);
        ms[ms.len() / 2]
    };
    let mut parts: Vec<_> = parts.into_iter().map(|(p, ms)| (p, median(ms))).collect();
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
    filled.sort_by(f32::total_cmp);
    let at = |share: f32| filled[((filled.len() - 1) as f32 * share) as usize];
    println!(
        "         view after each tick: p50 {:.2}  p95 {:.2}  p99 {:.2}",
        at(0.5),
        at(0.95),
        at(0.99),
    );
}
