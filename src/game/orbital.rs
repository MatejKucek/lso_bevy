//! Launch pads and satellites (`OrbitalPanelController.cs`): their sheet (K), what the mouse aims for them, their
//! lines and circles on the land and on the map in the corner, and their news.

use super::alerts::Alerts;
use super::camera::Rig;
use super::select::{ATTACK, MOVE, Pings, Pointer, Selection, WORK};
use super::ui::{
    self, Button, DIM, FAINT, LIVELY, Press, TEXT, Taps, Tip, WARM, button, card, text,
};
use super::{Battle, PLAYER};
use crate::render::colors;
use crate::render::launch::Launches;
use crate::render::orbital::sign_place;
use crate::sim::buildings::BuildingKind;
use crate::sim::orbital::{
    AWAY, EVERYBODY, Job, News, PASS, Pad, Payload, Phase, SHORTEST, SPOT, Sat, SatKind, Task,
    line, seconds, suits, uplinks,
};
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, Snapshot};
use crate::sim::terrain::Terrain;
use crate::sim::weapons::Weapon;
use bevy::math::vec3;
use bevy::prelude::*;
use std::f32::consts::TAU;

/// What the next click or drag on the land is for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Aim {
    /// The line of the satellite on this pad, and of one that is in orbit.
    Launch(Entity),
    Track(u32),
    /// A satellite for the rocket on this pad, or for this hunter.
    LaunchAt(Entity),
    Attack(u32),
    Burn(u32),
    Strike(u32),
}

/// Lists on the sheet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Pads,
    Own,
    Others,
}

/// Lines each list has room for.
const ROOM: [usize; 3] = [4, 8, 6];

/// The buttons of the sheet. Numbers are those of the line in its list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Open,
    Build(Payload),
    Launch(usize),
    Cancel(usize),
    Own(usize),
    Use(usize),
    Track(usize),
    Auto(usize),
    Other(usize),
    More(Part),
}

#[derive(Resource, Default)]
pub struct Space {
    pub open: bool,
    /// Which lines each list shows.
    page: [usize; 3],
    /// The satellite whose lines are drawn.
    pub chosen: Option<u32>,
    /// What there is to say about what is being aimed.
    pub words: String,
}

/// What stands on the sheet: own finished pads, own satellites, and those of the others.
struct Board<'a> {
    linked: bool,
    pads: Vec<Entity>,
    own: Vec<&'a Sat>,
    others: Vec<&'a Sat>,
}

impl<'a> Board<'a> {
    fn new(state: &'a Snapshot) -> Self {
        let linked = is_linked(state);
        let (own, others): (Vec<_>, Vec<_>) =
            state.orbit.sats.iter().partition(|s| s.owner == PLAYER);
        Self {
            linked,
            pads: pads(state).collect(),
            own,
            // Without a pad nobody knows what is up there.
            others: if linked { others } else { Vec::new() },
        }
    }

    fn count(&self, part: Part) -> usize {
        match part {
            Part::Pads => self.pads.len(),
            Part::Own => self.own.len(),
            Part::Others => self.others.len(),
        }
    }
}

fn pads(state: &Snapshot) -> impl Iterator<Item = Entity> {
    let all = state.buildings.iter();
    let own =
        all.filter(|(_, b, _)| b.owner == PLAYER && b.kind == BuildingKind::LaunchPad && b.done);
    own.map(|b| b.0)
}

/// Whether the player can see and command satellites.
pub fn is_linked(state: &Snapshot) -> bool {
    uplinks(state.buildings.iter().map(|b| (b.0, &b.1)))[PLAYER as usize].is_some()
}

fn map_size(terrain: &Terrain) -> Vec2 {
    terrain.size()
}

/// Whether this satellite can be what is aimed at.
fn fits(state: &Snapshot, aim: Aim, sat: &Sat) -> bool {
    let enemies = state.relations.enemies(PLAYER);
    match aim {
        Aim::Attack(_) => enemies >> sat.owner & 1 != 0,
        Aim::LaunchAt(pad) => {
            let ready = state.orbit.pad(pad).filter(|p| p.is_ready());
            ready.is_some_and(|p| suits(p.payload, sat, PLAYER, enemies))
        }
        _ => false,
    }
}

fn send_to(runner: &Runner, aim: Aim, target: u32) {
    let owner = PLAYER;
    match aim {
        Aim::Attack(sat) => runner.send(Command::Orbital(Job::Attack { owner, sat, target })),
        Aim::LaunchAt(pad) => runner.send(Command::Orbital(Job::LaunchAt { owner, pad, target })),
        _ => {}
    }
}

