//! The battle: an ECS world of its own, advanced 20 times a second on its own thread (`runner`). Drawing
//! only ever sees the `Snapshot` it leaves behind, and input reaches it as `Command`s.
//!
//! All units have the same components and therefore lie in one table. Systems take that table's columns as
//! slices, so a row number means the same unit everywhere within a tick; units come and go only at its end.

pub mod air;
pub mod airfield;
pub mod ammo;
pub mod arms;
pub mod base;
pub mod buildings;
pub mod city;
pub mod claims;
pub mod convoy;
pub mod course;
pub mod defence;
pub mod designs;
pub mod earth;
pub mod economy;
pub mod ferry;
pub mod fight;
pub mod frame;
pub mod fronts;
pub mod groups;
pub mod kept;
pub mod layouts;
pub mod machine;
pub mod maps;
pub mod mines;
pub mod nation;
pub mod operations;
pub mod orbital;
pub mod orders;
pub mod outcome;
pub mod para;
pub mod pit;
pub mod places;
pub mod plans;
pub mod push;
pub mod range;
pub mod record;
pub mod relief;
pub mod rounds;
pub mod runner;
pub mod scenario;
pub mod score;
pub mod ships;
pub mod showcase;
pub mod sight;
pub mod smoke;
pub mod states;
pub mod sums;
pub mod riches;
pub mod terrain;
pub mod transport;
pub mod travel;
pub mod units;
pub mod vision;
pub mod weapons;
pub mod work;
pub mod works;

#[cfg(test)]
mod air_tests;
#[cfg(test)]
mod arms_tests;
#[cfg(test)]
mod combat_tests;
#[cfg(test)]
mod command_tests;
#[cfg(test)]
mod economy_tests;
#[cfg(test)]
mod naval_tests;
#[cfg(test)]
mod plan_tests;
#[cfg(test)]
mod tests;

use crate::nav::{CHUNK, Nav, NavMap, Shape};
use bevy::ecs::entity::Entities;
use bevy::ecs::schedule::{Schedule, SingleThreadedExecutor};
use bevy::math::{IVec2, Vec2, Vec3, Vec3Swizzles, ivec2};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use buildings::BuildingKind;
use frame::Frame;
use std::sync::Arc;
use std::time::Instant;
use terrain::{STEP, TILE, Terrain};
use units::{Goods, UnitKind};
use weapons::Weapon;

pub use orders::Command;
pub use scenario::Scenario;

/// Sides a match can have; an owner is a number below it.
pub const OWNERS: usize = 64;
/// One bit for each owner.
pub type Owners = u64;

/// Something for each owner. Like the array in it, which has no default because it is so long.
#[derive(Clone, PartialEq, Debug)]
pub struct Each<T>(pub [T; OWNERS]);

impl<T: Default> Default for Each<T> {
    fn default() -> Self {
        Self(std::array::from_fn(|_| T::default()))
    }
}

impl<T> std::ops::Deref for Each<T> {
    type Target = [T; OWNERS];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> std::ops::DerefMut for Each<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl<'a, T> IntoIterator for &'a mut Each<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter_mut()
    }
}

#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Unit {
    pub kind: UnitKind,
    pub owner: u8,
}

#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Pos(pub Vec2);

/// Row of a unit in the table of all units, if it still lives and is not aboard another one.
pub fn row_of(entities: &Entities, all: &[Entity], id: Entity) -> Option<usize> {
    let row = entities.get_spawned(id).ok()?.table_row.index();
    (all.get(row) == Some(&id)).then_some(row)
}

/// Position at the start of the tick.
#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Prev(pub Vec2);

/// Metres above the ground or the sea, now and at the start of the tick; below 0 for divers.
#[derive(Component, Clone, Copy, Default, serde::Serialize)]
pub struct Height {
    pub now: f32,
    pub last: f32,
}

