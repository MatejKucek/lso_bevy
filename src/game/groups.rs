//! The groups above the map (`GroupBarController.cs`): how strong each is and what it does, and the keys and
//! clicks that make, choose and feed them.

use super::minimap::{MARGIN, SIDE};
use super::select::{Pings, Pointer, Selection};
use super::ui::{Button, FAINT, LIVELY, Press, TEXT, Taps, Tip, WARM, button, card, text};
use super::{Battle, PLAYER};
use crate::sim::groups::{Doing, GROUPS, Group, Job, name};
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, Snapshot};
use bevy::math::vec3;
use bevy::prelude::*;

const FEED: Color = Color::linear_rgb(0.4, 0.8, 4.0);

#[derive(Component)]
pub struct Chip(usize);

/// The bar that shows a group's health.
#[derive(Component)]
pub struct Strength(usize);

#[derive(Component)]
pub enum Words {
    Name(usize),
    Count(usize),
    Lost(usize),
    Doing(usize),
}

pub fn setup(mut commands: Commands) {
    let place = Node {
        position_type: PositionType::Absolute,
        left: px(MARGIN - 2.0),
        bottom: px(SIDE as f32 + 2.0 * MARGIN),
        width: px(SIDE as f32 + 8.0),
        flex_wrap: FlexWrap::WrapReverse,
        ..default()
    };
    let line = || Node {
        width: percent(100),
        justify_content: JustifyContent::SpaceBetween,
        ..default()
    };
    commands.spawn(place).with_children(|groups| {
        for n in (1..GROUPS).chain([0]) {
            let node = Node {
                flex_direction: FlexDirection::Column,
                display: Display::None,
                ..card(126.0, 46.0)
            };
            let tip = "Selects the group; twice shows it. Right click adds the selection, or what the \
                       selected factory makes";
            groups
                .spawn((
                    Chip(n),
                    button(Press::Group(n)),
                    node,
                    Tip(tip.into()),
                ))
                .with_children(|chip| {
                    chip.spawn(line()).with_children(|line| {
                        line.spawn((Words::Name(n), text("", 13.0, TEXT)));
                        line.spawn(Node::default()).with_children(|numbers| {
                            numbers.spawn((Words::Count(n), text("", 13.0, TEXT)));
                            numbers.spawn((Words::Lost(n), text("", 13.0, WARM)));
                        });
                    });
                    chip.spawn(Node {
                        width: percent(100),
                        height: px(3),
                        ..default()
                    })
                    .with_child((
                        Strength(n),
                        Node {
                            width: percent(100),
                            ..default()
                        },
                        BackgroundColor(LIVELY),
                    ));
                    chip.spawn((Words::Doing(n), text("", 11.0, FAINT)));
                });
        }
    });
}

/// The group of the player's that is selected as a whole, and nobody else.
pub fn chosen(state: &Snapshot, selection: &Selection) -> Option<u8> {
    let whole = |g: &&Group| {
        g.owner == PLAYER
            && !g.units.is_empty()
            && g.units.len() == selection.units.len()
            && g.units.iter().all(|id| selection.units.contains(id))
    };
    state.groups.all.iter().find(whole).map(|g| g.number)
}

