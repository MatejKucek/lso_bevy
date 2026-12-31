//! What there is of money and goods, the clock with the buttons for everything else, what a click means now, and
//! what there is to know about the selection.

use super::arms;
use super::flight;
use super::keys::Order;
use super::menu::Choice;
use super::orbital;
use super::overlays;
use super::panel::{self, FIVE};
use super::select::{Pointer, Selection};
use super::ui::{
    self, DARK, FAINT, HUGE, Icon, PLAIN, Press, SMALL, Skin, TEXT, Tip, WARM, Wall, bold, button,
    cell, column, icon, one_line, plate, put, row, slab, text, view,
};
use super::works::Draft;
use super::{Battle, PLAYER, nation};
use crate::render::mass::Mass;
use crate::sim::buildings::BuildingKind;
use crate::sim::nation::{perks::Stat, relations::Stance};
use crate::sim::runner::Runner;
use crate::sim::units::{DT, Good};
use crate::sim::{Building, OWNERS};
use bevy::prelude::*;
use std::collections::VecDeque;

/// Numbers for whoever works on the program; Ctrl+F1 shows them.
#[derive(Component)]
pub struct Status;

/// About the selection, in the plate at the lower right.
#[derive(Component)]
pub struct Chosen;

/// Beside the mouse: what the next click does.
#[derive(Component)]
pub struct Hint;
#[derive(Component)]
pub struct HintText;

/// Of money, people, steel, oil and chips, and of workers without work as the last.
#[derive(Component)]
pub struct Stock(usize);
const IDLE: usize = 5;

#[derive(Component, Clone, Copy, PartialEq)]
pub enum Words {
    Name(usize),
    Count(usize),
    /// How much comes or goes in a second, and how much finds room.
    Rate(usize),
    Room(usize),
    Clock,
    Speed,
}

/// The icon of a good, and the one that says that it is missing.
#[derive(Component)]
pub struct Sign(usize, bool);

/// How much there was, once a second, and the goods all buildings together have room for.
#[derive(Default)]
pub struct Past {
    list: VecDeque<panel::Five>,
    room: [i32; 3],
}

pub fn setup(mut commands: Commands) {
    let corner = |left: Val, right: Val, top: Val| Node {
        position_type: PositionType::Absolute,
        left,
        right,
        top,
        ..default()
    };
    let hidden = Node {
        display: Display::None,
        padding: UiRect::all(px(8)),
        ..corner(px(380), Val::Auto, px(8))
    };
    commands
        .spawn((hidden, BackgroundColor(DARK.with_alpha(0.8))))
        .insert(Status)
        .with_child(text("", 13.0, TEXT));

    let node = Node {
        padding: UiRect::all(px(6)),
        align_items: AlignItems::Center,
        ..column(4.0)
    };
    let node = Node {
        position_type: PositionType::Absolute,
        right: px(0),
        top: px(0),
        ..node
    };
    commands.spawn(plate(node)).with_children(clock);

    let node = Node {
        display: Display::None,
        padding: UiRect::axes(px(11), px(6)),
        border: UiRect::all(px(1)),
        max_width: px(420),
        ..corner(px(0), Val::Auto, px(0))
    };
    let edge = BorderColor::all(FAINT);
    commands
        .spawn((Hint, node, BackgroundColor(DARK), edge, GlobalZIndex(20)))
        .with_child((HintText, bold("", PLAIN, TEXT)));
}