/// Bits of the owners who see the unit with their eyes, and with radar or sonar.
#[derive(Component, Clone, Copy, Default, serde::Serialize)]
pub struct Seen {
    pub eyes: Owners,
    pub found: Owners,
    /// It lies in ambush, and only these find it.
    pub hidden: bool,
    pub finders: Owners,
}

/// Velocity the unit wants, without the pushing of others.
#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Vel(pub Vec2);

#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Radius(pub f32);

/// Nothing touches the unit and it does not move.
#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Asleep(pub bool);

/// Who the unit bumped into in the last tick (flags of `push`).
#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Contact(pub u8);

/// Angles of body and turret, now and at the start of the tick.
#[derive(Component, Clone, Copy, Default, serde::Serialize)]
pub struct Facing {
    pub body: f32,
    pub turret: f32,
    pub last_body: f32,
    pub last_turret: f32,
}

/// Health in sixteenths, so that adding up damage in any order gives the same sum.
#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Health(pub i32);

pub const HEALTH_UNIT: f32 = 16.0;

#[derive(Component, Clone, Copy, serde::Serialize)]
pub struct Building {
    pub kind: BuildingKind,
    pub owner: u8,
    pub at: Vec2,
    /// Which way it is turned.
    pub angle: f32,
    pub rally: Vec2,
    /// All it costs has been brought; before that it is a building site and does nothing.
    pub done: bool,
    /// Goods in it. For a site: what has been brought.
    pub stock: Goods,
    /// Ore waiting to be smelted, in m³.
    pub ore: f32,
    /// The unit it works on, seconds of work done, and how many it has made.
    pub making: Option<UnitKind>,
    pub progress: f32,
    pub made: u32,
    /// The most goods that something it was to make has cost, and the only kind it makes.
    pub dearest: Goods,
    pub only: Option<UnitKind>,
    /// Owners who have seen it.
    pub noticed: Owners,
    pub care: works::Care,
    /// Its roof is in the way of views and shots.
    roofed: bool,
    /// Goods a launch pad still has to use up for what it builds.
    pub owes: Goods,
}

impl Building {
    /// Stock of a good it wants to have at hand. If it makes only one kind, just what that takes.
    pub fn wants(&self, good: units::Good) -> i32 {
        let g = good as usize;
        let usual = self.kind.wants(good);
        // Carriers only come when a quarter is missing. The rest still has to be enough for one, or it would wait for ever.
        let enough = |takes: i32| usual.max((takes * 4 + 2) / 3);
        let makes = match self.only {
            Some(kind) if kind.def().cost.goods[g] == 0 => 0,
            Some(kind) => enough(kind.def().cost.goods[g]),
            None => enough(self.dearest[g]),
        };
        makes + self.owes[g]
    }

    /// The ground it stands on.
    pub fn frame(&self) -> Frame {
        Frame {
            at: self.at,
            half: self.kind.def().half,
            angle: self.angle,
        }
    }
}

/// Who is with whom, as bits of owners. Everybody else is an enemy.
#[derive(Resource, Clone, Copy, serde::Serialize)]
pub struct Relations {
    /// Itself and its allies: they share what they see.
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    pub friends: [Owners; OWNERS],
    /// Those it leaves alone.
    #[serde(serialize_with = "crate::sim::sums::wide::serialize")]
    pub peace: [Owners; OWNERS],
}

impl Default for Relations {
    fn default() -> Self {
        Self {
            friends: std::array::from_fn(|i| 1 << i),
            peace: [0; OWNERS],
        }
    }
}

impl Relations {
    pub fn enemies(&self, owner: u8) -> Owners {
        !(self.friends[owner as usize] | self.peace[owner as usize])
    }
}

type Roofs = [f32; (TILE * TILE) as usize];

fn write_roofs<S: serde::Serializer>(all: &[Option<Box<Roofs>>], to: S) -> Result<S::Ok, S::Error> {
    let all: Vec<_> = all.iter().map(|tile| tile.as_ref().map(|r| &r[..])).collect();
    sums::many(&all, to)
}

