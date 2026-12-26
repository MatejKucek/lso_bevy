//! Choosing units and telling them what to do. Keys are those of the C# version (`Hotkeys.cs`).

use super::camera::{Rig, Views};
use super::groups;
use super::keys::Order;
use super::naval;
use super::panel::Grid;
use super::ui::{Press, Taps};
use super::works::{self, Tool};
use super::{Battle, PLAYER};
use crate::sim::buildings::BuildingKind;
use crate::sim::frame::Frame as Shape;
use crate::sim::groups::{GROUPS, Job as Form};
use crate::sim::orders::Command;
use crate::sim::pit;
use crate::sim::plans::Aim;
use crate::sim::rounds::Target;
use crate::sim::runner::{Runner, UnitView};
use crate::sim::travel::Mode;
use crate::sim::works::{Job, level_enough};
use crate::sim::{Building, airfield};
use bevy::ecs::entity::EntityHashSet;
use bevy::math::{Isometry3d, Vec3Swizzles, vec3};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use std::sync::Arc;

#[derive(Resource, Default)]
pub struct Selection {
    pub units: EntityHashSet,
    /// A building of any side, when no units are chosen.
    pub building: Option<Entity>,
    /// Units of the player's groups, as the simulation knows them.
    pub groups: [Arc<Vec<Entity>>; GROUPS],
}

/// Where the mouse is, and what the next click means.
#[derive(Resource, Default)]
pub struct Pointer {
    pub screen: Option<Vec2>,
    pub ground: Option<Vec2>,
    /// Corner where a box began.
    pub drag: Option<Vec2>,
    pub armed: Option<Order>,
    pub building: Option<BuildingKind>,
    /// A layout of several buildings is about to be placed.
    pub layout: Option<u8>,
    /// The mouse draws one of these.
    pub drawing: Option<Tool>,
    /// The next click or drag stakes a pit, and where the drag began.
    pub staking: bool,
    /// Where a drag with the left button began.
    pub(super) edge: Option<Vec2>,
    /// What the next click or drag is for that has to do with satellites.
    pub orbital: Option<super::orbital::Aim>,
    /// The next click says where men are to jump.
    pub dropping: bool,
    /// Which way the building is turned that is about to be placed.
    pub angle: f32,
    /// The building under the mouse.
    pub over: Option<Entity>,
    /// The open grid, and whether the mouse is on it.
    pub grid: Option<Grid>,
    pub on_panel: bool,
    /// Where the right button was pressed, on the screen and on the land: a click, or a line being drawn.
    pub line: Option<(Vec2, Vec2)>,
    /// It is on the map in the corner.
    pub on_map: bool,
    last_click: Option<(f32, Vec2)>,
}

impl Pointer {
    /// The next click means nothing special any more.
    pub fn disarm(&mut self) {
        self.armed = None;
        self.building = None;
        self.layout = None;
        self.staking = false;
        self.drawing = None;
        self.orbital = None;
        self.edge = None;
    }

    /// Escape would cancel something.
    pub fn is_busy(&self) -> bool {
        self.armed.is_some()
            || self.is_placing()
            || self.drawing.is_some()
            || self.staking
            || self.orbital.is_some()
            || self.grid.is_some()
    }

    /// Something is about to be placed that can be turned.
    pub fn is_placing(&self) -> bool {
        self.building.is_some() || self.layout.is_some()
    }

    /// The left button has been pressed to place something.
    pub(super) fn begin(&mut self) {
        self.edge = self.ground;
    }

    /// It has been let go: where the thing stands, and which way.
    pub(super) fn end(&mut self) -> Option<(Vec2, f32)> {
        self.edge?;
        let place = self.turned()?;
        (self.edge, self.angle) = (None, place.1);
        Some(place)
    }

    /// The line from where the right button was pressed to here, if it is long enough to be meant.
    fn drawn(&self, (start, from): (Vec2, Vec2)) -> Option<(Vec2, Vec2)> {
        const LEAST: f32 = 30.0;
        let long = self.screen?.distance(start) > LEAST;
        long.then_some((from, self.ground?))
    }

    /// Where the building would stand now and which way: a drag turns it.
    pub fn placed(&self) -> Option<(BuildingKind, Vec2, f32)> {
        let (kind, (at, angle)) = (self.building?, self.turned()?);
        Some((kind, at, angle))
    }

