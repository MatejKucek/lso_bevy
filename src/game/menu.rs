//! Before, around and after a match (`FrontEnd/*.cs`, `MatchMenuController.cs`): setting it up, the menu on
//! Escape with settings and speed, and how it ended.

use super::camera::{Above, Rig, Start};
use super::keys::Help;
use super::select::Pointer;
use super::ui::{self, Button, FAINT, LIVELY, Press, TEXT, Taps, WARM, Wall, button, card, text};
use super::{Battle, PLAYER, Stage};
use crate::render::units::COLORS;
use crate::sim::maps;
use crate::sim::orders::Command;
use crate::sim::outcome::{Level, Seat, Setup};
use crate::sim::relief;
use crate::sim::runner::{self, Runner};
use crate::sim::units::TICKS;
use crate::sim::{OWNERS, Scenario, Settings, Sim};
use bevy::app::AppExit;
use bevy::asset::RenderAssetUsages;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::{PresentMode, PrimaryWindow};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Choice {
    Seat(usize),
    Team(usize),
    Map(usize),
    Size,
    Land,
    Water,
    Mountains,
    Forest,
    Money,
    Pace,
    Begin,
    Quit,
    Resume,
    Again,
    Surrender,
    Leave,
    Settings,
    Shadows,
    Smooth,
    Glow,
    Sync,
    Scale,
    Slower,
    Faster,
    Pause,
    Escape,
}

/// The match that is being set up, or was last.
#[derive(Resource, Default)]
pub struct Plan(pub Setup);

/// A match that is being made on a thread of its own.
#[derive(Resource, Default)]
pub struct Coming(Option<Mutex<Receiver<Sim>>>);

/// What lies over a match and stops it.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub enum Over {
    #[default]
    Nothing,
    Menu,
    Settings,
    /// How it ended; `true` once the player has seen it.
    End,
}

