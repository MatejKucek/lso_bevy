//! Before a match with people at other machines: the host opens a room, everybody who has come sees what the match is
//! going to be, and it begins when the host says so. Nothing here ever waits, so that a screen can go on meanwhile.

use super::search::Beacon;
use super::{AHEAD, Guest, Host, LONGEST, Link, SILENCE, STRANGER, Seated, Wire, Word};
use crate::sim::outcome::{Level, Seat, Setup};
use crate::sim::{OWNERS, maps, record};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::VecDeque;
use std::io;
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Letters in the longest name.
pub const LONGEST_NAME: usize = 16;
/// Somebody who has connected has to say hello in this time.
const HELLO: Duration = Duration::from_secs(15);
/// People who have connected, but not said hello yet.
const MOST_AT_THE_DOOR: usize = 16;
/// The same from one address, and the time between two who are let in at all. Anybody in the internet may knock.
const MOST_FROM_ONE: usize = 4;
const BETWEEN: Duration = Duration::from_millis(20);

/// People who can play states of the world.
pub const MOST_IN_WORLD: usize = 8;

/// Somebody who has a seat.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Person {
    pub seat: u8,
    pub name: String,
    pub ready: bool,
}

/// What everybody knows of the match that is to come.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Room {
    pub setup: Setup,
    pub unit_limit: u32,
    /// The host first.
    pub people: Vec<Person>,
}

impl Room {
    pub fn who(&self, seat: usize) -> Option<&Person> {
        self.people.iter().find(|p| usize::from(p.seat) == seat)
    }

    /// Seats for people on which nobody sits yet. In the world that is every state that a machine has, the great ones
    /// first, as long as not too many people are there.
    pub fn open(&self) -> Vec<u8> {
        let free = (0..OWNERS).filter(|i| self.who(*i).is_none());
        let mut open: Vec<usize> = if self.setup.world {
            free.collect()
        } else {
            free.filter(|i| self.setup.seats[*i] == Seat::Player)
                .collect()
        };
        if self.setup.world {
            open.sort_by_cached_key(|i| Reverse(self.setup.state(*i).map(|s| s.tier)));
            open.truncate(MOST_IN_WORLD.saturating_sub(self.people.len()));
        }
        open.into_iter().map(|i| i as u8).collect()
    }

    /// How many people there are and could be.
    pub fn count(&self) -> (usize, usize) {
        let here = self.people.len();
        let all = if self.setup.world {
            MOST_IN_WORLD.max(here)
        } else {
            here + self.open().len()
        };
        (here, all)
    }

    /// In the world people sit exactly where somebody is, and machines have all other states.
    fn settle(&mut self) {
        if !self.setup.world {
            return;
        }
        for owner in 0..OWNERS {
            if self.who(owner).is_some() {
                self.setup.seats[owner] = Seat::Player;
            } else if self.setup.seats[owner] == Seat::Player {
                self.setup.hand_back(owner);
            }
        }
    }
}

/// A name as it may be shown: not too long, on one line, and never empty.
pub fn tidy(name: &str) -> String {
    let letters = name.chars().filter(|c| !c.is_control());
    let name: String = letters.take(LONGEST_NAME).collect();
    match name.trim() {
        "" => "Player".into(),
        name => name.into(),
    }
}

/// What a host says, as it may be shown.
fn brief(why: &str) -> String {
    why.chars().filter(|c| !c.is_control()).take(100).collect()
}

/// Somebody at the door, since when, and from where.
struct Arrival {
    wire: Wire,
    since: Instant,
    from: IpAddr,
}

/// The room, as the host has it.
pub struct Lobby {
    door: TcpListener,
    /// Answers those who look for a match in the same network. Another program may have the port already.
    beacon: Option<Beacon>,
    room: Room,
    /// What the guests have been told last.
    told: Option<Room>,
    arrivals: Vec<Arrival>,
    last_arrival: Option<Instant>,
    /// The wire to each guest, by his seat.
    guests: Vec<(u8, Wire)>,
    /// What has happened last, in words.
    pub news: String,
}

