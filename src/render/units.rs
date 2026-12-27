//! Shows the state of the battle: units, wrecks, shots. Everything is worked out anew each frame from the two
//! newest ticks.

use super::colors;
use super::effects::{Effects, FIRE, SOOT};
use super::icons::{self, Heap, Icon, Icons, flag};
use super::launch::Launches;
use super::looks::{Look, Looks, is_animated};
use super::mass::{Builder, Copy, Lists, Mass, MassMaterial, Step, Tint, WAY, Way};
use super::models::{self, Model};
use super::orbital;
use super::puffs::{Puff, Puffs};
use super::rays::Able;
use super::rotors;
use super::signs::{self, Engineers};
use super::things::{self, Catalog, Scenery, Thing};
use super::upload::Uploads;
use super::veil::Veil;
use crate::game::camera::Rig;
use crate::game::select::Selection;
use crate::game::{Battle, PLAYER};
use crate::sim::OWNERS;
use crate::sim::rounds::RoundView;
use crate::sim::runner::{ORE, Runner, UnitView};
use crate::sim::units::{Domain, UnitKind};
use crate::sim::weapons::{Flight, SLOTS, Weapon};
use crate::sim::works::roads;
use bevy::math::{Vec3Swizzles, vec2, vec3};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use bevy::tasks::ComputeTaskPool;
use std::f32::consts::{PI, TAU};
use std::time::Instant;

/// Colours of the owners. Those after the eighth are as far as possible from each other and from all before them.
pub const COLORS: [Vec3; OWNERS] = [
    Vec3::new(0.05, 0.22, 0.85),
    Vec3::new(0.78, 0.05, 0.03),
    Vec3::new(0.05, 0.55, 0.12),
    Vec3::new(0.85, 0.50, 0.02),
    Vec3::new(0.42, 0.08, 0.65),
    Vec3::new(0.02, 0.55, 0.60),
    Vec3::new(0.75, 0.75, 0.75),
    Vec3::new(0.75, 0.12, 0.40),
    Vec3::new(0.06, 0.13, 0.06),
    Vec3::new(0.02, 0.01, 1.00),
    Vec3::new(0.40, 1.00, 0.01),
    Vec3::new(0.40, 0.25, 0.18),
    Vec3::new(0.25, 0.06, 0.13),
    Vec3::new(0.50, 0.40, 1.00),
    Vec3::new(1.00, 0.01, 1.00),
    Vec3::new(0.13, 1.00, 0.60),
    Vec3::new(1.00, 0.32, 0.32),
    Vec3::new(0.13, 0.03, 0.60),
    Vec3::new(0.01, 0.25, 0.01),
    Vec3::new(0.01, 0.13, 0.32),
    Vec3::new(1.00, 0.25, 1.00),
    Vec3::new(0.32, 0.32, 0.01),
    Vec3::new(0.32, 0.09, 0.01),
    Vec3::new(0.25, 0.18, 0.40),
    Vec3::new(0.50, 0.01, 0.25),
    Vec3::new(0.40, 0.60, 0.32),
    Vec3::new(1.00, 0.25, 0.01),
    Vec3::new(0.01, 0.32, 0.25),
    Vec3::new(0.85, 0.85, 0.32),
    Vec3::new(0.40, 0.01, 0.02),
    Vec3::new(0.32, 0.01, 1.00),
    Vec3::new(1.00, 0.50, 0.85),
    Vec3::new(1.00, 0.01, 0.18),
    Vec3::new(0.13, 0.40, 0.85),
    Vec3::new(0.25, 0.02, 0.32),
    Vec3::new(0.25, 0.72, 1.00),
    Vec3::new(0.40, 0.60, 0.01),
    Vec3::new(1.00, 0.01, 0.50),
    Vec3::new(0.50, 0.40, 0.50),
    Vec3::new(0.01, 0.85, 0.13),
    Vec3::new(0.25, 0.13, 1.00),
    Vec3::new(0.02, 0.09, 0.60),
    Vec3::new(0.13, 0.09, 0.40),
    Vec3::new(0.50, 0.13, 0.18),
    Vec3::new(0.18, 0.18, 0.01),
    Vec3::new(0.85, 0.85, 0.01),
    Vec3::new(0.60, 0.01, 1.00),
    Vec3::new(0.13, 0.13, 0.18),
    Vec3::new(0.18, 0.32, 0.40),
    Vec3::new(0.72, 0.40, 0.18),
    Vec3::new(0.60, 0.18, 1.00),
    Vec3::new(0.50, 0.18, 0.01),
    Vec3::new(1.00, 0.13, 0.18),
    Vec3::new(0.60, 0.25, 0.60),
    Vec3::new(0.01, 0.25, 0.50),
    Vec3::new(0.18, 0.40, 0.18),
    Vec3::new(0.40, 0.85, 0.25),
    Vec3::new(0.40, 0.09, 0.32),
    Vec3::new(0.01, 0.72, 0.40),
    Vec3::new(1.00, 0.60, 0.32),
    Vec3::new(0.25, 0.25, 0.85),
    Vec3::new(0.09, 0.09, 1.00),
    Vec3::new(0.60, 0.03, 0.13),
    Vec3::new(0.60, 0.60, 1.00),
];

/// The last level is a box, without a turret of its own and without animation.
pub const LEVELS: usize = 5;
const BOX: usize = LEVELS - 1;
/// Pixels below which a building gets its sign.
const BUILDING_FROM: f32 = 26.0;
/// A model of this many pixels, from its middle to its edge, is drawn at the level.
const LEVEL_PIXELS: [f32; LEVELS - 1] = [42.0, 15.0, 5.5, 3.2];
/// The level for something of this many pixels.
pub fn level(pixels: f32) -> usize {
    LEVEL_PIXELS.iter().position(|p| pixels > *p).unwrap_or(BOX)
}

/// From afar units are drawn larger than they are, so that one still sees them.
const LEAST_PIXELS: f32 = 2.6;

