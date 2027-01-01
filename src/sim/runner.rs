//! Runs the simulation on a thread of its own, 20 ticks a second, and hands its state to the picture. The two
//! never wait for each other: the picture blends between the two newest ticks, however long the next one takes.

use super::air::{Duty, Flight, Phase};
use super::airfield::Airfields;
use super::ammo::Ammo;
use super::arms::{self, Arms, Stance};
use super::designs::Designs;
use super::economy::Economy;
use super::ferry::Ferries;
use super::fight::Gun;
use super::frame::Frame;
use super::fronts::Fronts;
use super::groups::Groups;
use super::layouts::Layouts;
use super::nation::{self, powers::Powers};
use super::operations::Operations;
use super::orbital::Orbit;
use super::outcome::Outcome;
use super::pit::{Pit, Pits};
use super::plans::Plans;
use super::rounds::{RoundView, Rounds};
use super::score::Score;
use super::terrain::Terrain;
use super::transport::Lift;
use super::units::DT;
use super::vision::{self, Vision};
use super::weapons::SLOTS;
use super::work::{Task, Trip, Work, trips};
use super::works;
use super::{
    Building, Burst, Command, Death, Events, Facing, Health, Height, Land, Owners, Pos, Prev,
    Relations, Sea, Seen, Shot, Sim, Stats, Timing, Unit,
};
use crate::nav::{Nav, NavMap};
use crate::net::{self, Link, Went};
use bevy::math::{IVec2, Vec2, Vec3, Vec3Swizzles};
use bevy::prelude::*;
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct UnitView {
    pub id: Entity,
    pub last: Vec2,
    pub at: Vec2,
    pub height: Height,
    pub facing: Facing,
    pub unit: Unit,
    /// Share of health left, 255 for all.
    pub health: u8,
    pub moving: bool,
    /// Has a target, or digs.
    pub aims: bool,
    /// What it carries: nothing, one of the goods from 1 on, or ore.
    pub cargo: u8,
    /// Heads aboard.
    pub aboard: u16,
    /// The player's side sees it with eyes, or has found it with radar or sonar.
    pub seen: bool,
    pub found: bool,
    /// It lies in ambush.
    pub hidden: bool,
    pub stance: Stance,
    pub rank: u8,
    pub ammo: [Ammo; SLOTS],
    pub air: AirView,
}

/// What there is to know of an aircraft.
#[derive(Clone, Copy)]
pub struct AirView {
    pub phase: Phase,
    pub duty: Duty,
    pub rounds: [u8; SLOTS],
    pub altitude: u16,
    /// Lean to the side and up in 1/`TILT` radians, before and now.
    tilt: [[i16; 2]; 2],
}

const TILT: f32 = 1e4;

impl UnitView {
    /// The player's side knows where it is.
    pub fn known(&self) -> bool {
        self.seen || self.found
    }

    /// Where it is to be seen, and clicked on.
    pub fn place(&self, terrain: &Terrain) -> Vec3 {
        let ground = if self.unit.kind.walks() {
            terrain.height(self.at)
        } else {
            terrain.top(self.at)
        };
        self.at.extend(ground + self.height.now + 0.8).xzy()
    }
}

impl AirView {
    pub fn tilt(&self, share: f32) -> Vec2 {
        let [last, now] = self.tilt.map(|t| Vec2::from(t.map(f32::from)) / TILT);
        last.lerp(now, share)
    }
}

pub const ORE: u8 = 4;

