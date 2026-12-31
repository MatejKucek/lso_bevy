//! Hands out routes and flow fields. Equal requests share one result, the work runs on threads of its own,
//! and a unit only keeps the number of its result.

use super::flow::{self, Flow, Side, Target};
use super::grid::{CHUNK, NavMap};
use super::path::{self, Step};
use crate::sim::sums::of;
use bevy::math::{IVec2, Vec2};
use bevy::platform::collections::HashMap;
use bevy::prelude::Resource;
use rayon::prelude::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::hash::Hash;
use std::sync::atomic::{
    AtomicU32,
    Ordering::{Acquire, Relaxed, Release},
};
use std::sync::{Arc, Mutex, OnceLock};

/// Place of a result, and how often the place had been given away before: whoever still asks for a result that
/// has been dropped gets nothing, not somebody else's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Slot {
    index: u32,
    turn: u32,
}

/// Only the place in a table: the way itself is looked at there.
impl serde::Serialize for Slot {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_bool(*self == NONE)
    }
}

pub const NONE: Slot = Slot {
    index: u32::MAX,
    turn: 0,
};

/// Results beyond these numbers are dropped once nobody has used them for a while.
const KEEP_FLOWS: usize = 6144;
const KEEP_PATHS: usize = 16384;
const IDLE_TICKS: u32 = 100;

#[derive(Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub struct PathKey {
    pub from: (u32, u16),
    pub to: (u32, u16),
    /// The goal to 16 m, which is close enough for the corners of a route.
    pub near: IVec2,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub struct FlowKey {
    pub chunk: u32,
    pub target: Target,
}

pub enum State<T> {
    Working,
    Ready(T),
    /// There is no way.
    Failed,
}

struct Entry<K, T> {
    key: Option<K>,
    state: State<T>,
    used: AtomicU32,
    turn: u32,
    /// How often the map had changed when it was asked for.
    asked: u32,
    /// The chunks it leads through lie between these two.
    lo: IVec2,
    hi: IVec2,
}

struct Store<K, T> {
    entries: Vec<Entry<K, T>>,
    of: HashMap<K, Slot>,
    free: Vec<u32>,
}

impl<K: Copy + Eq + Hash, T> Store<K, T> {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            of: HashMap::default(),
            free: Vec::new(),
        }
    }

    /// The slot of `key`, and whether the result still has to be made.
    fn request(&mut self, key: K, tick: u32, asked: u32) -> (Slot, bool) {
        if let Some(&slot) = self.of.get(&key) {
            self.entries[slot.index as usize].used.store(tick, Relaxed);
            return (slot, false);
        }
        let index = self.free.pop().unwrap_or_else(|| {
            self.entries.push(Entry {
                key: None,
                state: State::Failed,
                used: AtomicU32::new(0),
                turn: 0,
                asked: 0,
                lo: IVec2::ZERO,
                hi: IVec2::MAX,
            });
            self.entries.len() as u32 - 1
        });
        let entry = &mut self.entries[index as usize];
        entry.key = Some(key);
        entry.state = State::Working;
        entry.asked = asked;
        entry.used.store(tick, Relaxed);
        let slot = Slot {
            index,
            turn: entry.turn,
        };
        self.of.insert(key, slot);
        (slot, true)
    }

    fn get(&self, slot: Slot, tick: u32) -> Option<&State<T>> {
        let entry = self
            .entries
            .get(slot.index as usize)
            .filter(|e| e.turn == slot.turn)?;
        entry.used.store(tick, Relaxed);
        Some(&entry.state)
    }

    /// The place of a result that has just been made, if somebody still wants it.
    fn wanted(&mut self, slot: Slot) -> Option<&mut Entry<K, T>> {
        let entry = &mut self.entries[slot.index as usize];
        (entry.turn == slot.turn).then_some(entry)
    }

    fn finish(&mut self, slot: Slot, result: Option<T>) {
        if let Some(entry) = self.wanted(slot) {
            entry.state = result.map_or(State::Failed, State::Ready);
        }
    }

    fn drop(&mut self, index: usize) {
        let entry = &mut self.entries[index];
        if let Some(key) = entry.key.take() {
            entry.state = State::Failed;
            entry.turn += 1;
            self.of.remove(&key);
            self.free.push(index as u32);
        }
    }

    fn drop_where(&mut self, gone: impl Fn(&K, &Entry<K, T>) -> bool) {
        for index in 0..self.entries.len() {
            let entry = &self.entries[index];
            if entry.key.is_some_and(|key| gone(&key, entry)) {
                self.drop(index);
            }
        }
    }
}

impl<K: serde::Serialize + Sync, T: Sync> Store<K, T> {
    /// How many results there are, and a sum over them, whatever places they have.
    fn sum<V: serde::Serialize>(&self, value: impl Fn(&T) -> V + Sync) -> (usize, u64) {
        let sums = self.entries.par_iter().filter_map(|entry| {
            // The turn only tells whether a slot is an old one.
            let Entry {
                key,
                state,
                used,
                turn: _,
                asked,
                lo,
                hi,
            } = entry;
            let state = match state {
                State::Working => (0, None),
                State::Ready(result) => (1, Some(value(result))),
                State::Failed => (2, None),
            };
            Some(of(&(key.as_ref()?, state, used, asked, lo, hi)))
        });
        (self.of.len(), sums.reduce(|| 0, u64::wrapping_add))
    }
}