/// `K`, and the buttons on the sheet.
pub fn press(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    mut pointer: ResMut<Pointer>,
    mut space: ResMut<Space>,
    mut rig: Single<&mut Rig>,
) {
    let state = &battle.snapshot;
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if keys.just_pressed(KeyCode::KeyK) && !control && pointer.grid.is_none() {
        space.open = !space.open;
    }
    if keys.just_pressed(KeyCode::Escape) && pointer.orbital.is_none() {
        space.open = false;
    }
    let board = Board::new(state);
    let owner = PLAYER;
    let order = |job: Job| runner.send(Command::Orbital(job));
    for tap in &taps.list {
        let Press::Orbital(act) = tap.press else {
            continue;
        };
        let start = |part: Part| space.page[part as usize] * ROOM[part as usize];
        let pad = |i: usize| board.pads.get(start(Part::Pads) + i).copied();
        let own = |i: usize| board.own.get(start(Part::Own) + i).copied();
        let other = |i: usize| board.others.get(start(Part::Others) + i).copied();
        let mut aim = |aim: Aim| {
            pointer.disarm();
            pointer.grid = None;
            pointer.orbital = Some(aim);
        };
        match act {
            Act::Open => space.open = !space.open,
            Act::More(part) => {
                let pages = board.count(part).div_ceil(ROOM[part as usize]).max(1);
                space.page[part as usize] = (space.page[part as usize] + 1) % pages;
            }
            Act::Build(payload) => {
                // On the pad that is selected, or else on the first one that is free.
                let free = |id: &Entity| state.orbit.pad(*id).is_none();
                let chosen = selection.building.filter(|id| board.pads.contains(id));
                let pad = chosen.or_else(|| board.pads.iter().copied().find(free));
                if let Some(pad) = pad {
                    order(Job::Build {
                        owner,
                        pad,
                        payload,
                    });
                }
            }
            Act::Launch(i) => {
                let Some(pad) = pad(i).and_then(|id| state.orbit.pad(id)) else {
                    continue;
                };
                let to = Aim::LaunchAt(pad.id);
                let mut targets = state.orbit.sats.iter().filter(|s| fits(state, to, s));
                match (pad.payload, targets.next(), targets.next()) {
                    (Payload::Sat(_), ..) => aim(Aim::Launch(pad.id)),
                    // There is nothing to choose.
                    (_, Some(only), None) => send_to(&runner, to, only.id),
                    _ => aim(to),
                }
            }
            Act::Cancel(i) => {
                if let Some(pad) = pad(i) {
                    order(Job::Cancel { owner, pad });
                }
            }
            Act::Own(i) => {
                let Some(sat) = own(i) else { continue };
                match pointer.orbital {
                    Some(to) if fits(state, to, sat) => {
                        send_to(&runner, to, sat.id);
                        pointer.disarm();
                    }
                    _ => space.chosen = (space.chosen != Some(sat.id)).then_some(sat.id),
                }
                if let Some(at) = sat.at(1.0).filter(|_| tap.right) {
                    rig.focus = at;
                }
            }
            Act::Other(i) => {
                let Some(sat) = other(i) else { continue };
                if let Some(to) = pointer.orbital.filter(|to| fits(state, *to, sat)) {
                    send_to(&runner, to, sat.id);
                    pointer.disarm();
                } else if let Some(at) = sat.at(1.0) {
                    rig.focus = at;
                }
            }
            Act::Use(i) => {
                let Some(sat) = own(i) else { continue };
                space.chosen = Some(sat.id);
                match (sat.task, sat.kind) {
                    (Some(_), _) => order(Job::Forget { owner, sat: sat.id }),
                    (_, SatKind::Laser) => aim(Aim::Burn(sat.id)),
                    (_, SatKind::Platform) => aim(Aim::Strike(sat.id)),
                    (_, SatKind::Hunter) => aim(Aim::Attack(sat.id)),
                    _ => {}
                }
            }
            Act::Track(i) => {
                let Some(sat) = own(i) else { continue };
                space.chosen = Some(sat.id);
                aim(Aim::Track(sat.id));
            }
            Act::Auto(i) => {
                if let Some(sat) = own(i) {
                    let on = !sat.auto;
                    order(Job::Auto {
                        owner,
                        sat: sat.id,
                        on,
                    });
                }
            }
        }
    }
}

/// What is aimed is still there.
fn is_valid(state: &Snapshot, aim: Aim) -> bool {
    match aim {
        Aim::Launch(pad) | Aim::LaunchAt(pad) => state.orbit.pad(pad).is_some_and(|p| p.is_ready()),
        Aim::Track(sat) | Aim::Burn(sat) | Aim::Strike(sat) | Aim::Attack(sat) => {
            state.orbit.sat(sat).is_some()
        }
    }
}