/// Frames of the soldier.
struct Clip {
    first: u32,
    count: u32,
    length: f32,
}

const CLIPS: [(&str, usize); 5] = [
    ("Idle", 8),
    ("Walk", 16),
    ("Aim", 6),
    ("Attack", 6),
    ("Death", 12),
];
const IDLE: Clip = Clip {
    first: 0,
    count: 8,
    length: 2.04,
};
const WALK: Clip = Clip {
    first: 8,
    count: 16,
    length: 1.04,
};
const AIM: Clip = Clip {
    first: 24,
    count: 6,
    length: 0.71,
};
/// Workers swing their tools with it.
const STRIKE: Clip = Clip {
    first: 30,
    count: 6,
    length: 1.1,
};
const DEATH: Clip = Clip {
    first: 36,
    count: 12,
    length: 1.04,
};

const SPIN: Clip = Clip {
    first: 0,
    count: rotors::FRAMES,
    length: rotors::TURN,
};

impl Clip {
    fn at(&self, seconds: f32) -> (u32, u32, f32) {
        let f = (seconds / self.length).rem_euclid(1.0) * self.count as f32;
        let a = f as u32 % self.count;
        (self.first + a, self.first + (a + 1) % self.count, f.fract())
    }

    fn once(&self, seconds: f32) -> (u32, u32, f32) {
        let last = self.count - 1;
        let f = (seconds / self.length * self.count as f32).min(last as f32);
        (
            self.first + f as u32,
            self.first + (f as u32 + 1).min(last),
            f.fract(),
        )
    }
}

/// Numbers of the models in `Mass`.
#[derive(Resource)]
pub struct Shapes {
    names: Vec<&'static str>,
    /// How each kind of unit is put together, and the levels of each model it names.
    looks: Vec<Look>,
    levels: Vec<[usize; LEVELS]>,
    rounds: [[usize; LEVELS]; ROUNDS.len()],
    space: [[usize; LEVELS]; orbital::MODELS.len()],
    /// What workers and trucks carry.
    cargo: usize,
    ring: usize,
    streak: usize,
    ball: usize,
    canopy: usize,
}

/// Models of what flies, and half their length in metres as drawn, larger than they are.
const ROUNDS: [(&str, f32); 9] = [
    ("Shell", 1.2),
    ("Rocket", 2.0),
    ("AA", 2.6),
    ("ATG", 1.8),
    ("AGM", 2.4),
    ("Cruise", 3.6),
    ("GBU", 2.0),
    ("Torpedo", 3.4),
    ("ICBM", 9.0),
];

fn round_model(weapon: Weapon) -> usize {
    use Weapon::*;
    match weapon {
        RocketPods | RocketArtillery | StrafeRockets => 1,
        AntiAir | Manpads | AirToAir => 2,
        AntiTank => 3,
        AirToGround | AntiRadar => 4,
        Cruise | AntiShip | StrikeDrone => 5,
        Bombs | GlideBomb => 6,
        Torpedo | DepthCharge => 7,
        Icbm => 8,
        _ => 0,
    }
}

/// Model of what this weapon sends off, and half its length; nothing for guns.
pub(super) fn round_name(weapon: Weapon) -> Option<(&'static str, f32)> {
    match round_model(weapon) {
        0 => None,
        i => Some(ROUNDS[i]),
    }
}

/// Colours of steel, oil, chips and ore.
const CARGO: [Vec3; 4] = [
    Vec3::new(0.42, 0.48, 0.55),
    Vec3::new(0.02, 0.02, 0.025),
    Vec3::new(0.05, 0.45, 0.16),
    Vec3::new(0.30, 0.15, 0.07),
];

/// Of a parachute, and half its width in metres.
const CANOPY: Vec3 = Vec3::new(0.86, 0.80, 0.61);
const CANOPY_SIZE: f32 = 2.8;

/// The model itself, three coarser ones and a box.
fn levels(name: &str, load: impl Fn(&str) -> Model) -> [Model; LEVELS] {
    let [model, a, b] = things::files(name, load);
    let (half, middle) = model.extent();
    let made = model.texture.is_some() || models::exists(&format!("{name}_lod2"));
    let c = if made {
        b.clone()
    } else {
        model.coarser(model.size() / 5.0)
    };
    let block = Model::block(half * 0.9, middle, Vec3::ONE, true);
    [model, a, b, c, block]
}

pub fn setup(
    mut commands: Commands,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut materials: ResMut<Assets<MassMaterial>>,
    mut images: ResMut<Assets<Image>>,
    veil: Res<Veil>,
    rays: Res<Able>,
) {
    let mut builder = Builder::default();
    let looks = Looks::new();
    // Coarser levels take a while, so all models are made at the same time.
    let made: Vec<[Model; LEVELS]> = ComputeTaskPool::get().scope(|scope| {
        for name in &looks.models {
            scope.spawn(async move {
                levels(name, |file| {
                    if is_animated(name) {
                        Model::load_animated(file, &CLIPS)
                    } else if !rotors::of(name).is_empty() {
                        rotors::load(file)
                    } else {
                        Model::load(file)
                    }
                })
            });
        }
        for (name, half) in ROUNDS {
            scope.spawn(async move {
                let by = half / (Model::load(name).size() * 0.5);
                levels(name, |file| {
                    let mut model = Model::load(file);
                    model.fit(by, Vec3::ZERO);
                    model
                })
            });
        }
        for model in orbital::MODELS {
            scope.spawn(async move { levels(model.name, Model::load) });
        }
    });
    let standing = things::load_all();
    let all = made.iter().flatten();
    let all = all.chain(standing.iter().flat_map(|m| &m.1));
    let pictures = things::pictures(all, &mut images);
    let catalog = things::add(&mut builder, &standing, &pictures);
    let first = looks.models.len() + ROUNDS.len();
    let mut models: Vec<[usize; LEVELS]> = made
        .iter()
        .enumerate()
        .map(|(n, levels)| {
            // What is shown between the camera and the land would throw its shadow on it.
            let shows = n < first || orbital::MODELS[n - first].shadow;
            std::array::from_fn(|i| {
                let near = i < 3 && shows;
                let model = builder.add(&levels[i], near, Way::Usual);
                if shows {
                    builder.trace(model);
                }
                model
            })
        })
        .collect();
    let rounds = models.split_off(looks.models.len());
    let space = std::array::from_fn(|i| rounds[ROUNDS.len() + i]);
    let rounds = std::array::from_fn(|i| rounds[i]);
    let ring = builder.add(&Model::ring(0.91, 1.0, 36), false, Way::Usual);
    let bolt = Model::block(vec3(0.5, 1.0, 1.0), vec3(0.5, 0.0, 0.0), Vec3::ONE, true);
    let streak = builder.add(&bolt, false, Way::Streak);
    let ball = builder.add(&Model::ball(6), false, Way::Usual);
    let mut canopy = Model::ball(6);
    for (p, _) in &mut canopy.frames[0] {
        p.y = p.y.max(0.0) * 0.6;
    }
    let canopy = builder.add(&canopy, true, Way::Usual);
    let crate_ = Model::block(Vec3::ONE, Vec3::ZERO, Vec3::ONE, true);
    let cargo = builder.add(&crate_, true, Way::Usual);
    let air = veil.buffer.clone();
    let mass = builder.finish(&mut buffers, &mut materials, &pictures, air, rays.0);
    commands.insert_resource(mass);
    commands.insert_resource(catalog);
    commands.insert_resource(Shapes {
        names: looks.models,
        looks: looks.looks,
        levels: models,
        rounds,
        space,
        cargo,
        ring,
        streak,
        ball,
        canopy,
    });
}

