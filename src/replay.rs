//! `lso_bevy bench record` plays a match without a window and writes it down, `lso_bevy bench replay` plays such a file
//! again, or one of a match that somebody has played, and tells whether it goes the same way.

use crate::sim::ammo::Ammo;
use crate::sim::arms::{Act, Stance};
use crate::sim::buildings::BuildingKind;
use crate::sim::convoy::Rides;
use crate::sim::designs::{self, Design, Module};
use crate::sim::maps::Choice;
use crate::sim::nation::{self, perks::Perk, regard::Ask, relations::Pact};
use crate::sim::outcome::{self, Character, Level, Outcome, Seat, Setup};
use crate::sim::record::{self, Recording};
use crate::sim::rounds::Target;
use crate::sim::scenario::Dice;
use crate::sim::states;
use crate::sim::sums::{self, Sums};
use crate::sim::travel::Mode;
use crate::sim::units::{Good, TICKS, UnitKind};
use crate::sim::works::{self, Job};
use crate::sim::{
    Building, Command, Land, Pos, Scenario, Settings, Sim, Unit, ferry, groups, operations,
    orbital, places,
};
use bevy::math::Vec2;
use bevy::prelude::*;
use std::path::Path;
use std::time::Instant;

/// Ticks between two of them.
const PAUSE: u32 = 10;

/// Says why nothing can be done, and ends the program so that a script can tell.
pub(crate) fn give_up(why: String) -> ! {
    eprintln!("{why}");
    std::process::exit(2);
}

/// The number behind this name, such as 7 in "seed:7".
pub(crate) fn named(args: &[&str], name: &str) -> Option<u32> {
    let all = args.iter().filter_map(|a| a.split_once(':'));
    let mut all = all.filter(|(n, _)| *n == name);
    all.next().and_then(|(_, number)| number.parse().ok())
}

/// Nobody wants to wait for a long run only to see that a word in front of it was wrong.
pub(crate) fn check(args: &[&str], names: &[&str]) {
    for arg in args {
        if let Some((name, number)) = arg.split_once(':')
            && !(names.contains(&name) && number.parse::<u32>().is_ok())
        {
            give_up(format!(
                "what is {arg}? There are {} with a number",
                names.join(", ")
            ));
        }
    }
}

pub(crate) fn settings(args: &[&str]) -> Settings {
    let usual = Settings::default();
    let threads = |name, or: usize| named(args, name).map_or(or, |n| (n as usize).max(1));
    Settings {
        threads: threads("threads", usual.threads),
        nav_threads: threads("nav", usual.nav_threads),
        ..usual
    }
}

pub fn record(file: &str, args: &[&str]) {
    check(args, &["seed", "threads", "nav"]);
    let plain: Vec<&str> = args.iter().copied().filter(|a| !a.contains(':')).collect();
    let number = |i: usize, or: u32| plain.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    let map = plain.first().unwrap_or(&"plains");
    let (players, minutes) = (number(2, 4) as usize, number(3, 10));
    let mut setup = if *map == "states" {
        Setup::of_the_world(&states::ALL[0], number(1, outcome::WORLD as u32) as i32)
    } else {
        let Some(map) = Choice::named(map, Some(number(1, 4) as i32)) else {
            give_up(format!("no map is called {map}"));
        };
        match_of(map, players, map.map().seed)
    };
    setup.seed = named(args, "seed").unwrap_or(setup.seed);
    let seed = setup.seed;
    let start = Instant::now();
    let sim = record::start_to(Path::new(file), Scenario::Match(setup), settings(args));
    let mut sim = match sim {
        Ok(sim) => sim,
        Err(error) => give_up(format!("cannot write {file}: {error}")),
    };
    let mut monkey = Monkey::new(seed);
    for _ in 0..(minutes as f32 * 60.0 * TICKS) as u32 {
        monkey.play(&mut sim);
        sim.step();
        if sim.world.resource::<Outcome>().winners != 0 {
            break;
        }
    }
    println!(
        "{file}: {} ticks, {} orders, {} units, in {:.1} s",
        sim.tick,
        monkey.given,
        sim.world.query::<&Unit>().iter(&sim.world).count(),
        start.elapsed().as_secs_f32()
    );
    let cost = Sums::cost(&mut sim);
    for (often, when) in [(true, "after each tick"), (false, "in turns")] {
        let parts = (0..cost.len()).filter(|i| sums::OFTEN[*i] == often);
        let parts = parts.map(|i| format!("{} {:.2}", sums::PARTS[i], cost[i]));
        println!(
            "ms to look at, {when}: {}",
            parts.collect::<Vec<_>>().join(", ")
        );
    }
}

