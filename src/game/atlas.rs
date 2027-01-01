//! The screen on which one chooses a state of the world: a map with all of them, their names below it, and what is to
//! be known about the chosen one.

use super::menu::{Choice, Page, column, extent, go_on, heading, row, shade, small};
use super::minimap::Fit;
use super::party::{Party, Role};
use super::ui::{self, FAINT, Press, TEXT, Tip, bold, button, card, text};
use crate::net::lobby::Room;
use crate::sim::OWNERS;
use crate::sim::earth;
use crate::sim::outcome::{Seat, Setup};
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

/// Who of the others plays the state at this place.
fn other(setup: &Setup, party: &Party, place: usize) -> Option<String> {
    let owner = setup.owner_at(place)?;
    let is_other = setup.seats[owner] == Seat::Player && owner != party.seat;
    is_other.then(|| party.who(owner).unwrap_or("somebody else").into())
}

pub fn page(
    all: &mut ChildSpawnerCommands,
    setup: &Setup,
    party: &Party,
    picture: Handle<Image>,
) {
    let states = earth::starts(OWNERS);
    let own = setup.state(party.seat);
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
            map(sheet, setup, party, &states, picture);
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
                    let other = other(setup, party, place);
                    let mut key = names.spawn((button(press), card(NAME, 24.0)));
                    key.insert(ui::Button {
                        press,
                        on,
                        off: other.is_some(),
                    });
                    if let Some(name) = &other {
                        key.insert(Tip(format!("{name} plays it").into()));
                    }
                    let shade = match state.tier {
                        _ if other.is_some() => ui::WARM,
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
                about(sheet, setup, party, &state);
            }
            if let Some(room) = &party.room {
                people(sheet, setup, room);
            }
        });
    });
    all.spawn(row()).with_children(|line| {
        small(line, Choice::Quit, "Quit", false, 110.0);
        // Others have come for this match, and not for another one.
        if !party.is_shared() {
            small(line, Choice::World, "Another match", false, 150.0);
        }
        small(line, Choice::Page(Page::People), party.others(), false, 150.0);
        let size = format!("Size: {}", extent(&setup.map));
        if party.role == Role::Guest {
            line.spawn(card(220.0, 30.0))
                .with_child(text(size, 14.0, FAINT));
        } else {
            small(line, Choice::Size, size, false, 220.0);
        }
        let name = own.map_or("nobody", |s| s.name);
        go_on(line, setup, party, Page::Map, format!("Start as {name}"));
    });
}

/// Everybody who has come, and what he plays.
fn people(sheet: &mut ChildSpawnerCommands, setup: &Setup, room: &Room) {
    heading(sheet, "People");
    for person in &room.people {
        let seat = usize::from(person.seat);
        let state = setup.state(seat).map_or("nobody", |s| s.name);
        sheet.spawn(row()).with_children(|line| {
            line.spawn((card(16.0, 20.0), BackgroundColor(shade(seat))));
            let words = format!("{}: {state}", person.name);
            line.spawn(text(words, 14.0, TEXT)).insert(Node {
                margin: UiRect::horizontal(px(6)),
                ..default()
            });
        });
    }
}

fn map(
    sheet: &mut ChildSpawnerCommands,
    setup: &Setup,
    party: &Party,
    states: &[State],
    picture: Handle<Image>,
) {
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
                let own = owner == Some(party.seat);
                let other = other(setup, party, place);
                let half = match state.tier {
                    _ if own || other.is_some() => 10.0,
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
                    edge: match &other {
                        _ if own => Color::WHITE,
                        Some(_) => ui::WARM,
                        None => Color::BLACK,
                    },
                };
                let mut tip = format!("{}, a {}", state.name, state.tier.name());
                if let Some(name) = other {
                    tip += &format!(", played by {name}");
                }
                image
                    .spawn((button(press), node, face, Tip(tip.into())))
                    .insert((BackgroundColor(face.back), BorderColor::all(face.edge)));
            }
        });
}

fn about(sheet: &mut ChildSpawnerCommands, setup: &Setup, party: &Party, state: &State) {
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
    let home = setup.home(party.seat);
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