/// Finds out what units look like that a player has put together since the last picture.
pub fn learn(mut shapes: ResMut<Shapes>) {
    while let Some(kind) = UnitKind::at(shapes.looks.len()) {
        let mut looks = Looks {
            models: shapes.names.clone(),
            looks: Vec::new(),
        };
        let look = looks.put_together(kind.def());
        assert!(
            looks.models.len() == shapes.names.len(),
            "a model is missing"
        );
        shapes.looks.push(look);
    }
}

/// Things that are over for the simulation but still to be seen.
#[derive(Resource, Default)]
pub struct Traces {
    shots: Vec<Trace>,
    wrecks: Vec<Wreck>,
    effects: Effects,
    launches: Launches,
    /// Where each round with a trail was in the last picture, by its number, and how far it had come since its last
    /// cloud; then the same for this picture.
    flown: [HashMap<u32, (Vec3, f32)>; 2],
    /// Where each satellite was in the last picture.
    sats: HashMap<u32, Vec3>,
    motion: Motion,
    /// Tick and share of the last picture.
    shown: (u32, f32),
}

impl Traces {
    /// Ticks that have gone by since the last picture. Whatever moves has gone on by as many of its last steps.
    fn since(&mut self, tick: u32, share: f32) -> f32 {
        let before = std::mem::replace(&mut self.shown, (tick, share));
        let ticks = (i64::from(tick) - i64::from(before.0)) as f32 + share - before.1;
        ticks.clamp(0.0, 8.0)
    }
}

/// What moves the parts of units: how far each has driven, and when each of its weapons has fired.
#[derive(Default)]
struct Motion {
    tick: u32,
    /// Seconds by the clock of the game.
    clock: f32,
    /// By the index of the entity.
    units: Vec<Move>,
}

#[derive(Clone, Copy)]
struct Move {
    /// Metres until the last tick and the one before.
    way: f32,
    last: f32,
    shots: [f32; SLOTS],
}

impl Move {
    const NONE: Self = Self {
        way: 0.0,
        last: 0.0,
        shots: [f32::MIN; SLOTS],
    };
}

/// Farther away nobody sees a wheel turn.
const MOVES_WITHIN: f32 = 700.0;
/// Seconds for which a rotary gun goes on turning after a shot.
const RUNS_ON: f32 = 1.2;

impl Motion {
    fn of(&mut self, id: Entity) -> &mut Move {
        let i = id.index_u32() as usize;
        if i >= self.units.len() {
            self.units.resize(i + 256, Move::NONE);
        }
        &mut self.units[i]
    }

    fn drive(&mut self, tick: u32, units: &[UnitView], eye: Vec3) {
        if tick == self.tick {
            return;
        }
        self.tick = tick;
        let eye = eye.xz();
        for unit in units {
            if unit.at.distance_squared(eye) > MOVES_WITHIN * MOVES_WITHIN {
                continue;
            }
            let step = (unit.at - unit.last).dot(Vec2::from_angle(unit.facing.body));
            let own = self.of(unit.id);
            let whole = (own.way / WAY).floor() * WAY;
            own.last = own.way - whole;
            own.way = own.last + step;
        }
    }

    /// Lets the parts of a body or of the turret in this slot stand as they do now. `flies` lets propellers run.
    fn pose(&self, copy: Copy, id: Entity, slot: Option<usize>, share: f32, flies: bool) -> Copy {
        let own = self.units.get(id.index_u32() as usize);
        let own = own.unwrap_or(&Move::NONE);
        let shot = match slot {
            Some(slot) => own.shots[slot],
            None => own.shots.into_iter().fold(f32::MIN, f32::max),
        };
        let age = self.clock - shot;
        let spin = if flies {
            1.0
        } else if age < RUNS_ON {
            self.clock
        } else {
            0.0
        };
        let way = own.last + (own.way - own.last) * share;
        copy.moved(way, Some(age), spin)
    }
}

struct Trace {
    from: Vec3,
    to: Vec3,
    age: f32,
    weapon: Weapon,
}

struct Wreck {
    at: Vec3,
    /// Above the ground, from where it falls.
    height: f32,
    yaw: f32,
    kind: UnitKind,
    owner: u8,
    age: f32,
}

const MOST_TRACES: usize = 12_000;
const MOST_WRECKS: usize = 12_000;
/// Seconds a wreck stays, and a shell flies per metre.
const WRECK_STAYS: f32 = 25.0;
const BOLT_SPEED: f32 = 900.0;