/// State after a tick.
#[derive(Default)]
pub struct Snapshot {
    pub tick: u32,
    pub units: Vec<UnitView>,
    pub rounds: Vec<RoundView>,
    /// What the side of the player sees.
    pub fog: Fog,
    pub relations: Relations,
    pub buildings: Vec<(Entity, Building, f32)>,
    pub stats: Stats,
    pub timing: Timing,
    /// How long it took to make this snapshot, which comes on top of the tick.
    pub filling: Timing,
    pub nav_waiting: u32,
    pub map: Option<Arc<NavMap>>,
    pub sea: Option<Arc<NavMap>>,
    pub terrain: Option<Arc<Terrain>>,
    pub economy: Economy,
    pub outcome: Outcome,
    pub plans: Plans,
    pub groups: Groups,
    pub fronts: Fronts,
    pub layouts: Layouts,
    pub ferries: Ferries,
    pub operations: Operations,
    pub designs: Designs,
    pub pits: Vec<Pit>,
    pub arms: arms::View,
    pub works: works::View,
    pub nation: nation::View,
    pub orbit: Orbit,
    pub houses: Arc<Vec<super::city::House>>,
    /// Houses that have fallen.
    pub fallen: u32,
    /// Taxiways.
    pub ways: Arc<Vec<Frame>>,
    pub score: Score,
    /// Who carries what where; only while somebody wants to see it.
    pub trips: Vec<Trip>,
}

impl Snapshot {
    pub fn building(&self, id: Entity) -> Option<&Building> {
        self.buildings.iter().find(|b| b.0 == id).map(|b| &b.1)
    }

    /// Ground on which nothing may be built although one can walk there.
    pub fn paved(&self) -> impl Iterator<Item = Frame> {
        let flat = self.buildings.iter().filter(|b| b.1.kind.is_flat());
        flat.map(|b| b.1.frame()).chain(self.ways.iter().copied())
    }
}

/// See `me`.
static ME: AtomicU8 = AtomicU8::new(0);

/// The side that whoever sits here plays, and whose view the picture shows. The match itself never asks: it is the same
/// for everybody who takes part.
pub fn me() -> u8 {
    ME.load(Relaxed)
}

/// Sits down somewhere else, before a match begins or after it.
pub fn sit(seat: u8) {
    ME.store(seat, Relaxed);
}

/// What the player and his allies see of the map. Copies of it are kept up to date, tile by tile, instead of being
/// made anew every tick.
#[derive(Default)]
pub struct Fog {
    /// Cells of `vision::CELL` metres along each side, and `SEEN` and `KNOWN` of each.
    pub size: IVec2,
    cells: Vec<u8>,
    /// Cells that are known.
    pub known: u32,
    friends: Owners,
    tick: u32,
}

pub const SEEN: u8 = 1;
pub const KNOWN: u8 = 2;

impl Fog {
    fn follow(&mut self, vision: &Vision, friends: Owners, tick: u32) {
        let count = vision.size.element_product() as usize;
        let anew = self.friends != friends || self.cells.len() != count || tick < self.tick;
        // A view may have changed in the tick of the last copy, too.
        let since = if anew { 0 } else { self.tick };
        self.cells.resize(count, 0);
        (self.size, self.friends, self.tick) = (vision.size, friends, tick);
        let width = self.size.x as usize;
        let tile = vision::TILE as usize;
        let bands = self.cells.par_chunks_mut(width * tile).enumerate();
        let more = bands.map(|(ty, cells)| {
            let mut more = 0;
            let from = ty * vision.tiles.x as usize;
            let changed = &vision.changed[from..from + vision.tiles.x as usize];
            for (tx, _) in changed.iter().enumerate().filter(|c| *c.1 >= since) {
                for (y, row) in cells.chunks_mut(width).enumerate() {
                    let start = (ty * tile + y) * width;
                    let end = (tx * tile + tile).min(width);
                    for x in tx * tile..end {
                        let sees = vision.visible[start + x] & friends != 0;
                        let knows = vision.known[start + x] & friends != 0;
                        let new = u8::from(sees) * SEEN | u8::from(knows) * KNOWN;
                        more += i32::from(new & KNOWN) - i32::from(row[x] & KNOWN);
                        row[x] = new;
                    }
                }
            }
            more / i32::from(KNOWN)
        });
        self.known = self.known.wrapping_add_signed(more.sum());
    }

