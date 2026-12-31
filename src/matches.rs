//! `lso_bevy bench match [minutes] [options]`: machines against each other, without a picture and several matches at
//! the same time, and a table of how they ended.
//!
//! Options: `maps:plains,quad` `seeds:1,2` `size:4` `a:General` `b:Old` (characters) `la:Medium` `lb:Hard` (levels)
//! `both` (also with the places of the two sides swapped) `players:2` `teams:2` (1: everybody for himself) `jobs:6`
//! `log` (how each side gets on, every other minute) `units:2500` (so many more tanks for everybody, to see what large
//! armies cost) `convoys:a` (whose goods go with convoys: `a`, `b` or `all`) `near:200` (metres that workers still carry
//! goods with them) `sites:200` (the same for building sites) `dear:1` (how many times the usual fee) `tame:a` (who neither
//! goes for convoys nor guards his own) `even` (oil and ore are the same
//! everywhere) `data` (a line of numbers for each side and minute, for a table).

use crate::nav::Nav;
use crate::sim::OWNERS;
use crate::sim::base::{self, Rules};
use crate::sim::convoy::{Convoys, NEAR, SITES};
use crate::sim::economy::Economy;
use crate::sim::machine::Machine;
use crate::sim::maps::Choice;
use crate::sim::nation::{Nations, perks::Perk};
use crate::sim::orbital::Orbit;
use crate::sim::outcome::{Character, Level, Outcome, Seat, Setup};
use crate::sim::pit::Pits;
use crate::sim::places;
use crate::sim::units::{TICKS, UnitKind};
use crate::sim::{Building, Land, Scenario, Settings, Sim, Stats, Timing, Unit};
use bevy::math::Vec2;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy)]
struct Fight {
    setup: Setup,
    /// Units that everybody gets besides.
    extra: usize,
    /// The second kind of player has the first seat.
    swapped: bool,
    /// Metres that workers carry goods, though there are convoys.
    near: [f32; 3],
    /// Who does not care about convoys.
    tame: [bool; OWNERS],
    /// Oil and ore are the same everywhere.
    even: bool,
    data: bool,
}

struct End {
    fight: Fight,
    minutes: f32,
    /// 0 for those of the first kind, 1 for the others; nobody, if there was no end.
    winner: Option<usize>,
    /// Of both kinds of players.
    buildings: [usize; 2],
    units: [u32; 2],
    lost: [u32; 2],
    /// Milliseconds: of all, on average and at most, and what the machines took of it.
    tick: [f32; 2],
    machine: [f32; 2],
    /// Ticks in which the machines took more than 5 ms.
    over: u32,
}

fn option<'a>(args: &[&'a str], name: &str) -> Option<&'a str> {
    args.iter()
        .find_map(|a| a.strip_prefix(name)?.strip_prefix(':'))
}

fn character(name: &str) -> Character {
    let mut all = Character::ALL.into_iter();
    all.find(|c| c.name().eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("no character {name}"))
}

fn level(name: &str) -> Level {
    let mut all = Level::ALL.into_iter();
    all.find(|l| format!("{l:?}").eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("no level {name}"))
}