/// What the camera sees.
pub struct Eye {
    at: Vec3,
    clip: Mat4,
    /// Pixels one metre covers in one metre distance.
    focal: f32,
    /// Of the picture, in pixels.
    size: Vec2,
}

impl Eye {
    /// One that looks at nothing, for tests.
    #[cfg(test)]
    pub fn above(at: Vec3) -> Self {
        Self {
            at,
            clip: Mat4::IDENTITY,
            focal: 1000.0,
            size: Vec2::splat(1000.0),
        }
    }

    /// Pixels a ball of this radius covers from its middle to its edge, if it is in the picture or close to it.
    pub fn pixels(&self, at: Vec3, radius: f32) -> Option<f32> {
        let p = self.clip * at.extend(1.0);
        // Something just outside may still throw its shadow into the picture.
        let edge = p.w.abs() * 1.06 + radius * 2.0 + 12.0;
        if p.w < -radius - 12.0 || p.x.abs() > edge || p.y.abs() > edge {
            return None;
        }
        Some(radius * self.focal / at.distance(self.at).max(0.5))
    }

    /// Metres that one pixel covers there.
    pub fn grain(&self, at: Vec3) -> f32 {
        at.distance(self.at).max(0.5) / self.focal
    }

    /// Of the camera.
    pub fn place(&self) -> Vec3 {
        self.at
    }

    /// The way that is up in the picture.
    pub fn up(&self) -> Vec3 {
        self.clip.row(1).truncate().normalize_or(Vec3::Y)
    }

    /// Where it is in the picture, in pixels from the upper left corner.
    pub fn spot(&self, at: Vec3) -> Option<Vec2> {
        let p = self.clip * at.extend(1.0);
        if p.w <= 0.1 {
            return None;
        }
        let share = vec2(p.x / p.w, -p.y / p.w) * 0.5 + 0.5;
        let margin = 0.03;
        if share.min_element() < -margin || share.max_element() > 1.0 + margin {
            return None;
        }
        Some(share * self.size)
    }
}