/// The ground and everything that stands on it.
#[derive(Resource, serde::Serialize)]
pub struct Land {
    pub terrain: Arc<Terrain>,
    /// Obstacles that are always there.
    pub fixed: Vec<Shape>,
    /// Footprints of the buildings.
    pub built: Vec<(Entity, Shape)>,
    /// Those of gates, with their owners; they do not block the ground.
    pub gates: Vec<(Entity, Shape, u8)>,
    pub roads: Arc<Vec<works::roads::Road>>,
    /// The same of those that nobody has to walk around.
    pub flat: Vec<(Entity, Frame)>,
    /// Heights of the roofs above the sea on the corners of the terrain, for the tiles of it that have any, and how
    /// many buildings have one.
    #[serde(serialize_with = "write_roofs")]
    roofs: Vec<Option<Box<Roofs>>>,
    houses: u32,
}

impl Land {
    pub fn new(terrain: Arc<Terrain>, fixed: Vec<Shape>) -> Self {
        let tiles = terrain.steps / TILE + 1;
        Self {
            terrain,
            fixed,
            built: Vec::new(),
            gates: Vec::new(),
            roads: Arc::default(),
            flat: Vec::new(),
            roofs: vec![None; tiles.element_product() as usize],
            houses: 0,
        }
    }

    /// Puts a roof on a finished building, or takes it off.
    pub fn roof(&mut self, b: &Building, on: bool) {
        self.cover(b.frame(), b.kind.def().roof, on);
    }

