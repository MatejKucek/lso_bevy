//! News for the player (`UiAlerts.cs`, `AlertFeed.cs`): a list at the upper left; a click or Backspace goes there.

use super::camera::Rig;
use super::ui::{
    ALARM, Face, Icon, LIVELY, PLAIN, Picture, Press, TEXT, Taps, WARM, bold, button, cell, column,
    icon, one_line, put, view,
};
use super::{Battle, PLAYER};
use crate::sim::HEALTH_UNIT;
use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;

/// Lines in the list, and how long each stays.
const LINES: usize = 5;
const STAYS: f32 = 14.0;
/// The same thing at the same place is told again after so many seconds only.
const QUIET: f32 = 12.0;
const NEAR: f32 = 250.0;

pub struct Alert {
    pub words: String,
    pub at: Vec2,
    pub age: f32,
    /// Bad news.
    pub bad: bool,
    count: u32,
}

/// The newest last.
#[derive(Resource, Default)]
pub struct Alerts {
    pub list: Vec<Alert>,
    /// Where the last one was.
    last: Option<Vec2>,
    health: EntityHashMap<f32>,
    done: EntityHashMap<(bool, u32)>,
    tick: u32,
}

impl Alerts {
    pub fn tell(&mut self, words: &str, at: Vec2, bad: bool) {
        self.last = Some(at);
        let same = |a: &&mut Alert| a.words == words && a.age < QUIET && a.at.distance(at) < NEAR;
        if let Some(old) = self.list.iter_mut().find(same) {
            old.count += 1;
            return;
        }
        self.list.push(Alert {
            words: words.into(),
            at,
            age: 0.0,
            bad,
            count: 1,
        });
        if self.list.len() > LINES {
            self.list.remove(0);
        }
    }
}

/// Compares the newest state with the one before.
pub fn notice(time: Res<Time<Real>>, battle: Res<Battle>, mut alerts: ResMut<Alerts>) {
    let alerts = &mut *alerts;
    let dt = time.delta_secs();
    alerts.list.iter_mut().for_each(|a| a.age += dt);
    alerts.list.retain(|a| a.age < STAYS);
    let state = &battle.snapshot;
    if state.tick < alerts.tick {
        *alerts = Alerts::default();
    }
    if state.tick == alerts.tick {
        return;
    }
    alerts.tick = state.tick;
    let fresh = alerts.done.is_empty();
    let mine = |owner: u8| owner == PLAYER;
    for b in battle.happened.collapses.iter().filter(|b| mine(b.owner)) {
        alerts.tell(&format!("{} lost", b.kind.def().name), b.at, true);
    }
    for d in battle.happened.deaths.iter().filter(|d| mine(d.owner)) {
        alerts.tell("Units lost", d.at, true);
    }
    for (id, b, share) in state.buildings.iter().filter(|b| mine(b.1.owner)) {
        let health = share * b.kind.def().health as f32 * HEALTH_UNIT;
        if alerts
            .health
            .insert(*id, health)
            .is_some_and(|h| h > health + 1.0)
        {
            alerts.tell(&format!("{} under attack", b.kind.def().name), b.at, true);
        }
        let now = (b.done, b.made);
        let before = alerts.done.insert(*id, now);
        match before {
            Some((false, _)) if b.done => {
                alerts.tell(&format!("{} finished", b.kind.def().name), b.at, false);
            }
            Some((_, made)) if made < b.made => alerts.tell("Unit ready", b.rally, false),
            None if !fresh && b.done => {
                alerts.tell(&format!("{} finished", b.kind.def().name), b.at, false);
            }
            _ => {}
        }
    }
    if alerts.done.len() > state.buildings.len() {
        let there = |id: &Entity| state.buildings.iter().any(|b| b.0 == *id);
        alerts.done.retain(|id, _| there(id));
        alerts.health.retain(|id, _| there(id));
    }
}

pub fn jump(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    alerts: Res<Alerts>,
    mut rig: Single<&mut Rig>,
) {
    let clicked = taps.list.iter().find_map(|t| match t.press {
        Press::Alert(line) => alerts.list.iter().rev().nth(line).map(|a| a.at),
        _ => None,
    });
    let back = keys.just_pressed(KeyCode::Backspace);
    if let Some(at) = clicked.or(alerts.last.filter(|_| back)) {
        rig.focus = at;
    }
}

#[derive(Component)]
pub struct Line(usize);
/// What has happened, and how often.
#[derive(Component)]
pub struct LineText(usize, bool);
#[derive(Component)]
pub struct Sign(usize);

pub fn setup(mut commands: Commands, mut alerts: ResMut<Alerts>) {
    *alerts = Alerts::default();
    let place = Node {
        position_type: PositionType::Absolute,
        left: px(116),
        top: px(8),
        ..column(4.0)
    };
    commands.spawn(place).with_children(|list| {
        for i in 0..LINES {
            let node = Node {
                display: Display::None,
                padding: UiRect::axes(px(10), px(0)),
                column_gap: px(9),
                ..cell(256.0, 34.0)
            };
            list.spawn((Line(i), button(Press::Alert(i)), ALARM, node))
                .with_children(|line| {
                    line.spawn((Sign(i), icon(Icon::Warn, 18.0, WARM)));
                    let grow = Node {
                        flex_grow: 1.0,
                        flex_basis: px(0),
                        overflow: Overflow::clip(),
                        ..default()
                    };
                    line.spawn(grow).with_child((
                        LineText(i, false),
                        bold("", PLAIN, TEXT),
                        one_line(),
                    ));
                    line.spawn((LineText(i, true), bold("", PLAIN, TEXT), one_line()));
                });
        }
    });
}

pub fn show(
    alerts: Res<Alerts>,
    mut lines: Query<(&Line, &mut Node, &mut Face)>,
    mut signs: Query<(&Sign, &mut ImageNode)>,
    mut texts: Query<(&LineText, &mut Text)>,
) {
    let line = |i: usize| alerts.list.iter().rev().nth(i);
    for (i, mut node, mut face) in &mut lines {
        let alert = line(i.0);
        view(&mut node, alert.is_some());
        if let Some(alert) = alert {
            face.set_if_neq(if alert.bad { ALARM } else { Face::default() });
        }
    }
    for (i, mut image) in &mut signs {
        let Some(alert) = line(i.0) else { continue };
        let (sign, color) = if alert.bad {
            (Icon::Warn, WARM)
        } else {
            (Icon::Check, LIVELY)
        };
        let part = Some(Picture::from(sign).part);
        if image.rect != part {
            (image.rect, image.color) = (part, color);
        }
    }
    for (i, mut text) in &mut texts {
        let Some(alert) = line(i.0) else { continue };
        match (i.1, alert.count) {
            (false, _) => put(&mut text, alert.words.as_str()),
            (true, 1) => put(&mut text, ""),
            (true, n) => put(&mut text, format!("x{n}")),
        }
    }
}