/// Clicks and drags on the land and on the map in the corner, as long as something is aimed.
pub fn aim(
    buttons: Res<ButtonInput<MouseButton>>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    mut pointer: ResMut<Pointer>,
    mut space: ResMut<Space>,
    mut pings: ResMut<Pings>,
    mut dragged: Local<bool>,
) {
    let state = &battle.snapshot;
    let Some(aim) = pointer.orbital else {
        return;
    };
    if !is_valid(state, aim) {
        pointer.disarm();
        return;
    }
    let free = !pointer.on_panel;
    if buttons.just_pressed(MouseButton::Right) && free && pointer.edge.take().is_none() {
        pointer.disarm();
        return;
    }
    space.words = words(state, aim, &pointer);
    let Some(at) = pointer.ground else {
        return;
    };
    let pressed = buttons.just_pressed(MouseButton::Left) && free;
    let released = buttons.just_released(MouseButton::Left);
    let owner = PLAYER;
    let order = |job: Job| runner.send(Command::Orbital(job));
    match aim {
        Aim::Strike(sat) if pressed => {
            order(Job::Strike { owner, sat, at });
            pings.show(at, ATTACK);
            pointer.disarm();
        }
        Aim::Attack(_) | Aim::LaunchAt(_) if pressed => {
            // The nearest one above that place.
            let above = state.orbit.sats.iter().filter(|s| fits(state, aim, s));
            let above = above.filter_map(|s| Some((s.at(1.0)?.distance(at), s.id)));
            let nearest = above.min_by(|a, b| a.0.total_cmp(&b.0));
            let near = map_size(&battle.terrain).x * 0.06;
            if let Some((_, target)) = nearest.filter(|n| n.0 < near) {
                send_to(&runner, aim, target);
                pointer.disarm();
            }
        }
        Aim::Burn(sat) => {
            if pressed {
                pointer.edge = Some(at);
            }
            if released && let Some(from) = pointer.edge {
                // A drag also says in which direction it is to come.
                let to = (from.distance(at) >= SHORTEST).then_some(at);
                order(Job::Burn {
                    owner,
                    sat,
                    at: from,
                    to,
                });
                pings.show(from, ATTACK);
                pointer.disarm();
            }
        }
        Aim::Launch(_) | Aim::Track(_) => {
            let long = |from: Vec2| from.distance(at) >= SHORTEST;
            let mut ends = false;
            if pressed {
                ends = pointer.edge.is_some_and(long);
                if pointer.edge.is_none() {
                    (pointer.edge, *dragged) = (Some(at), true);
                }
            }
            if released && std::mem::take(&mut *dragged) {
                ends = pointer.edge.is_some_and(long);
            }
            let Some(from) = pointer.edge.filter(|_| ends) else {
                return;
            };
            order(match aim {
                Aim::Launch(pad) => Job::Launch {
                    owner,
                    pad,
                    from,
                    to: at,
                },
                Aim::Track(sat) => Job::Track {
                    owner,
                    sat,
                    from,
                    to: at,
                },
                _ => return,
            });
            pointer.disarm();
        }
        _ => {}
    }
}

fn words(state: &Snapshot, aim: Aim, pointer: &Pointer) -> String {
    let from = pointer.edge;
    match aim {
        Aim::Launch(_) | Aim::Track(_) if from.is_none() => {
            "Line of the satellite: drag it across the land, from where it is to come".into()
        }
        Aim::Launch(_) | Aim::Track(_) => {
            let long = from.zip(pointer.ground).map_or(0.0, |(a, b)| a.distance(b));
            if long < SHORTEST {
                format!("Line of the satellite: at least {SHORTEST:.0} m")
            } else {
                "Line of the satellite: let go, or click its end".into()
            }
        }
        Aim::LaunchAt(pad) => {
            let what = state.orbit.pad(pad).map_or("", |p| p.payload.price().name);
            format!("{what}: click a satellite on the sheet or the land")
        }
        Aim::Attack(_) => "Attack: click an enemy satellite on the sheet or the land".into(),
        Aim::Strike(_) => "Warhead: click its target".into(),
        Aim::Burn(id) => {
            let at = from.or(pointer.ground);
            let when = state.orbit.sat(id).zip(at).map(|(sat, at)| {
                let next = burning_line(state, sat, at, pointer);
                sat.eta(at, &next)
            });
            let when = match when {
                Some(Some(ticks)) => format!("burns in {} s", seconds(ticks)),
                Some(None) => "never gets there on its line".into(),
                None => String::new(),
            };
            format!("Laser: click its target, or drag to say how it comes   {when}")
        }
    }
}

/// The line a laser would have from its next pass on, if the mouse was let go now.
fn burning_line(state: &Snapshot, sat: &Sat, at: Vec2, pointer: &Pointer) -> [Vec2; 2] {
    let size = state.terrain.as_deref().map_or(Vec2::ZERO, map_size);
    let to = pointer.ground.filter(|_| pointer.edge.is_some());
    let drawn = to.and_then(|to| line(at, to, size));
    drawn.or(sat.next).unwrap_or(sat.line)
}

fn paint(owner: u8) -> Color {
    let c = colors::of(owner as usize) * 2.5 + 0.15;
    Color::linear_rgb(c.x, c.y, c.z)
}