    /// The same for anything of this height.
    pub fn cover(&mut self, frame: Frame, height: f32, on: bool) {
        if height <= 0.0 {
            return;
        }
        let top = self.terrain.top(frame.at) + height;
        let step = STEP as f32;
        let (min, max) = frame.bounds();
        let lo = (min / step).round().as_ivec2().max(IVec2::ZERO);
        let hi = (max / step).round().as_ivec2();
        let hi = hi.min(self.terrain.steps);
        let reach = frame.half + step * 0.5;
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let p = frame.inner(ivec2(x, y).as_vec2() * step);
                if frame.angle != 0.0 && p.abs().cmpgt(reach).any() {
                    continue;
                }
                let (tile, i) = self.roof_place(ivec2(x, y));
                let roofs = &mut self.roofs[tile];
                let roofs = roofs.get_or_insert_with(|| Box::new([f32::MIN; _]));
                roofs[i] = if on { top } else { f32::MIN };
            }
        }
        self.houses = if on {
            self.houses + 1
        } else {
            self.houses.saturating_sub(1)
        };
    }

    fn roof_place(&self, at: IVec2) -> (usize, usize) {
        let (tile, d) = (at / TILE, at % TILE);
        let tiles = self.terrain.steps / TILE + 1;
        (
            (tile.y * tiles.x + tile.x) as usize,
            (d.y * TILE + d.x) as usize,
        )
    }

    /// Nothing stands between the two places: neither ground nor a roof. What is close to either end, such as
    /// the wall of the target itself, does not count.
    pub fn clear(&self, from: Vec3, to: Vec3) -> bool {
        const STRIDE: f32 = 8.0;
        const FREE: f32 = 7.0;
        if self.terrain.is_level() && self.houses == 0 {
            return true;
        }
        let way = to - from;
        let length = way.xz().length();
        // The ends of a building are its own walls, of which only the nearest is aimed at.
        let mut far = FREE;
        while far < length - FREE {
            let p = from + way * (far / length);
            let q = p.xz();
            if self.terrain.height(q) > p.y {
                return false;
            }
            if self.houses > 0 {
                let c = (q / STEP as f32).round().as_ivec2();
                let (tile, i) = self.roof_place(c.clamp(IVec2::ZERO, self.terrain.steps));
                if self.roofs[tile].as_ref().is_some_and(|r| r[i] > p.y) {
                    return false;
                }
            }
            far += STRIDE;
        }
        true
    }

    fn shapes(&self) -> impl Iterator<Item = &Shape> {
        self.fixed.iter().chain(self.built.iter().map(|b| &b.1))
    }

    /// What stands in each chunk.
    fn shapes_by_chunk(&self) -> HashMap<IVec2, Vec<Shape>> {
        let mut near: HashMap<IVec2, Vec<Shape>> = HashMap::default();
        for shape in self.shapes() {
            let (min, max) = shape.bounds();
            let side = CHUNK as f32;
            let (lo, hi) = (min / side, max / side);
            let (lo, hi) = (lo.floor().as_ivec2(), hi.floor().as_ivec2());
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    near.entry(ivec2(x, y)).or_default().push(shape.clone());
                }
            }
        }
        near
    }

    /// What stands in the chunks between these two places.
    fn shapes_between(&self, min: Vec2, max: Vec2) -> Vec<Shape> {
        let side = CHUNK as f32;
        // Beyond the edge nothing is changed but the chunks at the edge.
        let last = self.terrain.size() - 1.0;
        let (min, max) = (min.clamp(Vec2::ZERO, last), max.clamp(Vec2::ZERO, last));
        let (lo, hi) = (
            (min / side).floor() * side,
            (max / side).floor() * side + side,
        );
        let near = |s: &&Shape| {
            let (min, max) = s.bounds();
            min.cmple(hi).all() && max.cmpge(lo).all()
        };
        self.shapes().filter(near).cloned().collect()
    }

    pub fn map(&self, chunks: IVec2) -> NavMap {
        let shapes = self.shapes_by_chunk();
        let near = |at: IVec2| shapes.get(&at).map_or(&[][..], Vec::as_slice);
        NavMap::build(chunks, |at| self.cells(at, near(at)))
    }

    /// The water as ships use it; closed on a map without any.
    pub fn sea_map(&self, chunks: IVec2) -> NavMap {
        let shapes = self.shapes_by_chunk();
        let near = |at: IVec2| shapes.get(&at).map_or(&[][..], Vec::as_slice);
        NavMap::build(chunks, |at| self.terrain.sea(at, near(at)))
    }

    /// Updates the sea map after something has been built in the water or fallen into it.
    pub fn sea_changed(&self, sea: &mut Sea, min: Vec2, max: Vec2) {
        self.sea_changed_at(sea, &[(min, max)]);
    }

    /// The same for several places at once.
    pub fn sea_changed_at(&self, sea: &mut Sea, places: &[(Vec2, Vec2)]) {
        if sea.0.map.is_closed() || places.is_empty() {
            return;
        }
        let shapes = self.shapes_at(places);
        let sea = &mut sea.0;
        let map = sea
            .map
            .edited_at(places, |at, i| self.terrain.sea(at, &shapes[i]));
        if let Some(map) = map {
            sea.replace_map(map, places);
        }
    }

    /// Updates navigation where the ground between `min` and `max` has changed.
    pub fn changed(&self, nav: &mut Nav, min: Vec2, max: Vec2) {
        self.changed_at(nav, &[(min, max)]);
    }

    /// The same for several places at once. On a large map each new map takes milliseconds, however little is new.
    pub fn changed_at(&self, nav: &mut Nav, places: &[(Vec2, Vec2)]) {
        if places.is_empty() {
            return;
        }
        let shapes = self.shapes_at(places);
        let map = nav
            .map
            .edited_at(places, |at, i| self.cells(at, &shapes[i]));
        if let Some(map) = map {
            nav.replace_map(map, places);
        }
    }

    fn shapes_at(&self, places: &[(Vec2, Vec2)]) -> Vec<Vec<Shape>> {
        let shapes = |(min, max): &(Vec2, Vec2)| self.shapes_between(*min, *max);
        places.iter().map(shapes).collect()
    }
}

/// Ways over the water. It is a map of its own, because ships can go exactly where land units cannot.
#[derive(Resource, serde::Serialize)]
pub struct Sea(pub Nav);