pub fn draw(
    time: Res<Time>,
    runner: Res<Runner>,
    shapes: Res<Shapes>,
    mut battle: ResMut<Battle>,
    (selection, engineers): (Res<Selection>, Res<Engineers>),
    (catalog, scenery, standing, places): (
        Res<Catalog>,
        Res<Scenery>,
        Query<(&Thing, &Transform, Option<&ChildOf>)>,
        Query<&Transform>,
    ),
    space: Res<crate::game::orbital::Space>,
    camera: Single<(&Camera, &GlobalTransform, &Projection), With<Rig>>,
    mut mass: ResMut<Mass>,
    mut puffs: ResMut<Puffs>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut signs: ResMut<Icons>,
    mut traces: ResMut<Traces>,
    mut uploads: ResMut<Uploads>,
    mut commands: Commands,
    mut visibility: Query<&mut Visibility>,
) {
    let begun = Instant::now();
    let (camera, place, projection) = *camera;
    let Projection::Perspective(lens) = projection else {
        return;
    };
    let size = camera
        .physical_viewport_size()
        .map_or(vec2(1920.0, 1080.0), |s| s.as_vec2());
    let eye = Eye {
        at: place.translation(),
        clip: camera.clip_from_view() * place.to_matrix().inverse(),
        focal: size.y * 0.5 / (lens.fov * 0.5).tan(),
        size,
    };
    let battle = &mut *battle;
    traces.effects.list.clear();
    remember(battle, &mut traces, &shapes, &eye);
    let now = time.elapsed_secs();
    // Explosions and trails go with the clock of the game.
    let dt = if runner.is_paused() {
        0.0
    } else {
        time.delta_secs() * runner.speed()
    };
    traces.wrecks.retain_mut(|w| {
        w.age += dt;
        w.age < WRECK_STAYS
    });
    traces.motion.clock += dt;
    let state = &battle.snapshot;
    traces.motion.drive(state.tick, &state.units, eye.at);
    let since = traces.since(state.tick, battle.share);
    let (wrecks, motion) = (&traces.wrecks, &traces.motion);
    let terrain = &*battle.terrain;
    let map = battle.snapshot.map.as_deref();
    let share = battle.share;
    let units = &battle.snapshot.units;
    let friends = battle.snapshot.relations.friends[PLAYER as usize];

    let (shapes, eye_ref, empty) = (&*shapes, &eye, mass.lists());
    let (empty, chosen, engineers) = (&empty, &selection.units, &*engineers);
    let follows = mass.follows;
    let (catalog, groups) = (&*catalog, scenery.0.values().collect::<Vec<_>>());
    let made: Vec<(Lists, Heap, Vec<Puff>)> = ComputeTaskPool::get().scope(|scope| {
        for chunk in groups.chunks(24) {
            scope.spawn(async move {
                let mut lists = empty.clone();
                for group in chunk {
                    group.show(catalog, eye_ref, &mut lists);
                }
                (lists, Heap::default(), Vec::new())
            });
        }
        for chunk in wrecks.chunks(1024) {
            scope.spawn(async move {
                let (mut lists, mut soft) = (empty.clone(), Vec::new());
                for wreck in chunk {
                    show_wreck(wreck, dt, shapes, eye_ref, &mut lists, &mut soft);
                }
                (lists, Heap::default(), soft)
            });
        }
        for chunk in units.chunks(2048) {
            scope.spawn(async move {
                let mut lists = empty.clone();
                let mut heap = Heap::default();
                for unit in chunk {
                    let flat = unit.last + (unit.at - unit.last) * share;
                    if (unit.seen.eyes | unit.seen.found) & friends == 0 {
                        continue;
                    }
                    let h = &unit.height;
                    let height = h.last + (h.now - h.last) * share;
                    let def = unit.unit.kind.def();
                    let ground = |flat: Vec2| {
                        if def.domain == Domain::Land {
                            roads::footing(terrain, map, flat)
                        } else {
                            terrain.top(flat)
                        }
                    };
                    let at = vec3(flat.x, ground(flat) + height, flat.y);
                    let look = &shapes.looks[unit.unit.kind.index()];
                    let Some(pixels) = eye_ref.pixels(at, look.size) else {
                        continue;
                    };
                    // Radar and sonar tell where something is, not what it looks like.
                    let blip = unit.seen.eyes & friends == 0;
                    let picked = !chosen.is_empty() && chosen.contains(&unit.id);
                    let color = colors::of(unit.unit.owner as usize);
                    // People are thin and get lost before a vehicle of the same size does.
                    let falls = look.person && height > 0.0;
                    let (wide, from) = if falls {
                        (2.0 * CANOPY_SIZE, 10.0)
                    } else if look.person {
                        (2.0, 20.0)
                    } else {
                        (def.radius * 2.0, 16.0)
                    };
                    let wide = wide * pixels / look.size;
                    if blip || wide < from {
                        if let Some(spot) = eye_ref.spot(at) {
                            let (glyph, shape) = icons::sign(unit.unit.kind);
                            let flags = if picked { flag::PICKED } else { 0 }
                                | if unit.aims { flag::FIRES } else { 0 }
                                | if blip { flag::BLIP } else { 0 };
                            let size = icons::diameter(wide, from, icons::UNIT_PIXELS);
                            let icon = Icon::new(spot, size, glyph, shape, color, flags);
                            heap.add(icon, flat, look.size / pixels);
                        }
                        continue;
                    }
                    let level = LEVEL_PIXELS.iter().position(|p| pixels > *p).unwrap_or(BOX);
                    let size = (LEAST_PIXELS / pixels).clamp(1.0, 12.0);
                    let tint = Tint::new(
                        if picked {
                            color.lerp(Vec3::ONE, 0.04)
                        } else {
                            color
                        },
                        0.0,
                    );
                    let f = &unit.facing;
                    let body = blend(f.last_body, f.body, share);
                    // How far it has come and turned since the last picture.
                    let (went, turned) = if follows {
                        let way = (unit.at - unit.last) * since;
                        let rise = ground(flat) - ground(flat - way) + (h.now - h.last) * since;
                        let turned = blend(0.0, f.body - f.last_body, since);
                        (vec3(way.x, rise, way.y), turned)
                    } else {
                        (Vec3::ZERO, 0.0)
                    };
                    let step = if follows {
                        Step::new(went, turned)
                    } else {
                        Step::default()
                    };
                    let copy = Copy::new(at, body, size, tint);
                    let model = shapes.levels[look.body];
                    if falls {
                        let place = at + Vec3::Y * 5.5 * size;
                        let canopy = CANOPY_SIZE * size;
                        let canopy = Copy::new(place, body, canopy, Tint::new(CANOPY, 0.0));
                        lists.moving(shapes.canopy, canopy, step);
                    }
                    if level == BOX {
                        lists.moving(model[level], copy, step);
                    } else if look.person {
                        let phase = (unit.id.index_u32() % 97) as f32 * 0.13;
                        let (a, b, mix) = if falls {
                            IDLE.at(now + phase)
                        } else if unit.moving {
                            WALK.at(now * 1.5 + phase)
                        } else if unit.aims && unit.unit.kind == UnitKind::WORKER {
                            STRIKE.at(now + phase)
                        } else if unit.aims {
                            AIM.at(now + phase)
                        } else {
                            IDLE.at(now + phase)
                        };
                        lists.moving(model[level], copy.posed(a, b, mix), step);
                    } else {
                        let normal = if def.domain == Domain::Air {
                            leaning(body, unit.air.tilt(share))
                        } else if pixels > 3.0 && def.domain == Domain::Land {
                            terrain.normal(flat)
                        } else {
                            Vec3::Y
                        };
                        let mut copy = copy.leaning(normal);
                        let flies = def.domain == Domain::Air && unit.height.now > 0.3;
                        if !look.rotors {
                            copy = motion.pose(copy, unit.id, None, share, flies);
                        } else if flies {
                            let (a, b, mix) = SPIN.at(now + unit.id.index_u32() as f32 * 0.03);
                            copy = copy.posed(a, b, mix);
                        }
                        lists.moving(model[level], copy, step);
                        for (slot, mount) in look.mounts.iter().enumerate() {
                            let Some(mount) = mount else { continue };
                            let seat = on(normal, body, mount.seat) * size;
                            let yaw = blend(f.last_turret, f.turret, share);
                            let turret = Copy::new(at + seat, yaw, size, tint).leaning(normal);
                            let turret = motion.pose(turret, unit.id, Some(slot), share, false);
                            let step = if follows {
                                let before = on(normal, body - turned, mount.seat) * size;
                                let turned = blend(0.0, f.turret - f.last_turret, since);
                                Step::new(went + seat - before, turned)
                            } else {
                                step
                            };
                            lists.moving(shapes.levels[mount.model][level], turret, step);
                        }
                    }
                    if unit.cargo > 0 && level < BOX {
                        let (seat, half) = if !look.person {
                            (vec3(-1.7, 2.2, 0.0), 1.05)
                        } else {
                            (vec3(-0.32, 1.2, 0.0), 0.24)
                        };
                        let color = CARGO[unit.cargo.min(ORE) as usize - 1];
                        let place = at + on(Vec3::Y, body, seat) * size;
                        let cargo = Copy::new(place, body, half * size, Tint::new(color, 0.0));
                        lists.moving(shapes.cargo, cargo, step);
                    }
                    if picked {
                        let left = f32::from(unit.health) / 255.0;
                        let shade = vec3(1.0 - left, left, 0.05).lerp(Vec3::ONE, 0.1);
                        let radius = (def.radius * 1.25 + 0.4) * size;
                        let ring = Copy::new(
                            at + Vec3::Y * 0.15 * size,
                            0.0,
                            radius,
                            Tint::new(shade, 0.12),
                        );
                        lists.moving(shapes.ring, ring.leaning(terrain.normal(flat)), step);
                    }
                    let above = at + Vec3::Y * (look.size * 1.1 + 0.6);
                    if unit.unit.owner == PLAYER
                        && pixels > signs::FROM_PIXELS
                        && let Some(spot) = eye_ref.spot(above)
                    {
                        signs::show(unit, engineers, spot - Vec2::Y * 13.0, &mut heap);
                    }
                    if (picked || unit.health < 255 && pixels > 9.0)
                        && let Some(spot) = eye_ref.spot(above)
                    {
                        let wide = (pixels * 1.5).clamp(12.0, 60.0);
                        let left = f32::from(unit.health) / 255.0;
                        heap.icons.push(Icon::bar(spot, wide, left));
                    }
                }
                (lists, heap, Vec::new())
            });
        }
    });
    let (mut parts, mut heaps) = (Vec::new(), Vec::new());
    for (lists, heap, soft) in made {
        parts.push(lists);
        heaps.push(heap);
        traces.effects.list.extend(soft);
    }
    let mut under = Vec::new();
    let mut over = Vec::new();
    building_signs(battle, &selection, &eye, &mut under, &mut over);
    let mut extra = mass.lists();
    for (thing, place, above) in &standing {
        let place = match above.map(|a| places.get(a.parent())) {
            Some(Ok(above)) => *above * *place,
            _ => *place,
        };
        things::show(thing, &place, catalog, &eye, &mut extra);
    }
    let seen = |p: Vec2| battle.snapshot.fog.sees(p);
    let rounds = battle.snapshot.rounds.iter();
    // An ICBM is seen by everybody, and so are rockets, which `launches` draws.
    let shown =
        |r: &&RoundView| friends >> r.owner & 1 != 0 || r.weapon == Weapon::Icbm || seen(r.at.xz());
    let rounds = rounds.filter(|r| r.weapon != Weapon::SpaceRocket);
    let sky = orbital::Parts {
        models: &shapes.space,
        streak: shapes.streak,
    };
    let Traces {
        effects,
        launches,
        sats,
        ..
    } = &mut *traces;
    let chosen = (space.chosen, sats);
    sky.show(battle, now, chosen, &eye, &mut extra, effects, &mut over);
    let times = (dt, now);
    launches.show(battle, &sky, times, &eye, &mut extra, effects, &mut over);
    traces.flown.swap(0, 1);
    traces.flown[1].clear();
    for round in rounds.filter(shown) {
        let shares = (share, since);
        show_round(round, shares, shapes, &eye, &mut traces, &mut extra);
    }
    let mines = battle.snapshot.arms.mines.iter();
    for mine in mines.filter(|m| m.known & friends != 0) {
        let at = vec3(mine.at.x, terrain.height(mine.at), mine.at.y);
        if let Some(pixels) = eye.pixels(at, 0.55).filter(|p| *p > 0.25) {
            let size = 0.55 * (1.8 / pixels).clamp(1.0, 4.0);
            let tint = Tint::new(colors::of(mine.owner as usize) * 0.6, 0.0);
            extra[shapes.ball].push(Copy::new(at, 0.0, size, tint));
        }
    }
    traces
        .effects
        .show(dt, now, &battle.snapshot, terrain, &eye);
    show_traces(&mut traces, dt, &eye);
    puffs.show(&traces.effects.list, &eye, &mut uploads, &mut visibility);
    parts.push(extra);
    let unseen = things::unseen(&scenery, catalog, &eye, &mass);
    mass.show(
        &parts,
        &unseen,
        &mut commands,
        &mut meshes,
        &mut uploads,
        &mut visibility,
    );
    signs.show(&under, heaps, &over, &mut uploads, &mut visibility);
    mass.took = begun.elapsed().as_secs_f32() * 1000.0;
}