pub fn run(args: &[&str]) {
    let minutes: u32 = args.iter().find_map(|a| a.parse().ok()).unwrap_or(20);
    let number = |name: &str, or: usize| option(args, name).map_or(or, |v| v.parse().unwrap());
    let kinds = [("a", "la"), ("b", "lb")].map(|(who, how)| {
        (
            option(args, who).map_or(Character::General, character),
            option(args, how).map_or(Level::Medium, level),
        )
    });
    let players = number("players", 2);
    let teams = number("teams", 2);
    let mut fights = Vec::new();
    for map in option(args, "maps").unwrap_or("plains").split(',') {
        for seed in option(args, "seeds").unwrap_or("7").split(',') {
            for swapped in [false, true] {
                if swapped && !args.contains(&"both") {
                    continue;
                }
                let mut setup = Setup::default();
                let mut tame = [false; OWNERS];
                let size = number("size", 4) as i32;
                setup.map =
                    Choice::named(map, Some(size)).unwrap_or_else(|| panic!("no map {map}"));
                setup.map.slots = places::enough(players) as u8;
                setup.seed = seed.parse().expect("a number");
                for seat in 0..players.min(OWNERS) {
                    let (character, level) = kinds[(seat + usize::from(swapped)) % 2];
                    setup.seats[seat] = Seat::Machine(level);
                    setup.characters[seat] = character;
                    // The two kinds fight each other, however many there are of each.
                    let alone = players <= 2 || teams < 2;
                    setup.teams[seat] = if alone { 0 } else { 1 + (seat % teams) as u8 };
                    let whose = |name| match option(args, name) {
                        Some("all") => true,
                        Some("a") => (seat + usize::from(swapped)).is_multiple_of(2),
                        Some("b") => !(seat + usize::from(swapped)).is_multiple_of(2),
                        _ => false,
                    };
                    setup.convoys[seat] = whose("convoys");
                    tame[seat] = whose("tame");
                }
                setup.fit();
                fights.push(Fight {
                    setup,
                    extra: number("units", 0),
                    swapped,
                    near: [("near", NEAR), ("sites", SITES), ("dear", 1.0)].map(|(name, or)| {
                        option(args, name).map_or(or, |v| v.parse().expect("a number"))
                    }),
                    tame,
                    even: args.contains(&"even"),
                    data: args.contains(&"data"),
                });
            }
        }
    }
    let log = args.contains(&"log");
    if args.contains(&"data") {
        println!("DATA,map,kind,{DATA}");
    }
    let jobs = number("jobs", 6).clamp(1, 6).min(fights.len());
    let next = AtomicUsize::new(0);
    let ends: Mutex<Vec<(usize, End)>> = Mutex::default();
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(fight) = fights.get(i) else { break };
                    let end = play(*fight, minutes, (6 / jobs - 1).max(1), log);
                    ends.lock().unwrap().push((i, end));
                }
            });
        }
    });
    let mut ends = ends.into_inner().unwrap();
    ends.sort_by_key(|e| e.0);
    let title = kinds.map(|(c, l)| format!("{} {l:?}", c.name()));
    println!("A = {}, B = {}", title[0], title[1]);
    println!(
        "map        seed  A in seat  winner  minutes | buildings A    B | units A    B | lost A    B | tick ms   max | machine ms   max  >5 ms"
    );
    let mut won = [0; 3];
    for (_, e) in &ends {
        won[e.winner.unwrap_or(2)] += 1;
        println!(
            "{:<10} {:>4} {:>10} {:>7} {:>8.1} | {:>11} {:>4} | {:>7} {:>4} | {:>6} {:>4} | {:>7.2} {:>5.1} | {:>10.3} {:>5.2} {:>6}",
            e.fight.setup.map.map().name,
            e.fight.setup.seed,
            usize::from(e.fight.swapped) + 1,
            e.winner.map_or("-", |w| ["A", "B"][w]),
            e.minutes,
            e.buildings[0],
            e.buildings[1],
            e.units[0],
            e.units[1],
            e.lost[0],
            e.lost[1],
            e.tick[0],
            e.tick[1],
            e.machine[0],
            e.machine[1],
            e.over,
        );
    }
    println!("A won {}, B won {}, no end {}", won[0], won[1], won[2]);
}

/// Which kind of player has this seat.
fn kind_of(fight: &Fight, owner: usize) -> usize {
    (owner + usize::from(fight.swapped)) % 2
}

/// Stands more tanks around every base.
fn reinforce(sim: &mut Sim, fight: &Fight) {
    let map = sim.world.resource::<Nav>().map.clone();
    let mut units = Vec::new();
    for owner in fight.setup.owners() {
        let home = fight.setup.home(owner);
        let places = (400..).map(|i| {
            let i = i as f32;
            home + Vec2::from_angle(i * 2.399963) * i.sqrt() * 5.0
        });
        let free = places.filter(|p| !map.blocked(*p)).take(fight.extra);
        units.extend(free.map(|p| base::unit(UnitKind::TANK, owner as u8, p, 0.0)));
    }
    let mut rules = sim.world.resource_mut::<Rules>();
    rules.unit_limit += fight.extra as u32;
    let mut stats = sim.world.resource_mut::<Stats>();
    units
        .iter()
        .for_each(|u| stats.units[u.unit.owner as usize] += 1);
    sim.world.spawn_batch(units);
}

