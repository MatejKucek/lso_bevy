//! A match of several people over a network. Each machine works out the whole match by itself; only what people order
//! goes from one to the other. See `docs/parts/net.md`.
//!
//! One of them is the host. He collects the orders of all, puts them into turns, one for each tick, and sends every turn
//! to everybody. Nobody plays a tick before he has its turn, so all carry out the same orders in the same tick. After
//! each tick the guests send the sums over their state (`sums`), and the host compares them with his own.
//!
//! What goes over the line is text, one word (`Word`) in a line, written like the orders in a recording.

pub mod headless;
pub mod lobby;
pub mod search;

use crate::sim::outcome::{Seat, Setup};
use crate::sim::sums::Sums;
use crate::sim::{Command, Sim};
use lobby::{Heard, Lobby, MOST_IN_WORLD, Person, Room, Visit};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

pub const PORT: u16 = 24024;
/// Turns that are on their way while one is played: an order waits this many ticks, and a turn may be late by as many.
const AHEAD: u32 = 2;
/// Ticks the host may be ahead of the slowest guest before he waits.
const WINDOW: u32 = 20;
/// Somebody who says nothing for so long is gone. Whoever has nothing to say sends a `Beat` in time.
const SILENCE: Duration = Duration::from_secs(10);
/// Whoever is there but has not played a tick for so long while all wait for him is gone, too.
const STUCK: Duration = Duration::from_secs(60);
const BEAT: Duration = Duration::from_secs(1);
/// How long a guest may take to make the land.
const LAND: Duration = Duration::from_secs(300);
/// After the last word the other one has so long to hang up, too.
const PARTING: Duration = Duration::from_secs(2);
/// How long the news that somebody has left stays.
const NOTE: Duration = Duration::from_secs(12);
/// Bytes in the longest line that anybody reads: orders to every unit there can be, and more.
const LONGEST: u64 = 16 << 20;
/// The same of the first word of somebody who may be anybody.
const STRANGER: u64 = 1024;

/// Whom an order comes from; `None` is the host in the name of the match itself.
type Order = (Option<u8>, Command);

/// What somebody wants of the pace. The host applies it to what it is by then, so that wishes that cross do not undo each
/// other.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wish {
    Pause(bool),
    Faster,
    Slower,
}

/// How fast time goes on: the place on `runner::SPEEDS`.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pace {
    pub paused: bool,
    pub speed: usize,
}

#[derive(Serialize, Deserialize)]
enum Word {
    /// A guest comes in, with the sum of his program: another one plays another match.
    Hello {
        program: u64,
        name: String,
    },
    /// The match that is to come, which is another one now, and the seat of whoever hears it.
    Room {
        room: Box<Room>,
        seat: u8,
    },
    /// Whether a guest wants to begin.
    Willing(bool),
    /// The place of the state that a guest would like to have, in the world.
    Pick(u8),
    /// He cannot take part, or not any more.
    No(String),
    /// It begins, and everybody makes the land.
    Begin {
        room: Box<Room>,
        seat: u8,
    },
    /// His land is there.
    Ready,
    /// What a guest orders, and what he wants of the pace.
    Order(Command),
    Wish(Wish),
    /// How fast it goes from now on, by the host.
    Pace(Pace),
    /// Everything that is ordered in this tick.
    Turn {
        tick: u32,
        orders: Vec<Order>,
    },
    /// A guest has played this tick, and these are his sums after it.
    Done {
        tick: u32,
        sums: String,
    },
    /// Two machines do not play the same match any more.
    Apart {
        tick: u32,
        parts: Vec<String>,
    },
    /// He is still there.
    Beat,
    /// The end, as it should be.
    Bye,
}

/// A connection. Nobody ever waits for it: one thread writes, and another one reads.
struct Wire {
    out: Sender<Word>,
    heard: Receiver<Result<Word, String>>,
}

