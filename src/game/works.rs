//! Roads, walls, trenches and level land, which are drawn with the mouse; the market (M); and the card of the
//! chosen building.

use super::select::{Pointer, Selection};
use super::ui::{
    self, Button, FAINT, Skin, TEXT, Taps, WARM, button, card, plate, put, text, view,
};
use super::{Battle, PLAYER};
use crate::sim::buildings::BuildingKind;
use crate::sim::convoy::{PATIENCE, Rides, Why};
use crate::sim::nation::perks::Stat;
use crate::sim::orders::Command;
use crate::sim::riches::rate;
use crate::sim::runner::{Runner, Snapshot};
use crate::sim::units::{Good, TICKS};
use crate::sim::works::barter::ORDER;
use crate::sim::works::market::{LOAD, MOST_RUNS, PEOPLE, Run};
use crate::sim::works::trench::{self, Trench};
use crate::sim::works::{Job, level, roads, territory, walls};
use crate::sim::{Building, HEALTH_UNIT};
use bevy::math::vec3;
use bevy::prelude::*;

/// Things that are drawn from one place to another.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Road,
    Trench,
    Level,
    Wall(BuildingKind),
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::Road => "Road",
            Tool::Trench => "Trench",
            Tool::Level => "Level ground",
            Tool::Wall(kind) => kind.def().name,
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Tool::Road => "$8 per 100 m",
            Tool::Trench => "dug by the chosen infantry",
            Tool::Level => "done by workers",
            Tool::Wall(_) => "",
        }
    }

    /// The next piece begins where this one ends.
    fn goes_on(self) -> bool {
        matches!(self, Tool::Road) || matches!(self, Tool::Wall(kind) if !kind.is_gate())
    }
}

/// What is being drawn, and what there is to say about it.
#[derive(Resource, Default)]
pub struct Draft {
    tool: Option<Tool>,
    from: Option<Vec2>,
    /// The mouse button is still down since it began.
    dragged: bool,
    pub words: String,
    fits: bool,
    frames: Vec<[Vec2; 4]>,
}

const FITS: Color = Color::linear_rgb(0.2, 3.0, 0.5);
const REFUSED: Color = Color::linear_rgb(4.0, 0.4, 0.2);
const WORK: Color = Color::linear_rgb(3.0, 2.0, 0.3);

fn band(a: Vec2, b: Vec2, half: f32) -> [Vec2; 4] {
    let side = (b - a).normalize_or(Vec2::X).perp() * half;
    [a - side, b - side, b + side, a + side]
}