fn play(fight: Fight, minutes: u32, threads: usize, log: bool) -> End {
    let settings = Settings {
        threads,
        nav_threads: 1,
        repeatable: true,
        ..Settings::default()
    };
    let mut sim = Scenario::Match(fight.setup).start(settings);
    if fight.extra > 0 {
        reinforce(&mut sim, &fight);
    }
    let mut convoys = sim.world.resource_mut::<Convoys>();
    [convoys.near, convoys.sites, convoys.dear] = fight.near;
    (0..OWNERS).for_each(|o| convoys.tame[o] = fight.tame[o]);
    if fight.even {
        let mut land = sim.world.resource_mut::<Land>();
        Arc::make_mut(&mut land.terrain).riches = Arc::default();
        let mut pits = sim.world.resource_mut::<Pits>();
        pits.0.iter_mut().for_each(|p| p.rich = 1.0);
    }
    let mut hunger = Hunger::default();
    let (mut tick, mut machine) = ([0.0f32; 2], [0.0f32; 2]);
    let ticks = (minutes as f32 * 60.0 * TICKS) as u32;
    let (mut done, mut over) = (0, 0);
    let mut winners = 0;
    let mut lines = String::new();
    while done < ticks && winners == 0 {
        sim.step();
        done += 1;
        let timing = sim.world.resource::<Timing>();
        let all = timing.total();
        let part = timing.parts.iter().filter(|p| p.0 == "machine");
        let own: f32 = part.map(|p| p.1).sum();
        over += u32::from(own > 5.0);
        for (sum, ms) in [(&mut tick, all), (&mut machine, own)] {
            sum[0] += ms;
            sum[1] = sum[1].max(ms);
        }
        winners = sim.world.resource::<Outcome>().winners;
        if fight.data {
            if done.is_multiple_of(20) {
                hunger.note(&mut sim);
            }
            if done.is_multiple_of(1200) {
                print!("{}", numbers(&mut sim, &fight, &hunger, done, tick[0]));
            }
        }
        if log && (done.is_multiple_of(2400) || winners != 0) {
            lines += &report(&mut sim, &fight, done);
        }
    }
    if log {
        println!(
            "{} {}\n{lines}",
            fight.setup.map.map().name,
            fight.setup.seed
        );
    }
    let mut end = End {
        fight,
        minutes: done as f32 / TICKS / 60.0,
        winner: (winners != 0).then(|| kind_of(&fight, winners.trailing_zeros() as usize)),
        buildings: [0; 2],
        units: [0; 2],
        lost: [0; 2],
        tick: [tick[0] / done as f32, tick[1]],
        machine: [machine[0] / done as f32, machine[1]],
        over,
    };
    for b in sim.world.query::<&Building>().iter(&sim.world) {
        end.buildings[kind_of(&fight, b.owner as usize)] += 1;
    }
    let stats = sim.world.resource::<Stats>();
    for owner in fight.setup.owners() {
        let kind = kind_of(&fight, owner);
        end.units[kind] += stats.units[owner];
        end.lost[kind] += stats.lost[owner];
    }
    end
}

/// Factories that could begin something, had anybody brought the goods: looks at all, at those that work, and at those
/// that wait for nothing but goods.
#[derive(Default)]
struct Hunger([[u32; 3]; 8]);

impl Hunger {
    fn note(&mut self, sim: &mut Sim) {
        let world = &mut sim.world;
        let factories: Vec<Building> = world
            .query::<&Building>()
            .iter(world)
            .filter(|b| b.done && b.kind.is_factory() && usize::from(b.owner) < self.0.len())
            .copied()
            .collect();
        let economy = world.resource::<Economy>();
        let powers = world.resource::<crate::sim::nation::powers::Powers>();
        for b in factories {
            let side = &economy.side[b.owner as usize];
            let mut own = side
                .queue
                .iter()
                .filter(|k| b.kind.can_make(**k) && b.only.is_none_or(|only| only == **k));
            let waits = b.making.is_none()
                && own.next().is_some_and(|k| {
                    let cost = &k.def().cost;
                    let (money, people) = powers.price(b.owner, cost.money, cost.people);
                    side.can_pay(money, people) && (0..3).any(|g| b.stock[g] < cost.goods[g])
                });
            let sum = &mut self.0[b.owner as usize];
            sum[0] += 1;
            sum[1] += u32::from(b.making.is_some());
            sum[2] += u32::from(waits);
        }
    }
}

