//! Two sheets: what the nation researches and where that leads it (N), and how it stands with the others (U).

use super::alerts::Alerts;
use super::select::Pointer;
use super::ui::{
    self, Button, DIM, FAINT, LIVELY, Metal, Press, TEXT, Taps, Tip, WARM, bold, button, card, text,
};
use super::world::Deed;
use super::{Battle, PLAYER};
use crate::render::colors;
use crate::sim::OWNERS;
use crate::sim::buildings::BuildingKind;
use crate::sim::nation::perks::{FULL, Lane, Perk, Regime, describe};
use crate::sim::nation::regard::Ask;
use crate::sim::nation::relations::{Pact, Stance, possible};
use crate::sim::nation::{Job, Nation, News};
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, Snapshot};
use crate::sim::units::{Good, TICKS};
use bevy::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    None,
    Research,
    Players,
}

/// The sheet that is open.
#[derive(Resource, Default)]
pub struct Open(pub Page);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Open(Page),
    Perk(Perk),
    /// How one wants to stand with this player.
    Stand(u8, Stance),
    /// To what he has offered.
    Answer(u8, bool),
    Money(u8, i32),
    People(u8, i32),
    Goods(u8, Good),
    /// Shows the next players, or those before.
    Turn(bool),
    /// On the sheet of the world, which `world` has.
    World(Deed),
}

/// Players on the sheet at a time, and which of them, if there are more.
const LINES: usize = 14;

#[derive(Resource, Default)]
pub struct Leaf(usize);

/// Sums that are given at a time.
const MONEY: [i32; 2] = [100, 1000];
const PEOPLE: [i32; 2] = [10, 50];
const GOODS: [&str; 3] = ["Steel", "Oil", "Chips"];

fn color(regime: Regime) -> Color {
    match regime {
        Regime::Idealism => Color::srgb(0.72, 0.76, 0.80),
        Regime::Capitalism => Color::srgb(0.95, 0.74, 0.22),
        Regime::Communism => Color::srgb(0.90, 0.26, 0.22),
        Regime::Dictatorship => Color::srgb(0.38, 0.58, 0.95),
        Regime::Anarchy => Color::srgb(0.45, 0.80, 0.35),
    }
}

/// What an owner is called: his state in the world, his number in any other match.
pub fn name(state: &Snapshot, owner: u8) -> String {
    match &state.nation.regards {
        _ if owner == PLAYER => "you".into(),
        Some(regards) => regards.name(owner).into(),
        None => number(owner),
    }
}

fn number(owner: u8) -> String {
    if owner == PLAYER {
        "you".into()
    } else {
        format!("no. {}", owner + 1)
    }
}

/// What somebody asks for, and what he has done when he agrees.
pub fn wants(ask: Ask) -> String {
    match ask {
        Ask::Pay { money } => format!("demands ${money}"),
        Ask::Swap { give, take } => {
            format!("offers {} for {}", give.def().name, take.def().name)
        }
        Ask::Buy { perk, money } => format!("offers ${money} for {}", perk.def().name),
    }
}

fn grants(ask: Ask) -> String {
    match ask {
        Ask::Pay { .. } => "pays".into(),
        Ask::Swap { take, .. } => format!("teaches you {}", take.def().name),
        Ask::Buy { perk, .. } => format!("sells you {}", perk.def().name),
    }
}