/// A shot. Heights are those above the sea.
#[derive(Clone, Copy, serde::Serialize)]
pub struct Shot {
    pub from: Vec3,
    pub to: Vec3,
    pub weapon: Weapon,
    /// The unit it comes from, if not from a building, and which of its weapons.
    pub kind: Option<UnitKind>,
    pub slot: u8,
    pub by: Option<Entity>,
    pub owner: u8,
}

/// An explosion.
#[derive(Clone, Copy)]
pub struct Burst {
    pub at: Vec3,
    pub weapon: Weapon,
    pub ammo: ammo::Ammo,
    /// It went off without harm, because somebody has shot it.
    pub shot_down: bool,
}

#[derive(Clone, Copy)]
pub struct Death {
    pub at: Vec2,
    pub height: f32,
    pub yaw: f32,
    pub kind: UnitKind,
    pub owner: u8,
}

/// What happened in this tick that a picture shows.
#[derive(Resource, Default)]
pub struct Events {
    pub shots: Vec<Shot>,
    pub bursts: Vec<Burst>,
    pub deaths: Vec<Death>,
    pub collapses: Vec<Building>,
    /// Where the ground has changed.
    pub dug: Vec<(Vec2, Vec2)>,
    /// Flares that have been dropped.
    pub flares: Vec<Vec3>,
}

#[derive(Resource, Default, Clone, serde::Serialize)]
pub struct Stats {
    pub units: Each<u32>,
    pub lost: Each<u32>,
    pub moving: u32,
    pub awake: u32,
}

/// Whether there is anybody for the systems of the air and of the sea. If not, they do not look at all units.
#[derive(Resource, Default)]
pub struct Present {
    pub sky: bool,
    pub sea: bool,
}

/// Milliseconds of each part of the last tick.
#[derive(Resource, Default, Clone)]
pub struct Timing {
    pub parts: Vec<(&'static str, f32)>,
    mark: Option<Instant>,
}

impl Timing {
    pub(crate) fn begin(&mut self) {
        self.parts.clear();
        self.mark = Some(Instant::now());
    }

    pub(crate) fn end(&mut self, part: &'static str) {
        let now = Instant::now();
        if let Some(mark) = self.mark.replace(now) {
            self.parts.push((part, (now - mark).as_secs_f32() * 1000.0));
        }
    }

    pub fn total(&self) -> f32 {
        self.parts.iter().map(|p| p.1).sum()
    }
}

fn timed(part: &'static str) -> impl FnMut(ResMut<Timing>) {
    move |mut timing: ResMut<Timing>| timing.end(part)
}

#[derive(Clone, Copy)]
pub struct Settings {
    /// Threads for the tick itself and for finding ways.
    pub threads: usize,
    pub nav_threads: usize,
    /// The same input always gives the same battle; finding ways then counts towards the tick.
    pub repeatable: bool,
    /// Units a side can have before its factories stop.
    pub unit_limit: u32,
}

impl Default for Settings {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(8, |n| n.get());
        Self {
            threads: (cores - 2).max(1),
            nav_threads: (cores / 4).max(1),
            repeatable: false,
            unit_limit: 2000,
        }
    }
}

pub struct Sim {
    pub world: World,
    schedule: Schedule,
    pool: rayon::ThreadPool,
    pub tick: u32,
    recorder: Option<record::Recorder>,
}

