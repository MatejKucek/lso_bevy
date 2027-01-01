//! A match over the network without a window: `lso_bevy bench host` and `lso_bevy bench join`, each in a program of its
//! own, with orders at random on every side, as fast as it goes. It ends with whether all have played the same.

use super::lobby::Lobby;
use super::{Link, Pace, Went, gather, join, seat_people};
use crate::replay::{Monkey, check, give_up, match_of, named, settings};
use crate::sim::maps::Choice;
use crate::sim::outcome::{self, Setup};
use crate::sim::states;
use crate::sim::sums::Sums;
use crate::sim::units::TICKS;
use crate::sim::{Scenario, Settings, Sim, Unit, record};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

/// Somebody at one of the machines, who orders at random.
pub struct Person {
    pub link: Link,
    pub sim: Sim,
    pub monkey: Monkey,
    pub pace: Pace,
    /// After this tick one unit is moved by the smallest step there is, which the others must notice.
    pub nudge: Option<u32>,
    /// What each tick takes longer than it has to, as on a slow machine.
    pub lag: Duration,
}

impl Person {
    pub fn new(link: Link, setup: Setup, settings: Settings) -> Self {
        let settings = Settings {
            repeatable: true,
            ..settings
        };
        let seat = link.seat();
        Self {
            link,
            sim: Scenario::Match(setup).start(settings),
            monkey: Monkey::at(seat, setup.seed + u32::from(seat)),
            pace: Pace {
                paused: false,
                speed: super::FASTEST,
            },
            nudge: None,
            lag: Duration::ZERO,
        }
    }

    /// Plays until after this tick, or until it is over, and then says why.
    pub fn play(&mut self, until: u32) -> Result<(), String> {
        let mut thought = None;
        while self.sim.tick < until {
            let tick = self.sim.tick;
            if thought != Some(tick) {
                thought = Some(tick);
                for command in self.monkey.orders(&mut self.sim) {
                    self.link.give(command);
                }
                if self.nudge == Some(tick) {
                    record::nudge(&mut self.sim);
                }
            }
            match self.link.turn(&mut self.sim, &mut self.pace) {
                Went::On => std::thread::sleep(self.lag),
                Went::Waits(_) => std::thread::sleep(Duration::from_millis(1)),
                Went::Over(why) => return Err(why),
            }
        }
        Ok(())
    }

    fn report(&mut self, start: Instant) {
        let tick = self.sim.tick;
        let units = self
            .sim
            .world
            .query::<&Unit>()
            .iter(&self.sim.world)
            .count();
        println!(
            "player {}: {tick} ticks, {} own orders, {} units, {:.1} s\nsums after tick {tick}: {}",
            self.link.seat() + 1,
            self.monkey.given,
            units,
            start.elapsed().as_secs_f32(),
            Sums::of(&mut self.sim),
        );
    }
}

fn person(link: Link, setup: Setup, args: &[&str], unit_limit: u32) -> Person {
    let settings = Settings {
        unit_limit,
        ..settings(args)
    };
    Person {
        nudge: named(args, "nudge"),
        lag: Duration::from_millis(named(args, "lag").unwrap_or(0).into()),
        ..Person::new(link, setup, settings)
    }
}

pub fn host(args: &[&str]) {
    let names = ["people", "port", "seed", "threads", "nav", "nudge", "lag"];
    check(args, &names);
    let plain: Vec<&str> = args.iter().copied().filter(|a| !a.contains(':')).collect();
    let number = |i: usize, or: u32| plain.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    let map = plain.first().unwrap_or(&"plains");
    let people = named(args, "people").unwrap_or(2) as usize;
    let mut setup = if *map == "states" {
        Setup::of_the_world(&states::ALL[0], number(1, outcome::WORLD as u32) as i32)
    } else {
        let Some(map) = Choice::named(map, Some(number(1, 4) as i32)) else {
            give_up(format!("no map is called {map}"));
        };
        match_of(map, (number(2, 4) as usize).max(people), map.map().seed)
    };
    setup.seed = named(args, "seed").unwrap_or(setup.seed);
    if let Err(why) = seat_people(&mut setup, people) {
        give_up(why);
    }
    let port = named(args, "port").map_or(super::PORT, |p| p as u16);
    let limit = Settings::default().unit_limit;
    // Only for programs on this machine.
    let lobby = Lobby::open(Ipv4Addr::LOCALHOST, port, setup, limit, "Host");
    let lobby = lobby.unwrap_or_else(|error| give_up(format!("cannot be the host: {error}")));
    let (link, setup) = gather(lobby, people);
    let mut host = person(link, setup, args, limit);
    let start = Instant::now();
    let until = (number(3, 5) as f32 * 60.0 * TICKS) as u32;
    let end = host.play(until).and_then(|()| match &mut host.link {
        Link::Host(link) => link.finish(&host.sim),
        Link::Guest(_) => Ok(()),
    });
    host.report(start);
    match end {
        Ok(()) if host.link.has_lost_somebody() => {
            println!("not everybody was there at the end");
            std::process::exit(3);
        }
        Ok(()) => println!("ALL HAVE PLAYED THE SAME"),
        Err(why) => {
            println!("{why}");
            std::process::exit(1);
        }
    }
}

pub fn guest(address: &str, args: &[&str]) {
    check(args, &["threads", "nav", "nudge", "lag", "leave"]);
    let invited = join(super::with_port(address), "Guest");
    let invited = invited.unwrap_or_else(|why| give_up(format!("cannot take part: {why}")));
    let mut guest = person(invited.link, invited.setup, args, invited.unit_limit);
    let start = Instant::now();
    let end = guest.play(named(args, "leave").unwrap_or(u32::MAX));
    guest.report(start);
    match end {
        Ok(()) => println!("left"),
        Err(why) => println!("{why}"),
    }
    guest.link.leave();
    // What he has said last has to get out.
    std::thread::sleep(Duration::from_millis(200));
}