    /// Somebody of the side sees the cell. As long as there is no state yet, everything is seen.
    pub fn sees_cell(&self, c: IVec2) -> bool {
        self.has(c, SEEN)
    }

    /// Somebody of the side has ever seen it.
    pub fn knows_cell(&self, c: IVec2) -> bool {
        self.has(c, KNOWN)
    }

    /// The same for a place.
    pub fn sees(&self, p: Vec2) -> bool {
        self.has((p / vision::CELL).floor().as_ivec2(), SEEN)
    }

    pub fn knows(&self, p: Vec2) -> bool {
        self.has((p / vision::CELL).floor().as_ivec2(), KNOWN)
    }

    /// The same for squares of `coarse` cells each way, row by row: one in which anything is seen is `SEEN`.
    pub fn merged(&self, coarse: i32, list: &mut Vec<u8>) {
        let size = self.size / coarse;
        let (width, coarse) = (self.size.x as usize, coarse as usize);
        list.clear();
        list.resize(size.element_product() as usize, 0);
        let rows = list.par_chunks_mut(size.x as usize).enumerate();
        rows.for_each(|(ty, row)| {
            for y in ty * coarse..(ty + 1) * coarse {
                let cells = self.cells[y * width..][..width].chunks_exact(coarse);
                for (all, cells) in row.iter_mut().zip(cells) {
                    *all = cells.iter().fold(*all, |all, c| all | c);
                }
            }
        });
    }

    fn has(&self, c: IVec2, bit: u8) -> bool {
        let c = c.clamp(IVec2::ZERO, (self.size - 1).max(IVec2::ZERO));
        let cell = self.cells.get((c.y * self.size.x + c.x) as usize);
        cell.is_none_or(|c| c & bit != 0)
    }
}

/// Things that happened since they were last taken.
#[derive(Default)]
pub struct Happened {
    pub shots: Vec<Shot>,
    pub bursts: Vec<Burst>,
    pub deaths: Vec<Death>,
    pub collapses: Vec<Building>,
    pub dug: Vec<(Vec2, Vec2)>,
    pub flares: Vec<Vec3>,
}

#[derive(Default)]
struct Shared {
    newest: Option<Snapshot>,
    /// Memory of older snapshots, used again.
    spare: Vec<Snapshot>,
    happened: Happened,
}

#[derive(Resource)]
pub struct Runner {
    shared: Arc<Mutex<Shared>>,
    says: Mutex<Sender<Said>>,
    pace: Arc<Pace>,
    /// Others play at other machines, so nobody decides alone how fast time goes.
    shared_match: bool,
    /// What the player has to know about the others, such as whom the match waits for.
    word: Arc<Mutex<String>>,
}

/// What the picture has to say to the simulation.
enum Said {
    Order(Command),
    Wish(net::Wish),
}

/// How fast time goes on.
struct Pace {
    paused: AtomicBool,
    /// Place on the ladder of speeds.
    speed: AtomicUsize,
    /// Somebody looks at who carries what where.
    supply: AtomicBool,
}

/// Speeds of a match (`GameSpeed.cs`).
pub const SPEEDS: [f32; 8] = [0.1, 0.25, 0.5, 1.0, 2.0, 3.0, 5.0, 10.0];
const USUAL: usize = 3;

/// Shots kept for the picture if it falls behind.
const MOST_SHOTS: usize = 20_000;

impl Runner {
    pub fn start(sim: Sim) -> Self {
        Self::launch(sim, None)
    }

    /// The same for a match with people at other machines.
    pub fn start_linked(sim: Sim, link: Link) -> Self {
        Self::launch(sim, Some(link))
    }

