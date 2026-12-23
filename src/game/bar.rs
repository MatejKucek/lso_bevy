//! Buttons around the picture (`GroupBarController.cs`, `AbilityBar*.cs`): the groups above the map, the kinds
//! of units in the selection, and the orders they can get.

use super::arms::Abilities;
use super::keys::{ORDERS, Order};
use super::menu::Choice;
use super::minimap::{MARGIN, SIDE};
use super::select::{Pointer, Selection};
use super::ui::{
    Button, FAINT, LIVELY, Press, SHEET, TEXT, Taps, Tip, WARM, Wall, button, card, text,
};
use super::{Battle, PLAYER};
use crate::sim::runner::Runner;
use crate::sim::units::{Domain, UnitKind};
use bevy::ecs::entity::EntityHashMap;
use bevy::prelude::*;

/// Buttons in the row of kinds.
const KINDS: usize = 14;

#[derive(Component)]
pub struct GroupChip(usize);
#[derive(Component)]
pub struct GroupCount(usize);
/// The bar that shows a group's health.
#[derive(Component)]
pub struct GroupHealth(usize);

#[derive(Component)]
pub struct KindChip(usize);
#[derive(Component)]
pub struct KindCount(usize);

#[derive(Component)]
pub struct Orders;
#[derive(Component)]
pub struct OrderName(Order);

/// Clock and speed at the top right.
#[derive(Component)]
pub struct Clock;

/// What the selection consists of.
#[derive(Default, Clone, Copy, PartialEq)]
pub struct Makeup {
    pub any: bool,
    pub fighters: bool,
    pub workers: bool,
    /// Somebody who could ride, somebody who has passengers, a submarine, something that flies.
    walkers: bool,
    loaded: bool,
    boats: bool,
    aircraft: bool,
    arms: Abilities,
    /// A factory of the player's.
    pub factory: bool,
}

impl Makeup {
    fn allows(&self, order: Order) -> bool {
        match order {
            Order::Attack | Order::Patrol | Order::Follow => self.fighters,
            Order::Move | Order::Stop | Order::Hold => self.any,
            Order::Work => self.workers,
            Order::Board => self.walkers,
            Order::Unload => self.loaded,
            Order::Dive => self.boats,
            Order::Home | Order::Altitude => self.aircraft,
            Order::Rally => self.factory || !self.any,
            _ => self.arms.allows(order),
        }
    }
}

pub fn setup(mut commands: Commands) {
    let corner = |left: Val, right: Val, top: Val, bottom: Val| Node {
        position_type: PositionType::Absolute,
        left,
        right,
        top,
        bottom,
        ..default()
    };
    let above_map = px(SIDE as f32 + 2.0 * MARGIN);
    commands
        .spawn(Node {
            width: px(SIDE as f32 + 8.0),
            flex_wrap: FlexWrap::WrapReverse,
            ..corner(px(MARGIN - 2.0), Val::Auto, Val::Auto, above_map)
        })
        .with_children(|groups| {
            for n in (1..10).chain([0]) {
                let node = Node {
                    flex_direction: FlexDirection::Column,
                    display: Display::None,
                    padding: UiRect::all(px(3)),
                    ..card(48.0, 34.0)
                };
                groups
                    .spawn((
                        GroupChip(n),
                        button(Press::Group(n)),
                        node,
                        Tip(
                            "Selects the group; twice shows it. Right click adds the selection"
                                .into(),
                        ),
                    ))
                    .with_children(|chip| {
                        chip.spawn((GroupCount(n), text("", 13.0, TEXT)));
                        chip.spawn(Node {
                            width: percent(100),
                            height: px(3),
                            ..default()
                        })
                        .with_child((
                            GroupHealth(n),
                            Node {
                                width: percent(100),
                                ..default()
                            },
                            BackgroundColor(LIVELY),
                        ));
                    });
            }
        });
    commands
        .spawn(corner(
            px(SIDE as f32 + 2.0 * MARGIN + 4.0),
            Val::Auto,
            Val::Auto,
            px(MARGIN - 4.0),
        ))
        .with_children(|row| {
            for i in 0..KINDS {
                let node = Node {
                    display: Display::None,
                    ..card(0.0, 28.0)
                };
                row.spawn((
                    KindChip(i),
                    button(Press::Kind(UnitKind::WORKER)),
                    node,
                    Tip("Only these; right click: all but these".into()),
                ))
                .with_child((KindCount(i), text("", 13.0, TEXT)));
            }
        });
    commands
        .spawn((
            Orders,
            Wall,
            Node {
                width: px(4.0 * 100.0 + 12.0),
                flex_wrap: FlexWrap::Wrap,
                padding: UiRect::all(px(4)),
                border_radius: BorderRadius::all(px(6)),
                display: Display::None,
                flex_direction: FlexDirection::Row,
                ..corner(Val::Auto, px(MARGIN - 4.0), Val::Auto, px(MARGIN - 4.0))
            },
            BackgroundColor(SHEET),
        ))
        .with_children(|orders| {
            for key in ORDERS {
                orders
                    .spawn((
                        button(Press::Order(key.order)),
                        card(96.0, 30.0),
                        Tip(format!("{}  {}: {}", key.key, key.name, key.tip).into()),
                    ))
                    .with_children(|cell| {
                        cell.spawn((OrderName(key.order), text(key.name, 14.0, TEXT)));
                        cell.spawn(text(&key.key.replace("Ctrl ", "^"), 12.0, FAINT));
                    });
            }
        });
    commands
        .spawn(corner(Val::Auto, px(8), px(6), Val::Auto))
        .with_children(|row| {
            super::nation::openers(row);
            let mut add = |press: Choice, words: &str, tip: &'static str| {
                row.spawn((button(Press::Menu(press)), card(0.0, 26.0), Tip(tip.into())))
                    .with_child(text(words, 14.0, TEXT));
            };
            add(Choice::Slower, "-", "Slower (-)");
            add(Choice::Pause, "II", "Stop and go on (P)");
            add(Choice::Faster, "+", "Faster (+)");
            add(Choice::Escape, "Menu", "Menu and settings (Esc)");
        });
    commands.spawn((
        Clock,
        text("", 14.0, TEXT),
        corner(Val::Auto, px(12), px(38), Val::Auto),
    ));
}

