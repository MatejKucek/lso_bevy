//! Space flight: launch pads build satellites and rockets, and satellites cross the map along a line the player has
//! drawn. They look, burn, drop warheads and hunt each other. Ports `OrbitalOps`, `OrbitalSystem` and
//! `OrbitalTuning`.
//!
//! Satellites are records of a list, not entities. A battle without any of this pays one question a tick for it.

mod flight;
mod orders;
mod pads;
#[cfg(test)]
mod tests;

pub use flight::run;
pub use orders::suits;

use super::buildings::BuildingKind;
use super::units::{Goods, TICKS};
use super::{Building, OWNERS};
use bevy::math::Vec2;
use bevy::prelude::*;

/// Height of all orbits in metres.
pub const ALTITUDE: f32 = 6000.0;
/// Ticks a satellite takes from one edge of the map to the other, those until it comes back, and those until a new
/// one comes for the first time.
pub const PASS: u32 = 1200;
pub const AWAY: u32 = 2400;
pub const FIRST: u32 = 600;
/// How far around itself a satellite sees that is made for it. All others see, and burn, as far as `REACH`.
const VIEW: f32 = 2500.0;
pub const REACH: f32 = 1000.0;
/// Shortest line that can be drawn for a satellite.
pub const SHORTEST: f32 = 200.0;
/// Ticks between two warheads of a platform.
const RELOAD: u32 = 200;
/// Ticks a hunter's missile takes to its target, and the hunter itself.
const MISSILE: u32 = 400;
const RAM: u32 = 3600;
/// A laser burns for so many ticks, does this damage in each, and this far around its place.
const BURN: u32 = 30;
const HEAT: f32 = 400.0;
pub const SPOT: f32 = 40.0;
/// Where the rocket stands on its pad.
pub const PAD_HEIGHT: f32 = 3.5;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum SatKind {
    Recon,
    Laser,
    Platform,
    Hunter,
}

impl SatKind {
    pub fn name(self) -> &'static str {
        match self {
            SatKind::Recon => "Recon",
            SatKind::Laser => "Laser",
            SatKind::Platform => "Platform",
            SatKind::Hunter => "Hunter",
        }
    }

    /// Warheads or missiles it takes along.
    pub fn ammo(self) -> u8 {
        match self {
            SatKind::Platform => 8,
            SatKind::Hunter => 4,
            _ => 0,
        }
    }

    /// How far it sees.
    pub fn view(self) -> f32 {
        match self {
            SatKind::Recon => VIEW,
            _ => REACH,
        }
    }

    /// Hunters go for the most dangerous one first.
    fn danger(self) -> u8 {
        match self {
            SatKind::Platform => 4,
            SatKind::Laser => 3,
            SatKind::Hunter => 2,
            SatKind::Recon => 1,
        }
    }
}

/// What a launch pad can build.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Payload {
    Sat(SatKind),
    /// New ammunition for an own satellite of this kind.
    Ammo(SatKind),
    /// Destroys an enemy satellite.
    Interceptor,
}

pub struct Price {
    pub name: &'static str,
    pub about: &'static str,
    pub money: i32,
    pub goods: Goods,
    pub seconds: f32,
}

impl Payload {
    pub const ALL: [Payload; 7] = [
        Payload::Sat(SatKind::Recon),
        Payload::Sat(SatKind::Laser),
        Payload::Sat(SatKind::Platform),
        Payload::Sat(SatKind::Hunter),
        Payload::Ammo(SatKind::Platform),
        Payload::Ammo(SatKind::Hunter),
        Payload::Interceptor,
    ];