    fn launch(mut sim: Sim, link: Option<Link>) -> Self {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let pace = Arc::new(Pace {
            paused: AtomicBool::new(false),
            speed: AtomicUsize::new(USUAL),
            supply: AtomicBool::new(false),
        });
        let (says, inbox) = channel();
        let word = Arc::new(Mutex::new(String::new()));
        let shared_match = link.is_some();
        publish(&mut sim, &shared, false);
        let (theirs, stop, tell) = (shared.clone(), pace.clone(), word.clone());
        std::thread::Builder::new()
            .name("simulation".into())
            .spawn(move || match link {
                None => run(sim, &theirs, &inbox, &stop),
                Some(link) => run_linked(sim, link, &theirs, &inbox, &stop, &tell),
            })
            .expect("simulation thread");
        Self {
            shared,
            says: Mutex::new(says),
            pace,
            shared_match,
            word,
        }
    }

    pub fn send(&self, command: Command) {
        self.say(Said::Order(command));
    }

    fn say(&self, what: Said) {
        self.says.lock().unwrap().send(what).ok();
    }

    /// Whether people at other machines take part.
    pub fn is_shared(&self) -> bool {
        self.shared_match
    }

    /// What there is to say about them, or nothing.
    pub fn word(&self) -> String {
        self.word.lock().unwrap().clone()
    }

    /// With others in the match this is only a wish, as all about the pace. It becomes true when the host has told
    /// everybody.
    pub fn pause(&self, on: bool) {
        if self.shared_match {
            return self.say(Said::Wish(net::Wish::Pause(on)));
        }
        self.pace.paused.store(on, Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.pace.paused.load(Relaxed)
    }

    pub fn show_supply(&self, on: bool) {
        self.pace.supply.store(on, Relaxed);
    }

    /// How many times faster than the clock time goes.
    pub fn speed(&self) -> f32 {
        SPEEDS[self.pace.speed.load(Relaxed)]
    }

    pub fn set_speed(&self, speed: f32) {
        let nearest = SPEEDS.iter().position(|s| *s >= speed);
        let last = SPEEDS.len() - 1;
        self.pace.speed.store(nearest.unwrap_or(last), Relaxed);
    }

    /// The next speed up or down.
    pub fn faster(&self, up: bool) {
        if self.shared_match {
            let wish = if up {
                net::Wish::Faster
            } else {
                net::Wish::Slower
            };
            return self.say(Said::Wish(wish));
        }
        let now = self.pace.speed.load(Relaxed);
        let next = if up { now + 1 } else { now.saturating_sub(1) };
        self.pace.speed.store(next.min(SPEEDS.len() - 1), Relaxed);
    }

    /// Exchanges `old` for a newer state, if there is one.
    pub fn newer(&self, old: &mut Snapshot, happened: &mut Happened) -> bool {
        let mut shared = self.shared.lock().unwrap();
        let Some(newest) = shared.newest.take() else {
            return false;
        };
        shared.spare.push(std::mem::replace(old, newest));
        std::mem::swap(&mut shared.happened, happened);
        true
    }
}

fn run(mut sim: Sim, shared: &Mutex<Shared>, inbox: &Receiver<Said>, pace: &Pace) {
    let mut due = Instant::now();
    loop {
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        let step = Duration::from_secs_f32(DT / SPEEDS[pace.speed.load(Relaxed)]);
        // After a slow tick the next one starts at once, but lost time is not made up for.
        due = (due + step).max(Instant::now());
        loop {
            match inbox.try_recv() {
                Ok(Said::Order(command)) => sim.send(command),
                Ok(Said::Wish(_)) => {}
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }
        if !pace.paused.load(Relaxed) {
            sim.step();
            publish(&mut sim, shared, pace.supply.load(Relaxed));
        }
    }
}

/// Says so if the simulation breaks down, instead of leaving a picture that never moves again.
struct Fall<'a>(&'a Mutex<String>);

impl Drop for Fall<'_> {
    fn drop(&mut self) {
        if std::thread::panicking()
            && let Ok(mut word) = self.0.lock()
        {
            *word = "The match has broken down on this machine".into();
        }
    }
}