impl Wire {
    /// `first` is how long the first word of the other one may be.
    fn new(stream: TcpStream, first: u64) -> io::Result<Self> {
        // An order is small and must not wait for more to come.
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(SILENCE))?;
        stream.set_write_timeout(Some(SILENCE))?;
        let reader = stream.try_clone()?;
        let (out, words) = channel();
        let (tell, heard) = channel();
        let spawn = |name: &str, job: Box<dyn FnOnce() + Send>| {
            std::thread::Builder::new().name(name.into()).spawn(job)
        };
        spawn("net out", Box::new(move || write(&stream, &words)))?;
        spawn("net in", Box::new(move || read(reader, first, &tell)))?;
        Ok(Self { out, heard })
    }

    /// If the other one is gone, `hear` tells.
    fn say(&self, word: Word) {
        self.out.send(word).ok();
    }

    fn hear(&self) -> Option<Result<Word, String>> {
        match self.heard.try_recv() {
            Ok(word) => Some(word),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("the connection is gone".into())),
        }
    }

    /// Waits for a word that has to come.
    fn wait(&self, time: Duration) -> Result<Word, String> {
        match self.heard.recv_timeout(time) {
            Ok(word) => word,
            Err(RecvTimeoutError::Timeout) => Err("no answer".into()),
            Err(RecvTimeoutError::Disconnected) => Err("the connection is gone".into()),
        }
    }
}

fn put(to: &mut impl Write, word: &Word) -> io::Result<()> {
    let line = ron::to_string(word).map_err(io::Error::other)?;
    writeln!(to, "{line}")
}