/// One line for each side: see `DATA` for what stands in it.
fn numbers(sim: &mut Sim, fight: &Fight, hunger: &Hunger, tick: u32, ms: f32) -> String {
    use crate::sim::score::worth;
    use crate::sim::works::territory::Territory;
    let world = &mut sim.world;
    let mut army = [[0.0f64; 2]; OWNERS];
    for unit in world.query::<&Unit>().iter(world) {
        if unit.kind.fights() {
            army[unit.owner as usize][0] += 1.0;
            army[unit.owner as usize][1] += worth(&unit.kind.def().cost);
        }
    }
    let mut houses = [0; OWNERS];
    for b in world.query::<&Building>().iter(world) {
        houses[b.owner as usize] += u32::from(b.done && !b.kind.is_wall());
    }
    let mut land = [0u32; OWNERS];
    let claims = &world.resource::<Territory>().owner;
    for owner in claims.iter().filter(|o| usize::from(**o) < OWNERS) {
        land[*owner as usize] += 1;
    }
    let stats = world.resource::<Stats>();
    let score = &world.resource::<crate::sim::score::Score>().total;
    let convoys = world.resource::<Convoys>();
    let mut text = String::new();
    for owner in fight.setup.owners() {
        let side = &world.resource::<Economy>().side[owner];
        let t = &convoys.tally[owner];
        let [looks, busy, waits] = hunger.0.get(owner).copied().unwrap_or_default();
        let parts: Vec<String> = [
            f64::from(fight.setup.seed),
            owner as f64,
            f64::from(tick / 1200),
            f64::from(u8::from(convoys.on[owner])),
            army[owner][0],
            army[owner][1],
            f64::from(stats.lost[owner]),
            score[owner].lost,
            f64::from(land[owner]),
            f64::from(houses[owner]),
            f64::from(side.made[0]),
            f64::from(side.made[1]),
            f64::from(side.made[2]),
            side.money,
            score[owner].earned,
            f64::from(side.crew.digging),
            f64::from(side.crew.hauling),
            f64::from(looks),
            f64::from(busy),
            f64::from(waits),
            f64::from(t.trips),
            t.fees,
            f64::from(t.delivered.iter().sum::<i32>()),
            f64::from(t.lost.iter().sum::<i32>()),
            f64::from(t.shot),
            f64::from(t.stuck),
            f64::from(t.unpaid),
            f64::from(world.resource::<crate::sim::works::market::Market>().shot[owner]),
            f64::from(ms / tick as f32),
        ]
        .iter()
        .map(|v| format!("{v:.2}"))
        .collect();
        text += &format!(
            "DATA,{},{},{}\n",
            fight.setup.map.map().name,
            ["A", "B"][kind_of(fight, owner)],
            parts.join(",")
        );
    }
    text
}

/// What stands behind the map and the kind of player in a line of `data`.
pub const DATA: &str = "seed,owner,minute,convoys,units,army,fallen,lost,land,houses,steel,oil,chips,money,earned,\
    digging,hauling,looks,busy,waits,trips,fees,delivered,gone,shot,stuck,unpaid,trade,ms";