impl Sim {
    pub fn new(land: Land, chunks: IVec2, settings: Settings) -> Self {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(settings.threads)
            .thread_name(|i| format!("sim {i}"))
            .build()
            .expect("sim threads");
        let nav =
            pool.install(|| Nav::new(land.map(chunks), settings.nav_threads, settings.repeatable));
        let sea = pool.install(|| {
            let threads = (settings.nav_threads / 2).max(1);
            Nav::new(land.sea_map(chunks), threads, settings.repeatable)
        });
        let mut world = World::new();
        world.insert_resource(sight::Sight::new(nav.map.size()));
        world.insert_resource(vision::Vision::new(&land, nav.map.size()));
        world.init_resource::<rounds::Rounds>();
        world.init_resource::<Relations>();
        world.insert_resource(nav);
        world.insert_resource(Sea(sea));
        world.insert_resource(land);
        world.insert_resource(base::Rules {
            unit_limit: settings.unit_limit,
            ..default()
        });
        world.init_resource::<Solver>();
        world.init_resource::<Events>();
        world.init_resource::<Stats>();
        world.init_resource::<score::Score>();
        world.init_resource::<Present>();
        world.init_resource::<Timing>();
        world.init_resource::<orders::Inbox>();
        world.init_resource::<economy::Economy>();
        world.init_resource::<pit::Pits>();
        world.init_resource::<convoy::Convoys>();
        world.init_resource::<outcome::Outcome>();
        world.init_resource::<plans::Plans>();
        world.init_resource::<groups::Groups>();
        world.init_resource::<fronts::Fronts>();
        world.init_resource::<ferry::Ferries>();
        world.init_resource::<operations::Operations>();
        world.init_resource::<layouts::Layouts>();
        world.init_resource::<designs::Designs>();
        world.init_resource::<machine::Machine>();
        works::prepare(&mut world);
        nation::prepare(&mut world);
        world.init_resource::<orbital::Orbit>();
        world.init_resource::<ships::Fleet>();
        world.init_resource::<transport::Lift>();
        world.init_resource::<airfield::Airfields>();
        world.init_resource::<air::Sky>();
        world.init_resource::<para::Jumps>();
        world.init_resource::<arms::Tasks>();
        world.init_resource::<mines::Mines>();
        world.init_resource::<smoke::Smoke>();
        world.init_resource::<defence::Threats>();

        let mut schedule = Schedule::default();
        // The systems depend on each other in turn; each spreads its own work over all threads.
        schedule.set_executor(SingleThreadedExecutor::new());
        schedule.add_systems(
            (
                (
                    begin,
                    layouts::put_up,
                    orders::obey,
                    works::carry_out,
                    nation::carry_out,
                    plans::follow,
                    operations::lead,
                    groups::keep,
                    fronts::hold,
                    ferry::run,
                    fight::chase,
                    arms::close_in,
                    mines::work,
                    timed("orders"),
                )
                    .chain(),
                (travel::navigate, arms::halt, timed("navigate")).chain(),
                (travel::advance, timed("move")).chain(),
                (ships::sail, timed("ships")).chain(),
                (airfield::survey, air::fly, para::drop, timed("air")).chain(),
                (separate, works::gates::hold_back, timed("push")).chain(),
                (
                    arms::hide,
                    sight::gather,
                    air::pick,
                    timed("sight"),
                    works::around(),
                    timed("works"),
                )
                    .chain(),
                (
                    arms::launch,
                    defence::watch,
                    fight::aim_and_fire,
                    arms::give_away,
                    defence::dodge,
                    orbital::run,
                    rounds::fly,
                    mines::trigger,
                    city::crumble,
                    arms::aftermath,
                    smoke::disperse,
                    timed("fight"),
                )
                    .chain(),
                (
                    nation::science::recover,
                    outcome::judge,
                    fight::bury,
                    transport::lift,
                    economy::bring_forth,
                    economy::produce,
                    work::carry,
                    work::plan,
                    convoy::drive,
                    pit::sink,
                    roofs,
                    timed("economy"),
                )
                    .chain(),
                (works::systems(), timed("trade")).chain(),
                (score::keep, timed("score")).chain(),
                (nation::systems(), timed("nation")).chain(),
                (vision::look, vision::scan, timed("vision")).chain(),
                (machine::think, base::think, base::attack, timed("machine")).chain(),
            )
                .chain(),
        );
        Self {
            world,
            schedule,
            pool,
            tick: 0,
            recorder: None,
        }
    }

