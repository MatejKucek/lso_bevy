//! Hands out routes and flow fields. Equal requests share one result, the work runs on threads of its own,
//! and a unit only keeps the number of its result.

use super::flow::{self, Flow, Side, Target};
use super::grid::{CHUNK, NavMap};
use super::path::{self, Step};
use bevy::math::{IVec2, Vec2};
use bevy::platform::collections::HashMap;
use bevy::prelude::Resource;
use std::cell::RefCell;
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

pub const NONE: Slot = Slot {
    index: u32::MAX,
    turn: 0,
};

/// Results beyond these numbers are dropped once nobody has used them for a while.
const KEEP_FLOWS: usize = 6144;
const KEEP_PATHS: usize = 16384;
const IDLE_TICKS: u32 = 100;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PathKey {
    pub from: (u32, u16),
    pub to: (u32, u16),
    /// The goal to 16 m, which is close enough for the corners of a route.
    pub near: IVec2,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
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
    fn request(&mut self, key: K, tick: u32) -> (Slot, bool) {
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
            });
            self.entries.len() as u32 - 1
        });
        let entry = &mut self.entries[index as usize];
        entry.key = Some(key);
        entry.state = State::Working;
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

    fn finish(&mut self, slot: Slot, result: Option<T>) {
        let entry = &mut self.entries[slot.index as usize];
        if entry.turn == slot.turn {
            entry.state = result.map_or(State::Failed, State::Ready);
        }
    }

    fn drop_where(&mut self, gone: impl Fn(&K, &State<T>, u32) -> bool) {
        for (index, entry) in self.entries.iter_mut().enumerate() {
            let Some(key) = entry.key else { continue };
            if gone(&key, &entry.state, entry.used.load(Relaxed)) {
                entry.key = None;
                entry.state = State::Failed;
                entry.turn += 1;
                self.of.remove(&key);
                self.free.push(index as u32);
            }
        }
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
        }
    }

    /// Takes over what the threads have finished, and drops what nobody uses.
    pub fn begin_tick(&mut self) {
        self.tick += 1;
        self.collect();
        if self.tick.is_multiple_of(32) {
            let old = self.tick.saturating_sub(IDLE_TICKS);
            if self.flows.of.len() > KEEP_FLOWS {
                self.flows.drop_where(|_, _, used| used < old);
            }
            if self.paths.of.len() > KEEP_PATHS {
                self.paths.drop_where(|_, _, used| used < old);
            }
        }
    }

    fn collect(&mut self) {
        let done = std::mem::take(&mut *self.done.lock().unwrap());
        for item in done {
            match item {
                Done::Path(slot, steps) => {
                    self.paths_made += 1;
                    self.paths.finish(slot, steps);
                }
                Done::Flow(slot, flow) => {
                    self.flows_made += 1;
                    self.flows.finish(slot, Some(flow));
                }
            }
        }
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
        let (slot, new) = self.paths.request(PathKey { from, to, near }, self.tick);
        if new {
            let map = self.map.clone();
            self.run(move |s| Done::Path(slot, path::find(&map, start, goal, &mut s.path)));
        }
        slot
    }

    pub fn request_flow(&mut self, key: FlowKey) -> Slot {
        let (slot, new) = self.flows.request(key, self.tick);
        if new {
            let chunk = self.map.shared_chunk(key.chunk);
            self.run(move |s| Done::Flow(slot, flow::flood(&chunk, key.target, &mut s.flow)));
        }
        slot
    }

    /// Puts the changed map to use. Routes and flow fields stay where they do not touch the change.
    pub fn replace_map(&mut self, map: NavMap, min: Vec2, max: Vec2) {
        let (lo, hi) = map.chunks_touching(min, max);
        self.map = Arc::new(map);
        let width = self.map.chunks.x as u32;
        let changed = |chunk: u32| {
            let at = IVec2::new((chunk % width) as i32, (chunk / width) as i32);
            at.cmpge(lo).all() && at.cmple(hi).all()
        };
        self.paths.drop_where(|_, state, _| match state {
            State::Ready(steps) => steps.iter().any(|s| changed(s.chunk)),
            // Searches still running use the old map, and what failed on it may work now.
            State::Working | State::Failed => true,
        });
        self.flows.drop_where(|key, _, _| changed(key.chunk));
    }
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
