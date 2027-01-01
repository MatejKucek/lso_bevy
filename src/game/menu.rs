//! Before, around and after a match (`FrontEnd/*.cs`, `MatchMenuController.cs`): setting it up, the menu on
//! Escape with settings and speed, and how it ended.

use super::atlas;
use super::camera::{Above, Rig, Start};
use super::keys::Help;
use super::minimap::{self, Fit};
use super::paint::{self, Paint, STEPS};
use super::party::{self, Field, Party, Role, Where};
use super::select::Pointer;
use super::ui::{
    self, Button, FAINT, LIVELY, Press, TEXT, Taps, Tip, WARM, Wall, button, card, text,
};
use super::{Battle, me, Stage};
use crate::render::colors;
use crate::render::dlss::{self, Dlss};
use crate::render::film::Look;
use crate::render::rays::{Able, Rays};
use crate::render::weather::Weather;
use crate::net::Link;
use crate::sim::earth;
use crate::sim::maps;
use crate::sim::orders::Command;
use crate::sim::outcome::{self, Character, Level, Seat, Setup};
use crate::sim::places;
use crate::sim::record;
use crate::sim::relief;
use crate::sim::runner::{self, Runner};
use crate::sim::scenario::Dice;
use crate::sim::states;
use crate::sim::units::TICKS;
use crate::sim::{Scenario, Settings, Sim};
use bevy::app::AppExit;
use bevy::asset::RenderAssetUsages;
use bevy::clipboard::Clipboard;
use bevy::platform::cell::SyncCell;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{PresentMode, PrimaryWindow};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Choice {
    Seat(usize),
    Team(usize),
    /// What a computer player likes.
    Character(usize),
    /// Somebody is to begin somewhere else, and where.
    Move(usize),
    Place(usize),
    Sides(Sides),
    /// Whether teams begin scattered; each press deals anew.
    Scatter(bool),
    /// Owners in their own colours or in those of their teams.
    View,
    /// The team whose colour is being chosen.
    Tint(usize),
    /// Red, green or blue of that colour, and the step it is to have.
    Channel(u8, u8),
    /// How good all computer players are.
    Level(Level),
    /// Computer players on all free places.
    Everybody,
    /// To the states of the world, and back to any other match.
    World,
    Page(Page),
    Map(usize),
    Size,
    /// Opens and closes the list of how many places there can be, and one of it.
    Slots,
    Slot(usize),
    /// Which players are listed.
    Part(usize),
    Clime,
    Land,
    AnyLand,
    FirstLand,
    Water,
    Mountains,
    Forest,
    Money,
    Pace,
    /// Goods go with convoys, or with trucks that everybody builds.
    Convoys,
    Begin,
    /// With people at other machines (`party`): a field to type in, and to be the host.
    Type(Field),
    Host,
    /// To the host with the address that has been typed, or one that has been found.
    Join,
    Found(usize),
    /// Away from the others again.
    Depart,
    Ready,
    /// Sends the person on this seat away.
    Away(u8),
    /// By which address others come from the internet.
    AskInternet,
    Copy(Where),
    Quit,
    Resume,
    Again,
    Surrender,
    Leave,
    Settings,
    Stats,
    Shadows,
    Rays,
    Dlss,
    Smooth,
    Glow,
    Look,
    Sync,
    Scale,
    Weather,
    Slower,
    Faster,
    Pause,
    Escape,
}

/// The match that is being set up, or was last.
#[derive(Resource, Default, PartialEq)]
pub struct Plan(pub Setup);

/// A match that is being made on a thread of its own.
#[derive(Resource, Default)]
pub struct Coming {
    wait: Option<Mutex<Receiver<Sim>>>,
    /// The part in it, if people at other machines play, too.
    link: Option<SyncCell<Link>>,
}

impl Coming {
    pub fn is_busy(&self) -> bool {
        self.wait.is_some()
    }

    pub fn begin(&mut self, setup: Setup, settings: Settings, link: Option<Link>) {
        let (ready, wait) = channel();
        std::thread::spawn(move || {
            // Nobody waits any more if the game has been closed meanwhile.
            ready.send(record::start(Scenario::Match(setup), settings)).ok();
        });
        self.wait = Some(Mutex::new(wait));
        self.link = link.map(SyncCell::new);
    }
}

/// What lies over a match and stops it.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub enum Over {
    #[default]
    Nothing,
    Menu,
    Settings,
    Stats,
    /// How it ended; `true` once the player has seen it.
    End,
}

/// How the picture is made.
#[derive(Resource, Clone, Copy)]
pub struct Options {
    pub shadows: bool,
    pub smooth: bool,
    pub glow: bool,
    pub look: Look,
    pub sync: bool,
    pub scale: f32,
    pub weather: Weather,
    pub rays: Rays,
    pub dlss: Dlss,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            shadows: true,
            smooth: true,
            glow: true,
            look: default(),
            sync: true,
            scale: 1.0,
            weather: default(),
            rays: default(),
            dlss: default(),
        }
    }
}

/// Everything these screens are made of.
#[derive(Component)]
pub struct Screen;

const TITLE: f32 = 40.0;
const WIDE: f32 = 330.0;

fn whole(shade: f32) -> impl Bundle {
    (
        Screen,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.01, 0.015, 0.02, shade)),
        GlobalZIndex(50),
        Wall,
    )
}

pub(super) fn choice(list: &mut ChildSpawnerCommands, press: Choice, words: impl Into<String>, on: bool) {
    let mut line = list.spawn((button(Press::Menu(press)), card(WIDE, 34.0)));
    line.insert(Button {
        press: Press::Menu(press),
        on,
        off: false,
    });
    line.with_child(text(words, 16.0, TEXT));
}

fn seat_name(seat: Seat) -> &'static str {
    match seat {
        Seat::Empty => "nobody",
        Seat::Player => "you",
        Seat::Machine(Level::Easy) => "computer, easy",
        Seat::Machine(Level::Medium) => "computer, medium",
        Seat::Machine(Level::Hard) => "computer, hard",
        Seat::Machine(Level::Brutal) => "computer, brutal",
    }
}

/// The next of `list` after `now`, or the one before it.
fn next<T: PartialEq + Copy>(list: &[T], now: T, back: bool) -> T {
    let i = list.iter().position(|v| *v == now).unwrap_or(0);
    let step = if back { list.len() - 1 } else { 1 };
    list[(i + step) % list.len()]
}

const MONEY: [f32; 5] = [300.0, 1000.0, 3000.0, 10_000.0, 50_000.0];
const TEAMS: [u8; 9] = [0, 1, 2, 3, 4, 5, 6, 7, 8];
const PACES: [f32; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];
const SCALES: [f32; 5] = [0.8, 1.0, 1.2, 1.4, 1.7];

/// The pages of the screen before a match.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Page {
    #[default]
    Map,
    Players,
    /// People at other machines.
    People,
}

/// What is shown of the match that is being set up.
#[derive(Resource, Default)]
pub struct Shown {
    pub page: Page,
    /// The player who is to begin somewhere else.
    pub moves: Option<usize>,
    /// The list of how many places there can be is open.
    pub slots: bool,
    /// Which players are listed, `LINES` of them at a time.
    pub part: usize,
    /// Teams begin anywhere instead of together.
    pub scattered: bool,
    /// How often places have been dealt out.
    pub deals: u32,
    /// The team whose colour is being chosen.
    pub tint: usize,
    /// The match of the world, while another one is set up, or the other way round.
    pub other: Option<Setup>,
}