impl Lobby {
    /// `at` is where to listen, such as 0.0.0.0 for everybody who can reach this machine.
    pub fn open(
        at: Ipv4Addr,
        port: u16,
        setup: Setup,
        unit_limit: u32,
        name: &str,
    ) -> io::Result<Self> {
        // Takes a moment, for which no guest should wait.
        record::program();
        let door = TcpListener::bind((at, port))?;
        door.set_nonblocking(true)?;
        let port = door.local_addr()?.port();
        let mut room = Room {
            setup,
            unit_limit,
            people: vec![Person {
                seat: 0,
                name: tidy(name),
                ready: true,
            }],
        };
        room.settle();
        Ok(Self {
            beacon: Beacon::new(at, port).ok(),
            door,
            room,
            told: None,
            arrivals: Vec::new(),
            last_arrival: None,
            guests: Vec::new(),
            news: String::new(),
        })
    }

    pub fn port(&self) -> u16 {
        self.door.local_addr().map_or(super::PORT, |a| a.port())
    }

    pub fn room(&self) -> &Room {
        &self.room
    }

    /// Whether others in the network can find it.
    pub fn is_found(&self) -> bool {
        self.beacon.is_some()
    }

    /// The host has changed the match. Whoever has lost his seat gets another one, if there is any, and nobody is ready
    /// for what he has not seen yet.
    pub fn set(&mut self, setup: Setup) {
        let old = std::mem::replace(&mut self.room.setup, setup);
        // Who has come or gone meanwhile is no change of the host's.
        self.room.settle();
        if self.room.setup == old {
            return;
        }
        for person in &mut self.room.people[1..] {
            person.ready = false;
        }
        for i in (0..self.guests.len()).rev() {
            let old = self.guests[i].0;
            if self.room.setup.seats[usize::from(old)] == Seat::Player {
                continue;
            }
            let free = self.room.open().first().copied();
            match free {
                Some(seat) => {
                    self.guests[i].0 = seat;
                    let people = self.room.people.iter_mut();
                    people.filter(|p| p.seat == old).for_each(|p| p.seat = seat);
                }
                None => self.dismiss(old, "There is no seat for you any more"),
            }
        }
    }

    /// Sends a guest away.
    pub fn dismiss(&mut self, seat: u8, why: &str) {
        if let Some(i) = self.guests.iter().position(|g| g.0 == seat) {
            self.guests[i].1.say(Word::No(why.into()));
            self.part(seat);
        }
    }

    /// A guest is gone.
    fn part(&mut self, seat: u8) {
        self.guests.retain(|g| g.0 != seat);
        if let Some(i) = self.room.people.iter().position(|p| p.seat == seat) {
            let gone = self.room.people.remove(i);
            self.news = format!("{} has left", gone.name);
            self.room.settle();
        }
    }

    /// Everything that has happened since the last time. Returns whether anything looks different now.
    pub fn tick(&mut self) -> bool {
        // An error means only that somebody has gone before he was let in.
        if self.last_arrival.is_none_or(|l| l.elapsed() > BETWEEN)
            && let Ok((stream, from)) = self.door.accept()
        {
            // On Windows it does not wait either, like the door.
            let wire = stream
                .set_nonblocking(false)
                .and_then(|()| Wire::new(stream, STRANGER));
            self.last_arrival = Some(Instant::now());
            // Whoever has not said anything for the longest time makes room.
            let same = |a: &Arrival| a.from == from.ip();
            if self.arrivals.iter().filter(|a| same(a)).count() >= MOST_FROM_ONE {
                let oldest = self.arrivals.iter().position(same);
                oldest.map(|i| self.arrivals.remove(i));
            } else if self.arrivals.len() >= MOST_AT_THE_DOOR {
                self.arrivals.remove(0);
            }
            if let Ok(wire) = wire {
                self.arrivals.push(Arrival {
                    wire,
                    since: Instant::now(),
                    from: from.ip(),
                });
            }
        }
        for arrival in std::mem::take(&mut self.arrivals) {
            self.receive(arrival);
        }
        for i in (0..self.guests.len()).rev() {
            let seat = self.guests[i].0;
            while let Some(word) = self.guests[i].1.hear() {
                match word {
                    Ok(Word::Willing(ready)) => {
                        let people = self.room.people.iter_mut();
                        people
                            .filter(|p| p.seat == seat)
                            .for_each(|p| p.ready = ready);
                    }
                    // If somebody else has been faster, he keeps what he has.
                    Ok(Word::Pick(place)) => {
                        if self.room.setup.world {
                            self.room.setup.play_at(seat.into(), place.into());
                        }
                    }
                    _ => {
                        self.part(seat);
                        break;
                    }
                }
            }
        }
        if let Some(beacon) = &mut self.beacon {
            beacon.answer(&self.room);
        }
        if self.told.as_ref() == Some(&self.room) {
            return false;
        }
        for (seat, wire) in &self.guests {
            wire.say(Word::Room {
                room: Box::new(self.room.clone()),
                seat: *seat,
            });
        }
        self.told = Some(self.room.clone());
        true
    }