/// Lines and circles on the land.
pub fn show(
    battle: Res<Battle>,
    pointer: Res<Pointer>,
    space: Res<Space>,
    camera: Single<&GlobalTransform, With<Rig>>,
    mut gizmos: Gizmos,
) {
    let state = &battle.snapshot;
    if state.orbit.sats.is_empty() && pointer.orbital.is_none() {
        return;
    }
    let terrain = &*battle.terrain;
    let size = map_size(terrain);
    let flat = |p: Vec2| vec3(p.x, terrain.top(p) + 1.5, p.y);
    let ring = |gizmos: &mut Gizmos, at: Vec2, radius: f32, color: Color| {
        // What is beyond the edge of the map is not drawn.
        let place = |i: usize| at + Vec2::from_angle(i as f32 * TAU / 96.0) * radius;
        let inside = |p: Vec2| p.cmpge(Vec2::ZERO).all() && p.cmple(size).all();
        for i in 0..96 {
            let (a, b) = (place(i), place(i + 1));
            if inside(a) && inside(b) {
                gizmos.line(flat(a), flat(b), color);
            }
        }
    };
    // A line with arrows; one that only counts later has gaps.
    let way = |gizmos: &mut Gizmos, line: &[Vec2; 2], color: Color, gaps: bool| {
        let along = (line[1] - line[0]).normalize_or(Vec2::X);
        let count = (line[0].distance(line[1]) / 40.0).ceil().clamp(1.0, 800.0) as usize;
        let place = |i: usize| line[0].lerp(line[1], i as f32 / count as f32);
        for i in (0..count).filter(|i| !gaps || i % 3 != 2) {
            gizmos.line(flat(place(i)), flat(place(i + 1)), color);
        }
        let wing = size.x * 0.012;
        for k in 1..6 {
            let tip = line[0].lerp(line[1], k as f32 / 6.0);
            for side in [-1.0, 1.0] {
                let back = tip - along * wing + along.perp() * side * wing * 0.6;
                gizmos.line(flat(tip), flat(back), color);
            }
        }
    };
    if is_linked(state) {
        let eye = camera.translation();
        for sat in &state.orbit.sats {
            let own = sat.owner == PLAYER;
            let color = paint(sat.owner);
            if let Some(p) = sat.at(battle.share) {
                ring(&mut gizmos, p, sat.kind.view(), color);
                let ground = flat(p);
                gizmos.line(ground, sign_place(eye, ground), color);
            }
            if own && (space.open || space.chosen == Some(sat.id)) {
                let picked = space.chosen == Some(sat.id);
                if picked || space.chosen.is_none() {
                    way(&mut gizmos, &sat.line, color, false);
                }
                if let Some(next) = &sat.next {
                    way(&mut gizmos, next, MOVE, true);
                }
            }
            match sat.task.filter(|_| own) {
                Some(Task::Burn(at)) => {
                    ring(&mut gizmos, at, SPOT, ATTACK);
                    for way in [Vec2::X, Vec2::Y] {
                        let arm = way * SPOT * 1.6;
                        gizmos.line(flat(at - arm), flat(at + arm), ATTACK);
                    }
                }
                Some(Task::Strike(at)) => {
                    ring(&mut gizmos, at, Weapon::Icbm.def().blast(), ATTACK);
                }
                _ => {}
            }
        }
    }
    let (Some(aim), Some(to)) = (pointer.orbital, pointer.ground) else {
        return;
    };
    let from = pointer.edge.unwrap_or(to);
    match aim {
        Aim::Launch(_) | Aim::Track(_) => {
            let kind = match aim {
                Aim::Launch(pad) => state.orbit.pad(pad).and_then(|p| match p.payload {
                    Payload::Sat(kind) => Some(kind),
                    _ => None,
                }),
                Aim::Track(id) => state.orbit.sat(id).map(|s| s.kind),
                _ => None,
            };
            let reach = kind.map_or(0.0, SatKind::view);
            match line(from, to, size) {
                Some(line) => {
                    way(&mut gizmos, &line, MOVE, false);
                    ring(&mut gizmos, to, reach, MOVE);
                }
                None => ring(&mut gizmos, from, SHORTEST, WORK),
            }
        }
        Aim::Strike(_) => ring(&mut gizmos, to, Weapon::Icbm.def().blast(), ATTACK),
        Aim::Burn(id) => {
            ring(&mut gizmos, from, SPOT, ATTACK);
            if let Some(sat) = state.orbit.sat(id) {
                let next = burning_line(state, sat, from, &pointer);
                way(&mut gizmos, &next, MOVE, true);
            }
        }
        Aim::Attack(_) | Aim::LaunchAt(_) => {
            for sat in state.orbit.sats.iter().filter(|s| fits(state, aim, s)) {
                if let Some(p) = sat.at(battle.share) {
                    ring(&mut gizmos, p, size.x * 0.03, ATTACK);
                }
            }
        }
    }
}