/// Money and goods with what comes in, and workers without work; the lowest row of the panels in the middle.
pub fn stocks(line: &mut ChildSpawnerCommands) {
    let node = |wide: f32| Node {
        min_width: px(wide),
        padding: UiRect::axes(px(8), px(0)),
        justify_content: JustifyContent::Start,
        column_gap: px(7),
        ..cell(0.0, 36.0)
    };
    let clear = || (BackgroundColor(Color::NONE), BorderColor::all(Color::NONE));
    for (i, (sign, name)) in FIVE.into_iter().enumerate() {
        let wide = if i == 0 { 152.0 } else { 124.0 };
        line.spawn((Stock(i), Wall, Tip("".into()), node(wide), clear()))
            .with_children(|cell| {
                cell.spawn((Sign(i, false), icon(sign, 20.0, FAINT)));
                cell.spawn((Sign(i, true), icon(Icon::Warn, 20.0, WARM)));
                let mut name = name.to_owned();
                name[..1].make_ascii_uppercase();
                cell.spawn((Words::Name(i), bold(name, PLAIN, TEXT), one_line()));
                cell.spawn((Words::Count(i), bold("", HUGE, TEXT), one_line()));
                cell.spawn(column(0.0)).with_children(|side| {
                    side.spawn((Words::Rate(i), bold("", SMALL, FAINT), one_line()));
                    if i >= 2 {
                        side.spawn((Words::Room(i), text("", SMALL, FAINT), one_line()));
                    }
                });
            });
    }
    let node = Node {
        padding: UiRect::axes(px(8), px(0)),
        column_gap: px(6),
        margin: UiRect::left(px(4)),
        ..slab(0.0, 34.0)
    };
    line.spawn((
        Stock(IDLE),
        button(Press::Idle),
        Skin::Key,
        Tip("".into()),
        node,
    ))
    .with_children(|cell| {
        ui::key(cell, ".");
        cell.spawn(icon(Icon::Supply, 18.0, TEXT));
        cell.spawn((Words::Count(IDLE), bold("", PLAIN, TEXT), one_line()));
    });
}

fn clock(side: &mut ChildSpawnerCommands) {
    side.spawn((Words::Clock, bold("", HUGE, TEXT), one_line()));
    side.spawn(row(2.0)).with_children(|line| {
        for (choice, tip) in [
            (Choice::Slower, "Slower (-)"),
            (Choice::Pause, "Stop and go on (P)"),
            (Choice::Faster, "Faster (+)"),
        ] {
            let wide = if choice == Choice::Pause { 34.0 } else { 24.0 };
            let node = slab(wide, 28.0);
            line.spawn((
                button(Press::Menu(choice)),
                Skin::Key,
                node,
                Tip(tip.into()),
            ))
            .with_children(|cell| {
                match choice {
                    Choice::Slower => cell.spawn(icon(Icon::Minus, 14.0, TEXT)),
                    Choice::Faster => cell.spawn(icon(Icon::Plus, 14.0, TEXT)),
                    _ => cell.spawn((Words::Speed, bold("", PLAIN, TEXT), one_line())),
                };
            });
        }
    });
    let grid = Node {
        width: px(86),
        flex_wrap: FlexWrap::Wrap,
        column_gap: px(2),
        row_gap: px(3),
        ..default()
    };
    side.spawn(grid).with_children(|grid| {
        let menu = Press::Menu;
        for (press, sign, key, tip) in [
            (
                Press::Nation(nation::Act::Open(nation::Page::Research)),
                Icon::Research,
                "N",
                "Research and regime (N)",
            ),
            (
                Press::Nation(nation::Act::Open(nation::Page::Players)),
                Icon::Players,
                "U",
                "Players: war, peace, alliances, gifts (U)",
            ),
            (
                Press::Orbital(orbital::Act::Open),
                Icon::Orbit,
                "K",
                "Launch pads and satellites (K)",
            ),
            (Press::Market, Icon::Market, "M", "Market (M)"),
            (
                menu(Choice::Stats),
                Icon::Stats,
                "Stats",
                "How the match goes for each side",
            ),
            (
                menu(Choice::Escape),
                Icon::Menu,
                "Esc",
                "Menu and settings (Esc)",
            ),
        ] {
            let node = Node {
                flex_direction: FlexDirection::Column,
                ..slab(42.0, 44.0)
            };
            grid.spawn((button(press), Skin::Switch, node, Tip(tip.into())))
                .with_children(|cell| {
                    cell.spawn(icon(sign, 20.0, TEXT));
                    let key = (bold(key, SMALL, FAINT), one_line());
                    if sign == Icon::Research {
                        cell.spawn((nation::Label, key));
                    } else {
                        cell.spawn(key);
                    }
                });
        }
    });
}