    pub fn step(&mut self) {
        self.tick += 1;
        let Self {
            world,
            schedule,
            pool,
            ..
        } = self;
        pool.install(|| schedule.run(world));
        self.write_down();
    }

    /// Writes down everything from now on.
    pub fn record(&mut self, recorder: record::Recorder) {
        self.recorder = Some(recorder);
        self.write_down();
    }

    fn write_down(&mut self) {
        if let Some(mut recorder) = self.recorder.take() {
            recorder.state(self);
            self.recorder = Some(recorder);
        }
    }

    /// Runs `job` on the simulation's threads.
    pub fn install<R: Send>(&mut self, job: impl FnOnce(&mut World) -> R + Send) -> R {
        let world = &mut self.world;
        self.pool.install(|| job(world))
    }

    /// An order of whoever sits here, who can be anybody at another machine: only what is his own obeys.
    pub fn send_from(&mut self, seat: u8, command: Command) {
        if let Some(command) = claims::allowed(command, seat, &self.world) {
            self.send(command);
        }
    }

    /// An order from outside; the computer players put theirs into the inbox themselves.
    pub fn send(&mut self, command: Command) {
        if let Some(recorder) = &mut self.recorder {
            recorder.command(self.tick, &command);
        }
        self.world.resource_mut::<orders::Inbox>().0.push(command);
    }
}

/// Start of a tick: remembers where everything was.
fn begin(
    mut timing: ResMut<Timing>,
    (mut nav, mut sea_nav): (ResMut<Nav>, ResMut<Sea>),
    mut events: ResMut<Events>,
    mut present: ResMut<Present>,
    mut units: Query<(&Pos, &mut Prev, &mut Facing, &mut Height, &Unit)>,
) {
    use rayon::prelude::*;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let (sky, sea) = (AtomicBool::new(false), AtomicBool::new(false));
    timing.begin();
    nav.begin_tick();
    sea_nav.0.begin_tick();
    events.shots.clear();
    events.bursts.clear();
    events.deaths.clear();
    events.collapses.clear();
    events.dug.clear();
    events.flares.clear();
    for (at, mut prev, mut facing, mut height, unit) in units.contiguous_iter_mut().unwrap() {
        (
            at,
            prev.bypass_change_detection(),
            facing.bypass_change_detection(),
            height.bypass_change_detection(),
            unit,
        )
            .into_par_iter()
            .with_min_len(4096)
            .for_each(|(at, prev, facing, height, unit)| {
                prev.0 = at.0;
                facing.last_body = facing.body;
                facing.last_turret = facing.turret;
                height.last = height.now;
                if unit.kind.sails() {
                    sea.store(true, Relaxed);
                }
                if air::concerns(unit.kind, height.now) {
                    sky.store(true, Relaxed);
                }
            });
    }
    (present.sky, present.sea) = (sky.into_inner(), sea.into_inner());
}

/// Buildings that have been finished get their roofs.
fn roofs(mut land: ResMut<Land>, mut buildings: Query<&mut Building>) {
    for mut b in &mut buildings {
        if b.done && !b.roofed {
            b.roofed = true;
            land.roof(&b, true);
        }
    }
}

#[derive(Resource, Default)]
pub struct Solver(pub push::Push);

fn separate(
    nav: Res<Nav>,
    mut solver: ResMut<Solver>,
    mut stats: ResMut<Stats>,
    mut units: Query<(
        &Unit,
        &Height,
        &mut Pos,
        &Vel,
        &Radius,
        &mut Asleep,
        &mut Contact,
    )>,
) {
    let columns = units.contiguous_iter_mut().unwrap();
    for (unit, height, mut at, velocity, radius, mut asleep, mut contact) in columns {
        solver.0.step(
            &nav.map,
            push::Input {
                unit,
                height,
                at: at.bypass_change_detection(),
                velocity,
                radius,
                asleep: asleep.bypass_change_detection(),
                contact: contact.bypass_change_detection(),
                dt: units::DT,
            },
        );
    }
    stats.awake = solver.0.awake_count as u32;
}