/// Whether it can be there and what it costs, or why it cannot.
fn check(
    state: &Snapshot,
    tool: Tool,
    from: Vec2,
    to: Vec2,
) -> (Result<String, &'static str>, Vec<[Vec2; 4]>) {
    let (Some(map), Some(terrain)) = (state.map.as_deref(), state.terrain.as_deref()) else {
        return (Err(""), Vec::new());
    };
    let standing = || state.buildings.iter().map(|b| &b.1);
    let side = &state.economy.side[PLAYER as usize];
    let length = from.distance(to);
    let paid = |words: String, money: i32, people: i32| {
        if side.can_pay(money, people) {
            Ok(words)
        } else {
            Err("not enough money or people")
        }
    };
    match tool {
        Tool::Road => {
            let plan = roads::plan(&state.works.roads, terrain, map, &[from, to]);
            match plan {
                Ok(plan) => {
                    let price = roads::price(&plan);
                    let frames = plan.iter().map(|r| band(r.a, r.b, roads::HALF)).collect();
                    (paid(format!("{length:.0} m, ${price}"), price, 0), frames)
                }
                Err(why) => (Err(why), vec![band(from, to, roads::HALF)]),
            }
        }
        Tool::Wall(kind) => {
            let roads = &state.works.roads;
            match walls::plan(map, terrain, roads, standing, (kind, PLAYER), from, to) {
                Ok(plan) => {
                    let frame = |t: &walls::Tile| {
                        let half = t.kind.def().half;
                        let out = Vec2::from_angle(t.yaw) * half.x;
                        band(t.at - out, t.at + out, half.y)
                    };
                    let frames = plan.iter().map(frame).collect();
                    let foreign = |at| is_foreign(state, at);
                    if plan.iter().any(|t| foreign(t.at)) {
                        return (Err("the land of an enemy"), frames);
                    }
                    let (money, people) = walls::price(&plan);
                    let powers = &state.nation.powers;
                    let (money, people) = powers.price(PLAYER, money, people);
                    let steel: i32 = plan.iter().map(|t| t.kind.def().cost.goods[0]).sum();
                    let steel = match steel {
                        0 => String::new(),
                        n => format!(", {n} steel"),
                    };
                    (
                        paid(format!("{length:.0} m, ${money}{steel}"), money, people),
                        frames,
                    )
                }
                Err(why) => (Err(why), vec![band(from, to, 1.0)]),
            }
        }
        Tool::Trench => {
            let line = Trench::new(PLAYER, from, to);
            let fits = trench::fits(map, &state.works.trenches, &line);
            let words = fits.map(|()| format!("{length:.0} m"));
            (words, vec![band(from, to, 2.0)])
        }
        Tool::Level => {
            let area = level::area(PLAYER, from, to);
            let others = state.works.levels.iter().copied();
            let fits = level::fits(terrain, &state.pits, others, standing(), &area);
            let (lo, hi) = (area.min, area.max);
            let size = hi - lo;
            let words = fits.map(|()| {
                format!(
                    "{:.0} x {:.0} m, as high as at its beginning",
                    size.x, size.y
                )
            });
            let frame = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
            (words, vec![frame])
        }
    }
}

/// The land there belongs to an enemy.
pub fn is_foreign(state: &Snapshot, at: Vec2) -> bool {
    let works = &state.works;
    let owner = works.claims.get(territory::cell(works.claimed, at));
    owner.is_some_and(|o| territory::is_hostile(*o, &state.relations, PLAYER))
}

/// Drag from one end to the other, or click both. Roads and walls go on from there until a right click.
pub fn draw(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    mut pointer: ResMut<Pointer>,
    mut draft: ResMut<Draft>,
) {
    let Some(tool) = pointer.drawing else {
        if draft.tool.is_some() {
            *draft = Draft::default();
        }
        return;
    };
    if draft.tool != Some(tool) {
        *draft = Draft {
            tool: Some(tool),
            ..default()
        };
    }
    let state = &battle.snapshot;
    let free = !pointer.on_panel;
    if buttons.just_pressed(MouseButton::Right) && free && draft.from.take().is_none() {
        pointer.disarm();
        return;
    }
    let (Some(from), Some(at)) = (draft.from.or(pointer.ground), pointer.ground) else {
        return;
    };
    let mut ends = false;
    if buttons.just_pressed(MouseButton::Left) && free {
        ends = draft.from.is_some();
        if !ends {
            (draft.from, draft.dragged) = (Some(at), true);
        }
    }
    if buttons.just_released(MouseButton::Left) && std::mem::take(&mut draft.dragged) {
        ends = from.distance(at) > 8.0;
    }
    if draft.from.is_none() {
        draft.frames.clear();
        draft.words = format!("{}: drag it from one end to the other", tool.name());
        return;
    }
    let (words, frames) = check(state, tool, from, at);
    draft.frames = frames;
    draft.fits = words.is_ok();
    let words = words.unwrap_or_else(str::to_owned);
    draft.words = format!("{}: {words}", tool.name());
    if !ends || !draft.fits {
        return;
    }
    let owner = PLAYER;
    runner.send(Command::Works(match tool {
        Tool::Road => Job::Road {
            owner,
            through: vec![from, at],
        },
        Tool::Wall(kind) => Job::Wall {
            owner,
            kind,
            from,
            to: at,
        },
        Tool::Trench => Job::Trench {
            owner,
            units: selection.units.iter().copied().collect(),
            from,
            to: at,
        },
        Tool::Level => Job::Level {
            owner,
            from,
            to: at,
        },
    }));
    draft.from = tool.goes_on().then_some(at);
    if !tool.goes_on() && !keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        pointer.disarm();
    }
}