/// Players that are listed at a time.
const LINES: usize = 8;

/// Ways to put everybody on a side at once.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sides {
    Alone,
    Two,
    Four,
    Eight,
    Against,
}

impl Sides {
    const ALL: [Self; 5] = [
        Self::Alone,
        Self::Two,
        Self::Four,
        Self::Eight,
        Self::Against,
    ];

    fn name(self) -> &'static str {
        [
            "All alone",
            "2 teams",
            "4 teams",
            "8 teams",
            "You against all",
        ][self as usize]
    }

    /// The team of each owner. Whoever begins beside another is on his side.
    fn teams(self, setup: &Setup) -> [u8; crate::sim::OWNERS] {
        let mut teams = [0; crate::sim::OWNERS];
        let all: Vec<usize> = setup.owners().collect();
        for (i, owner) in all.iter().enumerate() {
            teams[*owner] = match self {
                Self::Alone => 0,
                Self::Two => (i % 2) as u8 + 1,
                Self::Four => (i % 4) as u8 + 1,
                Self::Eight => (i % 8) as u8 + 1,
                Self::Against => u8::from(*owner != PLAYER_SEAT) + 1,
            };
        }
        teams
    }
}

fn wide_card(width: f32) -> Node {
    card(width, 30.0)
}

/// A button of any width; `wide` 0 takes what the words need.
pub(super) fn small(
    list: &mut ChildSpawnerCommands,
    press: Choice,
    words: impl Into<String>,
    on: bool,
    wide: f32,
) {
    let mut line = list.spawn((button(Press::Menu(press)), wide_card(wide)));
    line.insert(Button {
        press: Press::Menu(press),
        on,
        off: false,
    });
    line.with_child(text(words, 15.0, TEXT));
}

pub(super) fn heading(list: &mut ChildSpawnerCommands, words: &str) {
    list.spawn((
        text(words.to_uppercase(), 12.0, FAINT),
        Node {
            margin: UiRect::new(px(6), px(4), px(7), px(1)),
            ..default()
        },
    ));
}

pub(super) fn row() -> Node {
    Node {
        align_items: AlignItems::Center,
        ..default()
    }
}

/// How many places there are, and below it, while it is open, the list to choose from.
fn slots(list: &mut ChildSpawnerCommands, map: &maps::Choice, shown: &Shown, wide: f32) {
    const HIGH: f32 = 30.0;
    list.spawn(Node::default()).with_children(|field| {
        let press = Press::Menu(Choice::Slots);
        let node = Node {
            justify_content: JustifyContent::SpaceBetween,
            ..wide_card(wide)
        };
        let mut head = field.spawn((button(press), node));
        head.insert(Button {
            press,
            on: shown.slots,
            off: false,
        });
        head.with_children(|line| {
            line.spawn(text(
                format!("Player slots: {}", map.most_players()),
                15.0,
                TEXT,
            ));
            // An arrow that points down.
            let arrow = Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                margin: UiRect::horizontal(px(4)),
                ..default()
            };
            line.spawn(arrow).with_children(|arrow| {
                for step in (1..=5).rev() {
                    let node = Node {
                        width: px(step * 2),
                        height: px(1),
                        ..default()
                    };
                    arrow.spawn((node, BackgroundColor(TEXT)));
                }
            });
        });
        if !shown.slots {
            return;
        }
        let node = Node {
            position_type: PositionType::Absolute,
            top: px(HIGH + 2.0),
            left: px(0),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(6)),
            ..default()
        };
        let plate = ui::plate_of(ui::Metal::Olive, node);
        field
            .spawn((plate, GlobalZIndex(60)))
            .with_children(|list| {
                for count in places::COUNTS {
                    let larger = map.with_slots(count);
                    let can = larger.most_players() == count;
                    let words = if !can {
                        format!("{count}   no room")
                    } else if larger.size != map.size {
                        format!("{count}   on {}", extent(&larger))
                    } else {
                        count.to_string()
                    };
                    let press = Press::Menu(Choice::Slot(count));
                    let mut line = list.spawn((button(press), wide_card(wide - 12.0)));
                    line.insert(Button {
                        press,
                        on: count == map.most_players(),
                        off: !can,
                    });
                    line.with_child(text(words, 15.0, if can { TEXT } else { FAINT }));
                }
            });
    });
}

/// How large a map is, as one says it.
pub(super) fn extent(map: &maps::Choice) -> String {
    let size = map.kilometres();
    format!("{} x {} km", size.x, size.y)
}

/// The screen where a match is set up, made anew after every change.
pub fn setup_screen(
    mut commands: Commands,
    plan: Res<Plan>,
    shown: Res<Shown>,
    coming: Res<Coming>,
    mut images: ResMut<Assets<Image>>,
    old: Query<Entity, With<Screen>>,
    mut last: Local<Option<(maps::Choice, u32, Vec<Vec2>, Handle<Image>)>>,
    paint: Res<Paint>,
    party: Res<Party>,
) {
    let changed = plan.is_changed() || paint.is_changed() || party.is_changed();
    let same = !changed && !coming.is_changed() && !shown.is_changed();
    if same && !old.is_empty() {
        return;
    }
    old.iter().for_each(|e| commands.entity(e).despawn());
    let setup = &plan.0;
    if coming.is_busy() {
        commands.spawn(whole(1.0)).with_children(|all| {
            all.spawn(text("LSO", TITLE, TEXT));
            all.spawn(text("The land is being made ...", 18.0, FAINT));
        });
        return;
    }
    // The picture only changes with the land.
    let bases = setup.bases();
    let known = last
        .as_ref()
        .filter(|(map, seed, old, _)| *map == setup.map && *seed == setup.seed && *old == bases);
    let picture = match known {
        Some((.., picture)) => picture.clone(),
        None => {
            let size = if setup.world {
                [atlas::WIDE, atlas::HIGH]
            } else {
                [SKETCH, SKETCH]
            };
            let picture = images.add(sketch(setup, &bases, size));
            *last = Some((setup.map, setup.seed, bases, picture.clone()));
            picture
        }
    };
    if setup.world && shown.page != Page::People {
        commands
            .spawn(whole(1.0))
            .with_children(|all| atlas::page(all, setup, &party, picture));
        return;
    }
    let players = setup.owners().count();
    let name = setup.map.map().name;
    commands.spawn(whole(1.0)).with_children(|all| {
        all.spawn(row()).with_children(|line| {
            line.spawn((
                text("LSO", 30.0, TEXT),
                Node {
                    margin: UiRect::horizontal(px(18)),
                    ..default()
                },
            ));
            let page = |page| shown.page == page;
            if setup.world {
                let world = format!("The world, {}", extent(&setup.map));
                choice(line, Choice::Page(Page::Map), world, page(Page::Map));
            } else {
                let map = format!("Map:  {name}, {}", extent(&setup.map));
                choice(line, Choice::Page(Page::Map), map, page(Page::Map));
                let count = format!("Players:  {players} of {}", setup.map.most_players());
                choice(line, Choice::Page(Page::Players), count, page(Page::Players));
            }
            small(line, Choice::Page(Page::People), party.others(), page(Page::People), 150.0);
            // Others have come for this match, and not for another one.
            if !party.is_shared() {
                let other = if setup.world {
                    "Another match"
                } else {
                    "The world, with diplomacy"
                };
                small(line, Choice::World, other, false, 240.0);
            }
        });
        // Both pages are of the same size, with the picture at the same place.
        let body = Node {
            height: px(BODY),
            ..default()
        };
        all.spawn(body).with_children(|line| match shown.page {
            Page::Map => map_page(line, setup, &shown, &paint, picture),
            Page::Players => players_page(line, setup, &shown, &paint, &party, picture),
            Page::People => party::page(line, &party),
        });
        all.spawn(row()).with_children(|line| {
            small(line, Choice::Quit, "Quit", false, 110.0);
            line.spawn((
                text(summary(setup), 14.0, FAINT),
                Node {
                    width: px(600),
                    margin: UiRect::horizontal(px(12)),
                    ..default()
                },
            ));
            go_on(line, setup, &party, shown.page, "Start".into());
        });
        let hint = if party.role == Role::Guest {
            "Only the host can change the match. F1 in the match shows all keys."
        } else {
            "Left click changes something, right click changes it back. F1 in the match shows all keys."
        };
        all.spawn(text(
            hint,
            13.0,
            FAINT,
        ));
    });
}