    pub fn price(self) -> &'static Price {
        const fn price(
            name: &'static str,
            about: &'static str,
            money: i32,
            goods: Goods,
            seconds: f32,
        ) -> Price {
            Price {
                name,
                about,
                money,
                goods,
                seconds,
            }
        }
        const TABLE: [Price; 7] = [
            price(
                "Recon satellite",
                "sees 2.5 km around it on every pass",
                300,
                [30, 15, 40],
                60.0,
            ),
            price(
                "Laser satellite",
                "burns one place on every pass",
                600,
                [50, 20, 100],
                90.0,
            ),
            price(
                "Missile platform",
                "drops 8 atomic warheads, one every 10 s",
                900,
                [140, 50, 60],
                120.0,
            ),
            price(
                "Hunter satellite",
                "4 missiles against satellites, then it rams",
                500,
                [40, 20, 60],
                90.0,
            ),
            price(
                "Warheads",
                "fills an own missile platform up again",
                450,
                [70, 25, 30],
                60.0,
            ),
            price(
                "Hunter missiles",
                "fills an own hunter up again",
                250,
                [20, 10, 30],
                45.0,
            ),
            price(
                "Interceptor",
                "destroys an enemy satellite on its pass",
                200,
                [20, 10, 20],
                45.0,
            ),
        ];
        let place = Payload::ALL.iter().position(|p| *p == self);
        // No pad offers warheads for a satellite that has none.
        &TABLE[place.unwrap_or(0)]
    }
}

/// From where a satellite comes in to where it leaves, both on the edge of the map.
pub type Line = [Vec2; 2];

/// The way across a map of this size through both places, exactly as drawn.
pub fn line(from: Vec2, to: Vec2, map: Vec2) -> Option<Line> {
    let way = to - from;
    if way.length() < SHORTEST {
        return None;
    }
    let (mut enter, mut leave) = (f32::NEG_INFINITY, f32::INFINITY);
    for axis in 0..2 {
        let (start, way, size) = (from[axis], way[axis], map[axis]);
        if way.abs() < 1e-6 {
            if start < 0.0 || start > size {
                return None;
            }
            continue;
        }
        let (a, b) = (-start / way, (size - start) / way);
        enter = enter.max(a.min(b));
        leave = leave.min(a.max(b));
    }
    (leave > enter).then(|| [from + way * enter, from + way * leave])
}