/// `N` and `U`, and the buttons on the sheets.
pub fn press(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    pointer: Res<Pointer>,
    mut open: ResMut<Open>,
    mut leaf: ResMut<Leaf>,
) {
    let turn = |open: &mut Open, page: Page| {
        open.0 = if open.0 == page { Page::None } else { page };
    };
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if pointer.grid.is_none() && !control {
        for (key, page) in [
            (KeyCode::KeyN, Page::Research),
            (KeyCode::KeyU, Page::Players),
        ] {
            if keys.just_pressed(key) {
                turn(&mut open, page);
            }
        }
    }
    if keys.just_pressed(KeyCode::Escape) {
        open.0 = Page::None;
    }
    let owner = PLAYER;
    let relations = &battle.snapshot.relations;
    for tap in &taps.list {
        let Press::Nation(act) = tap.press else {
            continue;
        };
        let job = match act {
            Act::Open(page) => {
                turn(&mut open, page);
                continue;
            }
            Act::Turn(on) => {
                leaf.0 = if on {
                    leaf.0 + 1
                } else {
                    leaf.0.saturating_sub(1)
                };
                continue;
            }
            Act::Perk(perk) if tap.right => Job::Forget { owner, perk },
            Act::Perk(perk) => Job::Research { owner, perk },
            Act::Stand(to, stance) => match (relations.stance(owner, to), stance) {
                (_, Stance::War) => Job::War { owner, on: to },
                (Stance::Allied, Stance::Peace) => Job::Leave { owner, ally: to },
                (_, Stance::Peace) => Job::Offer {
                    owner,
                    to,
                    pact: Pact::Peace,
                },
                (_, Stance::Allied) => Job::Offer {
                    owner,
                    to,
                    pact: Pact::Alliance,
                },
            },
            Act::Answer(by, yes) => Job::Answer { owner, by, yes },
            Act::Money(to, money) => Job::Give {
                owner,
                to,
                money,
                people: 0,
            },
            Act::People(to, people) => Job::Give {
                owner,
                to,
                money: 0,
                people,
            },
            Act::Goods(to, good) => Job::Load { owner, to, good },
            Act::World(_) => continue,
        };
        runner.send(Command::Nation(job));
    }
}

#[derive(Component)]
pub struct Frame(Page);

/// Name of a perk in the tree, and what else there is to say about it.
#[derive(Component)]
pub struct PerkText(Perk, bool);

/// Texts beside the tree.
#[derive(Component, Clone, Copy)]
pub enum Words {
    Regime,
    Brings,
    Science,
    Plan,
}

/// Where the nation is on the compass, and where the plan leads it.
#[derive(Component)]
pub struct Dot(bool);

/// Line of a player, its texts, and the buttons that answer him.
#[derive(Component)]
pub struct Line(u8);
#[derive(Component)]
pub struct LineText(u8, bool);
#[derive(Component)]
pub struct Reply(u8);
/// The colour of a player beside his line.
#[derive(Component)]
pub struct Swatch(pub u8);
/// Words on a button with this act.
#[derive(Component)]
pub struct Caption(Act);

/// The line with which one turns the pages of the players, and its words.
#[derive(Component)]
pub struct Turner;
#[derive(Component)]
pub struct Which;

/// The word on the button that opens the tree.
#[derive(Component)]
pub struct Label;

const RADIUS: f32 = 92.0;
const DOT: f32 = 10.0;
const SIDE: f32 = 262.0;
const CELL: Vec2 = Vec2::new(170.0, 27.0);

fn column() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        ..default()
    }
}

pub fn setup(mut commands: Commands) {
    commands.insert_resource(Open::default());
    commands.insert_resource(Leaf::default());
    let frame = |place: JustifyContent| Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: px(58),
        padding: UiRect::right(px(108)),
        justify_content: place,
        display: Display::None,
        ..default()
    };
    // The tree leaves the news at the left free.
    let (right, middle) = (JustifyContent::End, JustifyContent::Center);
    commands
        .spawn((Frame(Page::Research), frame(right), GlobalZIndex(5)))
        .with_children(|frame| {
            frame
                .spawn(ui::sheet_of(Metal::Steel))
                .with_children(|sheet| {
                    sheet.spawn(Node::default()).with_children(|parts| {
                        parts.spawn(column()).with_children(compass);
                        parts.spawn(column()).with_children(tree);
                    });
                });
        });
    commands
        .spawn((Frame(Page::Players), frame(middle), GlobalZIndex(5)))
        .with_children(|frame| {
            frame.spawn(ui::sheet()).with_children(|sheet| {
                sheet
                    .spawn(card(0.0, 26.0))
                    .with_child(text("Players   (U closes it)", 15.0, TEXT));
                (0..OWNERS as u8).for_each(|owner| line(sheet, owner));
                let node = Node {
                    align_items: AlignItems::Center,
                    display: Display::None,
                    ..default()
                };
                sheet.spawn((Turner, node)).with_children(|line| {
                    for (on, words) in [(false, "Before"), (true, "Next")] {
                        line.spawn((button(Press::Nation(Act::Turn(on))), card(76.0, 28.0)))
                            .with_child(text(words, 13.0, TEXT));
                    }
                    line.spawn(card(230.0, 28.0))
                        .with_child((Which, text("", 13.0, FAINT)));
                });
                let hint = "War begins at once, everything else has to be agreed to. Allies share what they \
                    see and win together; only they can be given something. Goods go by truck.";
                sheet
                    .spawn(card(0.0, 24.0))
                    .with_child(text(hint, 12.0, FAINT));
            });
        });
}

