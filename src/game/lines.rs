//! Lines that are drawn on the land for units: fronts that they hold, and their ways in an operation. A drag draws freely, clicks set the corners
//! one by one until a right click, a double click or Enter ends the line.

use super::camera::Rig;
use super::keys::Order;
use super::operations::{Fresh, arrow, open};
use super::select::{Pings, Pointer, Selection};
use super::ui::{Press, Taps};
use super::{Battle, PLAYER};
use crate::sim::fronts;
use crate::sim::operations;
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, UnitView};
use crate::sim::terrain::Terrain;
use bevy::math::vec3;
use bevy::prelude::*;

/// The line that is being drawn.
#[derive(Resource, Default)]
pub struct Sketch {
    pub line: Vec<Vec2>,
    /// Where the left button was pressed on the screen, and whether the mouse has gone on since.
    held: Option<(Vec2, bool)>,
    /// Some of it was drawn with the button held down.
    free: bool,
    last_click: Option<(f32, Vec2)>,
}

const FRONT: Color = Color::linear_rgb(0.3, 1.6, 3.2);
const FAINT: Color = Color::linear_rgb(0.12, 0.5, 0.9);
const WAY: Color = Color::linear_rgb(3.4, 0.9, 0.15);

/// Points on the screen after which a click is a drag.
const DRAG: f32 = 14.0;

impl Sketch {
    fn clear(&mut self) {
        self.line.clear();
        (self.held, self.last_click, self.free) = (None, None, false);
    }

    /// The line up to where the mouse is.
    fn whole(&self, mouse: Option<Vec2>) -> Vec<Vec2> {
        let mut line = self.line.clone();
        if self.held.is_none_or(|h| !h.1) {
            line.extend(mouse);
        }
        line
    }

    /// Takes in what the mouse does. `true` when the line is finished.
    fn go_on(
        &mut self,
        now: f32,
        buttons: &ButtonInput<MouseButton>,
        enter: bool,
        pointer: &Pointer,
    ) -> bool {
        let (Some(screen), Some(ground)) = (pointer.screen, pointer.ground) else {
            return false;
        };
        if enter {
            return true;
        }
        if buttons.just_pressed(MouseButton::Left) && !pointer.on_panel {
            let twice = self
                .last_click
                .is_some_and(|(t, p)| now - t < 0.35 && p.distance(screen) < 6.0);
            if twice {
                return true;
            }
            self.line.push(ground);
            self.held = Some((screen, false));
            self.last_click = Some((now, screen));
        }
        if let Some((from, moved)) = &mut self.held {
            *moved |= from.distance(screen) > DRAG;
            let far = self.line.last().is_none_or(|p| p.distance(ground) > 5.0);
            if *moved && far {
                self.free = true;
                self.line.push(ground);
            }
            if buttons.just_released(MouseButton::Left) {
                let done = *moved;
                self.held = None;
                return done;
            }
        }
        false
    }
}

/// Draws with the mouse and sends the units to the line.
pub fn draw(
    time: Res<Time<Real>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    mut pointer: ResMut<Pointer>,
    mut sketch: ResMut<Sketch>,
    mut fresh: ResMut<Fresh>,
    mut pings: ResMut<Pings>,
) {
    let tapped = [Order::Front, Order::Plan];
    let tapped = tapped.into_iter().find(|o| taps.has(Press::Order(*o)));
    if tapped.is_some() && !selection.units.is_empty() {
        pointer.disarm();
        pointer.armed = tapped;
        sketch.clear();
        return;
    }
    if !pointer.armed.is_some_and(Order::is_line) {
        if !sketch.line.is_empty() {
            sketch.clear();
        }
        return;
    }
    let right = buttons.just_pressed(MouseButton::Right) && !pointer.on_panel;
    let enter = keys.just_pressed(KeyCode::Enter) || (right && sketch.line.len() > 1);
    let done = sketch.go_on(time.elapsed_secs(), &buttons, enter, &pointer);
    if !done && !right && !selection.units.is_empty() {
        return;
    }
    if done && sketch.line.len() > 1 {
        let mut off = (0.01 * spread(&sketch.line)).clamp(1.0, 12.0);
        // Places that have been clicked are meant, even if they lie on a straight line.
        let mut line = match sketch.free {
            true => fronts::straighten(&sketch.line, off),
            false => sketch.line.clone(),
        };
        while line.len() > operations::PLACES {
            off *= 1.5;
            line = fronts::straighten(&sketch.line, off);
        }
        pings.show(line[line.len() - 1], FRONT);
        let own = battle.snapshot.units.iter();
        let units = own
            .filter(|u| u.unit.owner == PLAYER && selection.units.contains(&u.id))
            .map(|u| u.id)
            .collect();
        runner.send(if pointer.armed == Some(Order::Plan) {
            let operation = open(&battle, &fresh);
            fresh.0 = false;
            Command::Operation(operations::Job::Draw {
                owner: PLAYER,
                operation,
                units,
                places: line,
            })
        } else {
            Command::Front {
                owner: PLAYER,
                units,
                line,
            }
        });
    }
    sketch.clear();
    pointer.armed = None;
}