/// Satellites on the map in the corner: `dot` paints one pixel.
pub fn on_map(
    state: &Snapshot,
    space: &Space,
    (scale, now): (f32, f32),
    mut dot: impl FnMut(Vec2, [u8; 4]),
) {
    // Everybody sees a rocket: a ring runs out from its pad again and again.
    for (at, owner) in Launches::seen(state) {
        let color = shine(owner);
        for part in 0..2 {
            let share = (now * 0.9 + part as f32 * 0.5).fract();
            let reach = (3.0 + 17.0 * share) / scale;
            let count = (reach * scale * TAU).max(12.0) as usize;
            for i in 0..count {
                let angle = i as f32 * TAU / count as f32;
                dot(at + Vec2::from_angle(angle) * reach, color);
            }
        }
        for (x, y) in (-1..=1).flat_map(|y: i32| (-1..=1).map(move |x: i32| (x, y))) {
            dot(at + Vec2::new(x as f32, y as f32) / scale, [255; 4]);
        }
    }
    if state.orbit.sats.is_empty() || !is_linked(state) {
        return;
    }
    for sat in &state.orbit.sats {
        let color = shine(sat.owner);
        if sat.owner == PLAYER && (space.open || space.chosen == Some(sat.id)) {
            let [from, to] = sat.next.unwrap_or(sat.line);
            let count = (from.distance(to) * scale) as usize;
            for i in (0..=count).filter(|i| i % 4 < 2) {
                dot(from.lerp(to, i as f32 / count.max(1) as f32), color);
            }
        }
        let Some(at) = sat.at(1.0) else { continue };
        let reach = sat.kind.view();
        let count = (reach * scale * TAU).max(8.0) as usize;
        for i in 0..count {
            let angle = i as f32 * TAU / count as f32;
            dot(at + Vec2::from_angle(angle) * reach, color);
        }
        for (x, y) in (-2..=2).flat_map(|y: i32| (-2..=2).map(move |x: i32| (x, y))) {
            if x.abs() + y.abs() <= 2 {
                dot(at + Vec2::new(x as f32, y as f32) / scale, [255; 4]);
            }
        }
    }
}

/// Bright colour of an owner on the map.
fn shine(owner: u8) -> [u8; 4] {
    let c = (colors::of(owner as usize) * 1.6 + 0.12).clamp(Vec3::ZERO, Vec3::ONE);
    let c = (vec3(c.x.sqrt(), c.y.sqrt(), c.z.sqrt()) * 255.0).as_u8vec3();
    [c.x, c.y, c.z, 255]
}

/// What the pad with this number does, for the line about the chosen building.
pub fn about(state: &Snapshot, pad: Entity) -> String {
    let what = state
        .orbit
        .pad(pad)
        .map_or("free".into(), |p| progress(state, p));
    format!("   {what}   (K: launch pads and satellites)")
}

fn progress(state: &Snapshot, pad: &Pad) -> String {
    let name = pad.payload.price().name;
    if pad.is_ready() {
        return format!("{name} ready");
    }
    let mut line = format!("{name} {:.0} %", pad.share * 100.0);
    if let Some(b) = state.building(pad.id) {
        for (g, good) in ["steel", "oil", "chips"].iter().enumerate() {
            if b.owes[g] > b.stock[g] {
                line += &format!(", {good} {}/{}", b.stock[g], b.owes[g]);
            }
        }
    }
    line
}

/// Where a satellite is and what it is about to do.
fn doing(sat: &Sat, linked: bool) -> String {
    let own = sat.owner == PLAYER;
    if own && !linked {
        return "no uplink".into();
    }
    let place = match sat.phase {
        Phase::Climbs(_) => "climbs".into(),
        Phase::Away(ticks) => format!("back in {} s", seconds(AWAY - ticks)),
        Phase::Pass(ticks) => format!("here for {} s", seconds(PASS - ticks)),
    };
    let task = match sat.task.filter(|_| own) {
        Some(Task::Burn(at)) => match sat.eta(at, &sat.next.unwrap_or(sat.line)) {
            Some(ticks) => format!(", burns in {} s", seconds(ticks)),
            None => ", never gets there".into(),
        },
        Some(Task::Strike(_)) => match sat.phase {
            Phase::Pass(_) => format!(", drops in {} s", seconds(sat.reload)),
            _ => ", then drops".into(),
        },
        Some(Task::Attack {
            left, ram: false, ..
        }) => format!(", hits in {} s", seconds(left)),
        Some(Task::Attack { left, .. }) => format!(", rams in {} s", seconds(left)),
        None => String::new(),
    };
    place + &task
}

fn title(sat: &Sat) -> String {
    let ammo = match sat.kind.ammo() {
        most if most > 0 && sat.owner == PLAYER => format!("  {}/{most}", sat.ammo),
        _ => String::new(),
    };
    format!("{} {}{ammo}", sat.kind.name(), sat.id)
}

#[derive(Component)]
pub struct Frame;

/// A line of a list, and a part of the sheet that is there as long as its list has something in it.
#[derive(Component, Clone, Copy)]
pub struct Row(Part, usize);
#[derive(Component)]
pub struct Head(Part);