/// The monkey against machines of every level and character.
pub fn match_of(map: Choice, players: usize, seed: u32) -> Setup {
    let mut setup = Setup {
        map,
        seed,
        money: 5000.0,
        ..Setup::default()
    };
    setup.map.slots = places::enough(players) as u8;
    for seat in 1..players {
        setup.seats[seat] = Seat::Machine(Level::ALL[(seat + 1) % 4]);
        setup.characters[seat] = Character::ALL[(seat - 1) % 5];
    }
    setup.fit();
    setup
}

/// Ends the program with 1 if the match goes another way, so that a script can tell.
pub fn replay(file: &str, args: &[&str]) {
    check(args, &["threads", "nav", "until", "nudge"]);
    let recording = Recording::read(Path::new(file));
    let recording = recording.unwrap_or_else(|error| give_up(format!("{file}: {error}")));
    let (head, own) = (&recording.head, settings(args));
    println!(
        "{file}: {} ticks and {} orders\n  recorded on {}, threads {} and {}\n  played on   {}, threads {} and {}",
        recording.ticks(),
        recording.orders(),
        head.machine,
        head.threads.0,
        head.threads.1,
        record::machine(),
        own.threads,
        own.nav_threads,
    );
    if head.made_by != record::program() {
        println!("  !! by another build of the program, so a difference may come from that");
    }
    let (until, nudged) = (named(args, "until"), named(args, "nudge"));
    let start = Instant::now();
    let (mut sim, apart) = recording.play(own, until, |sim| {
        if nudged == Some(sim.tick) && record::nudge(sim) {
            println!(
                "  one unit moved by the smallest step there is after tick {}",
                sim.tick
            );
        }
    });
    let seconds = start.elapsed().as_secs_f32();
    let (tick, time) = (sim.tick, sim.tick as f32 / TICKS / 60.0);
    match &apart {
        None => println!("the same after each of {tick} ticks, in {seconds:.1} s"),
        Some(apart) => println!(
            "GOES ANOTHER WAY after tick {tick} (minute {time:.2}), in: {}",
            apart.parts.join(", ")
        ),
    }
    if apart.is_some() || until.is_some() {
        let text = format!("{file}.{tick}.txt");
        match std::fs::write(&text, sums::write_out(&mut sim)) {
            Ok(()) => println!("the state after this tick is in {text}"),
            Err(error) => println!("cannot write {text}: {error}"),
        }
    }
    if apart.is_some() {
        let last = recording.looked_at(tick).into_iter();
        let last = last.filter_map(|(part, tick)| Some(format!("{part} after tick {}", tick?)));
        println!(
            "it may have begun in a part that is not looked at so often; last found the same: {}",
            last.collect::<Vec<_>>().join(", ")
        );
        println!(
            "where the recording was made, \"bench replay {file} until:{tick}\" writes the same to compare"
        );
        std::process::exit(1);
    }
}

/// Gives orders of every kind but surrender at random, mostly ones that make sense. The same seed gives the same orders in the same
/// match.
pub struct Monkey {
    seat: u8,
    dice: Dice,
    pub given: usize,
}

impl Monkey {
    pub fn new(seed: u32) -> Self {
        Self::at(0, seed)
    }

    /// One for this seat.
    pub fn at(seat: u8, seed: u32) -> Self {
        Self {
            seat,
            dice: Dice(u64::from(seed) * 7919 + 3),
            given: 0,
        }
    }

    fn below(&mut self, count: usize) -> usize {
        ((self.dice.roll() * count as f32) as usize).min(count.saturating_sub(1))
    }