/// Outlines of what is drawn, and of what is being dug.
pub fn show(battle: Res<Battle>, draft: Res<Draft>, mut gizmos: Gizmos) {
    let state = &battle.snapshot;
    let flat = |p: Vec2| vec3(p.x, battle.terrain.top(p) + 0.5, p.y);
    let mut frame = |corners: &[Vec2; 4], color: Color| {
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            let steps = (a.distance(b) / 6.0).ceil().max(1.0) as i32;
            let line = (0..=steps).map(|i| flat(a.lerp(b, i as f32 / steps as f32)));
            gizmos.linestrip(line, color);
        }
    };
    let color = if draft.fits { FITS } else { REFUSED };
    draft.frames.iter().for_each(|f| frame(f, color));
    for area in state.works.levels.iter().filter(|a| a.owner == PLAYER) {
        let (lo, hi) = (area.min, area.max);
        let corners = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
        frame(&corners, WORK);
    }
    let trenches = state.works.trenches.iter();
    for t in trenches.filter(|t| t.owner == PLAYER && !t.is_done()) {
        frame(&band(t.a, t.b, 2.0), WORK);
    }
}

/// Infantry that is sent to an own bunker goes in, and lines up in a trench. Says whether there was one.
pub fn send_in(
    runner: &Runner,
    state: &Snapshot,
    over: Option<(Entity, Building)>,
    goal: Vec2,
    units: &[Entity],
) -> bool {
    if let Some((building, b)) = over {
        if b.owner == PLAYER && b.done && b.kind.is_post() {
            runner.send(Command::Works(Job::Enter {
                units: units.to_vec(),
                building,
            }));
            return true;
        }
        return false;
    }
    let mut trenches = state.works.trenches.iter();
    let there = trenches.any(|t| t.owner == PLAYER && t.distance(goal) < trench::WIDE);
    if there {
        runner.send(Command::Works(Job::Man {
            units: units.to_vec(),
            at: goal,
        }));
    }
    there
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    /// One load of the good with this number, or people.
    Trade(usize, bool),
    Demolish,
    WholeWall,
    Mend,
    First,
    /// The next of what can be spent on convoys for it.
    Rides,
    Leave,
    /// Changes the level at which a store buys or sells.
    Limit(usize, bool, i32),
}

/// When a part of the sheets is shown.
#[derive(Component, Clone, Copy)]
pub enum When {
    Market,
    Own,
    Done,
    Store,
    Wall,
    Post,
    /// The player has convoys.
    Convoys,
}

#[derive(Component, Clone, Copy)]
pub enum Words {
    Price(usize),
    Stock(usize),
    Offer(usize, bool),
    Runs,
    Hint,
    Title,
    State,
    Goods(usize),
    Level(usize, bool),
    /// What is spent on convoys for a building, and what it waits for.
    Rides,
    Waits,
}

/// The market sheet is open.
#[derive(Resource, Default)]
pub struct Open(pub bool);

const NAMES: [&str; 4] = ["Steel", "Oil", "Chips", "Men"];
/// People that are hired or let go at a time, and by how much levels change.
const HEADS: i32 = 10;
const NOTCH: i32 = 20;