/// How every side gets on.
fn report(sim: &mut Sim, fight: &Fight, tick: u32) -> String {
    let mut text = String::new();
    if tick == 2400 {
        text += "min side  money   +/s  men   +/s  steel  oil chips | made: steel  oil chips | dig haul idle | buildings sites pits | units lost | army\n";
    }
    let world = &mut sim.world;
    let buildings: Vec<Building> = world.query::<&Building>().iter(world).copied().collect();
    let all: Vec<Unit> = world.query::<&Unit>().iter(world).copied().collect();
    let stats = world.resource::<Stats>().clone();
    let pits = world.resource::<Pits>().0.clone();
    for owner in fight.setup.owners() {
        let side = &world.resource::<Economy>().side[owner];
        let own = || buildings.iter().filter(|b| b.owner as usize == owner);
        let mut army: Vec<(UnitKind, u32)> = Vec::new();
        for unit in all.iter().filter(|u| u.owner as usize == owner) {
            match army.iter_mut().find(|a| a.0 == unit.kind) {
                Some(a) => a.1 += 1,
                None => army.push((unit.kind, 1)),
            }
        }
        army.sort_by_key(|a| (std::cmp::Reverse(a.1), a.0.index()));
        let army: Vec<String> = army
            .iter()
            .take(9)
            .map(|(kind, count)| format!("{count} {}", kind.def().name))
            .collect();
        let built: Vec<String> = crate::sim::buildings::BuildingKind::ALL
            .iter()
            .map(|k| (k, own().filter(|b| b.kind == *k).count()))
            .filter(|(_, n)| *n > 0)
            .map(|(k, n)| format!("{n} {}", k.def().name))
            .collect();
        let runs = &world.resource::<crate::sim::works::market::Market>().runs;
        let runs = |good: usize, buy: bool| {
            let own = runs.iter().filter(|r| r.owner as usize == owner);
            own.filter(|r| r.good as usize == good && r.buy == buy)
                .count()
        };
        let runs: Vec<_> = (0..3).map(|g| (runs(g, true), runs(g, false))).collect();
        text += &format!("        # runs, bought and sold {runs:?}\n");
        // Where it digs and drills: how rich it is there, how far from home, and how deep the pit is.
        let (home, land) = (fight.setup.home(owner), world.resource::<Land>());
        for p in pits.iter().filter(|p| p.owner as usize == owner) {
            let far = p.at.distance(home);
            text += &format!(
                "        @ pit {:.1} at {far:.0} m, {:.0} m deep\n",
                p.rich, p.depth
            );
        }
        for b in own().filter(|b| b.kind.gives() == Some(crate::sim::units::Good::Oil)) {
            let (much, far) = (land.terrain.yields(b.kind, b.at), b.at.distance(home));
            text += &format!(
                "        @ {:?} {much:.1} at {far:.0} m, done {}\n",
                b.kind, b.done
            );
        }
        for b in own().filter(|b| b.kind.is_factory() || b.kind.stores() || !b.done) {
            text += &format!(
                "        # {:?} done {} at {:.0} stock {:?} making {:?} made {} queue {}\n",
                b.kind,
                b.done,
                b.at,
                b.stock,
                b.making.map(|k| k.def().name),
                b.made,
                side.queue.len()
            );
        }
        text += &format!(
            "{:>3} {}{:>3} {:>6.0} {:>5.1} {:>4.0} {:>5.1} {:>6} {:>4} {:>5} | {:>11} {:>4} {:>5} | {:>3} {:>4} {:>4} | {:>9} {:>5} {:>4} | {:>5} {:>4} | {}\n      {}\n      {}\n",
            tick / 1200,
            ["A", "B"][kind_of(fight, owner)],
            owner,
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
            pits.iter().filter(|p| p.owner as usize == owner).count(),
            stats.units[owner],
            stats.lost[owner],
            army.join(", "),
            built.join(", "),
            world.resource::<Machine>().minds[owner]
                .as_ref()
                .map_or(String::new(), |m| m.report()),
        );
        let nation = &world.resource::<Nations>().side[owner];
        let done = Perk::all().filter(|p| nation.has(*p));
        let done: Vec<&str> = done.map(|p| p.def().name).collect();
        let sats = &world.resource::<Orbit>().sats;
        let sats = sats.iter().filter(|s| s.owner as usize == owner);
        let sats: Vec<&str> = sats.map(|s| s.kind.name()).collect();
        text += &format!(
            "      science {:.0} +{:.2}, researched: {}; in orbit: {}\n",
            nation.science,
            nation.income,
            done.join(", "),
            sats.join(", ")
        );
    }
    text
}