#[derive(Component, Clone, Copy)]
pub enum Words {
    Uplink,
    /// The first and the second text of a line.
    Name(Part, usize),
    State(Part, usize),
    /// How many lines there are.
    More(Part),
}

/// Words on a button.
#[derive(Component)]
pub struct Caption(Act);
/// Colour of the owner.
#[derive(Component)]
pub struct Flag(usize);

const WIDE: f32 = 560.0;

pub fn setup(mut commands: Commands) {
    commands.insert_resource(Space::default());
    let frame = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: px(58),
        padding: UiRect::right(px(108)),
        justify_content: JustifyContent::End,
        display: Display::None,
        ..default()
    };
    let key = |list: &mut ChildSpawnerCommands, act: Act, words: &str, width: f32, tip: &str| {
        let tip = Tip(tip.to_owned().into());
        list.spawn((button(Press::Orbital(act)), card(width, 24.0), tip))
            .with_child((Caption(act), text(words, 12.0, TEXT)));
    };
    let flat = || Node {
        align_items: AlignItems::Center,
        ..default()
    };
    let rows = |sheet: &mut ChildSpawnerCommands, part: Part, name: &str| {
        let hidden = Node {
            display: Display::None,
            justify_content: JustifyContent::SpaceBetween,
            ..flat()
        };
        sheet.spawn((Head(part), hidden)).with_children(|head| {
            head.spawn(card(0.0, 22.0))
                .with_child(text(name, 13.0, FAINT));
            head.spawn((button(Press::Orbital(Act::More(part))), card(0.0, 22.0)))
                .with_child((Words::More(part), text("", 12.0, FAINT)));
        });
        for i in 0..ROOM[part as usize] {
            let hidden = Node {
                display: Display::None,
                ..flat()
            };
            sheet.spawn((Row(part, i), hidden)).with_children(|row| {
                let texts = |cell: &mut ChildSpawnerCommands| {
                    if part == Part::Others {
                        let node = Node {
                            width: px(12),
                            height: px(12),
                            margin: UiRect::right(px(6)),
                            ..default()
                        };
                        cell.spawn((Flag(i), node, BackgroundColor(TEXT)));
                    }
                    cell.spawn((Words::Name(part, i), text("", 13.0, TEXT)));
                    cell.spawn(Node {
                        flex_grow: 1.0,
                        ..default()
                    });
                    cell.spawn((Words::State(part, i), text("", 12.0, FAINT)));
                };
                match part {
                    Part::Pads => {
                        row.spawn(card(WIDE - 156.0, 24.0)).with_children(texts);
                        let tip = "Draw its line, or choose the satellite it is for";
                        key(row, Act::Launch(i), "Launch", 74.0, tip);
                        let tip = "Gives it up: the money comes back, the goods do not";
                        key(row, Act::Cancel(i), "Cancel", 74.0, tip);
                    }
                    Part::Own => {
                        let press = Press::Orbital(Act::Own(i));
                        let tip = "Shows its line. Right click: look there";
                        let node = card(WIDE - 196.0, 24.0);
                        row.spawn((button(press), node, Tip(tip.into())))
                            .with_children(texts);
                        let tip = "Laser: burn a place. Platform: drop a warhead. Hunter: attack a \
                            satellite. Pressed again: forget it";
                        key(row, Act::Use(i), "", 64.0, tip);
                        let tip = "Draw another line, which counts from the next pass on";
                        key(row, Act::Track(i), "Line", 50.0, tip);
                        let tip =
                            "The hunter shoots at the most dangerous enemy satellite by itself";
                        key(row, Act::Auto(i), "Auto", 50.0, tip);
                    }
                    Part::Others => {
                        let press = Press::Orbital(Act::Other(i));
                        row.spawn((button(press), card(WIDE - 4.0, 24.0)))
                            .with_children(texts);
                    }
                }
            });
        }
    };
    commands
        .spawn((Frame, frame, GlobalZIndex(4)))
        .with_children(|frame| {
            frame.spawn(ui::sheet()).with_children(|sheet| {
                sheet
                    .spawn(Node {
                        justify_content: JustifyContent::SpaceBetween,
                        ..flat()
                    })
                    .with_children(|line| {
                        line.spawn(card(0.0, 24.0)).with_child(text(
                            "Orbit   (K closes it)",
                            15.0,
                            TEXT,
                        ));
                        line.spawn(card(0.0, 24.0))
                            .with_child((Words::Uplink, text("", 12.0, FAINT)));
                    });
                let grid = Node {
                    flex_wrap: FlexWrap::Wrap,
                    width: px(WIDE),
                    ..default()
                };
                sheet.spawn(grid).with_children(|grid| {
                    for payload in Payload::ALL {
                        let price = payload.price();
                        let [steel, oil, chips] = price.goods;
                        let tip = format!(
                            "{}: {}\n${}, {steel} steel, {oil} oil, {chips} chips, {:.0} s",
                            price.name, price.about, price.money, price.seconds
                        );
                        let act = Act::Build(payload);
                        key(grid, act, price.name, WIDE / 4.0 - 4.0, &tip);
                    }
                });
                rows(sheet, Part::Pads, "Launch pads");
                rows(sheet, Part::Own, "Own satellites");
                rows(sheet, Part::Others, "Other satellites");
            });
        });
}