pub fn setup(mut commands: Commands) {
    commands.insert_resource(Open::default());
    let column = Node {
        position_type: PositionType::Absolute,
        right: px(108),
        top: px(58),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexEnd,
        row_gap: px(8),
        ..default()
    };
    let sheet = |when: When| {
        let node = Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(8)),
            display: Display::None,
            ..default()
        };
        (when, plate(node))
    };
    let line = || Node {
        align_items: AlignItems::Center,
        ..default()
    };
    // A field of fixed width, so that columns stand below each other.
    let field = |width: f32| card(width, 24.0);
    commands.spawn(column).with_children(|column| {
        column.spawn(sheet(When::Market)).with_children(|sheet| {
            sheet
                .spawn(card(464.0, 24.0))
                .with_child(text("Market   (M closes it)", 15.0, TEXT));
            for (g, name) in NAMES.iter().enumerate() {
                sheet.spawn(line()).with_children(|row| {
                    row.spawn(field(54.0)).with_child(text(*name, 13.0, TEXT));
                    row.spawn(field(48.0))
                        .with_child((Words::Price(g), text("", 13.0, FAINT)));
                    row.spawn(field(84.0))
                        .with_child((Words::Stock(g), text("", 13.0, FAINT)));
                    for buy in [true, false] {
                        row.spawn((
                            button(ui::Press::Works(Press::Trade(g, buy))),
                            Skin::Key,
                            field(128.0),
                        ))
                        .with_child((Words::Offer(g, buy), text("", 13.0, TEXT)));
                    }
                });
            }
            sheet
                .spawn(card(464.0, 22.0))
                .with_child((Words::Runs, text("", 12.0, FAINT)));
            sheet
                .spawn(card(464.0, 20.0))
                .with_child((Words::Hint, text("", 12.0, FAINT)));
        });
        column.spawn(sheet(When::Own)).with_children(|sheet| {
            sheet
                .spawn(card(464.0, 24.0))
                .with_child((Words::Title, text("", 15.0, TEXT)));
            sheet
                .spawn(card(464.0, 22.0))
                .with_child((Words::State, text("", 13.0, FAINT)));
            sheet
                .spawn((When::Convoys, card(464.0, 20.0)))
                .with_child((Words::Waits, text("", 12.0, FAINT)));
            for g in 0..PEOPLE {
                sheet.spawn((When::Store, line())).with_children(|row| {
                    row.spawn(field(108.0))
                        .with_child((Words::Goods(g), text("", 13.0, TEXT)));
                    for sell in [false, true] {
                        for by in [-NOTCH, NOTCH] {
                            if by > 0 {
                                row.spawn(field(100.0))
                                    .with_child((Words::Level(g, sell), text("", 12.0, FAINT)));
                            }
                            let words = if by < 0 { "-" } else { "+" };
                            row.spawn((
                                button(ui::Press::Works(Press::Limit(g, sell, by))),
                                Skin::Key,
                                field(22.0),
                            ))
                            .with_child(text(words, 13.0, TEXT));
                        }
                    }
                });
            }
            let mut buttons = |list: &[(Press, When, &str)]| {
                sheet.spawn(line()).with_children(|row| {
                    for (press, when, words) in list {
                        row.spawn((
                            button(ui::Press::Works(*press)),
                            Skin::Switch,
                            *when,
                            field(150.0),
                        ))
                        .with_child(text(*words, 13.0, TEXT));
                    }
                });
            };
            buttons(&[
                (Press::Demolish, When::Own, "Demolish   Del"),
                (Press::Mend, When::Done, "Repair"),
                (Press::First, When::Own, "Deliver first"),
            ]);
            buttons(&[
                (Press::WholeWall, When::Wall, "Whole wall   Shift+Del"),
                (Press::Leave, When::Post, "Everybody out"),
            ]);
            sheet.spawn(line()).with_children(|row| {
                row.spawn((
                    button(ui::Press::Works(Press::Rides)),
                    Skin::Key,
                    When::Convoys,
                    field(200.0),
                ))
                .with_child((Words::Rides, text("", 13.0, TEXT)));
            });
        });
    });
}

fn chosen(state: &Snapshot, selection: &Selection) -> Option<(Entity, Building, f32)> {
    let id = selection.building?;
    let mut all = state.buildings.iter();
    all.find(|b| b.0 == id && b.1.owner == PLAYER).copied()
}