/// The button with which the match begins, or why it cannot begin yet.
pub(super) fn go_on(
    line: &mut ChildSpawnerCommands,
    setup: &Setup,
    party: &Party,
    page: Page,
    start: String,
) {
    let not = |line: &mut ChildSpawnerCommands, why: &str| {
        line.spawn(card(WIDE, 34.0))
            .with_child(text(why, 16.0, WARM));
    };
    match party.role {
        Role::Guest if party.is_ready() => {
            choice(line, Choice::Ready, "Ready; waiting for the host", false);
        }
        Role::Guest => choice(line, Choice::Ready, "I am ready", true),
        Role::Calls => not(line, "Waiting for the host"),
        _ if !setup.can_start() => not(line, "There is nobody to fight"),
        Role::Host if !party.all_ready() => not(line, "Not everybody is ready"),
        Role::Alone if page == Page::People => {
            choice(line, Choice::Begin, "Start alone", false);
        }
        _ => choice(line, Choice::Begin, start, true),
    }
}

/// The whole match in one line.
fn summary(setup: &Setup) -> String {
    if setup.world {
        return "64 states, each with the money and the army it has".into();
    }
    let mut teams: Vec<u8> = setup.owners().map(|o| setup.teams[o]).collect();
    let alone = teams.iter().filter(|t| **t == 0).count();
    teams.retain(|t| *t > 0);
    teams.sort_unstable();
    teams.dedup();
    format!(
        "{}, {} players on {} sides, ${:.0} at the start, {:.0} times the income",
        setup.map.map().name,
        setup.owners().count(),
        teams.len() + alone,
        setup.money,
        setup.pace
    )
}

/// The height of either page, and the width of what is left of the picture.
const BODY: f32 = 690.0;
const BESIDE: f32 = 610.0;

/// A sheet of this width.
pub(super) fn column(
    line: &mut ChildSpawnerCommands,
    width: f32,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let outer = Node {
        width: px(width),
        flex_direction: FlexDirection::Column,
        ..default()
    };
    line.spawn(outer).with_children(|outer| {
        let node = Node {
            flex_grow: 1.0,
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(8)),
            ..default()
        };
        outer
            .spawn(ui::plate_of(ui::Metal::Olive, node))
            .with_children(fill);
    });
}

/// The page on which one chooses the land.
fn map_page(
    line: &mut ChildSpawnerCommands,
    setup: &Setup,
    shown: &Shown,
    paint: &Paint,
    picture: Handle<Image>,
) {
    let map = &setup.map;
    column(line, BESIDE / 2.0, |sheet| {
        for group in maps::Group::ALL {
            heading(sheet, group.name());
            let list = maps::LIST.iter().enumerate();
            for (i, about) in list.filter(|(_, m)| m.group == group) {
                small(sheet, Choice::Map(i), about.name, map.map == i, 285.0);
            }
        }
    });
    column(line, BESIDE / 2.0, |sheet| {
        const W: f32 = 285.0;
        let much = |n: u8| ["none", "a little", "some", "a lot"][usize::from(n.min(3))];
        heading(sheet, "Land");
        let size = format!("Size: {}", extent(map));
        small(sheet, Choice::Size, size, false, W);
        slots(sheet, map, shown, W);
        if map.map().style != maps::Style::World {
            let clime = format!("Climate: {}", map.clime.name());
            small(sheet, Choice::Clime, clime, false, W);
        }
        if map.map().style == maps::Style::Natural {
            let water = format!("Water: {}", much(map.water));
            small(sheet, Choice::Water, water, false, W);
            let mountains = format!("Mountains: {}", much(map.mountains));
            small(sheet, Choice::Mountains, mountains, false, W);
        }
        let forest = format!("Forests: {}", much(map.forest));
        small(sheet, Choice::Forest, forest, false, W);
        heading(sheet, "Number of the land");
        small(sheet, Choice::Land, format!("No. {}", setup.seed), false, W);
        sheet.spawn(row()).with_children(|line| {
            small(line, Choice::AnyLand, "Another one", false, 150.0);
            small(line, Choice::FirstLand, "As it was", false, 131.0);
        });
        heading(sheet, "Facts");
        let most = format!("room for {} players", map.room());
        let sea = match map.map().style {
            maps::Style::World => "by land on each continent, else by sea",
            _ if map.map().by_sea => "harbours for everybody",
            _ => "everybody can be reached by land",
        };
        for fact in [most.as_str(), sea] {
            sheet.spawn((
                text(fact, 14.0, FAINT),
                Node {
                    width: px(W),
                    margin: UiRect::axes(px(6), px(2)),
                    ..default()
                },
            ));
        }
    });
    column(line, PICTURE, |sheet| {
        land(sheet, setup, shown, paint, picture);
        sheet.spawn((
            text(map.map().about, 14.0, FAINT),
            Node {
                width: px(SKETCH as f32),
                margin: UiRect::all(px(4)),
                ..default()
            },
        ));
    });
}