    fn coin(&mut self) -> bool {
        self.dice.roll() < 0.5
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> Option<T> {
        let i = self.below(of.len());
        of.get(i).copied()
    }

    /// Up to so many of them.
    fn some(&mut self, of: &[Entity], most: usize) -> Vec<Entity> {
        let count = self.below(most) + 1;
        let mut all: Vec<Entity> = (0..count).filter_map(|_| self.one(of)).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// Gives its next order, if it is time for one.
    pub fn play(&mut self, sim: &mut Sim) {
        for command in self.orders(sim) {
            sim.send(command);
        }
    }

    /// The same without sending them, for those who reach the match in another way.
    pub fn orders(&mut self, sim: &mut Sim) -> Vec<Command> {
        if !sim.tick.is_multiple_of(PAUSE) {
            return Vec::new();
        }
        // Whoever has come to nothing has no orders to give.
        let all = (0..3).filter_map(|_| self.think(&mut sim.world));
        let all: Vec<Command> = all.collect();
        self.given += all.len();
        all
    }

    fn think(&mut self, world: &mut World) -> Option<Command> {
        let size = world.resource::<Land>().terrain.size();
        let mut all = world.query::<(Entity, &Unit, &Pos)>();
        let (mut own, mut others, mut soldiers, mut people, mut flying) =
            (vec![], vec![], vec![], vec![], vec![]);
        for (id, unit, _) in all.iter(world) {
            if unit.owner != self.seat {
                others.push(id);
                continue;
            }
            own.push(id);
            let kinds = [
                (unit.kind.is_soldier(), &mut soldiers),
                (unit.kind.is_person(), &mut people),
                (unit.kind.flies(), &mut flying),
            ];
            kinds.into_iter().filter(|k| k.0).for_each(|k| k.1.push(id));
        }
        let mut all = world.query::<(Entity, &Building)>();
        let (houses, theirs): (Vec<_>, Vec<_>) = all
            .iter(world)
            .map(|(id, b)| (id, *b))
            .partition(|(_, b)| b.owner == self.seat);
        let home = houses.first().map_or(size * 0.5, |h| h.1.at);
        let near = |monkey: &mut Self, reach: f32| {
            let way = monkey.dice.place(Vec2::splat(2.0 * reach)) - reach;
            (home + way).clamp(Vec2::ZERO, size - 1.0)
        };
        let owner = self.seat;
        let anywhere = self.dice.place(size);
        let at = if self.coin() {
            near(self, 400.0)
        } else {
            anywhere
        };
        let to = (at + self.dice.place(Vec2::splat(200.0)) - 100.0).clamp(Vec2::ZERO, size - 1.0);
        let units = self.some(&own, 12);
        let soldiers = self.some(&soldiers, 20);
        let people = self.some(&people, 6);
        let house = self.one(&houses);
        let kind = self.kind();
        let other = self.below(4) as u8;
        let number = self.below(5) as u8;
        let mode = if self.coin() {
            Mode::Attack
        } else {
            Mode::Move
        };
        let on = self.coin();
        let good = Good::ALL[self.below(3)];
        // Money is worth more than anything else, so what it is spent on comes more often.
        Some(match self.below(49) {
            0..=1 => Command::Go {
                units,
                goal: at,
                mode,
            },
            2 => Command::Line {
                units,
                from: at,
                to,
                mode,
            },
            3 => Command::Later {
                units,
                goal: at,
                mode,
            },
            4 => Command::Patrol { units, at, add: on },
            5 => Command::Guard {
                units,
                whom: self.one(&own)?,
            },
            6 => Command::Stop { units },
            7 => Command::Work {
                units,
                at: on.then_some(at),
            },
            8..=13 => Command::Build {
                kind: BuildingKind::ALL[self.below(BuildingKind::COUNT)],
                owner,
                at: near(self, 250.0),
                angle: self.dice.roll() * 6.0,
            },
            14 => Command::Pit {
                owner,
                at: near(self, 300.0),
                radius: 20.0 + self.dice.roll() * 30.0,
            },
            15..=20 => Command::Make {
                owner,
                kind,
                count: 1 + self.below(4) as u32,
            },
            21 => Command::Cancel { owner, kind },
            22 => Command::Repeat { owner, on },
            23..=24 => {
                let target = match on {
                    true => Target::Unit(self.one(&others)?),
                    false => Target::Building(self.one(&theirs)?.0),
                };
                Command::Attack {
                    units: soldiers,
                    target,
                }
            }
            25 => match on {
                true => Command::Board {
                    units: people,
                    carrier: self.one(&own)?,
                },
                false => Command::Unload { units, at },
            },
            26 => Command::Dive { units, down: on },
            27 => Command::Rally {
                owner,
                building: house.filter(|_| on).map(|h| h.0),
                at,
            },
            28 => Command::Arms {
                units: soldiers,
                act: self.act(at, to),
            },
            29 => match on {
                true => Command::Launch { owner, at },
                false => Command::Altitude {
                    units: flying,
                    height: 50.0 + self.dice.roll() * 400.0,
                },
            },
            30 => match on {
                true => Command::Home {
                    units: flying,
                    near: house.map(|h| h.0),
                },
                false => Command::Drop { units: flying, at },
            },
            31..=34 => Command::Works(self.works(house, (at, to), (people, good, on))?),
            35 => match on {
                true => Command::Layout {
                    owner,
                    layout: self.below(6) as u8,
                    at: near(self, 300.0),
                    angle: 0.0,
                },
                false => Command::Unlayout {
                    owner,
                    layout: self.below(6) as u8,
                },
            },
            36 => Command::Operation(match number {
                0..=2 => operations::Job::Draw {
                    owner,
                    operation: on.then_some(1),
                    units: soldiers,
                    places: vec![at, to],
                },
                3 => operations::Job::Start { owner, number: 1 },
                _ => operations::Job::Recall { owner, number: 1 },
            }),
            37 => Command::Ferry(match on {
                true => ferry::Job::Go {
                    owner,
                    units: people,
                    goal: at,
                },
                false => ferry::Job::Crew {
                    owner,
                    units,
                    factory: house?.0,
                },
            }),
            38 => Command::Design(designs::Job::Keep {
                owner,
                design: self.design(),
                name: format!("Monkey \"{number}\""),
                instead: None,
            }),
            39 => match on {
                true => Command::Only {
                    owner,
                    building: house?.0,
                    kind: self.coin().then_some(kind),
                },
                false => Command::Make {
                    owner,
                    kind: UnitKind::own(&self.design())?,
                    count: 1,
                },
            },
            40 => Command::Front {
                owner,
                units: soldiers,
                line: vec![at, to],
            },
            41 => Command::Group(match number {
                0..=2 => groups::Job::Form {
                    owner,
                    number,
                    units: soldiers,
                    add: on,
                },
                3 => groups::Job::Together {
                    owner,
                    number: 1,
                    on,
                },
                _ => groups::Job::Feed {
                    owner,
                    building: house?.0,
                    number: on.then_some(1),
                },
            }),
            42..=44 => Command::Nation(match self.below(8) {
                0..=3 => nation::Job::Research {
                    owner,
                    perk: Perk(self.below(Perk::COUNT) as u8),
                },
                4 => nation::Job::Offer {
                    owner,
                    to: other,
                    pact: if on { Pact::Peace } else { Pact::Alliance },
                },
                5 => nation::Job::Answer {
                    owner,
                    by: other,
                    yes: on,
                },
                6 => nation::Job::War { owner, on: other },
                _ => nation::Job::Give {
                    owner,
                    to: other,
                    money: 20,
                    people: 1,
                },
            }),
            45..=47 => self.rarer(world, house, (at, anywhere), (kind, good, on))?,
            _ => Command::Orbital(match on {
                true => orbital::Job::Build {
                    owner,
                    pad: house?.0,
                    payload: orbital::Payload::ALL[self.below(7)],
                },
                false => orbital::Job::Launch {
                    owner,
                    pad: house?.0,
                    from: at,
                    to: anywhere,
                },
            }),
        })
    }

    /// What only makes sense now and then: with a satellite, an ally or a plan, or in the world.
    fn rarer(
        &mut self,
        world: &World,
        house: Option<(Entity, Building)>,
        (at, to): (Vec2, Vec2),
        (kind, good, on): (UnitKind, Good, bool),
    ) -> Option<Command> {
        use nation::Job as Nation;
        use orbital::Job as Orbital;
        let owner = self.seat;
        let other = self.below(6) as u8;
        let perk = Perk(self.below(Perk::COUNT) as u8);
        let orbit = world.resource::<orbital::Orbit>();
        let sats: Vec<u32> = orbit.sats.iter().map(|s| s.id).collect();
        let sat = self.one(&sats).unwrap_or(0);
        let target = self.one(&sats).unwrap_or(1);
        let own = &world.resource::<designs::Designs>().own[owner as usize];
        let rides = [Rides::Usual, Rides::Swift, Rides::Full, Rides::Never];
        Some(match self.below(19) {
            0 => Command::Nation(Nation::Forget { owner, perk }),
            1 => Command::Nation(Nation::Leave { owner, ally: other }),
            2 => Command::Nation(Nation::Load {
                owner,
                to: other,
                good,
            }),
            3 => Command::Nation(Nation::Threaten { owner, to: other }),
            4 => Command::Nation(Nation::Ask {
                owner,
                to: other,
                ask: match self.below(3) {
                    0 => Ask::Pay { money: 50 },
                    1 => Ask::Swap {
                        give: Perk(self.below(Perk::COUNT) as u8),
                        take: perk,
                    },
                    _ => Ask::Buy { perk, money: 100 },
                },
            }),
            5 => Command::Nation(Nation::Reply {
                owner,
                by: other,
                yes: on,
            }),
            6 => Command::Works(Job::Convoys {
                owner,
                building: house?.0,
                rides: rides[self.below(4)],
            }),
            7 => Command::Works(Job::Want {
                owner,
                good,
                amount: 40,
            }),
            8 => Command::Operation(operations::Job::Together {
                owner,
                number: 1,
                on,
            }),
            9 => Command::Operation(operations::Job::Drop { owner, number: 1 }),
            10 => Command::Design(designs::Job::Drop {
                owner,
                kind: self.one(own).unwrap_or(kind),
            }),
            11 => Command::Orbital(Orbital::Cancel {
                owner,
                pad: house?.0,
            }),
            12 => Command::Orbital(Orbital::LaunchAt {
                owner,
                pad: house?.0,
                target,
            }),
            13 => Command::Orbital(Orbital::Track {
                owner,
                sat,
                from: at,
                to,
            }),
            14 => Command::Orbital(Orbital::Burn {
                owner,
                sat,
                at,
                to: on.then_some(to),
            }),
            15 => Command::Orbital(Orbital::Strike { owner, sat, at }),
            16 => Command::Orbital(Orbital::Attack { owner, sat, target }),
            17 => Command::Orbital(Orbital::Auto { owner, sat, on }),
            _ => Command::Orbital(Orbital::Forget { owner, sat }),
        })
    }

    fn kind(&mut self) -> UnitKind {
        // Most often those a small base can make.
        match self.below(3) {
            0 => [UnitKind::WORKER, UnitKind::TRUCK, UnitKind::ENGINEER][self.below(3)],
            1 => [UnitKind::RIFLEMAN, UnitKind::CAR, UnitKind::TANK][self.below(3)],
            _ => UnitKind::at(self.below(UnitKind::count())).expect("a kind of the catalog"),
        }
    }

    /// Something that nobody has thought of before, perhaps not even what it can carry.
    fn design(&mut self) -> Design {
        let i = self.below(UnitKind::count());
        let chassis = UnitKind::at(i)
            .expect("a kind of the catalog")
            .def()
            .chassis;
        let mut design = Design::bare(chassis);
        for _ in 0..=self.below(3) {
            if let Some(weapon) = self.one(designs::weapons(chassis)) {
                design.arm(weapon);
            }
        }
        let module = Module::ALL[self.below(Module::ALL.len())];
        if module.fits(chassis) {
            design.switch(module);
        }
        design
    }

    fn act(&mut self, at: Vec2, to: Vec2) -> Act {
        match self.below(5) {
            0 => Act::Stance(Stance::ALL[self.below(4)]),
            1 => Act::Load(Ammo::ALL[self.below(9)]),
            2 => Act::Shell {
                at,
                radius: self.dice.roll() * 80.0,
            },
            3 => Act::LayMines { from: at, to },
            _ => Act::ClearMines(at),
        }
    }

    fn works(
        &mut self,
        house: Option<(Entity, Building)>,
        (from, to): (Vec2, Vec2),
        (units, good, on): (Vec<Entity>, Good, bool),
    ) -> Option<works::Job> {
        let owner = self.seat;
        let building = house?.0;
        Some(match self.below(13) {
            0 => Job::Road {
                owner,
                through: vec![house?.1.at, from, to],
            },
            1 => Job::Wall {
                owner,
                kind: BuildingKind::ConcreteWall,
                from,
                to,
            },
            2 => Job::Trench {
                owner,
                units,
                from,
                to,
            },
            3 => Job::Man { units, at: from },
            4 => Job::Level { owner, from, to },
            // Not too often, or there is soon nothing left.
            5 if self.below(6) == 0 => Job::Demolish {
                owner,
                building,
                line: on,
            },
            5 | 6 => Job::Mend {
                owner,
                building,
                on,
            },
            7 => Job::First {
                owner,
                building,
                on,
            },
            8 => Job::Limits {
                owner,
                building,
                good,
                buy: 20,
                sell: 80,
            },
            9 => Job::Trade {
                owner,
                building: on.then_some(building),
                good,
                buy: self.coin(),
            },
            10 => Job::People {
                owner,
                buy: on,
                count: 5,
            },
            11 => Job::Enter { units, building },
            _ => Job::Leave { owner, building },
        })
    }
}