enum Done {
    Path(Slot, Option<Vec<Step>>),
    Flow(Slot, Flow),
}

#[derive(Default)]
struct Scratch {
    path: path::Scratch,
    flow: flow::Scratch,
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::default();
}

#[derive(Resource)]
pub struct Nav {
    pub map: Arc<NavMap>,
    paths: Store<PathKey, Vec<Step>>,
    flows: Store<FlowKey, Flow>,
    threads: usize,
    /// Started with the first request, so that a map nobody asks costs nothing.
    pool: OnceLock<rayon::ThreadPool>,
    /// Results are waited for in the tick that asks for them, which makes a run repeatable.
    repeatable: bool,
    done: Arc<Mutex<Vec<Done>>>,
    waiting: Arc<AtomicU32>,
    pub tick: u32,
    pub paths_made: u64,
    pub flows_made: u64,
    /// How often the map has changed, and where it did so lately.
    changes: u32,
    recent: VecDeque<(IVec2, IVec2)>,
}

/// Changes that are remembered for the sake of searches that run meanwhile.
const RECENT: usize = 512;

impl serde::Serialize for Nav {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let Self {
            map,
            paths,
            flows,
            threads: _,
            pool: _,
            repeatable: _,
            // Empty between two ticks, because each waits for its own.
            done: _,
            waiting: _,
            tick,
            paths_made,
            flows_made,
            changes,
            recent,
        } = self;
        let paths = paths.sum(|steps| steps.clone());
        let flows = flows.sum(|flow| flow.dirs.to_vec());
        let changes = (changes, recent);
        (map, tick, paths, flows, paths_made, flows_made, changes).serialize(to)
    }
}

impl Nav {
    pub fn new(map: NavMap, threads: usize, repeatable: bool) -> Self {
        Self {
            map: Arc::new(map),
            paths: Store::new(),
            flows: Store::new(),
            threads,
            pool: OnceLock::new(),
            repeatable,
            done: Arc::default(),
            waiting: Arc::default(),
            tick: 1,
            paths_made: 0,
            flows_made: 0,
            changes: 0,
            recent: VecDeque::new(),
        }
    }

    /// Takes over what the threads have finished, and drops what nobody uses.
    pub fn begin_tick(&mut self) {
        self.tick += 1;
        self.collect();
        if self.tick.is_multiple_of(32) {
            let old = self.tick.saturating_sub(IDLE_TICKS);
            if self.flows.of.len() > KEEP_FLOWS {
                self.flows.drop_where(|_, e| e.used.load(Relaxed) < old);
            }
            if self.paths.of.len() > KEEP_PATHS {
                self.paths.drop_where(|_, e| e.used.load(Relaxed) < old);
            }
        }
    }

    fn collect(&mut self) {
        let done = std::mem::take(&mut *self.done.lock().unwrap());
        for item in done {
            match item {
                Done::Path(slot, steps) => {
                    self.paths_made += 1;
                    self.arrive(slot, steps);
                }
                Done::Flow(slot, flow) => {
                    self.flows_made += 1;
                    self.flows.finish(slot, Some(flow));
                }
            }
        }
    }

    /// A route is there. The map may have changed while it was looked for: then it only counts if it does not lead
    /// through any of the changes, and whoever wants it asks again if it does.
    fn arrive(&mut self, slot: Slot, steps: Option<Vec<Step>>) {
        let map = &self.map;
        let Some(entry) = self.paths.wanted(slot) else {
            return;
        };
        let missed = (self.changes - entry.asked) as usize;
        let holds = match &steps {
            _ if missed == 0 => true,
            Some(steps) if missed <= self.recent.len() => {
                let since = self.recent.range(self.recent.len() - missed..);
                let mut places = steps.iter().map(|s| map.place(s.chunk));
                let since: Vec<_> = since.collect();
                !places.any(|at| since.iter().any(|(lo, hi)| within(at, *lo, *hi)))
            }
            _ => false,
        };
        if !holds {
            self.paths.drop(slot.index as usize);
            return;
        }
        if let Some(steps) = &steps {
            let places = || steps.iter().map(|s| map.place(s.chunk));
            entry.lo = places().fold(IVec2::MAX, IVec2::min);
            entry.hi = places().fold(IVec2::MIN, IVec2::max);
        }
        self.paths.finish(slot, steps);
    }

    /// In a repeatable run, waits for everything that was asked for.
    pub fn settle(&mut self) {
        if self.repeatable {
            while self.waiting.load(Acquire) > 0 {
                std::thread::yield_now();
            }
            self.collect();
        }
    }

    pub fn waiting(&self) -> u32 {
        self.waiting.load(Relaxed)
    }