/// `lso_bevy bench duel [money]`: the same money of each kind of land unit against that of every other, on open
/// ground. Prints how much of its money the row has left, less what the column has left, in percent.
pub fn duels(args: &[&str]) {
    use crate::sim::designs::Design;
    use crate::sim::machine::power;
    use crate::sim::units::Chassis;
    use crate::sim::weapons::Weapon::*;
    let money: f32 = args.iter().find_map(|a| a.parse().ok()).unwrap_or(4000.0);
    let find = |chassis, role| UnitKind::find(chassis, role).expect("a kind");
    let own = |chassis, arms: &[crate::sim::weapons::Weapon]| {
        let mut design = Design::bare(chassis);
        arms.iter().for_each(|w| design.arm(*w));
        UnitKind::own(&design).expect("a design")
    };
    let kinds = [
        UnitKind::RIFLEMAN,
        find(Chassis::MediumInfantry, "Rifle"),
        find(Chassis::MediumInfantry, "AT"),
        find(Chassis::MediumInfantry, "Sniper"),
        find(Chassis::MediumInfantry, "Mortar"),
        UnitKind::CAR,
        UnitKind::IFV,
        find(Chassis::Tank, "Cannon"),
        UnitKind::TANK,
        find(Chassis::Tank, "AT"),
        find(Chassis::Tank, "Howitzer"),
        find(Chassis::Tank, "Rockets"),
        own(Chassis::Tank, &[RocketPods, RocketPods]),
        own(Chassis::Tank, &[Autocannon, Autocannon]),
        own(Chassis::Tank, &[TankGun, Autocannon]),
        own(Chassis::Tank, &[TankGun, TankGun]),
        own(Chassis::Tank, &[Howitzer, Howitzer]),
        own(
            Chassis::Ifv,
            &[RocketPods, RocketPods, RocketPods, RocketPods],
        ),
        own(
            Chassis::Ifv,
            &[Autocannon, Autocannon, Autocannon, Autocannon],
        ),
        own(Chassis::Car, &[RocketPods, RocketPods]),
    ];
    let count = |k: UnitKind| {
        (money / power::price(k.def(), &power::USUALLY))
            .round()
            .max(1.0) as usize
    };
    let fight = |a: UnitKind, b: UnitKind| {
        let settings = Settings {
            threads: 1,
            nav_threads: 1,
            repeatable: true,
            ..Settings::default()
        };
        let mut sim = crate::sim::scenario::duel((a, count(a)), (b, count(b)), settings);
        for _ in 0..(240.0 * TICKS) as u32 {
            sim.step();
            if sim.world.resource::<Stats>().units[..2].contains(&0) {
                break;
            }
        }
        let left = &sim.world.resource::<Stats>().units;
        let share = |k: UnitKind, n: u32| n as f32 / count(k) as f32 * 100.0;
        share(a, left[0]) - share(b, left[1])
    };
    let pairs: Vec<(usize, usize)> = (0..kinds.len())
        .flat_map(|a| (0..kinds.len()).map(move |b| (a, b)))
        .collect();
    let next = AtomicUsize::new(0);
    let table: Mutex<Vec<f32>> = Mutex::new(vec![0.0; pairs.len()]);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((a, b)) = pairs.get(i) else { break };
                    let result = fight(kinds[*a], kinds[*b]);
                    table.lock().unwrap()[i] = result;
                }
            });
        }
    });
    let table = table.into_inner().unwrap();
    for (a, kind) in kinds.iter().enumerate() {
        let row = &table[a * kinds.len()..(a + 1) * kinds.len()];
        let cells: Vec<String> = row.iter().map(|v| format!("{v:>5.0}")).collect();
        let sum: f32 = row.iter().sum::<f32>() / row.len() as f32;
        println!(
            "{:>2} {:<44} {} | {sum:>5.0}",
            a,
            kind.def().name,
            cells.join("")
        );
    }
    // Whether the machine would have known who wins; fights that nobody wins clearly are left out.
    let clear = pairs
        .iter()
        .zip(&table)
        .filter(|((a, b), v)| a != b && v.abs() > 25.0);
    let right: Vec<bool> = clear
        .map(|((a, b), v)| {
            let of = |i: usize| {
                let mut mix = power::Mix::default();
                mix.add(&power::Punch::of_unit(kinds[i]), count(kinds[i]) as f32);
                mix
            };
            (of(*a).against(&of(*b)) > 1.0) == (*v > 0.0)
        })
        .collect();
    let known = right.iter().filter(|r| **r).count();
    println!("the machine knows who wins {known} of {}", right.len());
}