    /// Gives a seat to somebody who has said hello.
    fn receive(&mut self, arrival: Arrival) {
        let (program, name) = match arrival.wire.hear() {
            None if arrival.since.elapsed() < HELLO => return self.arrivals.push(arrival),
            Some(Ok(Word::Hello { program, name })) => (program, tidy(&name)),
            _ => return,
        };
        let free = self.room.open().first().copied();
        let no = if program != record::program() {
            Some("The host has another build of the game")
        } else if free.is_none() {
            Some("All seats are taken")
        } else {
            None
        };
        if let Some(why) = no {
            self.news = format!("{name} could not take part: {}", why.to_lowercase());
            return arrival.wire.say(Word::No(why.into()));
        }
        let seat = free.expect("a seat is free");
        self.news = format!("{name} has come");
        println!("player {} comes from {}", seat + 1, arrival.from);
        self.room.people.push(Person {
            seat,
            name,
            ready: false,
        });
        self.room.settle();
        self.guests.push((seat, arrival.wire));
        // He has to hear of it even if the room looks as before.
        self.told = None;
    }

    /// Everybody who is there wants to begin, and there is somebody to fight.
    pub fn can_begin(&self) -> bool {
        self.room.people.iter().all(|p| p.ready) && self.room.setup.can_start()
    }

    /// The match begins. Where nobody has come, a computer plays.
    pub fn begin(mut self) -> (Link, Setup) {
        // In the world machines have all other states already.
        if !self.room.setup.world {
            for seat in self.room.open() {
                self.room.setup.seats[usize::from(seat)] = Seat::Machine(Level::Medium);
            }
        }
        for arrival in &self.arrivals {
            arrival.wire.say(Word::No("The match has begun".into()));
        }
        let setup = self.room.setup;
        let guests = self.guests.into_iter().map(|(seat, wire)| {
            let room = Box::new(self.room.clone());
            wire.say(Word::Begin { room, seat });
            Seated {
                seat,
                name: self
                    .room
                    .who(seat.into())
                    .map_or_else(String::new, |p| p.name.clone()),
                wire: Some(wire),
                ready: false,
                done: 0,
                stuck: Some(Instant::now()),
                sums: VecDeque::new(),
            }
        });
        let host = Host {
            guests: guests.collect(),
            given: Vec::new(),
            wishes: Vec::new(),
            turns: (0..AHEAD).map(|_| Vec::new()).collect(),
            sums: VecDeque::new(),
            pace: None,
            note: None,
            over: None,
        };
        (Link::Host(host), setup)
    }

    /// Nothing comes of it.
    pub fn close(self) {
        for (_, wire) in &self.guests {
            wire.say(Word::No("The host has closed the match".into()));
        }
    }
}