/// Signs of buildings far away and bars over those that are damaged or selected.
fn building_signs(
    battle: &Battle,
    selection: &Selection,
    eye: &Eye,
    under: &mut Vec<Icon>,
    over: &mut Vec<Icon>,
) {
    let friends = battle.snapshot.relations.friends[PLAYER as usize];
    for (id, b, health) in &battle.snapshot.buildings {
        if b.noticed & friends == 0 || b.kind.is_wall() {
            continue;
        }
        let half = b.kind.def().half.min_element();
        let at = b.at.extend(battle.terrain.top(b.at)).xzy();
        let Some(pixels) = eye.pixels(at, half) else {
            continue;
        };
        let picked = selection.building == Some(*id);
        if pixels * 2.0 < BUILDING_FROM {
            let Some(spot) = eye.spot(at) else { continue };
            let flags =
                if picked { flag::PICKED } else { 0 } | if b.done { 0 } else { flag::UNFINISHED };
            let size = icons::diameter(pixels * 2.0, BUILDING_FROM, icons::BUILDING_PIXELS);
            let glyph = icons::building_sign(b.kind);
            let color = colors::of(b.owner as usize);
            under.push(Icon::new(
                spot,
                size,
                glyph,
                icons::Shape::Square,
                color,
                flags,
            ));
        } else if picked || b.done && *health < 0.995 {
            let above = at + Vec3::Y * 14.0;
            if let Some(spot) = eye.spot(above) {
                over.push(Icon::bar(spot, (pixels * 1.4).clamp(24.0, 110.0), *health));
            }
        }
    }
}

/// Between two angles the short way round.
fn blend(from: f32, to: f32, share: f32) -> f32 {
    from + ((to - from + PI).rem_euclid(TAU) - PI) * share
}

/// The upward direction of a body that leans to its right and lifts its nose.
fn leaning(yaw: f32, tilt: Vec2) -> Vec3 {
    let (s, c) = yaw.sin_cos();
    let (ahead, right) = (vec3(c, 0.0, s), vec3(-s, 0.0, c));
    let up = Quat::from_axis_angle(right, tilt.y) * Vec3::Y;
    Quat::from_axis_angle(ahead, tilt.x) * up
}

