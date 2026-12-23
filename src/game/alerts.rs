//! News for the player (`UiAlerts.cs`, `AlertFeed.cs`): a list at the left; a click or Backspace goes there.

use super::camera::Rig;
use super::ui::{LIVELY, Press, TEXT, Taps, WARM, button, card, text};
use super::{Battle, PLAYER};
use crate::sim::HEALTH_UNIT;
use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;

/// Lines in the list, and how long each stays.
const LINES: usize = 7;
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
#[derive(Component)]
pub struct LineText(usize);

pub fn setup(mut commands: Commands, mut alerts: ResMut<Alerts>) {
    *alerts = Alerts::default();
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: px(8),
            top: px(112),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            ..default()
        })
        .with_children(|list| {
            for i in 0..LINES {
                let node = Node {
                    display: Display::None,
                    ..card(0.0, 26.0)
                };
                list.spawn((Line(i), button(Press::Alert(i)), node))
                    .with_child((LineText(i), text("", 14.0, TEXT)));
            }
        });
}

pub fn show(
    alerts: Res<Alerts>,
    mut lines: Query<(&Line, &mut Node)>,
    mut texts: Query<(&LineText, &mut Text, &mut TextColor)>,
) {
    let line = |i: usize| alerts.list.iter().rev().nth(i);
    for (i, mut node) in &mut lines {
        let display = if line(i.0).is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    for (i, mut text, mut color) in &mut texts {
        let Some(alert) = line(i.0) else { continue };
        let words = match alert.count {
            1 => alert.words.clone(),
            n => format!("{} x{n}", alert.words),
        };
        if text.0 != words {
            text.0 = words;
        }
        let shade = if alert.bad { WARM } else { LIVELY };
        color.set_if_neq(TextColor(
            shade.with_alpha((STAYS - alert.age).clamp(0.2, 1.0)),
        ));
    }
}