/// The page on which one chooses who plays, with whom, and by which rules.
fn players_page(
    line: &mut ChildSpawnerCommands,
    setup: &Setup,
    shown: &Shown,
    paint: &Paint,
    party: &Party,
    picture: Handle<Image>,
) {
    column(line, BESIDE, |sheet| {
        heading(sheet, "Players");
        slots(sheet, &setup.map, shown, 230.0);
        let most = setup.map.most_players();
        let part = shown.part.min((most - 1) / LINES);
        if most > LINES {
            sheet.spawn(row()).with_children(|line| {
                for i in 0..most.div_ceil(LINES) {
                    let words = format!("{}-{}", i * LINES + 1, most.min((i + 1) * LINES));
                    small(line, Choice::Part(i), words, i == part, 0.0);
                }
            });
        }
        let starts = earth::starts(most);
        for i in (0..most).skip(part * LINES).take(LINES) {
            sheet.spawn(row()).with_children(|line| {
                line.spawn((card(20.0, 30.0), BackgroundColor(shade(i))));
                let there = setup.seats[i] != Seat::Empty;
                let who = match (setup.seats[i], party.who(i)) {
                    (Seat::Player, _) if i == party.seat => "you",
                    (Seat::Player, Some(name)) => name,
                    (Seat::Player, None) => "open for a person",
                    (seat, _) => seat_name(seat),
                };
                let name = format!("{}   {who}", i + 1);
                small(line, Choice::Seat(i), name, there, 200.0);
                if !there {
                    return;
                }
                let team = match setup.teams[i] {
                    0 => "alone".into(),
                    n => format!("team {n}"),
                };
                small(line, Choice::Team(i), team, false, 84.0);
                let place = usize::from(setup.places[i]);
                let place = match setup.map.map().style {
                    maps::Style::World => starts[place].name.into(),
                    _ => format!("place {}", place + 1),
                };
                small(line, Choice::Move(i), place, shown.moves == Some(i), 164.0);
                if matches!(setup.seats[i], Seat::Machine(_)) {
                    let character = setup.characters[i].name();
                    small(line, Choice::Character(i), character, false, 92.0);
                }
            });
        }
        heading(sheet, "Sides");
        sheet.spawn(row()).with_children(|line| {
            for sides in Sides::ALL {
                let on = sides.teams(setup) == setup.teams;
                small(line, Choice::Sides(sides), sides.name(), on, 0.0);
            }
        });
        sheet.spawn(row()).with_children(|line| {
            line.spawn(text("Teams begin:", 14.0, FAINT));
            let ways = [(false, "Together"), (true, "Scattered")];
            for (scattered, words) in ways {
                let on = shown.scattered == scattered;
                small(line, Choice::Scatter(scattered), words, on, 0.0);
            }
        });
        heading(sheet, "All computers");
        sheet.spawn(row()).with_children(|line| {
            for level in Level::ALL {
                let words = format!("{level:?}");
                let mut all = setup.seats.iter();
                let on = all.any(|s| *s == Seat::Machine(level)) && all_are(setup, level);
                small(line, Choice::Level(level), words, on, 0.0);
            }
            small(line, Choice::Everybody, "Fill the map", false, 0.0);
        });
    });
    column(line, PICTURE, |sheet| {
        land(sheet, setup, shown, paint, picture);
        let hint = match shown.moves {
            _ if party.role == Role::Guest => "The number is that of the player who begins there.".into(),
            Some(i) => format!("Click the place where player {} is to begin.", i + 1),
            None => "Click a player and then another place to begin there instead.".into(),
        };
        sheet.spawn((
            text(hint, 14.0, FAINT),
            Node {
                margin: UiRect::all(px(4)),
                ..default()
            },
        ));
        heading(sheet, "Rules");
        sheet.spawn(row()).with_children(|line| {
            let money = format!("Money at the start: ${:.0}", setup.money);
            small(line, Choice::Money, money, false, 236.0);
            let pace = format!("Income: {:.0} times", setup.pace);
            small(line, Choice::Pace, pace, false, 176.0);
        });
        sheet.spawn(row()).with_children(|line| {
            let on = setup.convoys[PLAYER_SEAT];
            let words = if on {
                "Goods: convoys come by themselves, for a fee"
            } else {
                "Goods: carried by trucks that you build"
            };
            small(line, Choice::Convoys, words, on, 0.0);
        });
        team_colors(sheet, setup, shown, paint);
    });
}

/// The colour of an owner as it is shown now.
pub(super) fn shade(owner: usize) -> Color {
    let c = colors::of(owner);
    Color::linear_rgb(c.x, c.y, c.z)
}

/// The colours of the teams that there are, and red, green and blue of the chosen one.
fn team_colors(sheet: &mut ChildSpawnerCommands, setup: &Setup, shown: &Shown, paint: &Paint) {
    heading(sheet, "Team colours");
    let used: Vec<usize> = (0..paint::TEAMS)
        .filter(|t| setup.owners().any(|o| usize::from(setup.teams[o]) == t + 1))
        .collect();
    let Some(first) = used.first() else {
        sheet.spawn(text("Put players into teams to colour them.", 14.0, FAINT));
        return;
    };
    let chosen = if used.contains(&shown.tint) {
        shown.tint
    } else {
        *first
    };
    let swatch = |line: &mut ChildSpawnerCommands, press, color, node: Node, picked: bool| {
        let press = Press::Menu(press);
        let edge = if picked { TEXT } else { Color::BLACK };
        let face = ui::Face { back: color, edge };
        line.spawn((button(press), node, face))
            .insert((BackgroundColor(color), BorderColor::all(edge)));
    };
    sheet.spawn(row()).with_children(|line| {
        for &team in &used {
            let node = Node {
                border: UiRect::all(px(if team == chosen { 3 } else { 1 })),
                ..card(44.0, 26.0)
            };
            let color = paint::team_color(paint.teams[team]);
            swatch(line, Choice::Tint(team), color, node, team == chosen);
        }
    });
    for (channel, name) in ["R", "G", "B"].into_iter().enumerate() {
        sheet.spawn(row()).with_children(|line| {
            line.spawn(text(name, 14.0, TEXT)).insert(Node {
                width: px(18),
                ..default()
            });
            let now = paint.teams[chosen];
            for step in 0..STEPS {
                let mut mixed = now;
                mixed[channel] = step;
                let picked = now[channel] == step;
                let node = Node {
                    width: px(22),
                    height: px(if picked { 22 } else { 16 }),
                    margin: UiRect::horizontal(px(1)),
                    border: UiRect::all(px(if picked { 3 } else { 1 })),
                    ..default()
                };
                let press = Choice::Channel(channel as u8, step);
                swatch(line, press, paint::team_color(mixed), node, picked);
            }
        });
    }
}

/// Nobody the machine plays is of another level.
fn all_are(setup: &Setup, level: Level) -> bool {
    let mut seats = setup.seats.iter();
    seats.all(|s| !matches!(s, Seat::Machine(l) if *l != level))
}

/// Pixels along the side of the picture of a map.
const SKETCH: usize = 420;
/// The width of the sheet it lies on.
const PICTURE: f32 = SKETCH as f32 + 24.0;

/// The picture of the land with a button at each place where one can begin.
fn land(
    sheet: &mut ChildSpawnerCommands,
    setup: &Setup,
    shown: &Shown,
    paint: &Paint,
    picture: Handle<Image>,
) {
    let fit = Fit::new(setup.map.extent(), SKETCH);
    let node = Node {
        width: px(SKETCH as f32),
        height: px(SKETCH as f32),
        margin: UiRect::all(px(4)),
        ..default()
    };
    sheet
        .spawn((ImageNode::new(picture), node))
        .with_children(|image| {
            let seats = setup.map.seats(setup.seed);
            // Many of them lie close together.
            let most = if seats.len() > 16 { 9.0 } else { 12.0 };
            for (place, at) in seats.iter().enumerate().take(setup.map.most_players()) {
                let owner = setup.owner_at(place);
                let half = if owner.is_some() { most } else { most * 0.6 };
                let at = fit.pixel(*at) - half;
                let color = match owner {
                    Some(o) => shade(o),
                    None => Color::srgba(0.9, 0.9, 0.9, 0.35),
                };
                let picked = owner.is_some() && owner == shown.moves;
                let node = Node {
                    position_type: PositionType::Absolute,
                    left: px(at.x),
                    top: px(at.y),
                    width: px(half * 2.0),
                    height: px(half * 2.0),
                    border: UiRect::all(px(if picked { 4 } else { 2 })),
                    border_radius: BorderRadius::MAX,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    ..default()
                };
                let tip = match setup.map.map().style {
                    maps::Style::World => earth::starts(seats.len())[place].name.into(),
                    _ => format!("Place {}", place + 1),
                };
                let mut mark = image.spawn((
                    button(Press::Menu(Choice::Place(place))),
                    node,
                    ui::Face {
                        edge: color,
                        ..default()
                    },
                    Tip(tip.into()),
                ));
                if let Some(owner) = owner {
                    mark.with_child(text(format!("{}", owner + 1), most + 1.0, TEXT));
                }
            }
            let corner = Node {
                position_type: PositionType::Absolute,
                left: px(2),
                top: px(2),
                ..default()
            };
            image.spawn(corner).with_children(|corner| {
                let words = if paint.by_team {
                    "View: team colours"
                } else {
                    "View: player colours"
                };
                small(corner, Choice::View, words, paint.by_team, 0.0);
            });
        });
}

