//! Buttons around the picture (`AbilityBar*.cs`): the kinds of units in the selection, and the orders they can get.

use super::arms::Abilities;
use super::keys::{ORDERS, Order};
use super::menu::Choice;
use super::minimap::{MARGIN, SIDE};
use super::select::{Pointer, Selection};
use super::ui::{Button, FAINT, Press, SHEET, TEXT, Taps, Tip, Wall, button, card, text};
use super::{Battle, PLAYER};
use crate::sim::runner::Runner;
use crate::sim::units::{Domain, UnitKind};
use bevy::prelude::*;

/// Buttons in the row of kinds.
const KINDS: usize = 14;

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
    /// Exactly one of the groups.
    group: bool,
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
            Order::Together => self.group,
            Order::Front | Order::Plan => self.fighters,
            Order::Ferry => self.walkers || self.aircraft,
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
            super::orbital::opener(row);
            let mut add = |press: Choice, words: &str, tip: &'static str| {
                row.spawn((button(Press::Menu(press)), card(0.0, 26.0), Tip(tip.into())))
                    .with_child(text(words, 14.0, TEXT));
            };
            add(Choice::Slower, "-", "Slower (-)");
            add(Choice::Pause, "II", "Stop and go on (P)");
            add(Choice::Faster, "+", "Faster (+)");
            add(
                Choice::Stats,
                "Statistics",
                "How the match goes for each side",
            );
            add(Choice::Escape, "Menu", "Menu and settings (Esc)");
        });
    commands.spawn((
        Clock,
        text("", 14.0, TEXT),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: Color::BLACK,
        },
        corner(Val::Auto, px(12), px(38), Val::Auto),
    ));
}

/// Clicks on buttons do not reach the land behind them.
pub fn block(taps: Res<Taps>, mut pointer: ResMut<Pointer>) {
    if taps.over && !pointer.on_panel {
        pointer.on_panel = true;
    }
}

/// What a click on the kinds does to the selection.
pub fn act(taps: Res<Taps>, battle: Res<Battle>, mut selection: ResMut<Selection>) {
    let units = &battle.snapshot.units;
    for tap in &taps.list {
        let Press::Kind(kind) = tap.press else {
            continue;
        };
        let these: Vec<Entity> = units
            .iter()
            .filter(|u| u.unit.kind == kind && selection.units.contains(&u.id))
            .map(|u| u.id)
            .collect();
        if tap.right {
            these.iter().for_each(|id| {
                selection.units.remove(id);
            });
        } else {
            selection.units = these.into_iter().collect();
        }
    }
}

/// Counts the selection, a few times a second.
pub fn write(
    time: Res<Time<Real>>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    pointer: Res<Pointer>,
    selection: Res<Selection>,
    mut since: Local<f32>,
    mut boxes: ParamSet<(
        Query<(&KindChip, &mut Node, &mut Button)>,
        Single<&mut Node, With<Orders>>,
        Query<(&mut Button, &mut Node)>,
    )>,
    mut texts: ParamSet<(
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

    let mut kinds: Vec<(UnitKind, u32)> = Vec::new();
    let mut makeup = Makeup {
        group: super::groups::chosen(state, &selection).is_some(),
        ..default()
    };
    makeup.arms.icbms = state.arms.icbms[PLAYER as usize];
    if !selection.units.is_empty() {
        for u in state.units.iter().filter(|u| u.unit.owner == PLAYER) {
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
    let building = state
        .buildings
        .iter()
        .find(|b| Some(b.0) == selection.building);
    makeup.factory = building.is_some_and(|(_, b, _)| b.owner == PLAYER && b.kind.is_factory());
    kinds.sort_by_key(|k| k.0.index());

    for (chip, mut node, mut button) in &mut boxes.p0() {
        show(&mut node, chip.0 < kinds.len());
        if let Some(kind) = kinds.get(chip.0) {
            button.press = Press::Kind(kind.0);
        }
    }
    for (count, mut text) in &mut texts.p0() {
        if let Some((kind, n)) = kinds.get(count.0) {
            write(&mut text, format!("{n} {}", kind.def().name));
        }
    }
    show(
        &mut boxes.p1(),
        pointer.grid.is_none() && (makeup.any || makeup.factory || makeup.allows(Order::Launch)),
    );
    for (mut button, mut node) in &mut boxes.p2() {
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
    for (name, mut text, mut color) in &mut texts.p1() {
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
    write(&mut texts.p2(), clock);
}