    pub fn turned(&self) -> Option<(Vec2, f32)> {
        const STEP: f32 = std::f32::consts::PI / 36.0;
        let to = self.ground?;
        let from = self.edge.unwrap_or(to);
        let angle = if from.distance(to) > 12.0 {
            ((to - from).to_angle() / STEP).round() * STEP
        } else {
            self.angle
        };
        Some((from, angle))
    }

    /// The pit that would be staked now: as wide as the mouse was dragged, or of usual size around it.
    fn pit(&self) -> Option<(Vec2, f32)> {
        const USUAL: f32 = 80.0;
        let to = self.ground.filter(|_| self.staking)?;
        Some(match self.edge {
            Some(from) if from.distance(to) > 12.0 => {
                let radius = (from.distance(to) * 0.5).clamp(pit::SMALLEST, pit::LARGEST);
                (from + (to - from).normalize() * radius, radius)
            }
            _ => (to, USUAL),
        })
    }
}

/// Rings that show for a moment where an order leads.
#[derive(Resource, Default)]
pub struct Pings(Vec<(Vec2, f32, Color)>);

impl Pings {
    pub fn show(&mut self, at: Vec2, color: Color) {
        self.0.push((at, 0.0, color));
    }
}

pub(super) const MOVE: Color = Color::linear_rgb(0.2, 3.0, 0.5);
pub(super) const ATTACK: Color = Color::linear_rgb(4.0, 0.4, 0.2);
pub(super) const WORK: Color = Color::linear_rgb(3.0, 2.0, 0.3);
/// Height that a click on a building may hit.
const ROOF: f32 = 11.0;