/// How far the points lie apart.
fn spread(line: &[Vec2]) -> f32 {
    let all = line.iter().copied();
    let low = all.clone().reduce(Vec2::min).unwrap_or_default();
    let high = all.reduce(Vec2::max).unwrap_or_default();
    low.distance(high)
}

pub(super) fn lifted(terrain: &Terrain, p: Vec2) -> Vec3 {
    vec3(p.x, terrain.top(p) + 0.6, p.y)
}

/// The line over hills and valleys.
pub(super) fn drape(gizmos: &mut Gizmos, terrain: &Terrain, line: &[Vec2], color: Color) {
    for leg in line.windows(2) {
        let steps = (leg[0].distance(leg[1]) / 8.0).clamp(1.0, 96.0) as i32;
        let point = |i: i32| lifted(terrain, leg[0].lerp(leg[1], i as f32 / steps as f32));
        gizmos.linestrip((0..=steps).map(point), color);
    }
}

/// Teeth towards the enemy.
fn teeth(
    gizmos: &mut Gizmos,
    terrain: &Terrain,
    line: &[Vec2],
    side: f32,
    size: f32,
    color: Color,
) {
    for leg in line.windows(2) {
        let way = leg[1] - leg[0];
        let out = way.perp().normalize_or_zero() * side * size;
        let count = (way.length() / (size * 3.0)).clamp(1.0, 200.0) as i32;
        for i in 0..count {
            let foot = leg[0] + way * (i as f32 + 0.5) / count as f32;
            let half = way.normalize_or_zero() * size * 0.5;
            let corners = [foot - half, foot + out, foot + half];
            gizmos.linestrip(corners.map(|p| lifted(terrain, p)), color);
        }
    }
}

/// The own fronts, and the posts on the one that is being drawn.
pub fn show(
    battle: Res<Battle>,
    selection: Res<Selection>,
    pointer: Res<Pointer>,
    sketch: Res<Sketch>,
    rig: Single<&Rig>,
    mut gizmos: Gizmos,
) {
    let (state, terrain) = (&battle.snapshot, &battle.terrain);
    let size = (rig.distance * 0.012).clamp(2.0, 40.0);
    for front in state.fronts.all.iter().filter(|f| f.owner == PLAYER) {
        let mut men = front.posts.iter();
        let chosen = !selection.units.is_empty() && men.any(|p| selection.units.contains(&p.0));
        let color = if chosen { FRONT } else { FAINT };
        drape(&mut gizmos, terrain, &front.line, color);
        teeth(&mut gizmos, terrain, &front.line, front.side, size, color);
    }
    let line = sketch.whole(pointer.ground);
    if line.len() < 2 {
        return;
    }
    match pointer.armed {
        Some(Order::Plan) => {
            let size = (rig.distance * 0.012).clamp(3.0, 60.0);
            arrow(&mut gizmos, terrain, &line, size, WAY);
            return;
        }
        Some(Order::Front) => {}
        _ => return,
    }
    drape(&mut gizmos, terrain, &line, FRONT);
    let men: Vec<&UnitView> = state
        .units
        .iter()
        .filter(|u| selection.units.contains(&u.id) && !u.unit.kind.flies())
        .collect();
    if men.is_empty() {
        return;
    }
    let widest = men
        .iter()
        .map(|u| u.unit.kind.def().radius)
        .fold(0.0, f32::max);
    let middle = men.iter().map(|u| u.at).sum::<Vec2>() / men.len() as f32;
    let side = fronts::side(&line, middle);
    teeth(&mut gizmos, terrain, &line, side, size, FRONT);
    let turn = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    for place in fronts::posts(&line, side, men.len().min(600), fronts::pitch(widest)).0 {
        let at = Isometry3d::new(lifted(terrain, place), turn);
        gizmos.circle(at, widest.max(0.6), FRONT).resolution(8);
    }
}