fn show_node(node: &mut Mut<Node>, on: bool) {
    let display = if on { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

pub fn write(
    battle: Res<Battle>,
    pointer: Res<Pointer>,
    mut space: ResMut<Space>,
    mut boxes: ParamSet<(
        Query<&mut Node, With<Frame>>,
        Query<(&Row, &mut Node)>,
        Query<(&Head, &mut Node)>,
    )>,
    mut buttons: Query<&mut Button>,
    mut texts: ParamSet<(
        Query<(&Words, &mut Text, &mut TextColor)>,
        Query<(&Caption, &mut Text, &mut TextColor)>,
    )>,
    mut flags: Query<(&Flag, &mut BackgroundColor)>,
) {
    for mut node in &mut boxes.p0() {
        show_node(&mut node, space.open);
    }
    let state = &battle.snapshot;
    let opens = |act: Act| act == Act::Open;
    if !space.open {
        for mut button in &mut buttons {
            if matches!(button.press, Press::Orbital(act) if opens(act)) && button.on {
                button.on = false;
            }
        }
        return;
    }
    let board = Board::new(state);
    for part in [Part::Pads, Part::Own, Part::Others] {
        let pages = board.count(part).div_ceil(ROOM[part as usize]);
        let page = &mut space.page[part as usize];
        *page = (*page).min(pages.saturating_sub(1));
    }
    let start = |part: Part| space.page[part as usize] * ROOM[part as usize];
    let pad = |i: usize| board.pads.get(start(Part::Pads) + i).copied();
    let own = |i: usize| board.own.get(start(Part::Own) + i).copied();
    let other = |i: usize| board.others.get(start(Part::Others) + i).copied();
    for (row, mut node) in &mut boxes.p1() {
        show_node(&mut node, start(row.0) + row.1 < board.count(row.0));
    }
    for (head, mut node) in &mut boxes.p2() {
        show_node(&mut node, board.count(head.0) > 0);
    }
    for (words, mut text, mut color) in &mut texts.p0() {
        let (line, shade) = match *words {
            Words::Uplink if !state.nation.nations.may_launch(PLAYER) && !board.linked => {
                ("Research the orbital programme first".into(), WARM)
            }
            Words::Uplink if !board.linked => ("No uplink: build a launch pad".into(), WARM),
            Words::Uplink => ("Uplink".into(), LIVELY),
            Words::More(part) => {
                let (from, all) = (start(part), board.count(part));
                let room = ROOM[part as usize];
                let line = if all > room {
                    format!("{} to {} of {all}, more", from + 1, (from + room).min(all))
                } else {
                    all.to_string()
                };
                (line, FAINT)
            }
            Words::Name(Part::Pads, i) => (format!("Pad {}", start(Part::Pads) + i + 1), TEXT),
            Words::State(Part::Pads, i) => match pad(i).map(|id| state.orbit.pad(id)) {
                Some(Some(p)) => {
                    let shade = if p.is_ready() { LIVELY } else { TEXT };
                    (progress(state, p), shade)
                }
                _ => ("free".into(), FAINT),
            },
            Words::Name(part, i) => {
                let sat = if part == Part::Own { own(i) } else { other(i) };
                (sat.map(title).unwrap_or_default(), TEXT)
            }
            Words::State(part, i) => {
                let sat = if part == Part::Own { own(i) } else { other(i) };
                let here = sat.is_some_and(|s| s.at(1.0).is_some());
                let line = sat.map(|s| doing(s, board.linked)).unwrap_or_default();
                (line, if here { LIVELY } else { FAINT })
            }
        };
        if text.0 != line {
            text.0 = line;
        }
        color.set_if_neq(TextColor(shade));
    }
    let side = &state.economy.side[PLAYER as usize];
    let free = board.pads.iter().any(|id| state.orbit.pad(*id).is_none());
    // Whether a button is on, and whether it cannot be pressed.
    let now = |act: Act| {
        let aimed = |sat: Option<&Sat>| {
            sat.zip(pointer.orbital)
                .is_some_and(|(s, aim)| fits(state, aim, s))
        };
        match act {
            Act::Open => (true, false),
            Act::Build(payload) => {
                let (money, _) = state.nation.powers.price(PLAYER, payload.price().money, 0);
                (false, !free || !side.can_pay(money, 0))
            }
            Act::Launch(i) => {
                let pad = pad(i);
                let armed = [pad.map(Aim::Launch), pad.map(Aim::LaunchAt)];
                let on = pointer.orbital.is_some() && armed.contains(&pointer.orbital);
                let ready = pad.and_then(|id| state.orbit.pad(id));
                (on, !ready.is_some_and(Pad::is_ready))
            }
            Act::Cancel(i) => (false, pad(i).is_none_or(|id| state.orbit.pad(id).is_none())),
            Act::Own(i) => {
                let sat = own(i);
                let chosen = sat.is_some_and(|s| space.chosen == Some(s.id));
                (chosen || aimed(sat), false)
            }
            Act::Other(i) => (aimed(other(i)), false),
            Act::Use(i) => {
                let sat = own(i);
                let on = sat.is_some_and(|s| {
                    let armed = [Aim::Burn(s.id), Aim::Strike(s.id), Aim::Attack(s.id)];
                    pointer.orbital.is_some_and(|aim| armed.contains(&aim))
                });
                let can = sat.is_some_and(|s| {
                    s.task.is_some()
                        || match s.kind {
                            SatKind::Recon => false,
                            SatKind::Laser => true,
                            SatKind::Platform => s.ammo > 0,
                            SatKind::Hunter => s.is_up(),
                        }
                });
                (on, !can || !board.linked)
            }
            Act::Track(i) => {
                let on = own(i).is_some_and(|s| pointer.orbital == Some(Aim::Track(s.id)));
                (on, !board.linked)
            }
            Act::Auto(i) => {
                let hunter = own(i).filter(|s| s.kind == SatKind::Hunter);
                (
                    hunter.is_some_and(|s| s.auto),
                    hunter.is_none() || !board.linked,
                )
            }
            Act::More(part) => (false, board.count(part) <= ROOM[part as usize]),
        }
    };
    for mut button in &mut buttons {
        let Press::Orbital(act) = button.press else {
            continue;
        };
        let (on, off) = now(act);
        if (button.on, button.off) != (on, off) {
            (button.on, button.off) = (on, off);
        }
    }
    for (caption, mut text, mut color) in &mut texts.p1() {
        let (on, off) = now(caption.0);
        color.set_if_neq(TextColor(if off && !on { DIM } else { TEXT }));
        let words = match caption.0 {
            Act::Use(i) => match own(i).map(|s| (s.task, s.kind)) {
                Some((Some(_), _)) => "Forget",
                Some((_, SatKind::Laser)) => "Burn",
                Some((_, SatKind::Platform)) => "Strike",
                Some((_, SatKind::Hunter)) => "Attack",
                _ => "-",
            },
            Act::Auto(i) if own(i).is_none_or(|s| s.kind != SatKind::Hunter) => "-",
            Act::Auto(_) => "Auto",
            _ => continue,
        };
        if text.0 != words {
            text.0 = words.into();
        }
    }
    for (flag, mut color) in &mut flags {
        if let Some(sat) = other(flag.0) {
            let c = colors::of(sat.owner as usize);
            color.set_if_neq(BackgroundColor(Color::linear_rgb(c.x, c.y, c.z)));
        }
    }
}

/// News of launch pads and satellites go to the list of alerts.
pub fn tell(battle: Res<Battle>, mut alerts: ResMut<Alerts>, mut told: Local<(u32, u32)>) {
    let state = &battle.snapshot;
    let (tick, last) = &mut *told;
    if state.tick < *tick {
        *last = 0;
    }
    *tick = state.tick;
    let news = &state.orbit.news;
    let fresh = news.iter().filter(|n| n.0 > *last);
    let mut own = state.buildings.iter().filter(|b| b.1.owner == PLAYER);
    let home = own.clone().find(|b| b.1.kind == BuildingKind::LaunchPad);
    let home = home.or_else(|| own.next()).map_or(Vec2::ZERO, |b| b.1.at);
    let friends = state.relations.friends[PLAYER as usize];
    for (_, _, news, at) in fresh.filter(|n| n.1 == PLAYER || n.1 == EVERYBODY) {
        let (words, bad) = match *news {
            News::Refused(no) => (no.words().into(), true),
            News::Uplink(true) => ("Satellite uplink restored".into(), false),
            News::Uplink(false) => ("Satellite uplink lost".into(), true),
            News::Ready(what) => (format!("{} ready for launch", what.price().name), false),
            News::Launch(PLAYER) => continue,
            News::Launch(by) if friends >> by & 1 != 0 => ("Allied rocket launched".into(), false),
            News::Launch(_) => ("Enemy rocket launch detected".into(), true),
            News::InOrbit(kind) => (format!("{} satellite in orbit", kind.name()), false),
            News::Lost(kind) => (format!("{} satellite lost", kind.name()), true),
            News::RocketLost => ("Rocket shot down".into(), true),
            News::Supplied(kind) => (format!("{} satellite supplied", kind.name()), false),
            News::Destroyed(kind) => (
                format!("Enemy {} satellite destroyed", kind.name().to_lowercase()),
                false,
            ),
        };
        alerts.tell(&words, at.unwrap_or(home), bad);
    }
    *last = news.last().map_or(*last, |n| n.0.max(*last));
}