/// A place on a body that stands on ground with this normal.
fn on(normal: Vec3, yaw: f32, local: Vec3) -> Vec3 {
    let ahead = vec3(yaw.cos(), 0.0, yaw.sin());
    let x = (ahead - normal * ahead.dot(normal)).normalize();
    x * local.x + normal * local.y + x.cross(normal) * local.z
}

/// Takes over what has happened in the last tick.
fn remember(battle: &mut Battle, traces: &mut Traces, shapes: &Shapes, eye: &Eye) {
    let terrain = &*battle.terrain;
    let effects = &mut traces.effects;
    effects.remember(&mut battle.happened, &battle.snapshot, terrain, eye);
    let ground = |p: Vec2| vec3(p.x, terrain.height(p), p.y);
    let friends = battle.snapshot.relations.friends[PLAYER as usize];
    for shot in battle.happened.shots.drain(..) {
        if let (Some(id), Some(_)) = (shot.by, shot.kind) {
            let now = traces.motion.clock;
            traces.motion.of(id).shots[usize::from(shot.slot) % 4] = now;
        }
        let visible = |p: Vec3| battle.snapshot.fog.sees(p.xz());
        if traces.shots.len() >= MOST_TRACES
            || !(friends >> shot.owner & 1 != 0 || visible(shot.from) || visible(shot.to))
        {
            continue;
        }
        let yaw = (shot.to - shot.from).xz().to_angle();
        let look = shot.kind.map(|k| &shapes.looks[k.index()]);
        let from = match look {
            Some(look) => {
                let muzzle = look.mounts[shot.slot as usize]
                    .map_or(vec3(0.8, 0.0, 0.0), |m| m.muzzle.with_y(0.0));
                shot.from + on(Vec3::Y, yaw, muzzle)
            }
            None => shot.from,
        };
        // Rounds are drawn themselves; of their launch only the flash.
        let flies = shot.weapon.def().flight != Flight::Instant;
        // A large gun drives smoke out of its barrel.
        if shot.weapon.def().damage >= 20.0 && eye.pixels(from, 1.0).is_some_and(|p| p > 3.0) {
            let ahead = vec3(yaw.cos(), 0.1, yaw.sin());
            for i in 0..2 {
                let place = from + ahead * (0.8 + i as f32 * 1.4);
                traces.effects.smoke(place, 1.1, 2.4, SOOT * 7.0, 0.35);
            }
        }
        traces.shots.push(Trace {
            from,
            to: if flies { from } else { shot.to },
            age: 0.0,
            weapon: shot.weapon,
        });
    }
    let overflow = (traces.wrecks.len() + battle.happened.deaths.len()).saturating_sub(MOST_WRECKS);
    traces.wrecks.drain(..overflow.min(traces.wrecks.len()));
    for death in battle.happened.deaths.drain(..) {
        if !battle.snapshot.fog.sees(death.at) {
            continue;
        }
        let afloat = death.kind.sails();
        let at = if afloat {
            death.at.extend(terrain.top(death.at)).xzy()
        } else {
            ground(death.at)
        };
        if !death.kind.is_person() {
            let size = shapes.looks[death.kind.index()].size * 1.2;
            let middle = at + Vec3::Y * (death.height + 1.5);
            let near = eye.pixels(middle, size).is_some_and(|p| p > 6.0);
            traces
                .effects
                .explode(middle, size, near, death.height < 2.0 && !afloat);
            if afloat && death.height < 5.0 {
                traces.effects.splash(at, size * 0.7);
            }
        }
        traces.wrecks.push(Wreck {
            at,
            height: death.height.max(0.0),
            yaw: death.yaw,
            kind: death.kind,
            owner: death.owner,
            age: 0.0,
        });
    }
}

impl Traces {
    pub fn smoke(&mut self, at: Vec3, lasts: f32, size: f32, cover: f32) {
        self.effects.smoke(at, lasts, size, SOOT * 2.5, cover);
    }
}

/// A round on its way, with its trail of smoke.
fn show_round(
    round: &RoundView,
    (share, since): (f32, f32),
    shapes: &Shapes,
    eye: &Eye,
    traces: &mut Traces,
    lists: &mut Lists,
) {
    let at = round.last.lerp(round.at, share);
    let k = round_model(round.weapon);
    let half = ROUNDS[k].1;
    let burns = matches!(
        round.weapon.def().flight,
        Flight::Missile | Flight::Ballistic
    ) || matches!(k, 1 | 7);
    if burns {
        traces.flown[1].insert(round.number, (at, 0.0));
    }
    let Some(pixels) = eye.pixels(at, half) else {
        return;
    };
    let level = LEVEL_PIXELS.iter().position(|p| pixels > *p).unwrap_or(BOX);
    let way = (round.at - round.last).normalize_or(Vec3::X);
    let flat = way.xz().normalize_or(Vec2::X);
    let rise = way.y.clamp(-0.995, 0.995);
    let up = vec3(-flat.x * rise, (1.0 - rise * rise).sqrt(), -flat.y * rise);
    let size = (1.6 / pixels).clamp(1.0, 6.0);
    let glow = if level == BOX { 0.35 } else { 0.0 };
    let tint = Tint::new(colors::of(round.owner as usize), glow);
    let copy = Copy::new(at, flat.to_angle(), size, tint).leaning(up);
    let step = Step::new((round.at - round.last) * since, 0.0);
    lists.moving(shapes.rounds[k][level], copy, step);
    if burns && pixels > 0.25 {
        // Several ticks may have passed since then. A number of an earlier match is far off.
        let most = round.last.distance(round.at) * 20.0;
        let from = traces.flown[0].get(&round.number).copied();
        let from = from.filter(|from| from.0.distance(at) <= most);
        let from = from.unwrap_or((round.last, 0.0));
        let since = traces.effects.trail(at, from, way, round.weapon, half);
        traces.flown[1].insert(round.number, (at, since));
    }
}