/// Clicks on buttons do not reach the land behind them.
pub fn block(taps: Res<Taps>, mut pointer: ResMut<Pointer>) {
    if taps.over && !pointer.on_panel {
        pointer.on_panel = true;
    }
}

/// What a click on these buttons does to the selection.
pub fn act(
    time: Res<Time<Real>>,
    taps: Res<Taps>,
    keys: Res<ButtonInput<KeyCode>>,
    battle: Res<Battle>,
    mut selection: ResMut<Selection>,
    mut rig: Single<&mut super::camera::Rig>,
    mut last: Local<Option<(usize, f32)>>,
) {
    const DIGITS: [KeyCode; 10] = [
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
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let units = &battle.snapshot.units;
    let mut group = DIGITS.iter().position(|k| keys.just_pressed(*k));
    let mut keep = (control || shift) && group.is_some();
    for tap in &taps.list {
        match tap.press {
            Press::Group(n) => (group, keep) = (Some(n), tap.right),
            Press::Kind(kind) => {
                let kinds = units.iter().filter(|u| u.unit.kind == kind);
                let these: Vec<Entity> = kinds
                    .map(|u| u.id)
                    .filter(|id| selection.units.contains(id))
                    .collect();
                if tap.right {
                    these.iter().for_each(|id| {
                        selection.units.remove(id);
                    });
                } else {
                    selection.units = these.into_iter().collect();
                }
            }
            _ => {}
        }
    }
    let Some(n) = group else { return };
    if keep {
        let mut list: Vec<Entity> = selection.units.iter().copied().collect();
        if !control {
            // Shift and a right click add to the group.
            let more = selection.groups[n].iter().filter(|id| !list.contains(id));
            let more: Vec<Entity> = more.copied().collect();
            list.extend(more);
        }
        selection.groups[n] = list;
        return;
    }
    selection.units = selection.groups[n].iter().copied().collect();
    selection.building = None;
    let now = time.elapsed_secs();
    let twice = last
        .replace((n, now))
        .is_some_and(|(m, t)| m == n && now - t < 0.35);
    if twice {
        let chosen = units.iter().filter(|u| selection.units.contains(&u.id));
        let (sum, count) = chosen.fold((Vec2::ZERO, 0), |(s, n), u| (s + u.at, n + 1));
        if count > 0 {
            rig.focus = sum / count as f32;
        }
    }
}

/// Counts the groups and the selection, a few times a second.
pub fn write(
    time: Res<Time<Real>>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    pointer: Res<Pointer>,
    mut selection: ResMut<Selection>,
    mut since: Local<f32>,
    mut boxes: ParamSet<(
        Query<(&GroupChip, &mut Node, &mut Button)>,
        Query<(&GroupHealth, &mut Node, &mut BackgroundColor)>,
        Query<(&KindChip, &mut Node, &mut Button)>,
        Single<&mut Node, With<Orders>>,
        Query<(&mut Button, &mut Node)>,
    )>,
    mut texts: ParamSet<(
        Query<(&GroupCount, &mut Text)>,
        Query<(&KindCount, &mut Text)>,
        Query<(&OrderName, &mut Text, &mut TextColor)>,
        Single<&mut Text, With<Clock>>,
    )>,
) {
    *since += time.delta_secs();
    if *since < 0.1 && !selection.is_changed() && !pointer.is_changed() {
        return;
    }
    *since = 0.0;
    let state = &battle.snapshot;
    let show = |node: &mut Mut<Node>, on: bool| {
        let display = if on { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    };
    let write = |text: &mut Mut<Text>, words: String| {
        if text.0 != words {
            text.0 = words;
        }
    };

    // Whoever is in a group, and how he is.
    let mut groups = [(0u32, 0u32); 10];
    let mut kinds: Vec<(UnitKind, u32)> = Vec::new();
    let mut of: EntityHashMap<u16> = EntityHashMap::default();
    for (n, group) in selection.groups.iter().enumerate() {
        group
            .iter()
            .for_each(|id| *of.entry(*id).or_default() |= 1 << n);
    }
    let mut makeup = Makeup::default();
    makeup.arms.icbms = state.arms.icbms[PLAYER as usize];
    if !of.is_empty() || !selection.units.is_empty() {
        for u in state.units.iter().filter(|u| u.unit.owner == PLAYER) {
            if let Some(bits) = of.get_mut(&u.id) {
                for (n, group) in groups.iter_mut().enumerate() {
                    if *bits >> n & 1 != 0 {
                        *group = (group.0 + 1, group.1 + u32::from(u.health));
                    }
                }
                *bits |= 1 << 15;
            }
            if selection.units.contains(&u.id) {
                makeup.any = true;
                makeup.fighters |= u.unit.kind.fights();
                makeup.workers |= u.unit.kind.hauls();
                makeup.walkers |= u.unit.kind.walks();
                makeup.loaded |= u.aboard > 0;
                makeup.boats |= u.unit.kind.def().domain == Domain::Deep;
                makeup.aircraft |= u.unit.kind.flies();
                makeup.arms.add(u);
                match kinds.iter_mut().find(|k| k.0 == u.unit.kind) {
                    Some(kind) => kind.1 += 1,
                    None => kinds.push((u.unit.kind, 1)),
                }
            }
        }
    }
    // The dead leave their groups.
    if of.values().any(|bits| bits >> 15 == 0) {
        for group in &mut selection.bypass_change_detection().groups {
            group.retain(|id| of.get(id).is_some_and(|bits| bits >> 15 != 0));
        }
    }
    let building = state
        .buildings
        .iter()
        .find(|b| Some(b.0) == selection.building);
    makeup.factory = building.is_some_and(|(_, b, _)| b.owner == PLAYER && b.kind.is_factory());
    kinds.sort_by_key(|k| k.0.index());

    for (chip, mut node, mut button) in &mut boxes.p0() {
        show(&mut node, groups[chip.0].0 > 0);
        let group = &selection.groups[chip.0];
        let on = !group.is_empty()
            && group.len() == selection.units.len()
            && group.iter().all(|id| selection.units.contains(id));
        if button.on != on {
            button.on = on;
        }
    }
    for (bar, mut node, mut color) in &mut boxes.p1() {
        let (count, health) = groups[bar.0];
        let share = health as f32 / (count.max(1) * 255) as f32;
        let wide = percent((share * 100.0).round());
        if node.width != wide {
            node.width = wide;
        }
        color.set_if_neq(BackgroundColor(WARM.mix(&LIVELY, share)));
    }
    for (count, mut text) in &mut texts.p0() {
        write(&mut text, format!("{}: {}", count.0, groups[count.0].0));
    }
    for (chip, mut node, mut button) in &mut boxes.p2() {
        show(&mut node, chip.0 < kinds.len());
        if let Some(kind) = kinds.get(chip.0) {
            button.press = Press::Kind(kind.0);
        }
    }
    for (count, mut text) in &mut texts.p1() {
        if let Some((kind, n)) = kinds.get(count.0) {
            write(&mut text, format!("{n} {}", kind.def().name));
        }
    }
    show(
        &mut boxes.p3(),
        pointer.grid.is_none() && (makeup.any || makeup.factory || makeup.allows(Order::Launch)),
    );
    for (mut button, mut node) in &mut boxes.p4() {
        if let Press::Order(order) = button.press {
            // Without a selection there is only the button for the ICBMs.
            let usual = !order.is_special() && (makeup.any || makeup.factory);
            show(&mut node, usual || makeup.allows(order));
            let (off, on) = (!makeup.allows(order), pointer.armed == Some(order));
            if (button.off, button.on) != (off, on) {
                (button.off, button.on) = (off, on);
            }
        }
    }
    for (name, mut text, mut color) in &mut texts.p2() {
        if let Some(words) = makeup.arms.label(name.0) {
            write(&mut text, words);
        }
        let shade = if makeup.allows(name.0) {
            TEXT
        } else {
            super::ui::DIM
        };
        color.set_if_neq(TextColor(shade));
    }
    let seconds = (state.tick as f32 * crate::sim::units::DT) as u32;
    let speed = if runner.is_paused() {
        "stopped".into()
    } else {
        format!("x{}", runner.speed())
    };
    let clock = format!("{}:{:02}   {speed}", seconds / 60, seconds % 60);
    write(&mut texts.p3(), clock);
}
