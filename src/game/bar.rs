//! The lower right (`AbilityBar*.cs`): what is selected, and under it the orders that can be given.

use super::arms::Abilities;
use super::hud::Chosen;
use super::keys::{ORDERS, Order};
use super::select::{Pointer, Selection};
use super::ui::{
    self, Button, FAINT, Icon, LARGE, PLAIN, Part, Parts, Picture, Press, Role, SMALL, Skin, TEXT,
    Taps, Tile, Tip, bold, button, column, icon, one_line, picture, plate, put, row, slab, text,
    view,
};
use super::{Battle, PLAYER};
use crate::sim::units::{Domain, UnitKind};
use bevy::prelude::*;

/// Kinds of units there is room for, and orders shown at a time.
const KINDS: usize = 15;
const CELLS: usize = 12;

#[derive(Component)]
pub struct KindChip(usize);
#[derive(Component)]
pub struct KindCount(usize);
#[derive(Component)]
pub struct KindPicture(usize);

/// The plate of the selection, the row of kinds on it, and the plate of the orders.
#[derive(Component, PartialEq, Clone, Copy)]
pub enum Plate {
    Selection,
    Kinds,
    Orders,
}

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

    /// The first ones are always at the same place, whoever is selected; then come those that can be given.
    fn orders(&self) -> Vec<Order> {
        const ALWAYS: Order = Order::Follow;
        let all = ORDERS.iter().map(|k| k.order);
        // Without a selection there is only the button for the ICBMs.
        let shows = |o: &Order| match o {
            Order::Rally => self.factory,
            o if *o as u8 <= ALWAYS as u8 => self.any,
            o => self.allows(*o),
        };
        all.filter(shows).collect()
    }
}

fn sign(order: Order) -> Icon {
    match order {
        Order::Attack => Icon::Attack,
        Order::Move => Icon::Move,
        Order::Stop => Icon::Stop,
        Order::Hold => Icon::Hold,
        Order::Patrol => Icon::Patrol,
        Order::Follow => Icon::Guard,
        Order::Work => Icon::Supply,
        Order::Rally => Icon::Stance,
        Order::Board => Icon::Board,
        Order::Unload => Icon::Unload,
        Order::Dive => Icon::Dive,
        Order::Home => Icon::Home,
        Order::Altitude => Icon::Altitude,
        Order::Together => Icon::Together,
        Order::Front => Icon::Front,
        Order::Ferry => Icon::Board,
        Order::Plan => Icon::Plan,
        Order::Stance => Icon::Stance,
        Order::Ammo => Icon::Rounds,
        Order::Shell => Icon::Danger,
        Order::LayMines => Icon::Mine,
        Order::ClearMines => Icon::Clear,
        Order::Launch => Icon::Icbm,
    }
}

const WIDE: f32 = 352.0;

pub fn setup(mut commands: Commands) {
    let place = Node {
        position_type: PositionType::Absolute,
        right: px(0),
        bottom: px(0),
        width: px(WIDE),
        ..column(4.0)
    };
    commands.spawn(place).with_children(|side| {
        let node = Node {
            display: Display::None,
            padding: UiRect::all(px(5)),
            ..column(3.0)
        };
        side.spawn((Plate::Selection, plate(node)))
            .with_children(|sheet| {
                let node = Node {
                    flex_wrap: FlexWrap::Wrap,
                    row_gap: px(4),
                    ..row(4.0)
                };
                sheet.spawn((Plate::Kinds, node)).with_children(|row| {
                    (0..KINDS).for_each(|i| chip(row, i));
                });
                let node = Node {
                    margin: UiRect::horizontal(px(4)),
                    ..default()
                };
                sheet.spawn((Chosen, node, text("", PLAIN, FAINT)));
            });
        let node = Node {
            display: Display::None,
            padding: UiRect::all(px(6)),
            flex_wrap: FlexWrap::Wrap,
            column_gap: px(4),
            row_gap: px(4),
            ..default()
        };
        side.spawn((Plate::Orders, plate(node)))
            .with_children(|orders| {
                for key in ORDERS {
                    let tip = format!("{}  {}: {}", key.key, key.name, key.tip);
                    order(orders, Press::Order(key.order), sign(key.order), tip);
                }
                order(orders, Press::More, Icon::More, "The other orders".into());
            });
    });
}

fn chip(row: &mut ChildSpawnerCommands, i: usize) {
    let node = Node {
        display: Display::None,
        padding: UiRect::new(px(4), px(6), px(0), px(0)),
        justify_content: JustifyContent::SpaceBetween,
        ..slab(64.8, 38.0)
    };
    let kind = UnitKind::WORKER;
    let tip = Tip("".into());
    row.spawn((KindChip(i), button(Press::Kind(kind)), Skin::Key, node, tip))
        .with_children(|cell| {
            cell.spawn((KindPicture(i), picture(Picture::unit(kind), 28.0, 28.0)));
            cell.spawn((KindCount(i), bold("", LARGE, TEXT), one_line()));
        });
}