fn show_traces(traces: &mut Traces, dt: f32, eye: &Eye) {
    let soft = &mut traces.effects.list;
    traces.shots.retain_mut(|t| {
        let way = t.to - t.from;
        let distance = way.length();
        let done = t.age * BOLT_SPEED;
        let damage = t.weapon.def().damage;
        let (length, thick): (f32, f32) = match damage {
            d if d < 10.0 => (9.0, 0.035),
            d if d < 20.0 => (15.0, 0.08),
            _ => (20.0, 0.14),
        };
        if done < distance {
            let head = t.from + way * (done / distance);
            if let Some(pixels) = eye.pixels(head, 1.0) {
                let half = f32::max(thick * 1.3, 1.1 / pixels.max(0.01)).min(1.6);
                // It grows out of the barrel.
                let tail = head - way * (length.min(done.max(1.0)) / distance);
                soft.push(Puff::streak(tail, head, half, FIRE, 0.95, 16.0));
            }
        }
        if t.age < 0.07 && eye.pixels(t.from, 0.5).is_some_and(|p| p > 1.0) {
            let size = thick * 6.0 * (1.0 - t.age / 0.09);
            let ball = Puff::new(t.from, size * 1.5, FIRE, 1.0, 20.0, t.from.x + t.age * 40.0);
            soft.push(ball.burning());
            if distance > 0.0 {
                // A tongue of fire out of the barrel.
                let tip = t.from + way * (size * 5.0 / distance);
                soft.push(Puff::streak(tip, t.from, size * 0.8, FIRE, 1.0, 20.0));
            }
        }
        let landed = t.age - distance / BOLT_SPEED;
        if landed > 0.0
            && damage > 8.0
            && distance > 0.0
            && eye.pixels(t.to, 1.0).is_some_and(|p| p > 0.6)
        {
            let grown = thick * (10.0 + landed * 40.0);
            let left = 1.0 - landed / 0.35;
            let (color, light) = if landed < 0.06 {
                (FIRE, 14.0)
            } else {
                (SOOT * 3.0, 0.0)
            };
            let puff = Puff::new(t.to, grown, color, left * 0.8, light, t.to.x);
            soft.push(puff.worn(1.0 - left));
        }
        t.age += dt;
        landed < 0.35
    });
}

impl Wreck {
    /// How far above the ground it is at this age: ships go down where they are, and what was in the air falls.
    fn rise(&self, size: f32, age: f32) -> f32 {
        let sunk = if self.kind.sails() {
            (age / 9.0).powi(2) * size
        } else {
            ((age - WRECK_STAYS + 5.0) / 5.0).max(0.0) * size
        };
        (self.height - 4.9 * age * age).max(0.0) - sunk
    }
}

/// `dt` is the time since the last picture.
fn show_wreck(
    w: &Wreck,
    dt: f32,
    shapes: &Shapes,
    eye: &Eye,
    lists: &mut Lists,
    soft: &mut Vec<Puff>,
) {
    let look = &shapes.looks[w.kind.index()];
    let model = shapes.levels[look.body];
    if let Some(pixels) = eye.pixels(w.at, look.size) {
        let level = LEVEL_PIXELS
            .iter()
            .position(|p| pixels > *p)
            .unwrap_or(LEVELS - 1);
        let rise = w.rise(look.size, w.age);
        let at = w.at + Vec3::Y * rise;
        let before = w.rise(look.size, (w.age - dt).max(0.0));
        let step = Step::new(Vec3::Y * (rise - before), 0.0);
        if w.kind.is_person() {
            if level == BOX {
                return;
            }
            let (a, b, mix) = DEATH.once(w.age);
            let tint = Tint::new(colors::of(w.owner as usize) * 0.4, 0.0);
            let copy = Copy::new(at, w.yaw, 1.0, tint).posed(a, b, mix);
            lists.moving(model[level], copy, step);
        } else {
            let copy = Copy::new(at, w.yaw, 1.0, Tint::BURNT);
            lists.moving(model[level], copy, step);
            // Over every third a column of smoke, thinner with time.
            let puffs = if w.at.x.to_bits().is_multiple_of(3) && pixels > 2.0 {
                12
            } else {
                0
            };
            // Under it the fire that it comes from.
            if puffs > 0 && w.age < WRECK_STAYS * 0.6 && at.y >= w.at.y - look.size * 0.3 {
                let flicker = 0.8 + 0.2 * (w.age * 11.0 + w.yaw).sin();
                let size = look.size * 0.42 * flicker;
                let place = at + Vec3::Y * look.size * 0.45;
                soft.push(Puff::new(place, size, FIRE, 0.7, 9.0, w.age * 1.7).burning());
            }
            for i in 0..puffs {
                let t = (w.age * 0.22 + i as f32 / puffs as f32).fract();
                let lasts = if w.kind.sails() { 14.0 } else { WRECK_STAYS };
                let fade = (1.0 - w.age / lasts).max(0.0);
                let drift = vec3(t * 5.0, 1.5 + t * 16.0, (i as f32 * 2.4).sin() * t * 1.5);
                let size = look.size * (0.30 + t * 0.85);
                let cover = (1.0 - t) * (t * 8.0).min(1.0) * fade * 0.75;
                let turn = i as f32 * 1.9 + w.yaw + t;
                let from = at.with_y(at.y.max(w.at.y - look.size));
                soft.push(Puff::new(from + drift, size, SOOT, cover, 0.0, turn).worn(t * 0.8));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picture goes on by the clock, whether a tick comes early, late or not at all.
    #[test]
    fn ticks_since_the_last_picture() {
        let mut traces = Traces {
            shown: (10, 0.5),
            ..default()
        };
        assert_eq!(traces.since(10, 0.75), 0.25);
        assert_eq!(traces.since(10, 0.75), 0.0);
        assert_eq!(traces.since(11, -0.25), 0.0);
        assert_eq!(traces.since(13, 0.25), 2.5);
        // Another match has begun.
        assert_eq!(traces.since(1, 0.0), 0.0);
    }
}
