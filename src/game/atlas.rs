//! The screen on which one chooses a state of the world: a map with all of them, their names below it, and what is to
//! be known about the chosen one.

use super::PLAYER;
use super::menu::{Choice, choice, column, extent, heading, row, shade, small};
use super::minimap::Fit;
use super::ui::{self, FAINT, Press, TEXT, Tip, bold, button, card, text};
use crate::sim::OWNERS;
use crate::sim::earth;
use crate::sim::outcome::Setup;
use crate::sim::states::{self, Bloc, State, Tier};
use bevy::prelude::*;

/// Pixels of the picture of the world.
pub const WIDE: usize = 1040;
pub const HIGH: usize = WIDE / 2;
const BESIDE: f32 = 330.0;
/// Names in a row below the map, and the width of each.
const NAMES: usize = 9;
const NAME: f32 = WIDE as f32 / NAMES as f32 - 5.0;

fn bloc(state: &State) -> &'static str {
    match state.bloc {
        Bloc::West => "The West",
        Bloc::East => "The East",
        Bloc::Neither => "none",
    }
}

/// How hard it is to play a state.
fn hardness(tier: Tier) -> &'static str {
    match tier {
        Tier::Great => "The easiest start: strong and rich, but everybody watches you.",
        Tier::Middle => "Can stand up to its neighbours, but needs friends against the great ones.",
        Tier::Small => "The hardest start: only trade, gifts and good alliances keep it alive.",
    }
}

pub fn page(all: &mut ChildSpawnerCommands, setup: &Setup, picture: Handle<Image>) {
    let states = earth::starts(OWNERS);
    let own = setup.state(PLAYER as usize);
    all.spawn(row()).with_children(|line| {
        line.spawn(text("The world", 30.0, TEXT)).insert(Node {
            margin: UiRect::horizontal(px(18)),
            ..default()
        });
        line.spawn(text(
            "64 states begin at peace. Trade, research, make friends, dig in - and be ready when somebody goes to war.",
            15.0,
            FAINT,
        ));
    });
    all.spawn(Node::default()).with_children(|line| {
        column(line, WIDE as f32 + 24.0, |sheet| {
            map(sheet, setup, &states, picture);
            let node = Node {
                flex_wrap: FlexWrap::Wrap,
                width: px(WIDE as f32 + 8.0),
                ..default()
            };
            sheet.spawn(node).with_children(|names| {
                let mut list: Vec<(usize, &State)> = states.iter().enumerate().collect();
                list.sort_by_key(|(_, s)| (std::cmp::Reverse(s.tier), s.name));
                for (place, state) in list {
                    let on = own.is_some_and(|o| o.name == state.name);
                    let press = Press::Menu(Choice::Place(place));
                    let mut key = names.spawn((button(press), card(NAME, 24.0)));
                    key.insert(ui::Button {
                        press,
                        on,
                        off: false,
                    });
                    let shade = match state.tier {
                        Tier::Great => ui::AMBER,
                        Tier::Middle => TEXT,
                        Tier::Small => FAINT,
                    };
                    key.with_child(text(state.name, 13.0, shade));
                }
            });
        });
        column(line, BESIDE, |sheet| {
            if let Some(state) = own {
                about(sheet, setup, &state);
            }
        });
    });
    all.spawn(row()).with_children(|line| {
        small(line, Choice::Quit, "Quit", false, 110.0);
        small(line, Choice::World, "Another match", false, 150.0);
        let size = format!("Size: {}", extent(&setup.map));
        small(line, Choice::Size, size, false, 220.0);
        let name = own.map_or("nobody", |s| s.name);
        choice(line, Choice::Begin, format!("Start as {name}"), true);
    });
}

fn map(sheet: &mut ChildSpawnerCommands, setup: &Setup, states: &[State], picture: Handle<Image>) {
    let fit = Fit::new(setup.map.extent(), WIDE);
    let node = Node {
        width: px(WIDE as f32),
        height: px(HIGH as f32),
        margin: UiRect::all(px(4)),
        ..default()
    };
    sheet
        .spawn((ImageNode::new(picture), node))
        .with_children(|image| {
            let seats = setup.map.seats(setup.seed);
            for (place, (at, state)) in seats.iter().zip(states).enumerate() {
                let owner = setup.owner_at(place);
                let own = owner == Some(PLAYER as usize);
                let half = match state.tier {
                    _ if own => 10.0,
                    Tier::Great => 8.0,
                    Tier::Middle => 6.0,
                    Tier::Small => 5.0,
                };
                // The picture is as wide as the square the map would lie in, and as high as the map.
                let at = fit.pixel(*at) - Vec2::new(0.0, (WIDE - HIGH) as f32 * 0.5) - half;
                let node = Node {
                    position_type: PositionType::Absolute,
                    left: px(at.x),
                    top: px(at.y),
                    width: px(half * 2.0),
                    height: px(half * 2.0),
                    border: UiRect::all(px(2)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                };
                let press = Press::Menu(Choice::Place(place));
                let color = owner.map_or(FAINT, shade);
                let face = ui::Face {
                    back: color,
                    edge: if own { Color::WHITE } else { Color::BLACK },
                };
                let tip = format!("{}, a {}", state.name, state.tier.name());
                image
                    .spawn((button(press), node, face, Tip(tip.into())))
                    .insert((BackgroundColor(face.back), BorderColor::all(face.edge)));
            }
        });
}

fn about(sheet: &mut ChildSpawnerCommands, setup: &Setup, state: &State) {
    let wide = |space: f32| Node {
        width: px(BESIDE - 28.0),
        margin: UiRect::new(px(6), px(4), px(2), px(space)),
        ..default()
    };
    sheet
        .spawn(bold(state.name, 24.0, TEXT))
        .insert(wide(2.0));
    let start = state.tier.start();
    let usual = Tier::Middle.start().wealth;
    let facts = format!(
        "A {}\nBloc: {}\n\nMoney: ${:.0}\nPeople: {:.0}\nFirst army: {} units\nMost units: {}\nIncome: {:.0} % of a middle power",
        state.tier.name(),
        bloc(state),
        start.money,
        start.people,
        start.army,
        start.limit,
        start.wealth / usual * 100.0,
    );
    sheet.spawn(text(facts, 15.0, TEXT)).insert(wide(6.0));
    sheet
        .spawn(text(hardness(state.tier), 14.0, FAINT))
        .insert(wide(6.0));
    let home = setup.home(PLAYER as usize);
    let seats = setup.map.seats(setup.seed);
    let mut near: Vec<(f32, State)> = seats
        .iter()
        .map(|at| at.distance(home))
        .zip(earth::starts(OWNERS))
        .filter(|(_, other)| other.name != state.name)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    heading(sheet, "Nearest");
    let list: Vec<String> = near
        .iter()
        .take(5)
        .map(|(far, other)| format!("{}, {:.1} km", other.name, far / 1000.0))
        .collect();
    sheet
        .spawn(text(list.join("\n"), 14.0, TEXT))
        .insert(wide(2.0));
    let rivals: Vec<&str> = states::ALL
        .iter()
        .filter(|other| states::are_rivals(state.name, other.name))
        .map(|other| other.name)
        .collect();
    heading(sheet, "Old rivals");
    let rivals = if rivals.is_empty() {
        "none".into()
    } else {
        rivals.join(", ")
    };
    sheet.spawn(text(rivals, 14.0, ui::WARM)).insert(wide(2.0));
}