    pub fn path(&self, slot: Slot) -> Option<&State<Vec<Step>>> {
        self.paths.get(slot, self.tick)
    }

    pub fn flow(&self, slot: Slot) -> Option<&State<Flow>> {
        self.flows.get(slot, self.tick)
    }

    fn run(&self, job: impl FnOnce(&mut Scratch) -> Done + Send + 'static) {
        let (done, waiting) = (self.done.clone(), self.waiting.clone());
        waiting.fetch_add(1, Relaxed);
        let pool = self.pool.get_or_init(|| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(self.threads)
                .thread_name(|i| format!("nav {i}"))
                .build()
                .expect("nav threads")
        });
        pool.spawn_fifo(move || {
            let result = SCRATCH.with_borrow_mut(job);
            done.lock().unwrap().push(result);
            waiting.fetch_sub(1, Release);
        });
    }

    pub fn request_path(&mut self, start: Vec2, goal: Vec2) -> Slot {
        let place = |p| {
            let (chunk, cell) = self.map.locate(p)?;
            Some((chunk, self.map.chunk(chunk).label(cell)))
        };
        let (Some(from), Some(to)) = (place(start), place(goal)) else {
            return NONE;
        };
        let near = goal.as_ivec2() / 16;
        let (slot, new) = self
            .paths
            .request(PathKey { from, to, near }, self.tick, self.changes);
        if new {
            let map = self.map.clone();
            self.run(move |s| Done::Path(slot, path::find(&map, start, goal, &mut s.path)));
        }
        slot
    }

    pub fn request_flow(&mut self, key: FlowKey) -> Slot {
        let (slot, new) = self.flows.request(key, self.tick, self.changes);
        if new {
            let chunk = self.map.shared_chunk(key.chunk).clone();
            self.run(move |s| Done::Flow(slot, flow::flood(&chunk, key.target, &mut s.flow)));
        }
        slot
    }

    /// Puts the changed map to use. Routes and flow fields stay where they do not touch the change.
    pub fn replace_map(&mut self, map: NavMap, places: &[(Vec2, Vec2)]) {
        let touching = |(min, max): &(Vec2, Vec2)| map.chunks_touching(*min, *max);
        let places: Vec<(IVec2, IVec2)> = places.iter().map(touching).collect();
        self.map = Arc::new(map);
        for place in &places {
            self.changes += 1;
            if self.recent.len() == RECENT {
                self.recent.pop_front();
            }
            self.recent.push_back(*place);
        }
        let map = self.map.clone();
        let changed = |chunk: u32| {
            let at = map.place(chunk);
            places.iter().any(|(lo, hi)| within(at, *lo, *hi))
        };
        self.paths.drop_where(|_, entry| match &entry.state {
            State::Ready(steps) => {
                let near = |(lo, hi): &(IVec2, IVec2)| {
                    entry.lo.cmple(*hi).all() && entry.hi.cmpge(*lo).all()
                };
                places.iter().any(near) && steps.iter().any(|s| changed(s.chunk))
            }
            // Whether it still counts is seen when it is there.
            State::Working => false,
            // What failed on the old map may work now.
            State::Failed => true,
        });
        self.flows.drop_where(|key, _| changed(key.chunk));
    }
}

fn within(at: IVec2, lo: IVec2, hi: IVec2) -> bool {
    at.cmpge(lo).all() && at.cmple(hi).all()
}

/// Flow field that leads through `step`.
pub fn exit_key(map: &NavMap, step: &Step) -> FlowKey {
    let corner = map.corner(step.chunk).as_vec2();
    let along = if matches!(step.side, Side::Right | Side::Left) {
        corner.y
    } else {
        corner.x
    };
    // Corners to 8 m: closer ones share a field.
    let toward = ((step.bend - corner) / 8.0).floor() * 8.0 + 4.0;
    let limit = 60.0 * CHUNK as f32;
    let toward = toward.clamp_length_max(limit);
    FlowKey {
        chunk: step.chunk,
        target: Target {
            side: step.side,
            lo: (step.lo - along) as u8,
            hi: (step.hi - along) as u8,
            toward: (toward.x as i16, toward.y as i16),
        },
    }
}

/// Flow field to the goal's own chunk; up close exactly to its cell, from afar to a cell within 8 m that
/// others share.
pub fn goal_key(map: &NavMap, chunk: u32, label: u16, goal: Vec2, exact: bool) -> FlowKey {
    let corner = map.corner(chunk);
    let cell = goal.floor().as_ivec2() - corner;
    let mut to = cell;
    if !exact {
        let first = cell / 8 * 8;
        'search: for y in first.y..first.y + 8 {
            for x in first.x..first.x + 8 {
                if map.chunk(chunk).label(super::grid::index(x, y)) == label {
                    to = IVec2::new(x, y);
                    break 'search;
                }
            }
        }
    }
    FlowKey {
        chunk,
        target: Target {
            side: Side::Goal,
            lo: 0,
            hi: 0,
            toward: (to.x as i16, to.y as i16),
        },
    }
}