/// Digits and clicks on the groups.
pub fn act(
    time: Res<Time<Real>>,
    taps: Res<Taps>,
    keys: Res<ButtonInput<KeyCode>>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    pointer: Res<Pointer>,
    mut selection: ResMut<Selection>,
    mut pings: ResMut<Pings>,
    mut rig: Single<&mut super::camera::Rig>,
    mut last: Local<Option<(usize, f32)>>,
) {
    const DIGITS: [KeyCode; GROUPS] = [
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    let state = &battle.snapshot;
    if battle.is_changed() {
        let groups = &mut selection.bypass_change_detection().groups;
        for (n, units) in groups.iter_mut().enumerate() {
            let group = state.groups.find(PLAYER, n as u8);
            *units = group.map(|g| g.units.clone()).unwrap_or_default();
        }
    }
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    // An open grid has the digits for itself.
    let mut digits = DIGITS.iter().take_while(|_| pointer.grid.is_none());
    let mut group = digits.position(|k| keys.just_pressed(*k));
    let mut keep = (control || shift) && group.is_some();
    for tap in &taps.list {
        if let Press::Group(n) = tap.press {
            (group, keep) = (Some(n), tap.right);
        }
    }
    let Some(n) = group else { return };
    let number = n as u8;
    if keep && selection.units.is_empty() {
        // A factory sends what it makes to the group, or stops doing so.
        let factory = selection
            .building
            .and_then(|id| Some((id, state.building(id)?)));
        if let Some((building, b)) = factory
            && b.owner == PLAYER
            && b.kind.is_factory()
        {
            let fed = state.groups.feed(building).map(|f| f.number);
            runner.send(Command::Group(Job::Feed {
                owner: PLAYER,
                building,
                number: (fed != Some(number)).then_some(number),
            }));
            pings.show(b.at, FEED);
        }
        return;
    }
    if keep {
        // Shift and a right click add to the group.
        let mut units: Vec<Entity> = selection.units.iter().copied().collect();
        units.sort_unstable();
        runner.send(Command::Group(Job::Form {
            owner: PLAYER,
            number,
            units: units.clone(),
            add: !control,
        }));
        // It shows at once, even while time stands still.
        if !control {
            let old = selection.groups[n].iter().copied();
            units.extend(old.filter(|id| !selection.units.contains(id)));
        }
        selection.groups[n] = units.into();
        return;
    }
    selection.units = selection.groups[n].iter().copied().collect();
    selection.building = None;
    let now = time.elapsed_secs();
    let twice = last
        .replace((n, now))
        .is_some_and(|(m, t)| m == n && now - t < 0.35);
    if twice && let Some(group) = state.groups.find(PLAYER, number) {
        rig.focus = group.at;
    }
}

/// What the group does, in a few words.
fn doing(state: &Snapshot, group: &Group) -> String {
    let mut fronts = state.fronts.all.iter();
    let holds = fronts.any(|f| f.owner == PLAYER && f.group == Some(group.number));
    let mut words = match group.doing {
        Doing::Waiting if holds => "holds a front",
        Doing::Waiting => "waits",
        Doing::Going => "on the way",
        Doing::Fighting => "fights",
    }
    .to_owned();
    if group.together {
        words += ", as one";
    }
    if !group.coming.is_empty() {
        words += &format!("  +{}", group.coming.len());
    }
    words
}

pub fn write(
    battle: Res<Battle>,
    selection: Res<Selection>,
    mut chips: Query<(&Chip, &mut Node, &mut Button)>,
    mut bars: Query<(&Strength, &mut Node, &mut BackgroundColor), Without<Chip>>,
    mut words: Query<(&Words, &mut Text)>,
) {
    if !battle.is_changed() && !selection.is_changed() {
        return;
    }
    let state = &battle.snapshot;
    let group = |n: usize| state.groups.find(PLAYER, n as u8);
    let whole = chosen(state, &selection);
    let feed = selection.building.and_then(|id| state.groups.feed(id));
    for (chip, mut node, mut button) in &mut chips {
        let there = group(chip.0).is_some() || !selection.groups[chip.0].is_empty();
        let display = if there { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        let number = chip.0 as u8;
        let on = whole == Some(number) || feed.is_some_and(|f| f.number == number);
        if button.on != on {
            button.on = on;
        }
    }
    for (bar, mut node, mut color) in &mut bars {
        let share = group(bar.0).map_or(1.0, |g| g.health);
        let wide = percent((share * 100.0).round());
        if node.width != wide {
            node.width = wide;
        }
        color.set_if_neq(BackgroundColor(WARM.mix(&LIVELY, share)));
    }
    for (words, mut text) in &mut words {
        let line = match *words {
            Words::Name(n) => format!("{n} {}", name(n as u8)),
            Words::Count(n) => selection.groups[n].len().to_string(),
            Words::Lost(n) => match group(n).map_or(0, |g| g.lost) {
                0 => String::new(),
                lost => format!(" -{lost}"),
            },
            Words::Doing(n) => group(n).map(|g| doing(state, g)).unwrap_or_default(),
        };
        if text.0 != line {
            text.0 = line;
        }
    }
}

/// Where the selected factory sends what it makes.
pub fn show(battle: Res<Battle>, selection: Res<Selection>, mut gizmos: Gizmos) {
    let state = &battle.snapshot;
    let Some(id) = selection.building else { return };
    let Some(feed) = state.groups.feed(id) else {
        return;
    };
    if let (Some(b), Some(group)) = (state.building(id), state.groups.find(PLAYER, feed.number)) {
        let flat = |p: Vec2| vec3(p.x, battle.terrain.top(p) + 0.5, p.y);
        let line = (0..=32).map(|i| flat(b.at.lerp(group.at, i as f32 / 32.0)));
        gizmos.linestrip(line, FEED);
    }
}