/// How the picture is made.
#[derive(Resource, Clone, Copy)]
pub struct Options {
    pub shadows: bool,
    pub smooth: bool,
    pub glow: bool,
    pub sync: bool,
    pub scale: f32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            shadows: true,
            smooth: true,
            glow: true,
            sync: true,
            scale: 1.0,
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

fn choice(list: &mut ChildSpawnerCommands, press: Choice, words: impl Into<String>, on: bool) {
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
const PACES: [f32; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];
const SCALES: [f32; 5] = [0.8, 1.0, 1.2, 1.4, 1.7];

/// The screen where a match is set up, made anew after every change.
pub fn setup_screen(
    mut commands: Commands,
    plan: Res<Plan>,
    coming: Res<Coming>,
    mut images: ResMut<Assets<Image>>,
    old: Query<Entity, With<Screen>>,
) {
    if !plan.is_changed() && !coming.is_changed() && !old.is_empty() {
        return;
    }
    old.iter().for_each(|e| commands.entity(e).despawn());
    let setup = &plan.0;
    let waiting = coming.0.is_some();
    commands.spawn(whole(1.0)).with_children(|all| {
        all.spawn(text("LSO", TITLE, TEXT));
        if waiting {
            all.spawn(text("The land is being made ...", 18.0, FAINT));
            return;
        }
        let picture = images.add(sketch(setup));
        all.spawn(Node::default()).with_children(|row| {
        row.spawn(ui::sheet()).with_children(|sheet| {
            for (i, map) in maps::LIST.iter().enumerate() {
                choice(sheet, Choice::Map(i), map.name, setup.map.map == i);
            }
        });
        row.spawn(ui::sheet()).with_children(|sheet| {
            sheet.spawn((
                ImageNode::new(picture),
                Node {
                    width: px(SKETCH as f32),
                    height: px(SKETCH as f32),
                    margin: UiRect::all(px(4)),
                    ..default()
                },
            ));
            sheet.spawn((text(setup.map.map().about, 14.0, FAINT), Node {
                width: px(SKETCH as f32),
                margin: UiRect::all(px(4)),
                ..default()
            }));
        });
        row.spawn(ui::sheet()).with_children(|sheet| {
            for (i, color) in COLORS.iter().enumerate().take(setup.map.most_players()) {
                sheet.spawn(Node::default()).with_children(|line| {
                    let color = Color::linear_rgb(color.x, color.y, color.z);
                    line.spawn((card(20.0, 34.0), BackgroundColor(color)));
                    choice(
                        line,
                        Choice::Seat(i),
                        format!("{}   {}", i + 1, seat_name(setup.seats[i])),
                        setup.seats[i] != Seat::Empty,
                    );
                    let team = match setup.teams[i] {
                        0 => "alone".into(),
                        n => format!("team {n}"),
                    };
                    let mut cell = line.spawn((button(Press::Menu(Choice::Team(i))), card(110.0, 34.0)));
                    cell.with_child(text(team, 15.0, TEXT));
                });
            }
        });
        });
        all.spawn(ui::sheet()).with_children(|sheet| {
            let map = &setup.map;
            sheet.spawn(Node::default()).with_children(|line| {
                choice(line, Choice::Size, format!("Size: {0} x {0} km", map.size), false);
                let much = |n: u8| ["none", "a little", "some", "a lot"][usize::from(n.min(3))];
                if map.map().style == maps::Style::Natural {
                    choice(line, Choice::Water, format!("Water: {}", much(map.water)), false);
                    choice(line, Choice::Mountains, format!("Mountains: {}", much(map.mountains)), false);
                }
                choice(line, Choice::Forest, format!("Forests: {}", much(map.forest)), false);
            });
            sheet.spawn(Node::default()).with_children(|line| {
                choice(line, Choice::Land, format!("Land no. {}", setup.seed), false);
                choice(line, Choice::Money, format!("Money at the start: ${:.0}", setup.money), false);
                choice(line, Choice::Pace, format!("Income: {:.0} times", setup.pace), false);
            });
        });
        all.spawn(Node::default()).with_children(|line| {
            if setup.can_start() {
                choice(line, Choice::Begin, "Start", true);
            } else {
                line.spawn((card(WIDE, 34.0), text("There is nobody to fight", 16.0, WARM)));
            }
            choice(line, Choice::Quit, "Quit", false);
        });
        all.spawn(text(
            "Left click changes something, right click changes it back. F1 in the match shows all keys.",
            14.0,
            FAINT,
        ));
    });
}

/// Pixels along the side of the picture of a map.
const SKETCH: usize = 288;

/// The map from above with a mark where each player begins.
fn sketch(setup: &Setup) -> Image {
    let homes = setup.map.seats(setup.seed);
    let owners: Vec<usize> = setup.owners().collect();
    let bases: Vec<Vec2> = owners.iter().map(|o| homes[*o]).collect();
    let heights = relief::sketch(&setup.map, setup.seed, &bases, SKETCH);
    let step = setup.map.side() / SKETCH as f32;
    let mut texels = super::minimap::shade(&heights, SKETCH, step);
    for (owner, home) in owners.iter().zip(&bases) {
        let c = COLORS[*owner];
        let color = Color::linear_rgb(c.x, c.y, c.z).to_srgba().to_u8_array();
        for (i, texel) in texels.iter_mut().enumerate() {
            let p = Vec2::new((i % SKETCH) as f32, (i / SKETCH) as f32) + 0.5;
            let away = p.distance(*home / step);
            if away < 7.5 {
                *texel = if away < 5.5 { color } else { [10, 12, 14, 255] };
            }
        }
    }
    let size = Extent3d {
        width: SKETCH as u32,
        height: SKETCH as u32,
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
    mut coming: ResMut<Coming>,
    mut exit: MessageWriter<AppExit>,
) {
    if coming.0.is_some() {
        return;
    }
    if keys.just_pressed(KeyCode::Enter) && plan.0.can_start() {
        begin(&mut coming, Scenario::Match(plan.0));
        return;
    }
    let mut kinds = vec![Seat::Empty];
    kinds.extend(Level::ALL.map(Seat::Machine));
    for tap in &taps.list {
        let Press::Menu(press) = tap.press else {
            continue;
        };
        let back = tap.right;
        match press {
            Choice::Seat(PLAYER_SEAT) => {}
            Choice::Seat(i) => plan.0.seats[i] = next(&kinds, plan.0.seats[i], back),
            Choice::Team(i) => plan.0.teams[i] = next(&[0, 1, 2, 3, 4], plan.0.teams[i], back),
            Choice::Land => {
                let seed = plan.0.seed;
                plan.0.seed = if back {
                    seed.saturating_sub(1).max(1)
                } else {
                    seed + 1
                };
            }
            Choice::Map(i) => plan.0.map.map = i,
            Choice::Size => {
                plan.0.map.size = next(&maps::SIZES, plan.0.map.size, back);
                plan.0.fit();
            }
            Choice::Water => plan.0.map.water = next(&[0, 1, 2, 3], plan.0.map.water, back),
            Choice::Mountains => {
                plan.0.map.mountains = next(&[0, 1, 2, 3], plan.0.map.mountains, back);
            }
            Choice::Forest => plan.0.map.forest = next(&[0, 1, 2, 3], plan.0.map.forest, back),
            Choice::Money => plan.0.money = next(&MONEY, plan.0.money, back),
            Choice::Pace => plan.0.pace = next(&PACES, plan.0.pace, back),
            Choice::Begin => begin(&mut coming, Scenario::Match(plan.0)),
            Choice::Quit => {
                exit.write(AppExit::Success);
            }
            _ => {}
        }
    }
}

const PLAYER_SEAT: usize = PLAYER as usize;

fn begin(coming: &mut Coming, scenario: Scenario) {
    let (ready, wait) = channel();
    std::thread::spawn(move || {
        // Nobody waits any more if the game has been closed meanwhile.
        ready.send(scenario.start(Settings::default())).ok();
    });
    coming.0 = Some(Mutex::new(wait));
}

/// Goes into the match as soon as it is there.
pub fn arrive(
    mut commands: Commands,
    plan: Res<Plan>,
    mut coming: ResMut<Coming>,
    mut stage: ResMut<NextState<Stage>>,
) {
    let Some(wait) = &coming.0 else { return };
    let Ok(sim) = wait.lock().unwrap().try_recv() else {
        return;
    };
    coming.0 = None;
    let home = plan.0.home(PLAYER as usize);
    let start = Rig::new(home + Vec2::new(60.0, -40.0), 420.0, -20.0, 48.0);
    commands.insert_resource(Battle::new(runner::terrain(&sim)));
    commands.insert_resource(Runner::start(sim));
    commands.insert_resource(Start(start));
    stage.set(Stage::Match);
}

/// Numbers of the match every ten seconds, for the picture at its end.
#[derive(Resource, Default)]
pub struct Record {
    /// What each side's units have cost.
    army: Vec<[f32; OWNERS]>,
    next: u32,
    pub razed: [u32; OWNERS],
}

const EVERY: u32 = 10 * TICKS as u32;

pub fn record(battle: Res<Battle>, mut record: ResMut<Record>) {
    if !battle.is_changed() {
        return;
    }
    for b in &battle.happened.collapses {
        record.razed[b.owner as usize] += 1;
    }
    let state = &battle.snapshot;
    if state.tick < record.next {
        return;
    }
    record.next = state.tick + EVERY;
    let mut army = [0.0; OWNERS];
    for u in state.units.iter().filter(|u| u.unit.kind.fights()) {
        army[u.unit.owner as usize] += u.unit.kind.def().cost.money as f32;
    }
    record.army.push(army);
}

/// Everything about a match begins anew.
pub fn enter(mut commands: Commands) {
    commands.insert_resource(Record::default());
    commands.insert_resource(Over::Nothing);
    commands.insert_resource(super::select::Selection::default());
    commands.insert_resource(Pointer::default());
    commands.insert_resource(super::select::Pings::default());
}

/// The simulation ends, and everything on the screen goes.
pub fn leave(mut commands: Commands, roots: Query<Entity, (With<Node>, Without<ChildOf>)>) {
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
    let mine = 1 << PLAYER;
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
    over: Res<Over>,
    options: Res<Options>,
    record: Res<Record>,
    mut images: ResMut<Assets<Image>>,
    old: Query<Entity, With<Screen>>,
) {
    if !over.is_changed() && !options.is_changed() {
        return;
    }
    old.iter().for_each(|e| commands.entity(e).despawn());
    let words = |on: bool| if on { "on" } else { "off" };
    match *over {
        Over::Nothing => {}
        Over::Menu => {
            commands.spawn(whole(0.6)).with_children(|all| {
                all.spawn(ui::sheet()).with_children(|list| {
                    choice(list, Choice::Resume, "Go on", true);
                    choice(list, Choice::Settings, "Settings", false);
                    choice(list, Choice::Again, "Start again", false);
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
                    line(Choice::Smooth, "Smooth edges", o.smooth);
                    line(Choice::Glow, "Glow", o.glow);
                    line(Choice::Sync, "Wait for the screen (V-sync)", o.sync);
                    let size = format!("Size of texts and buttons: {:.0} %", o.scale * 100.0);
                    choice(list, Choice::Scale, size, false);
                    choice(list, Choice::Escape, "Back", true);
                });
            });
        }
        Over::End => {
            let state = &battle.snapshot;
            let friends = state.relations.friends[PLAYER as usize];
            let won = state.outcome.winners & friends != 0;
            let picture = images.add(plot(&record.army));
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
                all.spawn(ui::sheet()).with_children(|sheet| {
                    let row = |sheet: &mut ChildSpawnerCommands, cells: &[String], color: Color| {
                        sheet.spawn(Node::default()).with_children(|line| {
                            for cell in cells {
                                line.spawn(card(120.0, 24.0))
                                    .with_child(text(cell, 15.0, color));
                            }
                        });
                    };
                    let heads = [
                        "",
                        "units",
                        "lost",
                        "buildings lost",
                        "steel",
                        "oil",
                        "chips",
                    ];
                    row(sheet, &heads.map(String::from), FAINT);
                    for o in (0..OWNERS).filter(|o| state.outcome.played >> o & 1 != 0) {
                        let made = state.economy.side[o].made;
                        let cells = [
                            if o == PLAYER as usize {
                                "you".into()
                            } else {
                                format!("no. {}", o + 1)
                            },
                            state.stats.units[o].to_string(),
                            state.stats.lost[o].to_string(),
                            record.razed[o].to_string(),
                            made[0].to_string(),
                            made[1].to_string(),
                            made[2].to_string(),
                        ];
                        row(
                            sheet,
                            &cells,
                            Color::linear_rgb(COLORS[o].x, COLORS[o].y, COLORS[o].z)
                                .mix(&Color::WHITE, 0.35),
                        );
                    }
                    sheet.spawn(text("Worth of each army over time", 14.0, FAINT));
                    sheet.spawn((
                        ImageNode::new(picture),
                        Node {
                            width: px(PLOT.0 as f32),
                            height: px(PLOT.1 as f32),
                            margin: UiRect::all(px(6)),
                            ..default()
                        },
                    ));
                });
                all.spawn(Node::default()).with_children(|line| {
                    choice(line, Choice::Again, "Again", true);
                    choice(line, Choice::Resume, "Keep watching", false);
                    choice(line, Choice::Leave, "To the first screen", false);
                });
            });
        }
    }
}

const PLOT: (u32, u32) = (860, 200);

/// A line for each side.
fn plot(samples: &[[f32; OWNERS]]) -> Image {
    let (wide, high) = (PLOT.0 as i32, PLOT.1 as i32);
    let mut texels = vec![[14u8, 18, 22, 255]; (wide * high) as usize];
    let most = samples.iter().flatten().copied().fold(1.0, f32::max);
    let last = samples.len().max(2) - 1;
    for owner in (0..OWNERS).rev() {
        if samples.iter().all(|s| s[owner] == 0.0) {
            continue;
        }
        let color = Color::linear_rgb(COLORS[owner].x, COLORS[owner].y, COLORS[owner].z);
        let color = color.to_srgba().to_u8_array();
        let at = |x: i32| {
            let place = x as f32 / (wide - 1) as f32 * last as f32;
            let i = (place as usize).min(samples.len() - 1);
            let j = (i + 1).min(samples.len() - 1);
            let value = samples[i][owner].lerp(samples[j][owner], place.fract());
            ((1.0 - value / most * 0.94) * (high - 3) as f32) as i32 + 1
        };
        let mut before = at(0);
        for x in 0..wide {
            let now = at(x);
            for y in before.min(now) - 1..=before.max(now) + 1 {
                texels[(y.clamp(0, high - 1) * wide + x) as usize] = color;
            }
            before = now;
        }
    }
    let size = Extent3d {
        width: PLOT.0,
        height: PLOT.1,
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
) {
    // The menus stop the match, and it goes on afterwards unless the player had stopped it himself.
    let menu = matches!(*over, Over::Menu | Over::Settings);
    if menu != *stopped {
        *stopped = menu;
        runner.pause(menu);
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
            Choice::Settings => *over = Over::Settings,
            Choice::Surrender => {
                *over = Over::Nothing;
                runner.send(Command::Surrender { owner: PLAYER });
            }
            Choice::Again => {
                begin(&mut coming, Scenario::Match(plan.0));
                stage.set(Stage::Menu);
            }
            Choice::Leave => stage.set(Stage::Menu),
            Choice::Quit => {
                exit.write(AppExit::Success);
            }
            Choice::Shadows => options.shadows ^= true,
            Choice::Smooth => options.smooth ^= true,
            Choice::Glow => options.glow ^= true,
            Choice::Sync => options.sync ^= true,
            Choice::Scale => options.scale = next(&SCALES, options.scale, tap.right),
            _ => {}
        }
    }
}

/// Makes the settings true.
pub fn apply(
    mut commands: Commands,
    options: Res<Options>,
    mut scale: ResMut<UiScale>,
    land: Single<Entity, With<Rig>>,
    cameras: Query<Entity, With<Camera>>,
    mut suns: Query<&mut DirectionalLight>,
    window: Option<Single<&mut Window, With<PrimaryWindow>>>,
) {
    let fresh = suns.iter_mut().any(|sun| sun.is_added());
    if !options.is_changed() && !fresh {
        return;
    }
    if scale.0 != options.scale {
        scale.0 = options.scale;
    }
    for mut sun in &mut suns {
        if sun.shadow_maps_enabled != options.shadows {
            sun.shadow_maps_enabled = options.shadows;
        }
    }
    // Both cameras draw into the same picture and must agree on this.
    for camera in &cameras {
        commands.entity(camera).insert(if options.smooth {
            Msaa::Sample4
        } else {
            Msaa::Off
        });
    }
    let mut land = commands.entity(*land);
    if options.glow {
        land.insert(Bloom::NATURAL);
    } else {
        land.remove::<Bloom>();
    }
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