/// Writes until nobody has anything to say any more, and hangs up.
fn write(stream: &TcpStream, words: &Receiver<Word>) {
    let mut to = BufWriter::new(stream);
    loop {
        let word = match words.recv_timeout(BEAT) {
            Ok(word) => word,
            Err(RecvTimeoutError::Timeout) => Word::Beat,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let more = words.try_iter();
        let mut all = std::iter::once(word).chain(more);
        if all.try_for_each(|w| put(&mut to, &w)).is_err() || to.flush().is_err() {
            break;
        }
    }
    // What is still under way arrives. The reader takes what the other one says until he hangs up, too, or Windows would
    // throw away the last words.
    let left = to.flush().is_ok();
    let how = if left {
        Shutdown::Write
    } else {
        Shutdown::Both
    };
    stream.shutdown(how).ok();
    // Whoever does not hang up must not keep the reader for good.
    std::thread::sleep(PARTING);
    stream.shutdown(Shutdown::Both).ok();
}

fn read(stream: TcpStream, first: u64, tell: &Sender<Result<Word, String>>) {
    let mut from = BufReader::new(stream);
    let mut line = Vec::new();
    let mut longest = first;
    loop {
        line.clear();
        let word = match (&mut from).take(longest).read_until(b'\n', &mut line) {
            Ok(_) if line.last() == Some(&b'\n') => understand(&line),
            Ok(0) => Err("the connection has ended".into()),
            Ok(_) => Err("half a word".into()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Err(format!("nothing heard for {} s", SILENCE.as_secs()))
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
                ) =>
            {
                Err("the connection has broken off".into())
            }
            Err(error) => Err(error.to_string()),
        };
        if matches!(word, Ok(Word::Beat)) {
            continue;
        }
        longest = LONGEST;
        let last = word.is_err();
        // Reads on even if nobody listens any more, see `write`.
        tell.send(word).ok();
        if last {
            return;
        }
    }
}

fn understand(line: &[u8]) -> Result<Word, String> {
    let line = std::str::from_utf8(line).map_err(|e| e.to_string())?;
    ron::from_str(line).map_err(|e| format!("not to be understood: {e}"))
}

/// What came of a turn.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Went {
    /// It has been played.
    On,
    /// Not yet, and for whom or what.
    Waits(&'static str),
    /// There will be no more.
    Over(String),
}

/// The part that this machine has in the match.
pub enum Link {
    Host(Host),
    Guest(Guest),
}

impl Link {
    pub fn seat(&self) -> u8 {
        match self {
            Self::Host(_) => 0,
            Self::Guest(guest) => guest.seat,
        }
    }

    /// Something that whoever sits here orders.
    pub fn give(&mut self, command: Command) {
        match self {
            Self::Host(host) => host.given.push((Some(0), command)),
            Self::Guest(guest) => guest.say(Word::Order(command)),
        }
    }

    /// How fast he wants it to go.
    pub fn wish(&mut self, wish: Wish) {
        match self {
            Self::Host(host) => host.wishes.push(wish),
            Self::Guest(guest) => guest.say(Word::Wish(wish)),
        }
    }

    /// Plays the next tick, if it can be played. `pace` is how fast it goes for everybody.
    pub fn turn(&mut self, sim: &mut Sim, pace: &mut Pace) -> Went {
        match self {
            Self::Host(host) => host.turn(sim, pace),
            Self::Guest(guest) => guest.turn(sim, pace),
        }
    }

    /// Tells the others that he goes.
    pub fn leave(&self) {
        match self {
            Self::Host(host) => host.say(|| Word::Bye),
            Self::Guest(guest) => guest.say(Word::Bye),
        }
    }

    /// Whether anybody who has begun the match is gone.
    pub fn has_lost_somebody(&self) -> bool {
        match self {
            Self::Host(host) => host.guests.iter().any(|g| g.wire.is_none()),
            Self::Guest(guest) => guest.wire.is_none(),
        }
    }

    /// Whether there is nobody else any more.
    pub fn is_alone(&self) -> bool {
        match self {
            Self::Host(host) => host.guests.iter().all(|g| g.wire.is_none()),
            Self::Guest(guest) => guest.wire.is_none(),
        }
    }

    /// Something new about the others that whoever sits here should know, or nothing.
    pub fn note(&self) -> String {
        let note = match self {
            Self::Host(host) => host.note.as_ref(),
            Self::Guest(guest) => guest.note.as_ref(),
        };
        let note = note.filter(|n| n.1.elapsed() < NOTE);
        note.map_or_else(String::new, |n| n.0.clone())
    }

    /// How much longer than usual this machine should take for the next tick, so that a guest neither falls behind nor
    /// runs out of turns.
    pub fn stretch(&self) -> f32 {
        match self {
            Self::Host(_) => 1.0,
            Self::Guest(guest) => match guest.turns.len() {
                0 => 1.05,
                1 | 2 => 1.0,
                3..=5 => 0.8,
                _ => 0.0,
            },
        }
    }
}

/// One tick with these orders, the same on every machine.
fn play(sim: &mut Sim, orders: Vec<Order>) -> Sums {
    for (seat, command) in orders {
        match seat {
            Some(seat) => sim.send_from(seat, command),
            None => sim.send(command),
        }
    }
    sim.step();
    Sums::due(sim)
}

/// Somebody at another machine.
struct Seated {
    seat: u8,
    name: String,
    /// `None` once he is gone.
    wire: Option<Wire>,
    ready: bool,
    /// The last tick he has played, and since when the host waits for the next one, or for his land.
    done: u32,
    stuck: Option<Instant>,
    /// Sums that the host does not have himself yet.
    sums: VecDeque<(u32, Sums)>,
}

pub struct Host {
    guests: Vec<Seated>,
    /// Orders for the turn that comes next.
    given: Vec<Order>,
    wishes: Vec<Wish>,
    /// Turns that everybody has got, but that are not played yet.
    turns: VecDeque<Vec<Order>>,
    /// His own, until all guests have sent theirs.
    sums: VecDeque<(u32, Sums)>,
    /// What the guests know of it.
    pace: Option<Pace>,
    /// Who has left, and when.
    note: Option<(String, Instant)>,
    over: Option<String>,
}

impl Host {
    fn say(&self, word: impl Fn() -> Word) {
        let wires = self.guests.iter().filter_map(|g| g.wire.as_ref());
        wires.for_each(|w| w.say(word()));
    }

    /// Everything that has come from the guests.
    fn hear(&mut self) {
        for guest in &mut self.guests {
            loop {
                let most = if guest.ready { STUCK } else { LAND };
                let stuck = guest.stuck.is_some_and(|s| s.elapsed() > most);
                let mut word = guest.wire.as_ref().and_then(Wire::hear);
                if stuck && word.is_none() && guest.wire.is_some() {
                    word = Some(Err("he does not get on".into()));
                }
                let Some(word) = word else { break };
                let gone = match word {
                    Ok(Word::Ready) => {
                        guest.ready = true;
                        guest.stuck = None;
                        None
                    }
                    // He has said so before he heard that it begins.
                    Ok(Word::Willing(_) | Word::Pick(_)) => None,
                    Ok(Word::Order(command)) => {
                        if is_sound(&command) {
                            self.given.push((Some(guest.seat), command));
                        }
                        None
                    }
                    Ok(Word::Wish(wish)) => {
                        self.wishes.push(wish);
                        None
                    }
                    Ok(Word::Done { tick, sums }) => match sums.parse() {
                        Ok(sums) if tick == guest.done + 1 => {
                            guest.done = tick;
                            guest.stuck = None;
                            guest.sums.push_back((tick, sums));
                            None
                        }
                        _ => Some("he has lost count".into()),
                    },
                    Ok(Word::Bye) => Some("he has left".into()),
                    Ok(_) => Some("he talks nonsense".into()),
                    Err(error) => Some(error),
                };
                if let Some(why) = gone {
                    println!("player {} is gone: {why}", guest.seat + 1);
                    self.note = Some(has_left(&guest.name));
                    guest.wire = None;
                    // What he has played last is of no account to those who stay.
                    guest.sums.clear();
                    // A machine goes on with what he has.
                    let owner = guest.seat;
                    self.given.push((None, Command::TakeOver { owner }));
                }
            }
        }
    }

    fn turn(&mut self, sim: &mut Sim, pace: &mut Pace) -> Went {
        self.hear();
        if let Some(why) = &self.over {
            return Went::Over(why.clone());
        }
        for wish in self.wishes.drain(..) {
            pace.follow(wish);
        }
        if self.pace != Some(*pace) {
            self.pace = Some(*pace);
            let pace = *pace;
            self.say(|| Word::Pace(pace));
        }
        let mut here = self.guests.iter().filter(|g| g.wire.is_some());
        if here.any(|g| !g.ready) {
            return Went::Waits("Waiting for the other player to get ready");
        }
        if pace.paused {
            return Went::Waits("");
        }
        let next = sim.tick + 1;
        let here = self.guests.iter_mut().filter(|g| g.wire.is_some());
        let mut waits = false;
        for guest in here.filter(|g| g.done + WINDOW < next) {
            guest.stuck.get_or_insert_with(Instant::now);
            waits = true;
        }
        if waits {
            return Went::Waits("Waiting for the other player");
        }
        let orders = std::mem::take(&mut self.given);
        let tick = next + AHEAD;
        self.say(|| Word::Turn {
            tick,
            orders: orders.clone(),
        });
        self.turns.push_back(orders);
        let orders = self
            .turns
            .pop_front()
            .expect("some are always on their way");
        let sums = play(sim, orders);
        self.sums.push_back((sim.tick, sums));
        self.compare();
        Went::On
    }

    /// Looks at all ticks that both the host and a guest have played.
    fn compare(&mut self) {
        let mut apart = None;
        for guest in &mut self.guests {
            while let Some((tick, theirs)) = guest.sums.front() {
                let own = self.sums.iter().find(|s| s.0 == *tick);
                let Some((_, own)) = own else { break };
                let parts = own.apart(theirs);
                if !parts.is_empty() && apart.is_none() {
                    apart = Some((*tick, parts, guest.seat));
                }
                guest.sums.pop_front();
            }
        }
        let here = self.guests.iter().filter(|g| g.wire.is_some());
        let least = here.map(|g| g.done).min().unwrap_or(u32::MAX);
        while self.sums.front().is_some_and(|s| s.0 <= least) {
            self.sums.pop_front();
        }
        if let Some((tick, parts, seat)) = apart {
            println!("player {} is out of step", seat + 1);
            let parts: Vec<String> = parts.into_iter().map(String::from).collect();
            self.over = Some(out_of_step(tick, &parts));
            self.say(|| Word::Apart {
                tick,
                parts: parts.clone(),
            });
        }
    }

    /// Waits until everybody has played as far as the host, and says goodbye. Returns why, if they did not end the same.
    pub fn finish(&mut self, sim: &Sim) -> Result<(), String> {
        let start = Instant::now();
        loop {
            self.hear();
            self.compare();
            if let Some(why) = &self.over {
                return Err(why.clone());
            }
            let mut here = self.guests.iter().filter(|g| g.wire.is_some());
            // They may have played the turns that are on their way, too.
            if here.all(|g| g.done >= sim.tick) {
                break;
            }
            if start.elapsed() > SILENCE {
                return Err("the others did not come to the end".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        self.say(|| Word::Bye);
        Ok(())
    }
}

fn has_left(name: &str) -> (String, Instant) {
    let note = format!("{name} has left; a computer goes on");
    (note, Instant::now())
}

/// Whether all numbers in it are numbers. The simulation relies on that, and nobody orders anything else by hand.
fn is_sound(command: &Command) -> bool {
    let Ok(text) = ron::to_string(command) else {
        return false;
    };
    // Not in names, which stand between quotes.
    let mut parts = text.split('"').step_by(2);
    let mut words = parts
        .by_ref()
        .flat_map(|p| p.split(|c: char| !c.is_alphanumeric()));
    words.all(|word| !matches!(word, "NaN" | "inf"))
}

fn out_of_step(tick: u32, parts: &[String]) -> String {
    let parts = parts.join(", ");
    format!("The two machines no longer play the same match, since tick {tick}, in: {parts}")
}

pub struct Guest {
    seat: u8,
    people: Vec<Person>,
    /// `None` once it is over, so that the host hears that he is gone.
    wire: Option<Wire>,
    /// Turns that have come, but that are not played yet, and the tick of the next one to come.
    turns: VecDeque<Vec<Order>>,
    coming: u32,
    ready: bool,
    /// Who has left, and when.
    note: Option<(String, Instant)>,
    over: Option<String>,
}

impl Guest {
    fn say(&self, word: Word) {
        if let Some(wire) = &self.wire {
            wire.say(word);
        }
    }

    fn turn(&mut self, sim: &mut Sim, pace: &mut Pace) -> Went {
        if !self.ready {
            self.ready = true;
            self.say(Word::Ready);
        }
        while let Some(word) = self.wire.as_ref().and_then(Wire::hear) {
            match word {
                Ok(Word::Turn { tick, orders }) if tick == self.coming => {
                    self.coming += 1;
                    self.turns.push_back(orders);
                }
                Ok(Word::Pace(new)) => *pace = new,
                Ok(Word::Apart { tick, parts }) => {
                    self.over = Some(out_of_step(tick, &parts));
                }
                Ok(Word::Bye) => self.over = Some("The host has left".into()),
                Ok(_) => self.over = Some("The host talks nonsense".into()),
                Err(error) => self.over = Some(format!("The host is gone: {error}")),
            }
            if self.over.is_some() {
                self.wire = None;
            }
        }
        let Some(orders) = self.turns.pop_front() else {
            return match &self.over {
                Some(why) => Went::Over(why.clone()),
                None if pace.paused => Went::Waits(""),
                None => Went::Waits("Waiting for the host"),
            };
        };
        for (_, command) in &orders {
            if let Command::TakeOver { owner } = command {
                let gone = self.people.iter().find(|p| p.seat == *owner);
                self.note = gone.map(|p| has_left(&p.name));
            }
        }
        let sums = play(sim, orders).to_string();
        let tick = sim.tick;
        self.say(Word::Done { tick, sums });
        Went::On
    }
}

impl Pace {
    /// Nobody can make it so slow that it stands still, or so fast that the others cannot follow.
    fn follow(&mut self, wish: Wish) {
        match wish {
            Wish::Pause(on) => self.paused = on,
            Wish::Faster => self.speed = (self.speed + 1).min(FASTEST),
            Wish::Slower => self.speed = (self.speed - 1).max(SLOWEST),
        }
    }
}

/// Half and three times the usual speed.
const SLOWEST: usize = 2;
const FASTEST: usize = 5;

/// The address with the usual port, if it names none.
pub fn with_port(address: &str) -> String {
    if address.contains(':') {
        address.into()
    } else {
        format!("{address}:{PORT}")
    }
}

/// What a guest has to know before he can make the land.
pub struct Invitation {
    pub setup: Setup,
    pub unit_limit: u32,
    pub link: Link,
}

/// Takes a seat at this host and waits until the match begins.
pub fn join(host: impl ToSocketAddrs, name: &str) -> Result<Invitation, String> {
    let mut visit = Visit::new(host, name)?;
    visit.ready(true);
    loop {
        match visit.tick() {
            Heard::Begin => break,
            Heard::Over(why) => return Err(why),
            Heard::Change if !visit.is_ready() => visit.ready(true),
            Heard::Nothing | Heard::Change => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    Ok(Invitation {
        setup: visit.room.setup,
        unit_limit: visit.room.unit_limit,
        link: visit.begin(),
    })
}

/// Waits until so many people are there, with the host, and everybody is ready, and begins.
pub fn gather(mut lobby: Lobby, people: usize) -> (Link, Setup) {
    let mut news = String::new();
    loop {
        lobby.tick();
        if lobby.news != news {
            news.clone_from(&lobby.news);
            println!("{news}");
        }
        if lobby.room().people.len() >= people && lobby.can_begin() {
            return lobby.begin();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Lets so many people play instead of machines, in the first seats. In the world each takes a state once he comes.
pub fn seat_people(setup: &mut Setup, people: usize) -> Result<(), String> {
    let room = if setup.world {
        MOST_IN_WORLD
    } else {
        setup.owners().count()
    };
    if !(2..=room).contains(&people) {
        return Err(format!(
            "{people} people cannot play on this map with {room} sides"
        ));
    }
    if !setup.world {
        setup.seats[..people].fill(Seat::Player);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