/// Mouse and keys on the sheets.
pub fn press(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    mut open: ResMut<Open>,
    mut buttons: Query<&mut Button>,
) {
    if keys.just_pressed(KeyCode::KeyM) || taps.has(ui::Press::Market) {
        open.0 = !open.0;
    }
    if keys.just_pressed(KeyCode::Escape) {
        open.0 = false;
    }
    let state = &battle.snapshot;
    let building = chosen(state, &selection);
    for mut button in &mut buttons {
        let care = |has: fn(&Building) -> bool| building.is_some_and(|b| has(&b.1));
        let on = match button.press {
            ui::Press::Market => open.0,
            ui::Press::Works(Press::Mend) => care(|b| b.care.mend),
            ui::Press::Works(Press::First) => care(|b| b.care.first),
            _ => continue,
        };
        if button.on != on {
            button.on = on;
        }
    }
    if !open.0 && building.is_none() {
        return;
    }
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let mut pressed = taps.list.iter().find_map(|t| match t.press {
        ui::Press::Works(press) if !t.right => Some(press),
        _ => None,
    });
    if keys.just_pressed(KeyCode::Delete) {
        pressed = Some(if shift {
            Press::WholeWall
        } else {
            Press::Demolish
        });
    }
    let owner = PLAYER;
    let job = match (pressed, building) {
        (Some(Press::Trade(PEOPLE, buy)), _) => Job::People {
            owner,
            buy,
            count: HEADS,
        },
        (Some(Press::Trade(g, buy)), _) => Job::Trade {
            owner,
            building: building.filter(|(_, b, _)| b.kind.stores()).map(|b| b.0),
            good: Good::ALL[g],
            buy,
        },
        (Some(press), Some((building, b, _))) => match press {
            Press::Demolish | Press::WholeWall => Job::Demolish {
                owner,
                building,
                line: press == Press::WholeWall,
            },
            Press::Mend => Job::Mend {
                owner,
                building,
                on: !b.care.mend,
            },
            Press::First => Job::First {
                owner,
                building,
                on: !b.care.first,
            },
            Press::Rides => Job::Convoys {
                owner,
                building,
                rides: b.care.rides.next(),
            },
            Press::Limit(g, sell, by) => {
                let change = |level: i32, on: bool| level + if on { by } else { 0 };
                Job::Limits {
                    owner,
                    building,
                    good: Good::ALL[g],
                    buy: change(b.care.buy[g], !sell),
                    sell: change(b.care.sell[g], sell),
                }
            }
            _ => Job::Leave { owner, building },
        },
        _ => return,
    };
    let trades = matches!(job, Job::Trade { .. } | Job::People { .. });
    for _ in 0..if shift && trades { 5 } else { 1 } {
        runner.send(Command::Works(job.clone()));
    }
}

/// Why goods do not come to this building, or leave it, and whether that is bad.
fn waits(state: &Snapshot, id: Entity, b: &Building) -> (String, bool) {
    let convoys = &state.works.convoys;
    let mut parts = Vec::new();
    let mut bad = false;
    for h in convoys.held.iter().filter(|h| h.at == id) {
        let good = NAMES[h.good as usize];
        let why = match h.why {
            // Whoever has only just begun to wait has no trouble.
            Why::Busy | Why::Few if state.tick < h.since + PATIENCE => continue,
            Why::Nobody => "none to be had".into(),
            Why::Few => "too little for a load".into(),
            Why::Dear => "not worth the fee".into(),
            Why::Money => "no money for the fee".into(),
            Why::Shut(until) => {
                let left = until.saturating_sub(state.tick) as f32 / TICKS;
                format!("way not safe, {left:.0} s")
            }
            Why::Busy => "too many under way".into(),
        };
        bad |= !matches!(h.why, Why::Few | Why::Busy);
        parts.push(format!("{good}: {why}"));
    }
    if parts.is_empty() {
        let coming = convoys.runs.iter().filter(|r| r.to == id);
        let mut sum = [0; 3];
        coming.for_each(|r| sum[r.good as usize] += r.load);
        let list = (0..3).filter(|g| sum[*g] > 0);
        let list: Vec<String> = list.map(|g| format!("{} {}", sum[g], NAMES[g])).collect();
        let words = match (list.is_empty(), b.care.rides) {
            (true, Rides::Never) => "Workers carry the goods, slowly and for nothing".into(),
            (true, _) => "No goods are waited for".into(),
            _ => format!("On the way: {}", list.join(", ")),
        };
        return (words, false);
    }
    (parts.join("   "), bad)
}