/// Ticks of a pass between which this place is within reach of the satellite.
fn window(line: &Line, at: Vec2) -> Option<(u32, u32)> {
    let way = line[1] - line[0];
    let length = way.length();
    let along = (at - line[0]).dot(way) / length;
    let aside = (at - line[0]).length_squared() - along * along;
    let half = (REACH * REACH - aside).max(-1.0);
    if half < 0.0 {
        return None;
    }
    let (first, last) = (along - half.sqrt(), along + half.sqrt());
    let tick = |metres: f32| metres / length * PASS as f32;
    let (first, last) = (tick(first).max(0.0).ceil(), tick(last).floor());
    let last = last.min(PASS as f32);
    (first <= last).then_some((first as u32, last as u32))
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub enum Phase {
    /// Rides on the rocket with this number.
    Climbs(u32),
    /// On the other side, for so many ticks.
    Away(u32),
    /// Over the map, for so many ticks.
    Pass(u32),
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub enum Task {
    /// The laser burns this place as soon as it is within reach.
    Burn(Vec2),
    /// A warhead falls on it as soon as the satellite is over the map.
    Strike(Vec2),
    /// A missile, or the satellite itself, is on its way to another satellite.
    Attack { target: u32, left: u32, ram: bool },
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Sat {
    /// Never used twice.
    pub id: u32,
    pub kind: SatKind,
    pub owner: u8,
    pub phase: Phase,
    pub line: Line,
    /// The line from its next pass on.
    pub next: Option<Line>,
    pub ammo: u8,
    /// Ticks until it can drop the next warhead.
    pub reload: u32,
    pub task: Option<Task>,
    /// A hunter that chooses its targets itself.
    pub auto: bool,
    /// Its laser has burnt something in this pass.
    pub spent: bool,
    /// What its laser burns right now, and for how many more ticks.
    pub beam: Option<(Vec2, u32)>,
}

impl Sat {
    /// Where it is, if it is over the map. `share` is how much of the last tick has gone by.
    pub fn at(&self, share: f32) -> Option<Vec2> {
        let Phase::Pass(ticks) = self.phase else {
            return None;
        };
        let ticks = (ticks as f32 - 1.0 + share).max(0.0);
        Some(self.line[0].lerp(self.line[1], ticks / PASS as f32))
    }

    pub fn is_up(&self) -> bool {
        !matches!(self.phase, Phase::Climbs(_))
    }

    /// Ticks until the laser burns this place if later passes go along `next`; none if it never gets there.
    pub fn eta(&self, at: Vec2, next: &Line) -> Option<u32> {
        let later = window(next, at);
        match self.phase {
            Phase::Climbs(_) => None,
            Phase::Away(gone) => later.map(|w| (AWAY - gone + w.0).max(1)),
            Phase::Pass(gone) => {
                let now = window(&self.line, at).filter(|w| w.1 > gone && !self.spent);
                match now {
                    Some(w) => Some(w.0.saturating_sub(gone).max(1)),
                    None => later.map(|w| PASS - gone + AWAY + w.0),
                }
            }
        }
    }
}

/// What a pad builds, or has built.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Pad {
    pub id: Entity,
    pub owner: u8,
    pub payload: Payload,
    /// 0 to 1.
    pub share: f32,
    used: Goods,
    paid: i32,
}

impl Pad {
    pub fn is_ready(&self) -> bool {
        self.share >= 1.0
    }
}

/// A rocket on its way to a satellite.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Climb {
    pub number: u32,
    pub payload: Payload,
    pub owner: u8,
    pub target: u32,
}

/// What a player can order.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Job {
    Build {
        owner: u8,
        pad: Entity,
        payload: Payload,
    },
    Cancel {
        owner: u8,
        pad: Entity,
    },
    /// Sends the satellite up that is ready. It passes along the line through both places.
    Launch {
        owner: u8,
        pad: Entity,
        from: Vec2,
        to: Vec2,
    },
    /// Sends the rocket up that is ready, to this satellite.
    LaunchAt {
        owner: u8,
        pad: Entity,
        target: u32,
    },
    /// Another line, from the next pass on.
    Track {
        owner: u8,
        sat: u32,
        from: Vec2,
        to: Vec2,
    },
    /// Burns this place; if `to` is given, it also flies in that direction over it from the next pass on.
    Burn {
        owner: u8,
        sat: u32,
        at: Vec2,
        to: Option<Vec2>,
    },
    Strike {
        owner: u8,
        sat: u32,
        at: Vec2,
    },
    Attack {
        owner: u8,
        sat: u32,
        target: u32,
    },
    /// The hunter chooses its targets itself.
    Auto {
        owner: u8,
        sat: u32,
        on: bool,
    },
    /// Forgets its task.
    Forget {
        owner: u8,
        sat: u32,
    },
}

/// Why an order is not carried out.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub enum No {
    Research,
    Pad,
    Busy,
    Money,
    Line,
    Target,
    Uplink,
    Ammo,
}

impl No {
    pub fn words(self) -> &'static str {
        match self {
            No::Research => "The orbital programme has not been researched",
            No::Pad => "The launch pad is not ready for that",
            No::Busy => "It is busy",
            No::Money => "Not enough money",
            No::Line => "The line is too short, or not on the map",
            No::Target => "This satellite cannot be its target",
            No::Uplink => "No uplink: it takes a finished launch pad",
            No::Ammo => "It has nothing left to drop",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize)]
pub enum News {
    Refused(No),
    /// There is a finished launch pad again, or none any more.
    Uplink(bool),
    Ready(Payload),
    /// This owner has launched something. It is for `EVERYBODY`: a rocket is seen from anywhere.
    Launch(u8),
    /// A satellite of his is in orbit.
    InOrbit(SatKind),
    /// A satellite of his is gone, or a rocket.
    Lost(SatKind),
    RocketLost,
    Supplied(SatKind),
    Destroyed(SatKind),
}

/// For whom news are that all owners get.
pub const EVERYBODY: u8 = u8::MAX;

/// News that are kept.
const PAPERS: usize = 32;

#[derive(Resource, Clone, Default, serde::Serialize)]
pub struct Orbit {
    pub sats: Vec<Sat>,
    /// Pads that have something on them.
    pub pads: Vec<Pad>,
    pub climbs: Vec<Climb>,
    /// The latest news with their numbers, for whom they are, and where it was.
    pub news: Vec<(u32, u8, News, Option<Vec2>)>,
    /// Orders since the last tick.
    pub jobs: Vec<Job>,
    /// The pad through which each owner talks to his satellites.
    link: super::Each<Option<Entity>>,
    /// There was something to do in the last tick, so `link` is that of then.
    awake: bool,
    told: u32,
    last_id: u32,
}