/// Shorter waits than this are not worth a word.
const PATIENCE: Duration = Duration::from_millis(700);

/// The same with people at other machines: a tick can only be played once it is known what everybody orders in it.
fn run_linked(
    mut sim: Sim,
    mut link: Link,
    shared: &Mutex<Shared>,
    inbox: &Receiver<Said>,
    pace: &Pace,
    word: &Mutex<String>,
) {
    let _fall = Fall(word);
    let mut now = net::Pace {
        paused: false,
        speed: USUAL,
    };
    let mut due = Instant::now();
    let mut last = Instant::now();
    loop {
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        loop {
            match inbox.try_recv() {
                Ok(Said::Order(command)) => link.give(command),
                Ok(Said::Wish(wish)) => link.wish(wish),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return link.leave(),
            }
        }
        let went = link.turn(&mut sim, &mut now);
        pace.speed.store(now.speed, Relaxed);
        let over = matches!(went, Went::Over(_));
        pace.paused.store(now.paused || over, Relaxed);
        let say = match went {
            Went::On => {
                publish(&mut sim, shared, pace.supply.load(Relaxed));
                last = Instant::now();
                let step = DT / SPEEDS[now.speed] * link.stretch();
                due = (due + Duration::from_secs_f32(step)).max(last);
                link.note()
            }
            Went::Waits(why) => {
                due = Instant::now() + Duration::from_millis(2);
                let long = !why.is_empty() && last.elapsed() > PATIENCE;
                if long { why.into() } else { link.note() }
            }
            Went::Over(why) => {
                due = Instant::now() + Duration::from_millis(50);
                why
            }
        };
        let mut word = word.lock().unwrap();
        if *word != say {
            *word = say;
        }
    }
}

/// What a picture would get of the state now, for those who only measure how long that takes.
pub fn look(sim: &mut Sim, next: &mut Snapshot) {
    next.tick = sim.tick;
    sim.install(|world| fill(next, world));
}

fn publish(sim: &mut Sim, shared: &Mutex<Shared>, supply: bool) {
    let mut next = shared.lock().unwrap().spare.pop().unwrap_or_default();
    next.tick = sim.tick;
    sim.install(|world| fill(&mut next, world));
    next.trips.clear();
    if supply {
        trips(&mut sim.world, &mut next.trips);
    }
    let mut shared = shared.lock().unwrap();
    let mut events = sim.world.resource_mut::<Events>();
    if shared.happened.shots.len() < MOST_SHOTS {
        shared.happened.shots.append(&mut events.shots);
    }
    shared.happened.bursts.append(&mut events.bursts);
    shared.happened.deaths.append(&mut events.deaths);
    shared.happened.collapses.append(&mut events.collapses);
    shared.happened.dug.append(&mut events.dug);
    shared.happened.flares.append(&mut events.flares);
    if let Some(unseen) = shared.newest.replace(next) {
        shared.spare.push(unseen);
    }
}