/// The four ways a nation can go, and what is to be said about its own.
fn compass(side: &mut ChildSpawnerCommands) {
    let words = |size: f32, color: Color| {
        let node = Node {
            width: px(SIDE - 16.0),
            margin: UiRect::axes(px(8), px(3)),
            ..default()
        };
        (node, text("", size, color))
    };
    side.spawn(card(SIDE, 24.0))
        .with_child(text("Research   (N closes it)", 15.0, TEXT));
    let place = |at: Vec2, size: Vec2| Node {
        position_type: PositionType::Absolute,
        left: px(at.x - size.x * 0.5),
        top: px(at.y - size.y * 0.5),
        width: px(size.x),
        height: px(size.y),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let whole = Vec2::new(SIDE, 2.0 * RADIUS + 44.0);
    let middle = whole * 0.5;
    side.spawn(Node {
        width: px(whole.x),
        height: px(whole.y),
        ..default()
    })
    .with_children(|field| {
        let disk = |r: f32, light: f32| {
            let shade = Color::srgba(light, light * 1.15, light * 1.3, 0.9);
            (place(middle, Vec2::splat(2.0 * r)), BackgroundColor(shade))
        };
        field.spawn(disk(RADIUS, 0.07));
        field.spawn(disk(RADIUS * FULL, 0.11));
        for regime in Regime::ALL.into_iter().skip(1) {
            let way = regime.way();
            let size = Vec2::splat(2.0) + way.abs() * RADIUS;
            let bar = place(middle + way * RADIUS * 0.5, size);
            let shade = color(regime).with_alpha(0.55);
            field.spawn((bar, BackgroundColor(shade)));
            // Left and right there is no room beside the disk, only below.
            let below = way.x.abs() * Vec2::new(0.0, RADIUS * 0.86);
            let label = Node {
                justify_content: JustifyContent::Center,
                ..place(
                    middle + way * (RADIUS + 11.0) * Vec2::new(0.84, 1.0) + below,
                    Vec2::new(100.0, 18.0),
                )
            };
            let name = bold(format!("{regime:?}"), 12.0, color(regime));
            field.spawn(label).with_children(|label| {
                label.spawn(ui::ground()).with_child(name);
            });
        }
        for planned in [true, false] {
            let shade = if planned { FAINT } else { TEXT };
            field.spawn((
                Dot(planned),
                place(middle, Vec2::splat(DOT)),
                BackgroundColor(shade.with_alpha(if planned { 0.45 } else { 1.0 })),
            ));
        }
    });
    side.spawn((Words::Regime, words(15.0, TEXT)));
    side.spawn((Words::Brings, words(12.0, TEXT)));
    side.spawn((Words::Science, words(14.0, TEXT)));
    side.spawn((Words::Plan, words(12.0, TEXT)));
}

/// One column for each kind of thing, the first steps at the top.
fn tree(body: &mut ChildSpawnerCommands) {
    body.spawn(Node::default()).with_children(|head| {
        for lane in Lane::ALL {
            head.spawn(card(CELL.x, 24.0))
                .with_child(bold(format!("{lane:?}"), 15.0, TEXT));
        }
    });
    for tier in 0..4 {
        let row = Node {
            margin: UiRect::bottom(px(7)),
            ..default()
        };
        body.spawn(row).with_children(|row| {
            for lane in Lane::ALL {
                let width = px(CELL.x + 4.0);
                row.spawn(Node { width, ..column() }).with_children(|list| {
                    let here = |p: &Perk| p.def().lane == lane && p.def().tier == tier;
                    Perk::all()
                        .filter(here)
                        .for_each(|perk| self::perk(list, perk));
                });
            }
        });
    }
    let hint = "Click: research it, and before it whatever it needs. Right click: take it back.";
    body.spawn(card(0.0, 22.0))
        .with_child(text(hint, 12.0, TEXT));
}

fn perk(list: &mut ChildSpawnerCommands, perk: Perk) {
    let def = perk.def();
    let mut tip = format!(
        "{}\n{:.0} science, {:.0} s",
        perk.words(),
        def.price,
        def.ticks / TICKS
    );
    if let Some(after) = def.after {
        tip += &format!("\nAfter {}", after.def().name);
    }
    if let Some(rival) = def.rival {
        tip += &format!("\nEither this or {}", rival.def().name);
    }
    if def.push > 0.0 {
        tip += &format!("\nA step towards {:?}", def.regime);
    }
    let node = Node {
        border: UiRect::left(px(4)),
        padding: UiRect::axes(px(6), px(3)),
        ..card(CELL.x, CELL.y)
    };
    list.spawn((
        button(Press::Nation(Act::Perk(perk))),
        node,
        ui::Face {
            edge: color(def.regime),
            ..Metal::Steel.face()
        },
        Tip(tip.into()),
    ))
    .with_children(|cell| {
        let size = if def.name.len() > 18 { 11.0 } else { 12.0 };
        cell.spawn((PerkText(perk, true), text(def.name, size, TEXT)));
        cell.spawn((PerkText(perk, false), text("", 11.0, FAINT)));
    });
}

/// One player: who he is, how one stands with him, and what one can give him.
fn line(sheet: &mut ChildSpawnerCommands, owner: u8) {
    let node = Node {
        align_items: AlignItems::Center,
        display: Display::None,
        ..default()
    };
    sheet.spawn((Line(owner), node)).with_children(|line| {
        let color = colors::of(owner as usize);
        let color = Color::linear_rgb(color.x, color.y, color.z);
        line.spawn((Swatch(owner), card(16.0, 28.0), BackgroundColor(color)));
        line.spawn(card(66.0, 28.0))
            .with_child((LineText(owner, false), text(number(owner), 14.0, TEXT)));
        line.spawn(card(230.0, 28.0))
            .with_child((LineText(owner, true), text("", 13.0, FAINT)));
        if owner == PLAYER {
            return;
        }
        let mut add = |act: Act, words: String, width: f32, tip: String| {
            let press = button(Press::Nation(act));
            line.spawn((press, card(width, 28.0), Tip(tip.into())))
                .with_child((Caption(act), text(words, 13.0, TEXT)));
        };
        for (stance, words, tip) in [
            (Stance::War, "War", "Attack him from now on"),
            (Stance::Peace, "Peace", "Offer peace, or leave the alliance"),
            (
                Stance::Allied,
                "Alliance",
                "Offer to fight and win together",
            ),
        ] {
            add(Act::Stand(owner, stance), words.into(), 76.0, tip.into());
        }
        for money in MONEY {
            let tip = format!("Give him ${money}");
            add(Act::Money(owner, money), format!("${money}"), 58.0, tip);
        }
        for people in PEOPLE {
            let tip = format!("Give him {people} people");
            add(
                Act::People(owner, people),
                format!("{people} men"),
                66.0,
                tip,
            );
        }
        for good in Good::ALL {
            let words = GOODS[good as usize];
            let tip = format!("Send him a truck with 20 {}", words.to_lowercase());
            add(Act::Goods(owner, good), words.into(), 56.0, tip);
        }
        for (yes, words) in [(true, "Accept"), (false, "Refuse")] {
            line.spawn((
                Reply(owner),
                button(Press::Nation(Act::Answer(owner, yes))),
                Node {
                    display: Display::None,
                    ..card(70.0, 28.0)
                },
            ))
            .with_child(text(words, 13.0, if yes { LIVELY } else { WARM }));
        }
    });
}

fn set(text: &mut Mut<Text>, words: String) {
    if text.0 != words {
        text.0 = words;
    }
}

fn show(node: &mut Mut<Node>, on: bool) {
    let display = if on { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

/// What stands on the button of a perk, and the colours of both texts.
fn state(nation: &Nation, perk: Perk) -> (String, Color, Color) {
    let price = || format!("{:.0}", perk.def().price);
    if nation.has(perk) {
        ("done".into(), TEXT, LIVELY)
    } else if nation.active == Some(perk) {
        (format!("{:.0} %", nation.share() * 100.0), LIVELY, LIVELY)
    } else if let Some(i) = nation.queue.iter().position(|p| *p == perk) {
        (format!("next {}", i + 1), LIVELY, FAINT)
    } else if nation.ruled_out(perk).is_some() {
        ("closed".into(), DIM, DIM)
    } else if perk.def().after.is_some_and(|p| !nation.has(p)) {
        (price(), FAINT, DIM)
    } else if nation.science < perk.def().price {
        (price(), TEXT, WARM)
    } else {
        (price(), TEXT, TEXT)
    }
}

fn say(what: Words, nation: &Nation) -> String {
    let (regime, share) = nation.regime();
    match what {
        Words::Regime if share == 0.0 => format!("{regime:?}"),
        Words::Regime => format!("{regime:?}, {:.0} %", share * 100.0),
        Words::Brings if share == 0.0 => {
            "Most steps lead the nation one way. The farther it goes, the more of its regime it has.".into()
        }
        Words::Brings => {
            let mut lines: Vec<String> = regime
                .effects()
                .iter()
                .map(|(whom, effect)| {
                    let line = describe(effect, share);
                    match whom.name {
                        "" => line,
                        name => format!("{name}: {line}"),
                    }
                })
                .collect();
            lines.push(format!("On own land: {}", describe(regime.at_home(), share)));
            lines.join("\n")
        }
        Words::Science => {
            let labs = match nation.labs {
                0 => "no research lab yet".into(),
                n => format!("+{:.1}/s, labs {n}", nation.income),
            };
            format!("Science {:.0}   ({labs})", nation.science)
        }
        Words::Plan => {
            let mut lines = Vec::new();
            if let Some(perk) = nation.active {
                lines.push(format!("Now: {}", perk.def().name));
            }
            if !nation.queue.is_empty() {
                let names = nation.queue.iter().map(|p| p.def().name);
                let names = names.collect::<Vec<_>>().join(", ");
                lines.push(match nation.active {
                    Some(_) => format!("Then: {names}"),
                    None => format!("Waiting for science: {names}"),
                });
            }
            if lines.is_empty() {
                "Labs make science of chips, which workers bring from stores that have more than 30.".into()
            } else {
                lines.join("\n")
            }
        }
    }
}

/// How this player stands with the one at the screen, in words.
fn relation(state: &Snapshot, owner: u8) -> String {
    let nations = &state.nation.nations;
    let units = state.stats.units[owner as usize];
    if state.outcome.is_out(owner) {
        return "out".into();
    }
    if owner == PLAYER {
        return format!("{units} units");
    }
    let pact = |pact| match pact {
        Pact::Peace => "peace",
        Pact::Alliance => "an alliance",
    };
    if let Some(offer) = nations.offered(owner, PLAYER) {
        return format!("offers {}", pact(offer));
    }
    if let Some(offer) = nations.offered(PLAYER, owner) {
        return format!("thinks about {}", pact(offer));
    }
    match state.relations.stance(PLAYER, owner) {
        Stance::War => "enemy".into(),
        Stance::Peace => "at peace".into(),
        Stance::Allied => format!("ally, {units} units"),
    }
}

pub fn write(
    battle: Res<Battle>,
    open: Res<Open>,
    mut leaf: ResMut<Leaf>,
    mut boxes: ParamSet<(
        Query<(&Frame, &mut Node)>,
        Query<(&Line, &mut Node)>,
        Query<(&Reply, &mut Node)>,
        Query<(&Dot, &mut Node)>,
        Query<&mut Node, With<Turner>>,
    )>,
    mut buttons: Query<&mut Button>,
    mut texts: ParamSet<(
        Query<(&PerkText, &mut Text, &mut TextColor)>,
        Query<(&Words, &mut Text)>,
        Query<(&LineText, &mut Text)>,
        Query<&mut Text, With<Label>>,
        Query<(&Caption, &mut TextColor)>,
        Query<&mut Text, With<Which>>,
    )>,
) {
    let state = &battle.snapshot;
    // There the states have a sheet of their own.
    let world = state.nation.regards.is_some();
    for (frame, mut node) in &mut boxes.p0() {
        let other = world && frame.0 == Page::Players;
        show(&mut node, frame.0 == open.0 && !other);
    }
    let nation = &state.nation.nations.side[PLAYER as usize];
    for mut label in &mut texts.p3() {
        let words = match nation.active {
            Some(_) => format!("N {:.0}%", nation.share() * 100.0),
            None => "N".into(),
        };
        set(&mut label, words);
    }
    let side = &state.economy.side[PLAYER as usize];
    // Whether a button is on, and whether it can be pressed at all.
    let now = |act: Act| {
        let allied = |o| state.relations.stance(PLAYER, o) == Stance::Allied;
        match act {
            Act::Open(page) => (open.0 == page, false),
            Act::Perk(perk) => (nation.has(perk), nation.ruled_out(perk).is_some()),
            Act::Stand(o, stance) => {
                let now = state.relations.stance(PLAYER, o);
                let can = |pact| possible(&state.outcome, &state.relations, PLAYER, o, pact);
                let may = match stance {
                    Stance::War => now != Stance::War,
                    Stance::Peace => now == Stance::Allied || can(Pact::Peace),
                    Stance::Allied => can(Pact::Alliance),
                };
                (now == stance, !may)
            }
            Act::Answer(..) | Act::Turn(_) | Act::World(_) => (false, false),
            Act::Money(o, money) => (false, !allied(o) || !side.can_pay(money, 0)),
            Act::People(o, people) => (false, !allied(o) || !side.can_pay(0, people)),
            Act::Goods(o, good) => (false, !allied(o) || side.stock[good as usize] < 20),
        }
    };
    for mut button in &mut buttons {
        let Press::Nation(act) = button.press else {
            continue;
        };
        // There are hundreds on the sheet of the players.
        let hidden = open.0 != Page::Players || world;
        let own = matches!(act, Act::World(_));
        if own || hidden && !matches!(act, Act::Open(_) | Act::Perk(_)) {
            continue;
        }
        let (on, off) = now(act);
        if (button.on, button.off) != (on, off) {
            (button.on, button.off) = (on, off);
        }
    }
    match open.0 {
        Page::None => {}
        Page::Research => {
            for (perk, mut text, mut color) in &mut texts.p0() {
                let (words, first, second) = self::state(nation, perk.0);
                if !perk.1 {
                    set(&mut text, words);
                }
                color.set_if_neq(TextColor(if perk.1 { first } else { second }));
            }
            for (what, mut text) in &mut texts.p1() {
                set(&mut text, say(*what, nation));
            }
            let plan = nation.active.iter().chain(&nation.queue);
            let ahead: Vec2 = plan.map(|p| p.def().regime.way() * p.def().push).sum();
            for (dot, mut node) in &mut boxes.p3() {
                let lean = nation.lean + if dot.0 { ahead } else { Vec2::ZERO };
                let at = lean.clamp_length_max(1.0) * RADIUS - DOT * 0.5;
                let middle = Vec2::new(SIDE, 2.0 * RADIUS + 44.0) * 0.5;
                let (left, top) = (px(middle.x + at.x), px(middle.y + at.y));
                if (node.left, node.top) != (left, top) {
                    (node.left, node.top) = (left, top);
                }
            }
        }
        Page::Players if world => {}
        Page::Players => {
            let mut there = state.outcome.played;
            state.buildings.iter().for_each(|b| there |= 1 << b.1.owner);
            let armed = (0..OWNERS).filter(|o| state.stats.units[*o] > 0);
            armed.for_each(|o| there |= 1 << o);
            let all: Vec<u8> = (0..OWNERS as u8).filter(|o| there >> o & 1 != 0).collect();
            let last = all.len().saturating_sub(1) / LINES;
            if leaf.0 > last {
                leaf.0 = last;
            }
            let from = leaf.0 * LINES;
            let seen = &all[from..all.len().min(from + LINES)];
            for (line, mut node) in &mut boxes.p1() {
                show(&mut node, seen.contains(&line.0));
            }
            for mut node in &mut boxes.p4() {
                show(&mut node, last > 0);
            }
            for mut text in &mut texts.p5() {
                let words = format!("{} to {} of {}", from + 1, from + seen.len(), all.len());
                set(&mut text, words);
            }
            for (reply, mut node) in &mut boxes.p2() {
                let offer = state.nation.nations.offered(reply.0, PLAYER);
                show(&mut node, offer.is_some());
            }
            for (line, mut text) in &mut texts.p2() {
                if line.1 {
                    set(&mut text, relation(state, line.0));
                }
            }
            for (caption, mut color) in &mut texts.p4() {
                let (on, off) = now(caption.0);
                color.set_if_neq(TextColor(if off && !on { DIM } else { TEXT }));
            }
        }
    }
}

/// News of research and of the others go to the list of alerts.
pub fn tell(battle: Res<Battle>, mut alerts: ResMut<Alerts>, mut told: Local<(u32, u32)>) {
    let state = &battle.snapshot;
    let (tick, last) = &mut *told;
    if state.tick < *tick {
        *last = 0;
    }
    *tick = state.tick;
    let fresh = |n: &&(u32, u8, News)| n.0 > *last && n.1 == PLAYER;
    let news: Vec<_> = state.nation.nations.news.iter().filter(fresh).collect();
    let Some(newest) = news.last().map(|n| n.0) else {
        return;
    };
    let mut own = state.buildings.iter().filter(|b| b.1.owner == PLAYER);
    let home = own.clone().find(|b| b.1.kind == BuildingKind::Headquarters);
    let at = home.or_else(|| own.next()).map_or(Vec2::ZERO, |b| b.1.at);
    for (_, _, news) in news {
        let pact = |pact| match pact {
            Pact::Peace => "peace",
            Pact::Alliance => "an alliance",
        };
        let name = |o: u8| self::name(state, o);
        let who = |o: u8| {
            let name = name(o);
            format!("{}{}", name[..1].to_uppercase(), &name[1..])
        };
        let (words, bad) = match *news {
            News::Threatened { by } => (format!("{} threatens you (U)", who(by)), true),
            News::Answered { by, bows: true } => (format!("{} gives way to you", who(by)), false),
            News::Answered { by, .. } => (format!("{} is not afraid of you", who(by)), true),
            News::Asked { by, ask } => (format!("{} {} (U)", who(by), wants(ask)), false),
            News::Granted { by, ask } => (format!("{} {}", who(by), grants(ask)), false),
            News::Denied { by } => (format!("{} says no", who(by)), true),
            News::Called { by, on } => {
                let words = format!("{} asks for help against {} (U)", who(by), name(on));
                (words, true)
            }
            News::Waylaid { good, amount } => {
                let good = GOODS[good as usize].to_lowercase();
                (format!("Convoy lost with {amount} {good}"), true)
            }
            News::NoTrade { good, buy } => {
                let good = GOODS[good as usize].to_lowercase();
                let words = if buy {
                    format!("Nobody sells {good} to you")
                } else {
                    format!("Nobody buys {good} from you")
                };
                (words, true)
            }
            News::Goods { by, good, amount } if state.works.barter.is_some() => {
                let good = GOODS[good as usize].to_lowercase();
                (format!("{amount} {good} from {}", name(by)), false)
            }
            News::Researched(perk) => (format!("Researched: {}", perk.def().name), false),
            News::War { by } => (format!("{} declares war", who(by)), true),
            News::Left { by } => (format!("{} leaves the alliance", who(by)), true),
            News::Out { by } => (format!("{} is out", who(by)), false),
            News::Offered { by, pact: p } => (format!("{} offers {} (U)", who(by), pact(p)), false),
            News::Refused { by, pact: p } => (format!("{} refuses {}", who(by), pact(p)), true),
            News::Agreed { with, pact: p } => {
                let words = if p == Pact::Peace {
                    "Peace"
                } else {
                    "Alliance"
                };
                (format!("{words} with {}", name(with)), false)
            }
            News::Money { by, money, people } => {
                let words = match (money, people) {
                    (m, 0) => format!("${m}"),
                    (0, p) => format!("{p} people"),
                    (m, p) => format!("${m} and {p} people"),
                };
                (format!("{} sends {words}", who(by)), false)
            }
            News::Goods { by, good, amount } => {
                let good = GOODS[good as usize].to_lowercase();
                (format!("{} sends {amount} {good}", who(by)), false)
            }
        };
        alerts.tell(&words, at, bad);
    }
    *last = newest;
}