/// Each owner's first finished launch pad. Only with one of them he sees satellites and gives them orders.
pub fn uplinks<'a>(
    buildings: impl Iterator<Item = (Entity, &'a Building)>,
) -> [Option<Entity>; OWNERS] {
    let mut link = [None; OWNERS];
    for (id, b) in buildings {
        if b.kind == BuildingKind::LaunchPad && b.done {
            link[b.owner as usize].get_or_insert(id);
        }
    }
    link
}

impl Orbit {
    fn is_idle(&self) -> bool {
        self.sats.is_empty()
            && self.pads.is_empty()
            && self.climbs.is_empty()
            && self.jobs.is_empty()
    }

    fn tell(&mut self, owner: u8, news: News, at: Option<Vec2>) {
        self.told += 1;
        if self.news.len() == PAPERS {
            self.news.remove(0);
        }
        self.news.push((self.told, owner, news, at));
    }

    fn is_linked(&self, owner: u8) -> bool {
        self.link[owner as usize].is_some()
    }

    pub fn sat(&self, id: u32) -> Option<&Sat> {
        self.sats.iter().find(|s| s.id == id)
    }

    pub fn pad(&self, id: Entity) -> Option<&Pad> {
        self.pads.iter().find(|p| p.id == id)
    }

    /// Puts a satellite into orbit without a rocket, for pictures and tests.
    pub fn deploy(&mut self, kind: SatKind, owner: u8, line: Line) -> u32 {
        self.add(kind, owner, line, Phase::Away(AWAY - FIRST))
    }

    /// Puts something on a pad at once, for pictures and tests.
    pub fn load(&mut self, id: Entity, owner: u8, payload: Payload) {
        self.pads.push(Pad {
            id,
            owner,
            payload,
            share: 1.0,
            used: [0; 3],
            paid: 0,
        });
    }

    fn add(&mut self, kind: SatKind, owner: u8, line: Line, phase: Phase) -> u32 {
        self.last_id += 1;
        self.sats.push(Sat {
            id: self.last_id,
            kind,
            owner,
            phase,
            line,
            next: None,
            ammo: kind.ammo(),
            reload: 0,
            task: None,
            auto: false,
            spent: false,
            beam: None,
        });
        self.last_id
    }

    /// What the satellites of this owner see right now: circles, and nothing is in their way.
    pub fn eyes(&self, owner: u8) -> impl Iterator<Item = (Vec2, f32)> {
        let linked = self.is_linked(owner);
        let own = self.sats.iter().filter(move |s| linked && s.owner == owner);
        own.filter_map(|s| Some((s.at(1.0)?, s.kind.view())))
    }
}

/// Metres a rocket has climbed after so many seconds. Its engines come up to full power first, then it leaves the pad
/// slowly and gets faster and faster: 6 m after the first second, 90 m after the third, in orbit after 14.4 s.
pub fn climbed(seconds: f32) -> f32 {
    const HOLD: f32 = 0.8;
    const CREEP: f32 = 0.4;
    const PUSH: f32 = 4.0;
    const MORE: f32 = 2.09;
    let t = (seconds - HOLD).max(0.0);
    CREEP * seconds + PUSH * t * t + MORE * t * t * t
}

/// A warhead flies so fast at the height of the orbit, and falls for so many seconds.
const COAST: f32 = 1500.0;
const DROP: f32 = 5.94;

/// Seconds a warhead takes to a place at this distance.
pub fn descent(distance: f32) -> f32 {
    (distance / COAST).max(DROP)
}

/// Its height so many seconds before it hits, from 1 to 0: level at first, then it falls.
pub fn fallen(left: f32) -> f32 {
    let share = (1.0 - left / DROP).max(0.0);
    1.0 - share * share
}

/// Ticks as the player reads them.
pub fn seconds(ticks: u32) -> u32 {
    (ticks as f32 / TICKS).ceil() as u32
}