fn fill(next: &mut Snapshot, world: &mut World) {
    next.filling.begin();
    let mut units = world.query::<(
        Entity,
        &Prev,
        &Pos,
        &Height,
        &Facing,
        &Unit,
        &Health,
        &Gun,
        &Work,
        &Seen,
        &Arms,
        &Flight,
    )>();
    next.units.clear();
    let powers = world.resource::<Powers>();
    let friends = world.resource::<Relations>().friends[me() as usize];
    if let Some(columns) = units.query(world).contiguous_iter().unwrap().next() {
        columns
            .into_par_iter()
            .with_min_len(4096)
            .map(
                |(id, last, at, height, facing, unit, health, gun, work, seen, arms, flight)| {
                    let full = arms.full_health(powers.health(*unit)) as f32;
                    UnitView {
                        id: *id,
                        last: last.0,
                        at: at.0,
                        height: flight.lifted(*height),
                        facing: *facing,
                        seen: seen.eyes & friends != 0,
                        found: seen.found & friends != 0,
                        hidden: seen.hidden,
                        unit: *unit,
                        health: (health.0 as f32 / full * 255.0).clamp(1.0, 255.0) as u8,
                        moving: last.0.distance_squared(at.0) > 1e-4,
                        aims: gun.target().is_some()
                            || arms.strike.is_some()
                            || matches!(work.task, Task::Dig | Task::Grade),
                        stance: arms.stance,
                        rank: arms.rank(),
                        ammo: gun.ammo,
                        cargo: match (work.load, work.ore) {
                            (0, 0.0) => 0,
                            (0, _) => ORE,
                            _ => 1 + work.good as u8,
                        },
                        aboard: 0,
                        air: AirView {
                            phase: flight.phase,
                            duty: flight.duty,
                            rounds: gun.rounds,
                            altitude: flight.altitude as u16,
                            tilt: [flight.last_tilt, flight.tilt]
                                .map(|t| (t * TILT).to_array().map(|v| v as i16)),
                        },
                    }
                },
            )
            .collect_into_vec(&mut next.units);
    }
    for load in &world.resource::<Lift>().loads {
        if let Ok(place) = world.entities().get_spawned(load.carrier) {
            let unit = next.units.get_mut(place.table_row.index());
            if let Some(unit) = unit.filter(|u| u.id == load.carrier) {
                unit.aboard = load.heads;
            }
        }
    }
    next.filling.end("view units");
    next.rounds.clear();
    let rounds = &world.resource::<Rounds>().all;
    next.rounds.extend(rounds.iter().map(RoundView::from));
    let vision = world.resource::<Vision>();
    next.relations = *world.resource::<Relations>();
    next.fog.follow(vision, friends, next.tick);
    next.filling.end("view fog");
    let mut buildings = world.query::<(Entity, &Building, &Health)>();
    next.buildings.clear();
    let powers = world.resource::<Powers>();
    next.buildings
        .extend(buildings.iter(world).map(|(id, building, health)| {
            let full = powers.walls(building.kind, building.owner) as f32;
            (id, *building, health.0 as f32 / full)
        }));
    next.filling.end("view buildings");
    next.stats = world.resource::<Stats>().clone();
    next.timing = world.resource::<Timing>().clone();
    let nav = world.resource::<Nav>();
    next.nav_waiting = nav.waiting();
    next.map = Some(nav.map.clone());
    next.sea = Some(world.resource::<Sea>().0.map.clone());
    next.terrain = Some(world.resource::<Land>().terrain.clone());
    next.economy.clone_from(world.resource::<Economy>());
    next.outcome = *world.resource::<Outcome>();
    next.plans.clone_from(world.resource::<Plans>());
    next.groups.clone_from(world.resource::<Groups>());
    next.fronts.clone_from(world.resource::<Fronts>());
    next.layouts.clone_from(world.resource::<Layouts>());
    next.ferries.clone_from(world.resource::<Ferries>());
    next.operations.clone_from(world.resource::<Operations>());
    next.designs.clone_from(world.resource::<Designs>());
    next.pits.clone_from(&world.resource::<Pits>().0);
    next.filling.end("view sides");
    next.arms.fill(world);
    next.filling.end("view arms");
    works::show(world, &mut next.works);
    next.filling.end("view works");
    nation::show(world, &mut next.nation);
    next.filling.end("view nation");
    next.orbit.clone_from(world.resource::<Orbit>());
    if let Some(city) = world.get_resource::<super::city::City>() {
        next.houses = city.houses.clone();
        next.fallen = city.fallen;
    }
    next.ways = world.resource::<Airfields>().ways.clone();
    next.score.clone_from(world.resource::<Score>());
    next.filling.end("view rest");
}

/// The land, for whoever draws it.
pub fn terrain(sim: &Sim) -> Arc<super::terrain::Terrain> {
    sim.world.resource::<Land>().terrain.clone()
}