fn say(
    words: Words,
    state: &Snapshot,
    building: Option<&(Entity, Building, f32)>,
) -> (String, bool) {
    let market = &state.works.market;
    let side = &state.economy.side[PLAYER as usize];
    let plain = |words: String| (words, false);
    // At a trade depot it is cheaper.
    let depot = match building {
        Some((_, b, _)) if b.kind.stores() => b.kind == BuildingKind::TradeDepot,
        _ => state
            .buildings
            .iter()
            .any(|(_, b, _)| b.owner == PLAYER && b.done && b.kind == BuildingKind::TradeDepot),
    };
    match words {
        Words::Price(g) => plain(format!("${}", market.price[g])),
        Words::Stock(PEOPLE) => plain(format!("have {:.0}", side.people.floor())),
        Words::Stock(g) if state.works.barter.is_none() => plain(format!("have {}", side.stock[g])),
        Words::Hint => plain(match &state.works.barter {
            None => "Trucks carry it to and from the edge of the map. Shift: five".into(),
            Some(_) => {
                "The states trade with each other: somebody has to have it, or to need it".into()
            }
        }),
        Words::Stock(g) => {
            let wish = state
                .works
                .barter
                .as_ref()
                .map_or(0, |b| b.wishes[PLAYER as usize][g].amount);
            let words = match wish {
                0 => format!("have {}", side.stock[g]),
                w if w > 0 => format!("{} want {w}", side.stock[g]),
                w => format!("{} sell {}", side.stock[g], -w),
            };
            plain(words)
        }
        Words::Offer(PEOPLE, _) if state.works.barter.is_some() => ("not for sale".into(), true),
        Words::Offer(g, buy) if state.works.barter.is_some() => {
            let sum = market.price[g] * ORDER;
            let verb = if buy { "ask for" } else { "offer" };
            let short = if buy {
                side.money < f64::from(sum)
            } else {
                side.stock[g] < ORDER
            };
            (format!("{verb} {ORDER}  ${sum}"), short)
        }
        Words::Runs if state.works.barter.is_some() => {
            let hauls = state.works.barter.iter().flat_map(|b| &b.hauls);
            let own = hauls.filter(|h| !h.back);
            let name = |o| super::nation::name(state, o);
            let list: Vec<String> = own
                .filter_map(|h| {
                    let good = NAMES[h.good as usize].to_lowercase();
                    let (load, by) = (h.load, h.means.name());
                    match () {
                        () if h.buyer == PLAYER => {
                            Some(format!("{load} {good} from {} by {by}", name(h.seller)))
                        }
                        () if h.seller == PLAYER => {
                            Some(format!("{load} {good} to {} by {by}", name(h.buyer)))
                        }
                        () => None,
                    }
                })
                .collect();
            let more = list.len().saturating_sub(2);
            let line = list.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
            plain(match (list.len(), more) {
                (0, _) => "Nothing is on its way".into(),
                (_, 0) => format!("On the way: {line}"),
                _ => format!("On the way: {line} and {more} more"),
            })
        }
        Words::Offer(PEOPLE, buy) => {
            let sum = market.price[PEOPLE] * HEADS;
            if buy {
                let short = side.money < f64::from(market.price[PEOPLE]);
                (format!("hire {HEADS}  ${sum}"), short)
            } else {
                (format!("let go {HEADS}  ${sum}"), side.people < 1.0)
            }
        }
        Words::Offer(g, buy) => {
            let sum = market.with_fee(Good::ALL[g], buy, depot) * LOAD;
            if buy {
                (format!("buy {LOAD}  ${sum}"), side.money < f64::from(sum))
            } else {
                (format!("sell {LOAD}  ${sum}"), side.stock[g] < LOAD)
            }
        }
        Words::Runs => {
            let own = market.runs.iter().filter(|r| r.owner == PLAYER);
            let (buy, sell): (Vec<&Run>, Vec<&Run>) = own.partition(|r| r.buy);
            let mut line = format!(
                "On the way: {} trucks bring goods, {} fetch some (most {MOST_RUNS})",
                buy.iter().filter(|r| !r.back).count(),
                sell.len()
            );
            let convoys = &state.works.convoys;
            if convoys.on[PLAYER as usize] {
                let own = convoys.runs.iter().filter(|r| r.owner == PLAYER);
                let tally = &convoys.tally[PLAYER as usize];
                line = format!(
                    "Trade: {} trucks. Convoys: {}, ${:.0} for {} trips so far, {} shot",
                    buy.len() + sell.len(),
                    own.count(),
                    tally.fees,
                    tally.trips,
                    tally.shot
                );
            }
            plain(line)
        }
        _ => {
            let Some((id, b, health)) = building else {
                return plain(String::new());
            };
            let def = b.kind.def();
            match words {
                Words::Rides => plain(b.care.rides.name().into()),
                Words::Waits => waits(state, *id, b),
                Words::Title if b.done => plain(def.name.into()),
                Words::Title => plain(format!("Site: {}", def.name)),
                Words::State => {
                    let share = health.clamp(0.0, 1.0);
                    let full = state.nation.powers.walls(b.kind, b.owner) as f32 / HEALTH_UNIT;
                    let mut line = format!("{:.0} of {full:.0} health", share * full);
                    if b.kind.is_post() {
                        line += &format!("   {} of 8 people inside", b.care.guests);
                    }
                    let limits = if b.done { def.room } else { def.cost.goods };
                    if !b.kind.stores() || !b.done {
                        for g in (0..3).filter(|g| limits[*g] > 0) {
                            line += &format!("   {} {}/{}", NAMES[g], b.stock[g], limits[g]);
                        }
                    }
                    (line, share < 0.5 && b.done)
                }
                Words::Goods(g) => plain(format!("{} {}/{}", NAMES[g], b.stock[g], def.room[g])),
                Words::Level(g, sell) => plain(match (sell, b.care.buy[g], b.care.sell[g]) {
                    (false, 0, _) => "never buy".into(),
                    (false, n, _) => format!("buy to {n}"),
                    (true, _, 0) => "never sell".into(),
                    (true, _, n) => format!("sell over {n}"),
                }),
                _ => plain(String::new()),
            }
        }
    }
}