pub fn point(
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    camera: Single<(&Camera, &GlobalTransform), With<Rig>>,
    battle: Res<Battle>,
    mut pointer: ResMut<Pointer>,
) {
    let (camera, place) = *camera;
    pointer.screen = window.and_then(|w| w.cursor_position());
    let ray = pointer
        .screen
        .and_then(|p| camera.viewport_to_world(place, p).ok());
    pointer.ground = ray
        .and_then(|ray| battle.terrain.hit(ray.origin, *ray.direction))
        .map(|p| p.xz());
    pointer.over = ray.and_then(|ray| {
        // Between the last side of the box the ray gets into and the first one it gets out of.
        let distance = |b: &Building| {
            let roof = match b.kind {
                kind if kind.is_flat() => 1.0,
                kind if kind.is_wall() => 2.0,
                _ => ROOF,
            };
            let half = b.kind.def().half.extend(roof).xzy();
            // As seen from the building, which may be turned.
            let turn = Quat::from_rotation_y(b.angle);
            let from = turn * (ray.origin - b.at.extend(battle.terrain.top(b.at)).xzy());
            let way = turn * *ray.direction;
            let (a, b) = ((-half - from) / way, (half - from) / way);
            let (enter, leave) = (a.min(b).max_element(), a.max(b).min_element());
            (enter.max(0.0) <= leave).then_some(enter)
        };
        let buildings = battle.snapshot.buildings.iter();
        buildings
            .filter_map(|(id, b, _)| Some((distance(b)?, *id)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|hit| hit.1)
    });
}

/// Left button: a click takes one unit, a double click all of its kind in the picture, a box everybody in it.
pub fn pick(
    time: Res<Time<Real>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    camera: Single<(&Camera, &GlobalTransform), With<Rig>>,
    battle: Res<Battle>,
    mut pointer: ResMut<Pointer>,
    mut selection: ResMut<Selection>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        pointer.disarm();
    }
    if pointer.armed.is_some()
        || pointer.is_placing()
        || pointer.staking
        || pointer.on_map && pointer.drag.is_none()
        || pointer.drawing.is_some()
        || pointer.orbital.is_some()
    {
        pointer.drag = None;
        return;
    }
    let Some(at) = pointer.screen else { return };
    if buttons.just_pressed(MouseButton::Left) && !pointer.on_panel {
        pointer.drag = Some(at);
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let Some(from) = pointer.drag.take() else {
        return;
    };
    let (camera, place) = *camera;
    let own = |u: &&UnitView| u.unit.owner == PLAYER;
    let seen = |u: &UnitView| {
        let p = u.place(&battle.terrain);
        camera.world_to_viewport(place, p).ok()
    };
    let units = battle.snapshot.units.iter().filter(own);
    let picked: Vec<Entity> = if from.distance(at) < 6.0 {
        // A ship can be taken anywhere between bow and stern.
        let on = |u: &UnitView| {
            let hull = u.unit.kind.sails() && pointer.ground.is_some_and(|p| naval::covers(u, p));
            if hull { 0.0 } else { 1.0 }
        };
        let nearest = units
            .filter_map(|u| Some((seen(u)?.distance(at) * on(u), u)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|(d, _)| *d < 22.0);
        let now = time.elapsed_secs();
        let double = pointer
            .last_click
            .replace((now, at))
            .is_some_and(|(t, p)| now - t < 0.32 && p.distance(at) < 6.0);
        match nearest {
            Some((_, unit)) if double => {
                let size = camera.logical_viewport_size().unwrap_or(Vec2::splat(1e4));
                let kind = unit.unit.kind;
                battle
                    .snapshot
                    .units
                    .iter()
                    .filter(own)
                    .filter(|u| u.unit.kind == kind)
                    .filter(|u| {
                        seen(u).is_some_and(|p| p.cmpge(Vec2::ZERO).all() && p.cmple(size).all())
                    })
                    .map(|u| u.id)
                    .collect()
            }
            Some((_, unit)) => vec![unit.id],
            None => Vec::new(),
        }
    } else {
        let (lo, hi) = (from.min(at), from.max(at));
        let boxed: Vec<&UnitView> = units
            .filter(|u| seen(u).is_some_and(|p| p.cmpge(lo).all() && p.cmple(hi).all()))
            .collect();
        // Whoever draws a box around soldiers does not want the workers that pass between them.
        let fighters = boxed.iter().any(|u| u.unit.kind.is_soldier());
        boxed
            .iter()
            .filter(|u| u.unit.kind.is_soldier() == fighters)
            .map(|u| u.id)
            .collect()
    };
    if !keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        selection.units.clear();
    }
    selection.units.extend(picked);
    let click = from.distance(at) < 6.0 && selection.units.is_empty();
    selection.building = pointer.over.filter(|_| click);
}

/// Right button: go there, attack if an enemy is there, dig if it is a pit. Q attack-move, E move, X stop, G back
/// to work, R rally point.
pub fn command(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    camera: Single<(&Camera, &GlobalTransform), With<Rig>>,
    mut selection: ResMut<Selection>,
    mut pointer: ResMut<Pointer>,
    mut pings: ResMut<Pings>,
) {
    // The dead leave the selection.
    if battle.is_changed() && !selection.units.is_empty() {
        let alive: EntityHashSet = battle
            .snapshot
            .units
            .iter()
            .map(|u| u.id)
            .filter(|id| selection.units.contains(id))
            .collect();
        if alive.len() != selection.units.len() {
            selection.units = alive;
        }
    }
    let state = &battle.snapshot;
    let building = |id: Entity| state.buildings.iter().find(|b| b.0 == id).map(|b| b.1);
    if selection.building.is_some_and(|b| building(b).is_none()) {
        selection.building = None;
    }
    let pressed = |order: Order| taps.has(Press::Order(order));
    let stop = pressed(Order::Stop);
    let (work, rally) = (pressed(Order::Work), pressed(Order::Rally));
    // On the map in the corner orders can be given, but nothing can be placed.
    let placing = pointer.building.is_some() || pointer.staking;
    let free = !pointer.on_panel && pointer.drawing.is_none() && pointer.orbital.is_none();
    let click = buttons.just_pressed(MouseButton::Left) && free && !(pointer.on_map && placing);
    let right = buttons.just_pressed(MouseButton::Right) && free;
    let factory = selection
        .building
        .and_then(building)
        .filter(|b| b.owner == PLAYER && b.kind.is_factory());
    if let Some(at) = pointer.ground
        && (rally || (right && factory.is_some() && selection.units.is_empty()))
    {
        runner.send(Command::Rally {
            owner: PLAYER,
            building: selection.building.filter(|_| factory.is_some()),
            at,
        });
        pings.0.push((at, 0.0, Color::linear_rgb(0.4, 0.8, 4.0)));
    }
    let keep = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if pointer.building.is_some() {
        if click {
            pointer.edge = pointer.ground;
        }
        if buttons.just_released(MouseButton::Left)
            && let Some(kind) = pointer.building
            && let Some((at, angle)) = pointer.end()
        {
            runner.send(Command::Build {
                kind,
                owner: PLAYER,
                at,
                angle,
            });
            if !keep {
                pointer.building = None;
            }
        }
        if right {
            pointer.disarm();
        }
        return;
    }
    if pointer.staking {
        if click {
            pointer.edge = pointer.ground;
        }
        if buttons.just_released(MouseButton::Left)
            && pointer.edge.is_some()
            && let Some((at, radius)) = pointer.pit()
        {
            runner.send(Command::Pit {
                owner: PLAYER,
                at,
                radius,
            });
            pointer.disarm();
        }
        if right {
            pointer.disarm();
        }
        return;
    }
    if selection.units.is_empty() {
        // An ICBM can be sent without choosing anybody.
        if right || pointer.armed != Some(Order::Launch) {
            pointer.armed = None;
        }
        pointer.line = None;
        return;
    }
    let units = || selection.units.iter().copied().collect::<Vec<_>>();
    if stop {
        runner.send(Command::Stop { units: units() });
    }
    if work {
        runner.send(Command::Work {
            units: units(),
            at: None,
        });
    }
    if pressed(Order::Hold) {
        runner.send(Command::Stop { units: units() });
    }
    if pressed(Order::Together)
        && let Some(number) = groups::chosen(state, &selection)
    {
        let group = state.groups.find(PLAYER, number);
        runner.send(Command::Group(Form::Together {
            owner: PLAYER,
            number,
            on: !group.is_some_and(|g| g.together),
        }));
    }
    for order in [Order::Attack, Order::Move, Order::Patrol, Order::Follow] {
        if pressed(order) {
            pointer.armed = Some(order);
        }
    }
    if pointer.armed.is_some_and(Order::is_line) || pointer.layout.is_some() {
        return;
    }
    // What `arms` does with a click or a drag ends with the right button, too.
    if pointer.armed.is_some_and(Order::is_drawn) && !right {
        return;
    }
    // The right button says where to go when it is let go: until then a line can be drawn.
    if right && pointer.armed.take().is_none() {
        pointer.line = pointer.screen.zip(pointer.ground);
    }
    let let_go = buttons.just_released(MouseButton::Right);
    let drawn = if let_go { pointer.line.take() } else { None };
    let right = drawn.is_some();
    if let Some((from, to)) = drawn.and_then(|line| pointer.drawn(line)) {
        runner.send(Command::Line {
            units: units(),
            from,
            to,
            mode: Mode::Move,
        });
        pings.0.push(((from + to) * 0.5, 0.0, MOVE));
        return;
    }
    let mode = match pointer.armed {
        Some(Order::Attack) if click => Mode::Attack,
        Some(_) if click => Mode::Move,
        None if right => Mode::Move,
        _ => return,
    };
    let over = pointer.over.and_then(building).filter(|_| right);
    let Some(goal) = over.map(|b| b.at).or(pointer.ground) else {
        return;
    };
    let armed = pointer.armed;
    if !keep {
        pointer.armed = None;
    }
    match armed {
        Some(Order::Patrol) => {
            runner.send(Command::Patrol {
                units: units(),
                at: goal,
                add: keep,
            });
            pings.0.push((goal, 0.0, ATTACK));
            return;
        }
        Some(Order::Follow) => {
            let own = state.units.iter().filter(|u| u.unit.owner == PLAYER);
            let near = own.map(|u| (u.at.distance(goal) - u.unit.kind.def().radius, u.id));
            let near = near.filter(|(far, _)| *far < 5.0);
            if let Some((_, whom)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) {
                runner.send(Command::Guard {
                    units: units(),
                    whom,
                });
                pings.0.push((goal, 0.0, MOVE));
            }
            return;
        }
        _ => {}
    }
    let enemies = state.relations.enemies(PLAYER);
    let friends = state.relations.friends[PLAYER as usize];
    let (camera, place) = *camera;
    // What flies is where the mouse is, whatever ground is behind it.
    let off = |u: &UnitView| {
        let seen = camera.world_to_viewport(place, u.place(&battle.terrain));
        let gap = seen.ok()?.distance(pointer.screen?);
        Some(if gap < 24.0 { gap * 0.1 } else { f32::MAX })
    };
    let foe = state
        .units
        .iter()
        .filter(|u| enemies >> u.unit.owner & 1 != 0)
        .filter(|u| (u.seen.eyes | u.seen.found) & friends != 0)
        .map(|u| {
            let far = if u.height.now > 2.0 {
                off(u).unwrap_or(f32::MAX)
            } else {
                u.at.distance(goal) - u.unit.kind.def().radius
            };
            (far, u.id)
        })
        .filter(|(far, _)| *far < 5.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| Target::Unit(id))
        .or_else(|| {
            let id = pointer.over?;
            let b = building(id)?;
            (enemies >> b.owner & 1 != 0).then_some(Target::Building(id))
        });
    let foe = foe.filter(|_| right);
    let hostile = foe.is_some();
    let mode = if hostile { Mode::Attack } else { mode };

    // Aircraft sent to a place where they can live move there.
    let (aircraft, others): (Vec<&UnitView>, Vec<&UnitView>) = state
        .units
        .iter()
        .filter(|u| selection.units.contains(&u.id))
        .partition(|u| u.unit.kind.flies());
    let home = super::flight::home_at(&battle, &pointer).filter(|_| right && !aircraft.is_empty());
    let others = if home.is_some() {
        runner.send(Command::Home {
            units: aircraft.iter().map(|u| u.id).collect(),
            near: home,
        });
        pings.0.push((goal, 0.0, WORK));
        others
    } else {
        aircraft.into_iter().chain(others).collect()
    };
    if others.is_empty() {
        return;
    }

    // Workers and trucks sent to an own building or pit work there; everybody else goes.
    let site = right
        && !hostile
        && (over.is_some()
            || state
                .pits
                .iter()
                .any(|p| p.owner == PLAYER && p.at.distance(goal) < p.radius));
    let (workers, others): (Vec<&UnitView>, Vec<&UnitView>) = others
        .into_iter()
        .partition(|u| site && !u.unit.kind.is_soldier());
    let ids = |list: Vec<&UnitView>| list.iter().map(|u| u.id).collect::<Vec<_>>();
    let color = match (workers.is_empty(), mode) {
        (false, _) => WORK,
        (_, Mode::Attack) => ATTACK,
        _ => MOVE,
    };
    let over = pointer.over.and_then(|id| Some((id, building(id)?)));
    let over = over.filter(|(_, b)| right && b.owner == PLAYER);
    if !workers.is_empty() {
        // A damaged building is what they are to repair.
        if let Some((id, b)) = over
            && b.done
            && state.buildings.iter().any(|s| s.0 == id && s.2 < 1.0)
        {
            runner.send(Command::Works(Job::Mend {
                owner: PLAYER,
                building: id,
                on: true,
            }));
        }
        runner.send(Command::Work {
            units: ids(workers),
            at: Some(goal),
        });
    }
    // Whoever fits into the own carrier under the mouse gets in, and the others go there.
    let ride = if right && !hostile && !site {
        naval::carrier_at(state, &selection, goal)
    } else {
        None
    };
    let mut others = others;
    if let Some((carrier, guests)) = ride {
        others.retain(|u| !guests.contains(&u.id));
        runner.send(Command::Board {
            units: guests,
            carrier,
        });
    }
    let inside = !others.is_empty()
        && right
        && !hostile
        && works::send_in(&runner, state, over, goal, &ids(others.clone()));
    if !others.is_empty() && !inside {
        runner.send(match foe {
            Some(target) => Command::Attack {
                units: ids(others),
                target,
            },
            None if keep => Command::Later {
                units: ids(others),
                goal,
                mode,
            },
            None => Command::Go {
                units: ids(others),
                goal,
                mode,
            },
        });
    }
    pings.0.push((goal, 0.0, color));
}

/// Keys that find somebody: the next idle worker or soldier, the whole army, the next factory, saved views.
pub fn seek(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    mut selection: ResMut<Selection>,
    mut views: ResMut<Views>,
    mut rig: Single<&mut Rig>,
    mut last: Local<Option<Entity>>,
) {
    const VIEWS: [KeyCode; 4] = [KeyCode::F5, KeyCode::F6, KeyCode::F7, KeyCode::F8];
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let state = &battle.snapshot;
    let own = || state.units.iter().filter(|u| u.unit.owner == PLAYER);
    let army = || own().filter(|u| u.unit.kind.is_soldier());
    let idle = |u: &&UnitView| !u.moving && !u.aims;
    if keys.just_pressed(KeyCode::F2) {
        selection.units = army().map(|u| u.id).collect();
        selection.building = None;
    }
    if keys.just_pressed(KeyCode::Comma) && control {
        selection.units = army().filter(idle).map(|u| u.id).collect();
        selection.building = None;
        return;
    }
    // One after the other, in the order of their numbers.
    let mut after = |list: &mut dyn Iterator<Item = (Entity, Vec2)>| {
        let all: Vec<(Entity, Vec2)> = list.collect();
        let next = all.iter().filter(|(id, _)| Some(*id) > *last);
        let next = next.min_by_key(|(id, _)| *id);
        let found = next
            .or_else(|| all.iter().min_by_key(|(id, _)| *id))
            .copied();
        *last = found.map(|f| f.0);
        found
    };
    let unit = if keys.just_pressed(KeyCode::Period) || taps.has(Press::Idle) {
        let workers = own().filter(|u| !u.unit.kind.is_soldier()).filter(idle);
        after(&mut workers.map(|u| (u.id, u.at)))
    } else if keys.just_pressed(KeyCode::Comma) {
        after(&mut army().filter(idle).map(|u| (u.id, u.at)))
    } else {
        None
    };
    if let Some((id, at)) = unit {
        selection.units = [id].into_iter().collect();
        selection.building = None;
        rig.focus = at;
    }
    let mine = || state.buildings.iter().filter(|b| b.1.owner == PLAYER);
    if keys.just_pressed(KeyCode::F3) {
        let factories = mine().filter(|b| b.1.kind.is_factory() && b.1.done);
        if let Some((id, at)) = after(&mut factories.map(|b| (b.0, b.1.at))) {
            selection.units.clear();
            selection.building = Some(id);
            rig.focus = at;
        }
    }
    if keys.just_pressed(KeyCode::Home) {
        let home = mine().find(|b| b.1.kind == BuildingKind::Headquarters);
        if let Some(home) = home.or_else(|| mine().next()) {
            rig.focus = home.1.at;
        }
    }
    if let Some(n) = VIEWS.iter().position(|k| keys.just_pressed(*k)) {
        if control {
            views.0[n] = Some(**rig);
        } else if let Some(view) = views.0[n] {
            **rig = view;
        }
    }
}

#[derive(Component)]
pub struct Frame;

pub fn show_box(
    mut commands: Commands,
    pointer: Res<Pointer>,
    mut frame: Query<(&mut Node, &mut Visibility), With<Frame>>,
) {
    let Ok((mut node, mut visibility)) = frame.single_mut() else {
        commands.spawn((
            Frame,
            Node {
                position_type: PositionType::Absolute,
                border: UiRect::all(px(1)),
                ..default()
            },
            BorderColor::all(Color::srgb(0.5, 1.0, 0.6)),
            BackgroundColor(Color::srgba(0.4, 1.0, 0.5, 0.08)),
            Visibility::Hidden,
        ));
        return;
    };
    let (Some(from), Some(to)) = (pointer.drag, pointer.screen) else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    visibility.set_if_neq(Visibility::Visible);
    let (lo, hi) = (from.min(to), from.max(to));
    node.left = px(lo.x);
    node.top = px(lo.y);
    node.width = px(hi.x - lo.x);
    node.height = px(hi.y - lo.y);
}

/// Rings where orders lead.
pub fn show_pings(
    time: Res<Time<Real>>,
    battle: Res<Battle>,
    rig: Single<&Rig>,
    mut pings: ResMut<Pings>,
    mut gizmos: Gizmos,
) {
    let flat = |p: Vec2| vec3(p.x, battle.terrain.top(p) + 0.5, p.y);
    let size = rig.distance * 0.03;
    pings.0.retain_mut(|(at, age, color)| {
        *age += time.delta_secs();
        let turn = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let radius = size * (1.0 - *age / 0.7).max(0.05);
        gizmos.circle(Isometry3d::new(flat(*at), turn), radius, *color);
        *age < 0.7
    });
}

/// Outlines: the chosen building and its rally point, the pits, and what is about to be placed.
pub fn show_places(
    battle: Res<Battle>,
    pointer: Res<Pointer>,
    selection: Res<Selection>,
    mut gizmos: Gizmos,
) {
    let state = &battle.snapshot;
    let flat = |p: Vec2| vec3(p.x, battle.terrain.top(p) + 0.5, p.y);
    let frame = |gizmos: &mut Gizmos, shape: Shape, color: Color, lifts: [f32; 2]| {
        let c = shape.corners();
        for lift in lifts {
            let line = (0..=32).map(|i| {
                let (side, share) = (i / 8, (i % 8) as f32 / 8.0);
                flat(c[side % 4].lerp(c[(side + 1) % 4], share)) + Vec3::Y * lift
            });
            gizmos.linestrip(line, color);
        }
    };
    if let Some(id) = selection.building
        && let Some((_, b, _)) = state.buildings.iter().find(|b| b.0 == id)
    {
        frame(&mut gizmos, b.frame().grown(1.0), MOVE, [0.0, 0.4]);
        if b.owner == PLAYER && b.kind.is_factory() {
            let line = (0..=32).map(|i| flat(b.at.lerp(b.rally, i as f32 / 32.0)));
            gizmos.linestrip(line, Color::linear_rgb(0.4, 0.8, 4.0));
        }
    }
    if let Some((from, to)) = pointer.line.and_then(|line| pointer.drawn(line)) {
        let line = (0..=32).map(|i| flat(from.lerp(to, i as f32 / 32.0)));
        gizmos.linestrip(line, MOVE);
    }
    // The ways that lie before the selection.
    for plan in &state.plans.all {
        let Aim::Way { stops, now, again } = &plan.aim else {
            continue;
        };
        let Some(first) = plan.units.iter().find(|id| selection.units.contains(*id)) else {
            continue;
        };
        let Some(unit) = state.units.iter().find(|u| u.id == *first) else {
            continue;
        };
        let rest = stops[*now..].iter().map(|s| s.at);
        let round = stops[..if *again { *now + 1 } else { 0 }]
            .iter()
            .map(|s| s.at);
        let places: Vec<Vec2> = [unit.at].into_iter().chain(rest).chain(round).collect();
        for leg in places.windows(2) {
            let line = (0..=12).map(|i| flat(leg[0].lerp(leg[1], i as f32 / 12.0)));
            gizmos.linestrip(line, if *again { ATTACK } else { MOVE });
        }
    }
    let ring = |gizmos: &mut Gizmos, at: Vec2, radius: f32, color: Color| {
        let step = std::f32::consts::TAU / 64.0;
        gizmos.linestrip(
            (0..=64).map(|i| flat(at + Vec2::from_angle(i as f32 * step) * radius)),
            color,
        );
    };
    let working = !selection.units.is_empty()
        && state
            .units
            .iter()
            .any(|u| !u.unit.kind.is_soldier() && selection.units.contains(&u.id));
    if working || pointer.grid == Some(Grid::Buildings) || pointer.staking {
        for pit in state.pits.iter().filter(|p| p.owner == PLAYER) {
            ring(&mut gizmos, pit.at, pit.radius, WORK);
        }
    }
    let Some(map) = state.map.as_deref() else {
        return;
    };
    if let Some((at, radius)) = pointer.pit() {
        let standing = state.buildings.iter().map(|(_, b, _)| b.frame());
        let fits = pit::fits(map, &battle.terrain, &state.pits, standing, at, radius);
        let color = if fits { MOVE } else { ATTACK };
        ring(&mut gizmos, at, radius, color);
    }
    if let (Some((kind, at, angle)), Some(sea)) = (pointer.placed(), &state.sea) {
        use crate::sim::base;
        let shape = base::site(kind, at, angle);
        let (terrain, paved) = (&battle.terrain, state.paved());
        let fits = base::fits_turned((map, sea), terrain, &state.pits, paved, kind, shape)
            && !works::is_foreign(state, at)
            && level_enough(terrain, at, kind.def().half);
        let color = if fits { MOVE } else { ATTACK };
        let lift = if kind.is_flat() { 0.5 } else { 3.0 };
        frame(&mut gizmos, shape, color, [0.0, lift]);
        if let Some(link) = super::flight::link(&battle, kind, &shape) {
            let way = Shape::between(link.gate, link.foot, airfield::HALF_WIDTH);
            frame(&mut gizmos, way, WORK, [0.0, 0.0]);
        }
    }
}