/// The map from above.
fn sketch(setup: &Setup, bases: &[Vec2], [wide, high]: [usize; 2]) -> Image {
    let map = &setup.map;
    let fit = Fit::new(map.extent(), wide);
    let count = (map.extent() * fit.scale).round().as_ivec2();
    let heights = relief::sketch(map, setup.seed, bases, count);
    let climes = relief::climes(map, setup.seed, count);
    let step = 1.0 / fit.scale;
    // What is not so high is cut off above and below.
    let first = fit.corner.round().as_ivec2() - IVec2::new(0, (wide - high) as i32 / 2);
    let at = |c: IVec2| {
        let c = c.clamp(IVec2::ZERO, count - 1);
        heights[(c.y * count.x + c.x) as usize]
    };
    let texels: Vec<[u8; 4]> = (0..(wide * high) as i32)
        .map(|i| {
            let c = IVec2::new(i % wide as i32, i / wide as i32) - first;
            if c.cmplt(IVec2::ZERO).any() || c.cmpge(count).any() {
                return minimap::BESIDE;
            }
            let across = at(c - IVec2::X) - at(c + IVec2::X);
            let down = at(c - IVec2::Y) - at(c + IVec2::Y);
            let normal = Vec3::new(across, 2.0 * step, down).normalize();
            let clime = climes[(c.y * count.x + c.x) as usize];
            minimap::color(at(c), -at(c), normal, clime)
        })
        .collect();
    let size = Extent3d {
        width: wide as u32,
        height: high as u32,
        depth_or_array_layers: 1,
    };
    Image::new(
        size,
        TextureDimension::D2,
        texels.as_flattened().to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Carries out what is pressed on the screen before a match.
pub fn set_up(
    taps: Res<Taps>,
    keys: Res<ButtonInput<KeyCode>>,
    mut plan: ResMut<Plan>,
    mut shown: ResMut<Shown>,
    mut coming: ResMut<Coming>,
    mut exit: MessageWriter<AppExit>,
    mut paint: ResMut<Paint>,
    mut party: ResMut<Party>,
    mut clipboard: Option<ResMut<Clipboard>>,
) {
    if coming.is_busy() {
        return;
    }
    let enter = keys.just_pressed(KeyCode::Enter) && shown.page != Page::People;
    if enter && plan.0.can_start() && party.role == Role::Alone {
        coming.begin(plan.0, Settings::default(), None);
        return;
    }
    let mut kinds = vec![Seat::Empty];
    if party.role == Role::Host {
        kinds.push(Seat::Player);
    }
    kinds.extend(Level::ALL.map(Seat::Machine));
    for tap in &taps.list {
        let Press::Menu(press) = tap.press else {
            continue;
        };
        let back = tap.right;
        // Any click ends the typing, but one into a field.
        if party.typing.is_some() {
            party.typing = None;
        }
        let looks = matches!(
            press,
            Choice::Page(_)
                | Choice::Part(_)
                | Choice::View
                | Choice::Tint(_)
                | Choice::Channel(..)
                | Choice::Ready
                | Choice::Depart
                | Choice::Quit
        );
        match party.role {
            // In the world everybody chooses his own state.
            Role::Guest if plan.0.world && matches!(press, Choice::Place(_)) => {
                let plan = &mut plan.bypass_change_detection().0;
                party.press(press, plan, &mut shown, &mut coming, None);
                continue;
            }
            // Only the host changes the match.
            Role::Guest | Role::Calls if !looks => continue,
            Role::Host if press == Choice::World => continue,
            _ => {}
        }
        // Whatever else is pressed, the list goes.
        let listed = std::mem::take(&mut shown.slots);
        match press {
            Choice::Slots => shown.slots = !listed,
            Choice::Slot(count) => {
                plan.0.map = plan.0.map.with_slots(count);
                plan.0.fit();
            }
            Choice::Part(part) => shown.part = part,
            Choice::Seat(PLAYER_SEAT) => {}
            // Whoever sits there is sent away on the page of the people.
            Choice::Seat(i) if party.who(i).is_some() => {}
            Choice::Seat(i) => plan.0.seats[i] = next(&kinds, plan.0.seats[i], back),
            Choice::Team(i) => plan.0.teams[i] = next(&TEAMS, plan.0.teams[i], back),
            Choice::Character(i) => {
                plan.0.characters[i] = next(&Character::ALL, plan.0.characters[i], back);
            }
            Choice::Land => {
                let seed = plan.0.seed;
                plan.0.seed = if back {
                    seed.saturating_sub(1).max(1)
                } else {
                    seed + 1
                };
            }
            Choice::AnyLand => {
                let mut dice = Dice(u64::from(plan.0.seed) * 31 + 17);
                plan.0.seed = (dice.roll() * 9998.0) as u32 + 1;
            }
            Choice::FirstLand => plan.0.seed = plan.0.map.map().seed,
            Choice::Map(i) => {
                // It may have to be larger for as many players as there could be.
                let old = plan.0.map;
                plan.0.map = old.of(i).with_slots(old.most_players());
                plan.0.map.slots = old.slots;
                plan.0.seed = maps::LIST[i].seed;
                plan.0.fit();
            }
            Choice::Size if plan.0.world => {
                let room = |size: &i32| {
                    let map = maps::Choice {
                        size: *size,
                        ..plan.0.map
                    };
                    map.room() >= crate::sim::OWNERS
                };
                let sizes = plan.0.map.sizes().iter().copied().filter(room);
                plan.0.map.size = next(&sizes.collect::<Vec<i32>>(), plan.0.map.size, back);
            }
            Choice::World => {
                // The other one stays as it is meanwhile.
                let next = shown.other.take().unwrap_or_else(|| {
                    if plan.0.world {
                        Setup::default()
                    } else {
                        Setup::of_the_world(&states::ALL[0], outcome::WORLD)
                    }
                });
                shown.other = Some(std::mem::replace(&mut plan.0, next));
            }
            Choice::Place(place) if plan.0.world => {
                plan.0.play_at(PLAYER_SEAT, place);
            }
            Choice::Size => {
                plan.0.map.size = next(plan.0.map.sizes(), plan.0.map.size, back);
                plan.0.fit();
            }
            Choice::Clime => {
                plan.0.map.clime = next(&maps::Clime::ALL, plan.0.map.clime, back);
            }
            Choice::Page(page) => {
                shown.page = page;
                shown.moves = None;
            }
            Choice::Move(i) => {
                shown.moves = if shown.moves == Some(i) {
                    None
                } else {
                    Some(i)
                };
            }
            Choice::Place(place) => match shown.moves.take().filter(|o| plan.0.plays(*o)) {
                Some(owner) => plan.0.take(owner, place),
                None => shown.moves = plan.0.owner_at(place),
            },
            Choice::Sides(sides) => {
                plan.0.teams = sides.teams(&plan.0);
                shown.deals += 1;
                plan.0.arrange(!shown.scattered, shown.deals);
            }
            Choice::Scatter(scattered) => {
                shown.scattered = scattered;
                shown.deals += 1;
                plan.0.arrange(!scattered, shown.deals);
            }
            Choice::View => paint.by_team ^= true,
            Choice::Tint(team) => shown.tint = team,
            Choice::Channel(channel, step) => {
                // The chosen one, or the first that there is, as it is shown.
                let used = |t: usize| {
                    let setup = &plan.0;
                    setup.owners().any(|o| usize::from(setup.teams[o]) == t + 1)
                };
                let team = Some(shown.tint)
                    .filter(|t| used(*t))
                    .or_else(|| (0..paint::TEAMS).find(|t| used(*t)));
                if let Some(team) = team {
                    paint.teams[team][usize::from(channel)] = step;
                    paint.by_team = true;
                }
            }
            Choice::Level(level) => {
                let machines = plan.0.seats.iter_mut();
                machines
                    .filter(|s| matches!(s, Seat::Machine(_)))
                    .for_each(|s| *s = Seat::Machine(level));
            }
            Choice::Everybody => {
                let most = plan.0.map.most_players();
                let level = plan.0.seats.iter().find_map(|s| match s {
                    Seat::Machine(level) => Some(*level),
                    _ => None,
                });
                let free = plan.0.seats[..most].iter_mut();
                free.filter(|s| **s == Seat::Empty)
                    .for_each(|s| *s = Seat::Machine(level.unwrap_or_default()));
            }
            Choice::Water => plan.0.map.water = next(&[0, 1, 2, 3], plan.0.map.water, back),
            Choice::Mountains => {
                plan.0.map.mountains = next(&[0, 1, 2, 3], plan.0.map.mountains, back);
            }
            Choice::Forest => plan.0.map.forest = next(&[0, 1, 2, 3], plan.0.map.forest, back),
            Choice::Money => plan.0.money = next(&MONEY, plan.0.money, back),
            Choice::Pace => plan.0.pace = next(&PACES, plan.0.pace, back),
            Choice::Convoys => {
                let on = !plan.0.convoys[PLAYER_SEAT];
                plan.0.convoys.fill(on);
            }
            Choice::Begin if party.role == Role::Alone => {
                coming.begin(plan.0, Settings::default(), None);
                return;
            }
            Choice::Type(_)
            | Choice::Host
            | Choice::Join
            | Choice::Found(_)
            | Choice::Depart
            | Choice::Ready
            | Choice::Away(_)
            | Choice::AskInternet
            | Choice::Copy(_)
            | Choice::Begin => {
                let clipboard = clipboard.as_deref_mut();
                party.press(press, &mut plan.0, &mut shown, &mut coming, clipboard);
                if coming.is_busy() {
                    return;
                }
            }
            Choice::Quit => {
                exit.write(AppExit::Success);
            }
            _ => {}
        }
    }
}

/// Before a match there is only one person here, and he sits first.
const PLAYER_SEAT: usize = 0;

/// Goes into the match as soon as it is there.
pub fn arrive(
    mut commands: Commands,
    plan: Res<Plan>,
    mut coming: ResMut<Coming>,
    mut stage: ResMut<NextState<Stage>>,
) {
    let Some(wait) = &coming.wait else { return };
    let Ok(sim) = wait.lock().unwrap().try_recv() else {
        return;
    };
    coming.wait = None;
    let link = coming.link.take().map(SyncCell::to_inner);
    if let Some(link) = &link {
        runner::sit(link.seat());
    }
    let home = plan.0.home(me() as usize);
    let start = Rig::new(home + Vec2::new(60.0, -40.0), 420.0, -20.0, 48.0);
    commands.insert_resource(Battle::new(runner::terrain(&sim)));
    commands.insert_resource(match link {
        Some(link) => Runner::start_linked(sim, link),
        None => Runner::start(sim),
    });
    commands.insert_resource(Start(start));
    stage.set(Stage::Match);
}

/// Everything about a match begins anew.
pub fn enter(mut commands: Commands) {
    commands.insert_resource(Over::Nothing);
    commands.insert_resource(super::select::Selection::default());
    commands.insert_resource(Pointer::default());
    commands.insert_resource(super::select::Pings::default());
}

/// The simulation ends, and everything on the screen goes.
pub fn leave(
    mut commands: Commands,
    runner: Res<Runner>,
    mut plan: ResMut<Plan>,
    mut party: ResMut<Party>,
    roots: Query<Entity, (With<Node>, Without<ChildOf>)>,
) {
    if runner.is_shared() {
        // Alone again, he sits first, and machines play instead of the others.
        runner::sit(0);
        for owner in 1..plan.0.seats.len() {
            if plan.0.seats[owner] == Seat::Player {
                let level = plan.0.usual(owner).unwrap_or(Level::Medium);
                plan.0.seats[owner] = Seat::Machine(level);
            }
        }
        // What he had set up before he went to the others, if he has been on that page.
        party.seat = 0;
        if let Some(before) = party.before.take() {
            plan.0 = before;
        }
    }
    commands.remove_resource::<Runner>();
    roots.iter().for_each(|e| commands.entity(e).despawn());
}

pub fn clear(mut commands: Commands, screens: Query<Entity, With<Screen>>) {
    screens.iter().for_each(|e| commands.entity(e).despawn());
}

/// Without a match only the second camera draws, on a dark ground.
pub fn light(
    stage: Res<State<Stage>>,
    mut land: Single<&mut Camera, (With<Rig>, Without<Above>)>,
    mut above: Single<&mut Camera, (With<Above>, Without<Rig>)>,
) {
    let on = *stage.get() == Stage::Match;
    if land.is_active != on {
        land.is_active = on;
        above.clear_color = if on {
            ClearColorConfig::None
        } else {
            ClearColorConfig::Custom(Color::srgb(0.02, 0.03, 0.04))
        };
    }
}

/// Escape opens and closes the menu when there is nothing else to cancel; the end of the match opens it too.
pub fn open(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    pointer: Res<Pointer>,
    help: Query<(), With<Help>>,
    market: Res<super::works::Open>,
    nation: Res<super::nation::Open>,
    space: Res<super::orbital::Space>,
    mut over: ResMut<Over>,
    mut told: Local<u32>,
) {
    let outcome = &battle.snapshot.outcome;
    let mine = 1 << me();
    let ended = outcome.winners | (outcome.out & mine);
    if battle.snapshot.tick < *told {
        *told = 0;
    }
    if ended != 0 && *told == 0 {
        *told = battle.snapshot.tick.max(1);
        *over = Over::End;
        return;
    }
    let button = taps.has(Press::Menu(Choice::Escape));
    if keys.just_pressed(KeyCode::Escape) || button {
        let sheet = market.0 || nation.0 != super::nation::Page::None || space.open;
        let busy = pointer.is_busy() || !help.is_empty() || sheet;
        *over = match *over {
            Over::Nothing if busy && !button => return,
            Over::Nothing => Over::Menu,
            Over::Settings => Over::Menu,
            _ => Over::Nothing,
        };
    }
}

/// The screens over a match.
pub fn show(
    mut commands: Commands,
    battle: Res<Battle>,
    (over, runner): (Res<Over>, Res<Runner>),
    options: Res<Options>,
    (able, able_dlss): (Res<Able>, Res<dlss::Able>),
    mut images: ResMut<Assets<Image>>,
    old: Query<Entity, With<Screen>>,
    mut noted: Local<usize>,
) {
    let notes = battle.snapshot.score.notes.len();
    let newer = matches!(*over, Over::Stats | Over::End) && notes != *noted;
    if !over.is_changed() && !options.is_changed() && !newer {
        return;
    }
    *noted = notes;
    old.iter().for_each(|e| commands.entity(e).despawn());
    let words = |on: bool| if on { "on" } else { "off" };
    match *over {
        Over::Nothing => {}
        Over::Menu => {
            commands.spawn(whole(0.6)).with_children(|all| {
                all.spawn(ui::sheet()).with_children(|list| {
                    choice(list, Choice::Resume, "Go on", true);
                    choice(list, Choice::Settings, "Settings", false);
                    choice(list, Choice::Stats, "Statistics", false);
                    if !runner.is_shared() {
                        choice(list, Choice::Again, "Start again", false);
                    }
                    choice(list, Choice::Surrender, "Give up", false);
                    choice(list, Choice::Leave, "To the first screen", false);
                    choice(list, Choice::Quit, "Quit", false);
                });
            });
        }
        Over::Settings => {
            commands.spawn(whole(0.6)).with_children(|all| {
                all.spawn(ui::sheet()).with_children(|list| {
                    let o = &*options;
                    let mut line = |press, name: &str, on: bool| {
                        choice(list, press, format!("{name}: {}", words(on)), on);
                    };
                    line(Choice::Shadows, "Shadows", o.shadows);
                    let rays = if able.0 { o.rays.name() } else { "not here" };
                    let on = o.rays != Rays::Off;
                    choice(list, Choice::Rays, format!("Ray tracing: {rays}"), on);
                    let large = if able_dlss.0 {
                        o.dlss.name()
                    } else {
                        "not here"
                    };
                    let on = o.dlss != Dlss::Off;
                    choice(list, Choice::Dlss, format!("DLSS: {large}"), on);
                    let edges = if on { "with DLSS" } else { words(o.smooth) };
                    let edges = format!("Smooth edges: {edges}");
                    choice(list, Choice::Smooth, edges, on || o.smooth);
                    let mut line = |press, name: &str, on: bool| {
                        choice(list, press, format!("{name}: {}", words(on)), on);
                    };
                    line(Choice::Glow, "Glow", o.glow);
                    line(Choice::Sync, "Wait for the screen (V-sync)", o.sync);
                    let size = format!("Size of texts and buttons: {:.0} %", o.scale * 100.0);
                    choice(list, Choice::Scale, size, false);
                    let sky = format!("Weather: {}", o.weather.name());
                    choice(list, Choice::Weather, sky, false);
                    let look = format!("Picture: {}", o.look.name());
                    choice(list, Choice::Look, look, false);
                    choice(list, Choice::Escape, "Back", true);
                });
            });
        }
        Over::Stats => {
            commands.spawn(whole(0.6)).with_children(|all| {
                super::score::sheet(all, &battle.snapshot, &mut images);
                all.spawn(Node::default()).with_children(|line| {
                    choice(line, Choice::Resume, "Go on", true);
                });
            });
        }
        Over::End => {
            let state = &battle.snapshot;
            let friends = state.relations.friends[me() as usize];
            let won = state.outcome.winners & friends != 0;
            commands.spawn(whole(0.7)).with_children(|all| {
                let (title, color) = if won {
                    ("Victory", LIVELY)
                } else {
                    ("Defeat", WARM)
                };
                all.spawn(text(title, TITLE, color));
                let seconds = state.tick as f32 / TICKS;
                let length = format!(
                    "after {:.0} min {:02.0} s",
                    (seconds / 60.0).floor(),
                    seconds % 60.0
                );
                all.spawn(text(length, 16.0, FAINT));
                super::score::sheet(all, state, &mut images);
                all.spawn(Node::default()).with_children(|line| {
                    if !runner.is_shared() {
                        choice(line, Choice::Again, "Again", true);
                    }
                    choice(line, Choice::Resume, "Keep watching", false);
                    choice(line, Choice::Leave, "To the first screen", false);
                });
            });
        }
    }
}

/// Carries out what is pressed in a match: menus, speed and settings.
pub fn act(
    taps: Res<Taps>,
    keys: Res<ButtonInput<KeyCode>>,
    runner: Res<Runner>,
    pointer: Res<Pointer>,
    plan: Res<Plan>,
    mut over: ResMut<Over>,
    mut options: ResMut<Options>,
    mut coming: ResMut<Coming>,
    mut stage: ResMut<NextState<Stage>>,
    mut exit: MessageWriter<AppExit>,
    mut stopped: Local<bool>,
    mut paint: ResMut<Paint>,
) {
    // The menus stop the match, and it goes on afterwards unless the player had stopped it himself.
    let menu = matches!(*over, Over::Menu | Over::Settings);
    if menu != *stopped {
        *stopped = menu;
        // The others would not know why.
        if !runner.is_shared() {
            runner.pause(menu);
        }
    }
    let pressed = |list: &[KeyCode]| !menu && keys.any_just_pressed(list.iter().copied());
    if pressed(&[KeyCode::Pause]) || pointer.grid.is_none() && pressed(&[KeyCode::KeyP]) {
        runner.pause(!runner.is_paused());
    }
    if pressed(&[KeyCode::Equal, KeyCode::NumpadAdd]) {
        runner.faster(true);
    }
    if pressed(&[KeyCode::Minus, KeyCode::NumpadSubtract]) {
        runner.faster(false);
    }
    for tap in &taps.list {
        let Press::Menu(press) = tap.press else {
            continue;
        };
        match press {
            Choice::Pause => runner.pause(!runner.is_paused()),
            Choice::Slower => runner.faster(false),
            Choice::Faster => runner.faster(true),
            Choice::Resume => *over = Over::Nothing,
            Choice::View => paint.by_team ^= true,
            Choice::Settings => *over = Over::Settings,
            Choice::Stats => {
                *over = match *over {
                    Over::Stats => Over::Nothing,
                    _ => Over::Stats,
                };
            }
            Choice::Surrender => {
                *over = Over::Nothing;
                runner.send(Command::Surrender { owner: me() });
            }
            Choice::Again => {
                coming.begin(plan.0, Settings::default(), None);
                stage.set(Stage::Menu);
            }
            Choice::Leave => stage.set(Stage::Menu),
            Choice::Quit => {
                exit.write(AppExit::Success);
            }
            Choice::Shadows => options.shadows ^= true,
            // `rays::switch` takes it back if the graphics card cannot do it.
            Choice::Rays => options.rays = next(&Rays::ALL, options.rays, tap.right),
            // The same with `dlss::switch`.
            Choice::Dlss => options.dlss = next(&Dlss::ALL, options.dlss, tap.right),
            Choice::Smooth => options.smooth ^= true,
            Choice::Glow => options.glow ^= true,
            Choice::Look => options.look = next(&Look::ALL, options.look, tap.right),
            Choice::Sync => options.sync ^= true,
            Choice::Scale => options.scale = next(&SCALES, options.scale, tap.right),
            Choice::Weather => {
                options.weather = next(&Weather::ALL, options.weather, tap.right);
            }
            _ => {}
        }
    }
}

/// The size for which the panels of a match are laid out. In a smaller window they shrink, or they would lie on each
/// other.
const LAID_OUT: Vec2 = Vec2::new(1920.0, 1080.0);

/// How large the panels are.
pub fn fit(
    options: Res<Options>,
    stage: Res<State<Stage>>,
    camera: Single<&Camera, With<Rig>>,
    mut scale: ResMut<UiScale>,
) {
    let size = camera.logical_viewport_size().unwrap_or(LAID_OUT);
    let share = match stage.get() {
        Stage::Match => (size / LAID_OUT).min_element().clamp(0.5, 1.0),
        Stage::Menu => 1.0,
    };
    let new = options.scale * share;
    if scale.0 != new {
        scale.0 = new;
    }
}

/// Makes the settings true.
pub fn apply(
    mut commands: Commands,
    options: Res<Options>,
    land: Single<Entity, With<Rig>>,
    cameras: Query<Entity, With<Camera>>,
    mut suns: Query<&mut DirectionalLight>,
    window: Option<Single<&mut Window, With<PrimaryWindow>>>,
) {
    let fresh = suns.iter_mut().any(|sun| sun.is_added());
    if !options.is_changed() && !fresh {
        return;
    }
    // What rays find out takes the place of what is in the shadow maps, so there must be some.
    let shadows = options.shadows || options.rays != Rays::Off;
    for mut sun in &mut suns {
        if sun.shadow_maps_enabled != shadows {
            sun.shadow_maps_enabled = shadows;
        }
    }
    // Both cameras draw into the same picture and must agree on this. DLSS makes edges smooth by itself.
    let several = options.smooth && options.dlss == Dlss::Off;
    for camera in &cameras {
        commands
            .entity(camera)
            .insert(if several { Msaa::Sample4 } else { Msaa::Off });
    }
    options
        .look
        .put_on(&mut commands.entity(*land), options.glow);
    if let Some(mut window) = window {
        let mode = if options.sync {
            PresentMode::AutoVsync
        } else {
            PresentMode::AutoNoVsync
        };
        if window.present_mode != mode {
            window.present_mode = mode;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::ui::Tap;

    /// Presses these one after the other on the first screen, and returns what the match is to be then.
    fn pressed(list: &[(Choice, bool)]) -> (Setup, Page) {
        let mut app = App::new();
        app.init_resource::<Taps>()
            .init_resource::<Plan>()
            .init_resource::<Shown>()
            .init_resource::<Paint>()
            .init_resource::<Coming>()
            .init_resource::<Party>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<AppExit>()
            .add_systems(Update, set_up);
        for (press, right) in list {
            app.world_mut().resource_mut::<Taps>().list = vec![Tap {
                press: Press::Menu(*press),
                right: *right,
            }];
            app.update();
        }
        let world = app.world();
        (world.resource::<Plan>().0, world.resource::<Shown>().page)
    }

    #[test]
    fn players_swap_their_places() {
        let find = |name| Choice::Map(maps::find(name).unwrap());
        let (setup, page) = pressed(&[
            (find("world"), false),
            (Choice::Page(Page::Players), false),
            (Choice::Everybody, false),
            (Choice::Move(0), false),
            (Choice::Place(5), false),
        ]);
        assert_eq!(page, Page::Players);
        assert_eq!((setup.places[0], setup.places[5]), (5, 0));
        assert_eq!(setup.home(0), setup.map.seats(setup.seed)[5]);
        assert_eq!(setup.owners().count(), 8);
        // The land does not care who begins where.
        let mut before = setup;
        before.take(0, 0);
        assert_eq!(before.places, Setup::default().places);
        assert_eq!(before.bases(), setup.bases());
    }

    #[test]
    fn a_map_brings_its_climate_and_sides_are_set_at_once() {
        let canyon = maps::find("red canyon").unwrap();
        let (setup, _) = pressed(&[
            (Choice::Size, true),
            (Choice::AnyLand, false),
            (Choice::Map(canyon), false),
            (Choice::Everybody, false),
            (Choice::Sides(Sides::Two), false),
            (Choice::Level(Level::Hard), false),
        ]);
        assert_eq!(setup.map.clime, maps::Clime::Desert);
        assert_eq!((setup.map.size, setup.seed), (4, 7));
        assert_eq!(setup.teams[..8], [1, 2, 1, 2, 1, 2, 1, 2]);
        assert!(
            setup.seats[1..8]
                .iter()
                .all(|s| *s == Seat::Machine(Level::Hard))
        );
        assert!(setup.can_start());
    }

    #[test]
    fn teams_begin_together_or_scattered() {
        let teamed = [
            (Choice::Everybody, false),
            (Choice::Sides(Sides::Two), false),
        ];
        let (together, _) = pressed(&teamed);
        let apart = |setup: &Setup| -> f32 {
            let friends = (0..8).flat_map(|a| (a + 2..8).step_by(2).map(move |b| (a, b)));
            friends
                .map(|(a, b)| setup.home(a).distance(setup.home(b)))
                .sum()
        };
        let mut unmoved = together;
        unmoved.places = Setup::default().places;
        assert!(apart(&together) <= apart(&unmoved));
        // Scattered differs, and the land is the same.
        let mut list = teamed.to_vec();
        list.push((Choice::Scatter(true), false));
        let (scattered, _) = pressed(&list);
        assert_ne!(scattered.places, together.places);
        assert_eq!(scattered.bases(), together.bases());
        assert!(apart(&together) < apart(&scattered));
    }

    #[test]
    fn more_places_need_a_larger_map() {
        let (setup, _) = pressed(&[
            (Choice::Slots, false),
            (Choice::Slot(64), false),
            (Choice::Everybody, false),
            (Choice::Sides(Sides::Eight), false),
        ]);
        assert_eq!(setup.map.most_players(), 64);
        assert_eq!(setup.owners().count(), 64);
        let team = |t: u8| setup.teams.iter().filter(|o| **o == t).count();
        assert!((1..=8).all(|t| team(t) == 8));
        // Smaller again, and who has no place any more is gone.
        let (setup, _) = pressed(&[
            (Choice::Slot(64), false),
            (Choice::Everybody, false),
            (Choice::Slot(2), false),
        ]);
        assert_eq!(setup.owners().count(), 2);
        assert!(setup.can_start());
        // Where there is no room for so many, the map grows.
        let isles = maps::find("fire isles").unwrap();
        let (setup, _) = pressed(&[(Choice::Map(isles), false), (Choice::Slot(64), false)]);
        assert!(setup.map.size > 4 && setup.map.room() == 64);
    }
}