/// Thousands apart.
fn grouped(n: i32) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::from(if n < 0 { "-" } else { "" });
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Goods, the clock and the speed, a few times a second.
pub fn count(
    time: Res<Time<Real>>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    mut last: Local<(f32, f32, bool)>,
    mut past: Local<Past>,
    mut noted: Local<u32>,
    mut boxes: Query<(
        &Stock,
        &mut Node,
        &mut Tip,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
    mut signs: Query<(&Sign, &mut Node), Without<Stock>>,
    mut words: Query<(&Words, &mut Text, &mut TextColor)>,
) {
    /// The rate is that of so many seconds.
    const SPAN: usize = 10;
    // The speed follows its buttons at once.
    let (since, pace) = (
        last.0 + time.delta_secs(),
        (runner.speed(), runner.is_paused()),
    );
    if since < 0.1 && pace == (last.1, last.2) && !past.list.is_empty() {
        last.0 = since;
        return;
    }
    *last = (0.0, pace.0, pace.1);
    let state = &battle.snapshot;
    let side = &state.economy.side[PLAYER as usize];
    let stock = panel::have(side);
    let second = (state.tick as f32 * DT) as u32;
    if state.tick < *noted {
        past.list.clear();
        *noted = 0;
    }
    if past.list.is_empty() || second > (*noted as f32 * DT) as u32 {
        *noted = state.tick;
        past.list.push_back(stock);
        if past.list.len() > SPAN + 1 {
            past.list.pop_front();
        }
        past.room = [0; 3];
        let mine = |b: &&(Entity, Building, f32)| b.1.owner == PLAYER && b.1.done;
        for (_, b, _) in state.buildings.iter().filter(mine) {
            for (sum, room) in past.room.iter_mut().zip(b.kind.def().room) {
                *sum += room;
            }
        }
    }
    let rate = |i: usize| match i {
        0 | 1 => side.income[i] as f32,
        _ => (stock[i] - past.list[0][i]) as f32 / (past.list.len().max(2) - 1) as f32,
    };
    let waits = panel::stall(state).and_then(|s| s.1);
    let low = |i: usize| i < IDLE && Some(FIVE[i].0) == waits;
    let crew = &side.crew;
    for (cell, mut node, mut tip, mut back, mut edge) in &mut boxes {
        let i = cell.0;
        view(&mut node, i != IDLE || crew.idle > 0);
        let (shade, line) = if low(i) {
            (ui::ALARM.back, ui::ALARM.edge)
        } else {
            (Color::NONE, Color::NONE)
        };
        if i != IDLE {
            back.set_if_neq(BackgroundColor(shade));
            edge.set_if_neq(BorderColor::all(line));
        }
        let line = if i == IDLE {
            format!(
                "Workers and trucks: {}\n{} dig, {} haul, {} build, {} held\n{} idle: a click or the key . goes to the next",
                crew.all(),
                crew.digging,
                crew.hauling,
                crew.building,
                crew.held,
                crew.idle,
            )
        } else if i >= 2 {
            let room = past.room[i - 2];
            format!(
                "{}: {:+.1} a second, room for {} in all buildings",
                FIVE[i].1,
                rate(i),
                grouped(room)
            )
        } else {
            format!("{}: {:+.1} a second", FIVE[i].1, rate(i))
        };
        if tip.0 != line {
            tip.0 = line.into();
        }
    }
    for (sign, mut node) in &mut signs {
        view(&mut node, low(sign.0) == sign.1);
    }
    for (what, mut text, mut color) in &mut words {
        let mut shade = color.0;
        let line = match *what {
            Words::Name(i) if low(i) => {
                let mut name = FIVE[i].1.to_owned();
                name[..1].make_ascii_uppercase();
                name
            }
            Words::Rate(i) => {
                let rate = rate(i);
                shade = if rate < -0.05 || low(i) { WARM } else { FAINT };
                match rate {
                    r if r.abs() < 0.05 => "+0/s".into(),
                    r => format!("{r:+.1}/s"),
                }
            }
            Words::Room(i) => format!("of {}", grouped(past.room[i - 2])),
            Words::Name(_) => String::new(),
            Words::Count(IDLE) => format!("{} idle", crew.idle),
            Words::Count(0) => format!("${}", grouped(stock[0])),
            Words::Count(i) => grouped(stock[i]),
            Words::Clock => format!("{}:{:02}", second / 60, second % 60),
            Words::Speed => {
                let stopped = runner.is_paused();
                shade = if stopped { WARM } else { TEXT };
                if stopped {
                    "II".into()
                } else {
                    format!("x{}", runner.speed())
                }
            }
        };
        put(&mut text, line);
        if matches!(*what, Words::Speed | Words::Rate(_)) {
            color.set_if_neq(TextColor(shade));
        }
    }
}

/// What the next click on the land does, if that is something special.
fn next(battle: &Battle, pointer: &Pointer, draft: &Draft, space: &orbital::Space) -> String {
    match (pointer.building, pointer.armed) {
        _ if pointer.drawing.is_some() => draft.words.clone(),
        _ if pointer.orbital.is_some() => space.words.clone(),
        _ if pointer.staking => "Pit: drag from one edge to the other".into(),
        (Some(kind), _) => format!(
            "Place: {}   (Shift: several, drag or Ctrl+wheel: turn){}",
            kind.def().name,
            flight::hint(battle, pointer)
        ),
        _ if pointer.layout.is_some() => {
            "Place the layout   (Shift: several, drag or Ctrl+wheel: turn)".into()
        }
        (_, Some(Order::Attack)) => "Attack: click a place".into(),
        (_, Some(Order::Patrol)) => "Patrol: click a place".into(),
        (_, Some(Order::Unload)) => "Unload: click a place".into(),
        (_, Some(Order::Front)) => {
            "Front: drag a line, or click its corners and end it with a right click".into()
        }
        (_, Some(Order::Plan)) => {
            "Operation: click where they gather, then the places on their way, and end it with a right click"
                .into()
        }
        (_, Some(Order::Ferry)) => {
            "By transport: click where to, or an own factory whose units these shall carry".into()
        }
        (_, Some(Order::Follow)) => "Guard: click an own unit".into(),
        (_, Some(order)) => arms::hint(order).unwrap_or("Move: click a place").into(),
        _ => String::new(),
    }
}

/// The hint goes with the mouse.
pub fn hint(
    battle: Res<Battle>,
    pointer: Res<Pointer>,
    draft: Res<Draft>,
    (space, layers): (Res<orbital::Space>, Res<overlays::Layers>),
    scale: Res<UiScale>,
    window: Option<Single<&Window>>,
    mut node: Single<&mut Node, With<Hint>>,
    mut text: Single<&mut Text, With<HintText>>,
) {
    let mut words = next(&battle, &pointer, &draft, &space);
    if let Some(found) = overlays::find(&battle, *layers, &pointer) {
        words = match words.is_empty() {
            true => found,
            false => format!("{found}\n{words}"),
        };
    }
    let at = pointer.screen.filter(|_| !pointer.on_panel);
    view(&mut node, at.is_some() && !words.is_empty());
    let (Some(at), Some(window)) = (at, window) else {
        return;
    };
    if words.is_empty() {
        return;
    }
    put(&mut text, words);
    let (at, size) = (at / scale.0, window.size() / scale.0);
    let left = at.x > size.x * 0.7;
    let place = (
        if left { Val::Auto } else { px(at.x + 26.0) },
        if left {
            px(size.x - at.x + 26.0)
        } else {
            Val::Auto
        },
        px((at.y - 17.0).max(0.0)),
    );
    if (node.left, node.right, node.top) != place {
        (node.left, node.right, node.top) = place;
    }
}

pub fn write(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    battle: Res<Battle>,
    selection: Res<Selection>,
    mass: Option<Res<Mass>>,
    mut frame: Local<(f32, f32)>,
    mut status: Single<(&mut Node, &Children), With<Status>>,
    mut texts: Query<&mut Text, Without<Chosen>>,
    mut chosen: Single<&mut Text, With<Chosen>>,
) {
    let (average, since) = &mut *frame;
    *average += (time.delta_secs() - *average) * 0.05;
    *since += time.delta_secs();
    let (node, children) = &mut *status;
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if control && keys.just_pressed(KeyCode::F1) {
        let hidden = node.display == Display::None;
        view(node, hidden);
    }
    if *since < 0.2 && !selection.is_changed() {
        return;
    }
    *since = 0.0;
    let s = &battle.snapshot;
    if node.display != Display::None
        && let Ok(mut text) = texts.get_mut(children[0])
    {
        let foes = s.relations.enemies(PLAYER);
        let all = |count: &[u32; OWNERS]| -> u32 {
            let list = count.iter().enumerate();
            list.filter(|(o, _)| foes >> o & 1 != 0).map(|n| n.1).sum()
        };
        text.0 = format!(
            "{:.0} FPS   tick {:.1} ms\nown {}  lost {}\nenemy {}  lost {}\nmoving {}  awake {}  routes waiting {}  drawn {}",
            1.0 / average.max(1e-4),
            s.timing.total(),
            s.stats.units[PLAYER as usize],
            s.stats.lost[PLAYER as usize],
            all(&s.stats.units),
            all(&s.stats.lost),
            s.stats.moving,
            s.stats.awake,
            s.nav_waiting,
            mass.map_or(0, |m| m.drawn),
        );
    }
    let words = match selection.building {
        Some(id) => about(&battle, id),
        None => {
            aboard(&battle, &selection)
                + &flight::about(&battle, &selection)
                + &arms::ranks(&battle, &selection)
        }
    };
    put(&mut chosen, words.trim());
}

/// How many ride with the selected units.
fn aboard(battle: &Battle, selection: &Selection) -> String {
    if selection.units.is_empty() {
        return String::new();
    }
    let units = battle.snapshot.units.iter();
    let chosen = units.filter(|u| u.aboard > 0 && selection.units.contains(&u.id));
    match chosen.map(|u| u32::from(u.aboard)).sum::<u32>() {
        0 => String::new(),
        n => format!("{n} aboard"),
    }
}

/// What there is to know about a building.
fn about(battle: &Battle, id: Entity) -> String {
    let mut list = battle.snapshot.buildings.iter();
    let Some((_, b, health)) = list.find(|b| b.0 == id) else {
        return String::new();
    };
    let def = b.kind.def();
    let mut line = format!("{}   {:.0} % intact", def.name, health.min(1.0) * 100.0);
    if b.owner != PLAYER {
        return line
            + match battle.snapshot.relations.stance(PLAYER, b.owner) {
                Stance::War => "   enemy",
                Stance::Peace => "   at peace",
                Stance::Allied => "   ally",
            };
    }
    for good in Good::ALL {
        let g = good as usize;
        let most = if b.done {
            def.room[g]
        } else {
            def.cost.goods[g]
        };
        if most > 0 {
            line += &format!("   {} {}/{most}", ["steel", "oil", "chips"][g], b.stock[g]);
        }
    }
    if !b.done {
        return format!("Site: {line}");
    }
    if b.ore > 0.0 {
        line += &format!("   ore {:.0} m³", b.ore);
    }
    if let Some(kind) = b.making {
        let time = battle.snapshot.nation.powers.of(PLAYER, Stat::Time);
        let share = b.progress / (kind.def().build * time) * 100.0;
        line += &format!("   makes {} {:.0} %", kind.def().name, share.min(100.0));
    }
    if b.kind == BuildingKind::LaunchPad {
        line += &orbital::about(&battle.snapshot, id);
    }
    if let Some(kind) = b.only {
        line += &format!("   only makes {}", kind.def().name);
    }
    if b.kind.is_factory() {
        line += &match battle.snapshot.groups.feed(id) {
            Some(feed) => format!("   for group {}", crate::sim::groups::name(feed.number)),
            None => "   (right click: rally point)".into(),
        };
    }
    line
}