pub fn write(
    battle: Res<Battle>,
    selection: Res<Selection>,
    open: Res<Open>,
    mut parts: Query<(&When, &mut Node)>,
    mut words: Query<(&Words, &mut Text, &mut TextColor)>,
) {
    let state = &battle.snapshot;
    let building = chosen(state, &selection);
    for (when, mut node) in &mut parts {
        let b = building.map(|b| b.1);
        let on = match when {
            When::Market => open.0,
            When::Own => b.is_some(),
            When::Done => b.is_some_and(|b| b.done),
            When::Store => b.is_some_and(|b| b.done && b.kind.stores()),
            When::Wall => b.is_some_and(|b| b.kind.is_wall()),
            When::Post => b.is_some_and(|b| b.done && b.kind.is_post()),
            When::Convoys => {
                let has = state.works.convoys.on[PLAYER as usize];
                has && b.is_some_and(|b| !b.kind.is_wall())
            }
        };
        view(&mut node, on);
    }
    if !open.0 && building.is_none() {
        return;
    }
    for (what, mut text, mut color) in &mut words {
        let (mut new, lacking) = say(*what, state, building.as_ref());
        if matches!(what, Words::State)
            && let Some((_, b, _)) = building.filter(|(_, b, _)| b.done)
            && matches!(b.kind, BuildingKind::Refinery | BuildingKind::OilRig)
        {
            let own = state.nation.powers.of(b.owner, Stat::Oil);
            let brings = rate(&battle.terrain, b.kind, b.at) * own;
            new += &format!("   brings {brings:.1} a second");
        }
        put(&mut text, new);
        let usual = match what {
            Words::Offer(..) | Words::Title | Words::Goods(_) => TEXT,
            _ => FAINT,
        };
        color.set_if_neq(TextColor(if lacking { WARM } else { usual }));
    }
}