fn order(orders: &mut ChildSpawnerCommands, press: Press, sign: Icon, tip: String) {
    let node = Node {
        flex_direction: FlexDirection::Column,
        overflow: Overflow::clip(),
        // A little less than there is room for, or rounding breaks the row in a small window.
        ..slab(81.6, 47.0)
    };
    orders
        .spawn((button(press), Skin::Key, node, Tip(tip.into())))
        .with_children(|cell| {
            cell.spawn(icon(sign, 20.0, TEXT));
            cell.spawn((Part(press, Role::Name), bold("", PLAIN, TEXT), one_line()));
            let corner = Node {
                position_type: PositionType::Absolute,
                left: px(4),
                top: px(4),
                ..default()
            };
            // The key is where all buttons have it.
            cell.spawn(corner).with_children(|corner| {
                corner.spawn(ui::tag()).with_child((
                    Part(press, Role::Side),
                    bold("", SMALL, TEXT),
                    one_line(),
                ));
            });
        });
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
    pointer: Res<Pointer>,
    taps: Res<Taps>,
    selection: Res<Selection>,
    mut since: Local<f32>,
    mut page: Local<(usize, Vec<Order>)>,
    mut plates: Query<(&Plate, &mut Node), (Without<Button>, Without<Part>)>,
    mut buttons: ParamSet<(Parts, Query<(&KindChip, &mut Button, &mut Tip, &mut Node)>)>,
    mut pictures: Query<(&KindPicture, &mut ImageNode), Without<Part>>,
    mut counts: Query<(&KindCount, &mut Text), (Without<Part>, Without<Chosen>)>,
    chosen: Single<&Text, (With<Chosen>, Without<Part>)>,
) {
    let more = taps.has(Press::More);
    *since += time.delta_secs();
    if *since < 0.1 && !selection.is_changed() && !pointer.is_changed() && !more {
        return;
    }
    *since = 0.0;
    let state = &battle.snapshot;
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
    let building = selection.building.and_then(|id| state.building(id));
    makeup.factory = building.is_some_and(|b| b.owner == PLAYER && b.kind.is_factory());
    // The most first, so that whoever finds no room matters least.
    kinds.sort_by_key(|k| (std::cmp::Reverse(k.1), k.0.index()));

    for (chip, mut button, mut tip, mut node) in &mut buttons.p1() {
        view(&mut node, chip.0 < kinds.len());
        let Some((kind, _)) = kinds.get(chip.0) else {
            continue;
        };
        if button.press != Press::Kind(*kind) || tip.0.is_empty() {
            button.press = Press::Kind(*kind);
            let name = state.designs.name(PLAYER, *kind);
            tip.0 = format!("{name}: only these; right click: all but these").into();
        }
    }
    for (place, mut image) in &mut pictures {
        if let Some((kind, _)) = kinds.get(place.0) {
            let part = Some(Picture::unit(*kind).part);
            if image.rect != part {
                image.rect = part;
            }
        }
    }
    for (count, mut text) in &mut counts {
        if let Some((_, n)) = kinds.get(count.0) {
            put(&mut text, n.to_string());
        }
    }

    let orders = makeup.orders();
    let (page, before) = &mut *page;
    // Others are selected: the usual orders come first again.
    if *before != orders {
        *page = 0;
        before.clone_from(&orders);
    }
    let pages = if orders.len() > CELLS {
        orders.len().div_ceil(CELLS - 1)
    } else {
        1
    };
    if more {
        *page += 1;
    }
    *page %= pages;
    let shown = if pages > 1 {
        let rest = orders.chunks(CELLS - 1).nth(*page);
        rest.unwrap_or_default()
    } else {
        &orders[..]
    };
    for (plate, mut node) in &mut plates {
        let on = match plate {
            Plate::Selection => !kinds.is_empty() || !chosen.0.is_empty(),
            Plate::Kinds => !kinds.is_empty(),
            Plate::Orders => !shown.is_empty(),
        };
        view(&mut node, on);
    }
    // An open panel has the keys for itself.
    let keys = pointer.grid.is_none();
    let look = |press: Press| match press {
        Press::More => (pages > 1).then(|| Tile {
            name: "More".into(),
            side: (format!("{}/{pages}", *page + 1), FAINT),
            ..default()
        }),
        Press::Order(order) if shown.contains(&order) => {
            let key = ORDERS.iter().find(|k| k.order == order)?;
            let name = makeup.arms.label(order);
            Some(Tile {
                on: pointer.armed == Some(order),
                off: !makeup.allows(order),
                name: name.unwrap_or_else(|| key.name.into()),
                side: if keys {
                    (key.key.replace("Ctrl ", "^"), TEXT)
                } else {
                    (String::new(), FAINT)
                },
                ..default()
            })
        }
        _ => None,
    };
    let mine = |p| matches!(p, Press::Order(_) | Press::More);
    ui::dress(&mut buttons.p0(), mine, look);
}