/// Whether the match can be shown and played, whoever has sent it.
fn is_possible(room: &Room, seat: u8) -> bool {
    let setup = &room.setup;
    let most = || setup.map.most_players();
    let mut seats = setup.seats.iter().enumerate();
    let mut people = room.people.iter();
    setup.map.map < maps::LIST.len()
        && setup.map.sizes().contains(&setup.map.size)
        && usize::from(setup.map.slots) <= OWNERS
        && setup.places.iter().all(|p| usize::from(*p) < OWNERS)
        && seats.all(|(i, s)| *s == Seat::Empty || usize::from(setup.places[i]) < most())
        && setup.seats.get(usize::from(seat)) == Some(&Seat::Player)
        && (!setup.world || is_whole(room))
        && room.people.len() <= OWNERS
        && people.all(|p| usize::from(p.seat) < OWNERS && p.name == tidy(&p.name))
        && setup.money.is_finite()
        && setup.pace.is_finite()
}

/// Whether every state of the world is there once, and somebody plays it.
fn is_whole(room: &Room) -> bool {
    let setup = &room.setup;
    let mut places = setup.places;
    places.sort_unstable();
    setup.map.map().style == maps::Style::World
        && setup.map.most_players() == OWNERS
        && places.iter().enumerate().all(|(i, p)| i == usize::from(*p))
        && setup.seats.iter().enumerate().all(|(i, s)| match s {
            Seat::Player => room.who(i).is_some(),
            Seat::Machine(_) => room.who(i).is_none(),
            Seat::Empty => false,
        })
}

/// The room, as a guest has it.
pub struct Visit {
    wire: Wire,
    pub seat: u8,
    pub room: Room,
}

/// What a guest hears.
#[derive(PartialEq, Debug)]
pub enum Heard {
    Nothing,
    /// The room is different now.
    Change,
    Begin,
    /// He is out, and why.
    Over(String),
}

impl Visit {
    /// Goes to the host at this address. Waits until he has answered.
    pub fn new(host: impl ToSocketAddrs, name: &str) -> Result<Self, String> {
        let program = record::program();
        let all = host.to_socket_addrs();
        let all = all.map_err(|_| "There is no such address".to_string())?;
        let mut last = "There is no such address";
        let mut stream = None;
        for at in all {
            match TcpStream::connect_timeout(&at, SILENCE / 2) {
                Ok(found) => {
                    stream = Some(found);
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                    last = "Nobody is the host of a match there";
                }
                Err(_) => last = "Nobody answers there",
            }
        }
        let wire = Wire::new(stream.ok_or(last)?, LONGEST).map_err(|e| e.to_string())?;
        let name = tidy(name);
        wire.say(Word::Hello { program, name });
        match wire.wait(HELLO)? {
            Word::Room { room, seat } if is_possible(&room, seat) => Ok(Self {
                wire,
                seat,
                room: *room,
            }),
            Word::No(why) => Err(brief(&why)),
            _ => Err("The host talks nonsense".into()),
        }
    }

    pub fn tick(&mut self) -> Heard {
        let mut heard = Heard::Nothing;
        while let Some(word) = self.wire.hear() {
            match word {
                Ok(Word::Room { room, seat }) if is_possible(&room, seat) => {
                    (self.room, self.seat) = (*room, seat);
                    heard = Heard::Change;
                }
                // What comes after it is for the match.
                Ok(Word::Begin { room, seat }) if is_possible(&room, seat) => {
                    (self.room, self.seat) = (*room, seat);
                    return Heard::Begin;
                }
                Ok(Word::No(why)) => return Heard::Over(brief(&why)),
                Ok(_) => return Heard::Over("The host talks nonsense".into()),
                Err(why) => return Heard::Over(format!("The host is gone: {why}")),
            }
        }
        heard
    }

    pub fn is_ready(&self) -> bool {
        self.room.who(self.seat.into()).is_some_and(|p| p.ready)
    }

    pub fn ready(&self, on: bool) {
        self.wire.say(Word::Willing(on));
    }

    /// He would like to have the state at this place of the world.
    pub fn pick(&self, place: u8) {
        self.wire.say(Word::Pick(place));
    }

    /// His part in the match, once it begins.
    pub fn begin(self) -> Link {
        Link::Guest(Guest {
            seat: self.seat,
            people: self.room.people,
            wire: Some(self.wire),
            turns: (0..AHEAD).map(|_| Vec::new()).collect(),
            coming: AHEAD + 1,
            ready: false,
            note: None,
            over: None,
        })
    }
}
