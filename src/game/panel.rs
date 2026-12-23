//! The two grids at the bottom: what factories shall make (Tab) and what to build (Space). As in the C#
//! version each cell has a key, and while a grid is open those keys belong to it.

use super::designer;
use super::select::{Pointer, Selection};
use super::works::Tool;
use super::{Battle, PLAYER};
use crate::sim::Building;
use crate::sim::buildings::{BuildingKind, Site};
use crate::sim::layouts::{LAYOUTS, Layout};
use crate::sim::nation::{self, perks::Perk};
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, Snapshot};
use crate::sim::units::{Category, Cost, UnitDef, UnitKind};
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::window::PrimaryWindow;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grid {
    Units,
    Buildings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Make(UnitKind),
    Repeat,
    /// The chosen factory makes only one kind, which is picked next, or everything again.
    Only,
    Place(BuildingKind),
    Pit,
    Draw(Tool),
    /// A layout of several buildings, by its number.
    Layout(u8),
}

impl Act {
    fn cost(self) -> Option<&'static Cost> {
        match self {
            Act::Make(kind) => Some(&kind.def().cost),
            Act::Place(kind) => Some(&kind.def().cost),
            Act::Layout(i) => Some(Layout::cost(i as usize)),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Act::Make(kind) => kind.def().name,
            Act::Place(kind) => kind.def().name,
            Act::Repeat => "Repeat",
            Act::Only => "Only",
            Act::Pit => "Pit",
            Act::Draw(tool) => tool.name(),
            Act::Layout(i) => LAYOUTS[i as usize].name,
        }
    }

    /// What it costs this player now.
    fn cost_now(self, view: &nation::View) -> Option<Cost> {
        Some(today(self.cost()?, view))
    }

    /// What has to be researched before.
    fn lacks(self, view: &nation::View) -> Option<Perk> {
        match self {
            Act::Make(kind) => view.nations.lacks_for(PLAYER, kind),
            Act::Place(kind) => view.nations.lacks_to_build(PLAYER, kind),
            _ => None,
        }
    }
}

pub(super) const TOP: [(KeyCode, &str); 10] = [
    (KeyCode::KeyQ, "Q"),
    (KeyCode::KeyW, "W"),
    (KeyCode::KeyE, "E"),
    (KeyCode::KeyR, "R"),
    (KeyCode::KeyT, "T"),
    (KeyCode::KeyY, "Y"),
    (KeyCode::KeyU, "U"),
    (KeyCode::KeyI, "I"),
    (KeyCode::KeyO, "O"),
    (KeyCode::KeyP, "P"),
];
pub(super) const MIDDLE: [(KeyCode, &str); 10] = [
    (KeyCode::KeyA, "A"),
    (KeyCode::KeyS, "S"),
    (KeyCode::KeyD, "D"),
    (KeyCode::KeyF, "F"),
    (KeyCode::KeyG, "G"),
    (KeyCode::KeyH, "H"),
    (KeyCode::KeyJ, "J"),
    (KeyCode::KeyK, "K"),
    (KeyCode::KeyL, "L"),
    (KeyCode::Semicolon, ";"),
];
/// The page on which players put together units of their own.
pub(super) const DESIGNS: usize = Category::ALL.len();
const PAGES: [KeyCode; 7] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
];

/// Pages of the grid of buildings; each takes the keys from Q and from A on, five in a row.
const BUILDINGS: [(&str, &[Act]); 5] = {
    use BuildingKind::*;
    [
        (
            "Economy",
            &[
                Act::Place(Storage),
                Act::Place(SteelMill),
                Act::Place(Refinery),
                Act::Place(ChipFactory),
                Act::Pit,
                Act::Place(Fundraising),
                Act::Place(Enlistment),
                Act::Place(TradeDepot),
                Act::Place(OilRig),
                Act::Place(ResearchLab),
            ],
        ),
        (
            "Factories",
            &[
                Act::Place(Barracks),
                Act::Place(VehicleFactory),
                Act::Place(AerialFactory),
                Act::Place(Shipyard),
                Act::Place(SpecialFactory),
                Act::Place(Runway),
                Act::Place(Parking),
                Act::Place(Hangar),
                Act::Place(LaunchPad),
            ],
        ),
        (
            "Defence",
            &[
                Act::Place(Bunker),
                Act::Place(SentryGun),
                Act::Place(AntiAir),
                Act::Place(MissileSilo),
                Act::Place(Radar),
                Act::Place(Sonar),
                Act::Place(Jammer),
            ],
        ),
        (
            "Walls, roads",
            &[
                Act::Place(Sandbags),
                Act::Place(ConcreteWall),
                Act::Place(BoomBarrier),
                Act::Place(IronGate),
                Act::Draw(Tool::Road),
                Act::Draw(Tool::Trench),
                Act::Draw(Tool::Level),
            ],
        ),
        (
            "Layouts",
            &[
                Act::Layout(0),
                Act::Layout(1),
                Act::Layout(2),
                Act::Layout(3),
                Act::Layout(4),
                Act::Layout(5),
            ],
        ),
    ]
};

/// Which page of each grid is shown, and the chassis that has been chosen by key.
#[derive(Resource, Default)]
pub struct Shown {
    pages: [usize; 2],
    row: usize,
    /// The next kind chosen is the only one that this factory shall make.
    only: Option<Entity>,
}

impl Shown {
    pub fn page(&self, grid: Grid) -> usize {
        self.pages[grid as usize]
    }

    pub fn open(&mut self, grid: Grid, page: usize) {
        self.pages[grid as usize] = page;
    }
}

#[derive(Component)]
pub struct Sheet(Grid);

/// The part of a sheet that belongs to one page, and the tab that opens it.
#[derive(Component)]
pub struct Page(Grid, usize);
#[derive(Component)]
pub struct Tab(Grid, usize);

/// Head of a row of the grid of units.
#[derive(Component)]
pub struct Row(usize);

/// What a chosen unit or building is like.
#[derive(Component)]
pub struct Details;

#[derive(Component)]
pub struct Cell(pub Act);

/// Line with what it costs, and how many are ordered.
#[derive(Component)]
pub struct Price(Act);
#[derive(Component)]
pub struct Badge(Act);

pub(super) const CARD: Color = Color::srgba(0.06, 0.08, 0.10, 0.88);
pub(super) const HOVERED: Color = Color::srgba(0.16, 0.22, 0.27, 0.95);
pub(super) const ON: Color = Color::srgba(0.10, 0.34, 0.20, 0.95);
pub(super) const TEXT: Color = Color::srgb(0.92, 0.95, 0.96);
pub(super) const FAINT: Color = Color::srgb(0.66, 0.72, 0.76);
pub(super) const LACKING: Color = Color::srgb(1.0, 0.45, 0.36);
const LIVELY: Color = Color::srgb(0.55, 0.95, 0.65);
const DIM: Color = Color::srgb(0.38, 0.42, 0.45);

pub fn price(cost: &Cost) -> String {
    let mut line = format!("${}", cost.money);
    if cost.people > 0 {
        line += &format!("  {} men", cost.people);
    }
    let goods = ["steel", "oil", "chips"];
    let list: Vec<String> = goods
        .iter()
        .zip(cost.goods)
        .filter(|(_, n)| *n > 0)
        .map(|(name, n)| format!("{n} {name}"))
        .collect();
    if list.is_empty() {
        line
    } else {
        format!("{line}\n{}", list.join("  "))
    }
}

pub(super) fn text(words: String, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(words),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

/// What the player pays for it now.
pub(super) fn today(cost: &Cost, view: &nation::View) -> Cost {
    let (money, people) = view.powers.price(PLAYER, cost.money, cost.people);
    Cost {
        money,
        people,
        goods: cost.goods,
    }
}

/// Price in few characters: money, and steel, oil and chips.
pub(super) fn short_price(cost: &Cost) -> String {
    let [steel, oil, chips] = cost.goods;
    format!("${}  {steel}/{oil}/{chips}", cost.money)
}

/// Price of a unit and what it can do.
pub(super) fn about(def: &UnitDef, view: &nation::View) -> String {
    let mut line = format!(
        "{}, {:.0} s, {} health, {:.0} m/s",
        price(&today(&def.cost, view)).replace('\n', "  "),
        def.build,
        def.health,
        def.speed
    );
    for weapon in def.armed() {
        let w = weapon.def();
        line += &format!(", {} {:.0} m", w.name.to_lowercase(), w.range);
    }
    let extras = [
        (def.carries > 0, format!(", carries {}", def.carries)),
        (def.seats > 0, format!(", {} seats", def.seats)),
        (def.radar > 0.0, format!(", radar {:.0} m", def.radar)),
        (def.sonar > 0.0, format!(", sonar {:.0} m", def.sonar)),
        (def.jams > 0.0, format!(", jams {:.0} m", def.jams)),
        (def.flares, ", flares".into()),
        (def.repairs, ", repairs".into()),
    ];
    extras.iter().filter(|e| e.0).for_each(|e| line += &e.1);
    line
}

/// How many of a kind the player has ordered or in the making.
pub(super) fn ordered(state: &Snapshot, kind: UnitKind) -> usize {
    let making = |b: &Building| b.owner == PLAYER && b.making == Some(kind);
    let queue = &state.economy.side[PLAYER as usize].queue;
    queue.iter().filter(|k| **k == kind).count()
        + state.buildings.iter().filter(|b| making(&b.1)).count()
}

/// Orders one of these or takes one back, five with Shift. If a factory waits to hear what it shall make, it is
/// told so.
pub(super) fn order(
    runner: &Runner,
    battle: &Battle,
    shown: &mut Shown,
    kind: UnitKind,
    back: bool,
    five: bool,
) {
    if let Some(building) = shown.only.take() {
        let mut all = battle.snapshot.buildings.iter();
        if all.any(|b| b.0 == building && b.1.kind.can_make(kind)) {
            runner.send(Command::Only {
                owner: PLAYER,
                building,
                kind: Some(kind),
            });
        }
        return;
    }
    let count = if five { 5 } else { 1 };
    if back {
        for _ in 0..count {
            runner.send(Command::Cancel {
                owner: PLAYER,
                kind,
            });
        }
    } else {
        runner.send(Command::Make {
            owner: PLAYER,
            kind,
            count,
        });
    }
}

/// What to know about a unit before one orders it.
fn describe(act: Act, view: &nation::View) -> String {
    let cost = act.cost_now(view).map(|c| price(&c).replace('\n', "  "));
    let cost = cost.unwrap_or_default();
    let words = match act {
        Act::Make(kind) => format!("{}: {}", kind.def().name, about(kind.def(), view)),
        Act::Place(kind) => {
            let def = kind.def();
            let mut line = format!("{}: {}, {} health", def.name, cost, def.health);
            match def.site {
                Site::Land => {}
                Site::Water => line += ", stands in the water",
                Site::Coast => line += ", at the coast",
            }
            line
        }
        Act::Layout(i) => format!(
            "{}: {}; each is paid when there is money, a right click takes the last one back",
            act.name(),
            LAYOUTS[i as usize].about.to_lowercase()
        ),
        Act::Repeat => "Whatever has been made is ordered again".into(),
        Act::Only => "The chosen factory makes only the kind you click next, and gets only the goods for it; again: everything".into(),
        Act::Pit => "A pit for ore: drag it from edge to edge".into(),
        Act::Draw(Tool::Road) => {
            "Road: twice as fast on it, also over water; drag or click, a right click ends it"
                .into()
        }
        Act::Draw(Tool::Trench) => {
            "Trench: the chosen infantry digs it and then takes half the damage in it".into()
        }
        Act::Draw(_) => {
            "Level ground: workers make the rectangle as high as its first corner".into()
        }
    };
    match act.lacks(view) {
        Some(perk) => format!("{words}. Research {} first (N)", perk.def().name),
        None => words,
    }
}

pub fn setup(mut commands: Commands) {
    commands.init_resource::<Shown>();
    for grid in [Grid::Units, Grid::Buildings] {
        let frame = Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            bottom: px(64),
            justify_content: JustifyContent::Center,
            display: Display::None,
            ..default()
        };
        let sheet = Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(6)),
            border_radius: BorderRadius::all(px(6)),
            ..default()
        };
        let names: Vec<&str> = match grid {
            Grid::Units => {
                let own = ["Own designs"];
                Category::ALL.iter().map(|c| c.name()).chain(own).collect()
            }
            Grid::Buildings => BUILDINGS.map(|b| b.0).to_vec(),
        };
        commands.spawn((Sheet(grid), frame)).with_children(|frame| {
            frame
                .spawn((sheet, BackgroundColor(Color::srgba(0.02, 0.03, 0.04, 0.72))))
                .with_children(|sheet| {
                    sheet.spawn(Node::default()).with_children(|tabs| {
                        for (i, name) in names.iter().enumerate() {
                            tabs.spawn((Tab(grid, i), card(150.0, 24.0), BackgroundColor(CARD)))
                                .with_child(text(format!("{}  {name}", i + 1), 13.0, TEXT));
                        }
                        if grid == Grid::Units {
                            for (act, words) in
                                [(Act::Repeat, "Z  Repeat"), (Act::Only, "X  Only one")]
                            {
                                tabs.spawn((Cell(act), card(130.0, 24.0), BackgroundColor(CARD)))
                                    .with_child(text(words.into(), 13.0, TEXT));
                            }
                        }
                    });
                    for (page, _) in names.iter().enumerate() {
                        let node = Node {
                            flex_direction: FlexDirection::Column,
                            display: Display::None,
                            ..default()
                        };
                        sheet
                            .spawn((Page(grid, page), node))
                            .with_children(|body| match grid {
                                Grid::Units if page == DESIGNS => designer::build(body),
                                Grid::Units => units(body, Category::ALL[page]),
                                Grid::Buildings => buildings(body, BUILDINGS[page].1),
                            });
                    }
                    sheet
                        .spawn(Node {
                            min_height: px(20),
                            margin: UiRect::axes(px(6), px(3)),
                            ..default()
                        })
                        .with_child((Details, text(String::new(), 13.0, TEXT)));
                });
        });
    }
}

pub(super) fn card(width: f32, height: f32) -> Node {
    Node {
        width: px(width),
        height: px(height),
        margin: UiRect::all(px(2)),
        padding: UiRect::axes(px(7), px(3)),
        justify_content: JustifyContent::SpaceBetween,
        border_radius: BorderRadius::all(px(4)),
        ..default()
    }
}

/// One row per chassis, one column per role.
fn units(body: &mut ChildSpawnerCommands, category: Category) {
    const WIDE: f32 = 122.0;
    const HEAD: f32 = 176.0;
    body.spawn(Node::default()).with_children(|head| {
        head.spawn(card(HEAD, 20.0));
        for (name, key) in category.columns().iter().zip(MIDDLE) {
            head.spawn(card(WIDE, 20.0)).with_child(text(
                format!("{}  {name}", key.1),
                13.0,
                FAINT,
            ));
        }
    });
    for (row, chassis) in category.rows().iter().enumerate() {
        body.spawn(Node::default()).with_children(|line| {
            line.spawn((Row(row), card(HEAD, 24.0), BackgroundColor(CARD)))
                .with_child(text(
                    format!("{}  {}", TOP[row].1, chassis.def().name),
                    13.0,
                    TEXT,
                ));
            for column in 0..category.columns().len() {
                let Some(kind) = category.cell(row, column) else {
                    line.spawn(card(WIDE, 24.0));
                    continue;
                };
                let act = Act::Make(kind);
                line.spawn((Cell(act), card(WIDE, 24.0), BackgroundColor(CARD)))
                    .with_children(|cell| {
                        let words = short_price(&kind.def().cost);
                        cell.spawn((Price(act), text(words, 12.0, FAINT)));
                        cell.spawn((Badge(act), text(String::new(), 12.0, LIVELY)));
                    });
            }
        });
    }
}

fn buildings(body: &mut ChildSpawnerCommands, acts: &[Act]) {
    for (line, keys) in acts.chunks(5).zip([TOP, MIDDLE]) {
        body.spawn(Node::default()).with_children(|row| {
            for (act, key) in line.iter().zip(keys) {
                let node = Node {
                    flex_direction: FlexDirection::Column,
                    ..card(200.0, 66.0)
                };
                row.spawn((Cell(*act), node, BackgroundColor(CARD)))
                    .with_children(|card| {
                        card.spawn(text(format!("{}  {}", key.1, act.name()), 14.0, TEXT));
                        let words = match act {
                            Act::Draw(tool) => tool.about().into(),
                            _ => act.cost().map_or("drag it from edge to edge".into(), price),
                        };
                        card.spawn((Price(*act), text(words, 12.0, FAINT)));
                    });
            }
        });
    }
}

/// What the keys pressed now stand for, on the page that is open.
fn by_key(keys: &ButtonInput<KeyCode>, grid: Grid, shown: &mut Shown) -> Option<Act> {
    let pressed = |list: &[(KeyCode, &str)]| list.iter().position(|k| keys.just_pressed(k.0));
    match grid {
        Grid::Units => {
            if keys.just_pressed(KeyCode::KeyZ) {
                return Some(Act::Repeat);
            }
            if keys.just_pressed(KeyCode::KeyX) {
                return Some(Act::Only);
            }
            let category = Category::ALL.get(shown.page(grid))?;
            if let Some(row) = pressed(&TOP)
                && row < category.rows().len()
            {
                shown.row = row;
            }
            let column = pressed(&MIDDLE).filter(|c| *c < category.columns().len())?;
            category.cell(shown.row, column).map(Act::Make)
        }
        Grid::Buildings => {
            let acts = BUILDINGS[shown.page(grid)].1;
            let i = pressed(&TOP[..5]).or_else(|| pressed(&MIDDLE[..5]).map(|i| i + 5))?;
            acts.get(i).copied()
        }
    }
}

/// Opens and closes the grids, and carries out what is chosen by key or mouse.
pub fn choose(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    mut shown: ResMut<Shown>,
    mut pointer: ResMut<Pointer>,
    mut parts: ParamSet<(
        Query<(&Sheet, &mut Node)>,
        Query<(&Page, &mut Node)>,
        Query<(
            Option<&Cell>,
            Option<&Tab>,
            Option<&Row>,
            &ComputedNode,
            &UiGlobalTransform,
            &mut BackgroundColor,
        )>,
        Query<&mut Text, With<Details>>,
    )>,
) {
    let toggled = [
        (KeyCode::Tab, Grid::Units),
        (KeyCode::Space, Grid::Buildings),
    ]
    .into_iter()
    .find(|(key, _)| keys.just_pressed(*key));
    if let Some((_, grid)) = toggled {
        pointer.grid = if pointer.grid == Some(grid) {
            None
        } else {
            Some(grid)
        };
        pointer.disarm();
    }
    if keys.just_pressed(KeyCode::Escape) {
        pointer.grid = None;
    }
    let mut chosen = None;
    if let Some(grid) = pointer.grid {
        let count = match grid {
            Grid::Units => DESIGNS + 1,
            Grid::Buildings => BUILDINGS.len(),
        };
        let turned = PAGES[..count].iter().position(|k| keys.just_pressed(*k));
        if let Some(page) = turned {
            shown.pages[grid as usize] = page;
            shown.row = 0;
        }
        let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
        chosen = by_key(&keys, grid, &mut shown).map(|act| (act, control));
    }
    let state = &battle.snapshot;
    let factory = state
        .buildings
        .iter()
        .find(|b| Some(b.0) == selection.building && b.1.owner == PLAYER && b.1.kind.is_factory());
    if shown.only.is_some() && (pointer.grid.is_none() || factory.map(|b| b.0) != shown.only) {
        shown.only = None;
    }
    let set = |node: &mut Mut<Node>, on: bool| {
        let display = if on { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    };
    for (sheet, mut node) in &mut parts.p0() {
        set(&mut node, pointer.grid == Some(sheet.0));
    }
    for (page, mut node) in &mut parts.p1() {
        set(&mut node, shown.page(page.0) == page.1);
    }

    pointer.on_panel = false;
    let Some(grid) = pointer.grid else { return };
    let at = window.and_then(|w| w.physical_cursor_position());
    let mut hovered = None;
    for (cell, tab, row, node, place, mut color) in &mut parts.p2() {
        // Nodes that are not displayed have no size and are never hit.
        let over =
            node.size().min_element() > 0.0 && at.is_some_and(|at| node.contains_point(*place, at));
        let left = over && buttons.just_pressed(MouseButton::Left);
        pointer.on_panel |= over;
        let on = if let Some(cell) = cell {
            if over {
                hovered = Some(cell.0);
            }
            if left {
                chosen = Some((cell.0, false));
            } else if over && buttons.just_pressed(MouseButton::Right) {
                chosen = Some((cell.0, true));
            }
            match cell.0 {
                Act::Repeat => battle.snapshot.economy.side[PLAYER as usize].repeat,
                Act::Only => shown.only.is_some() || factory.is_some_and(|b| b.1.only.is_some()),
                Act::Place(kind) => {
                    pointer.building == Some(kind) || pointer.drawing == Some(Tool::Wall(kind))
                }
                Act::Draw(tool) => pointer.drawing == Some(tool),
                Act::Pit => pointer.staking,
                Act::Layout(i) => pointer.layout == Some(i),
                Act::Make(kind) => factory.is_some_and(|b| b.1.only == Some(kind)),
            }
        } else if let Some(tab) = tab {
            if left {
                shown.pages[tab.0 as usize] = tab.1;
                shown.row = 0;
            }
            shown.page(tab.0) == tab.1
        } else if let Some(row) = row {
            if left {
                shown.row = row.0;
            }
            grid == Grid::Units && shown.row == row.0
        } else {
            continue;
        };
        let shade = if on {
            ON
        } else if over {
            HOVERED
        } else {
            CARD
        };
        color.set_if_neq(BackgroundColor(shade));
    }
    if let Some(act) = hovered.or(chosen.map(|c| c.0)) {
        let words = describe(act, &battle.snapshot.nation);
        for mut text in &mut parts.p3() {
            if text.0 != words {
                text.0.clone_from(&words);
            }
        }
    }
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    match chosen.filter(|c| c.0.lacks(&battle.snapshot.nation).is_none()) {
        Some((Act::Make(kind), back)) => order(&runner, &battle, &mut shown, kind, back, shift),
        Some((Act::Only, _)) => {
            if let Some((building, b, _)) = factory {
                if b.only.is_some() {
                    runner.send(Command::Only {
                        owner: PLAYER,
                        building: *building,
                        kind: None,
                    });
                } else {
                    shown.only = shown.only.is_none().then_some(*building);
                }
            }
        }
        Some((Act::Repeat, _)) => runner.send(Command::Repeat {
            owner: PLAYER,
            on: !battle.snapshot.economy.side[PLAYER as usize].repeat,
        }),
        Some((Act::Place(kind), false)) if kind.is_wall() => {
            pointer.disarm();
            pointer.drawing = Some(Tool::Wall(kind));
        }
        Some((Act::Draw(tool), false)) => {
            pointer.disarm();
            pointer.drawing = Some(tool);
        }
        Some((Act::Place(kind), false)) => {
            pointer.disarm();
            pointer.building = Some(kind);
        }
        Some((Act::Layout(i), false)) => {
            pointer.disarm();
            pointer.layout = Some(i);
        }
        Some((Act::Layout(layout), true)) => runner.send(Command::Unlayout {
            owner: PLAYER,
            layout,
        }),
        Some((Act::Pit, false)) => {
            pointer.disarm();
            pointer.staking = true;
        }
        _ => {}
    }
}

/// How many are ordered or in the making, and what cannot be paid now.
pub fn write(
    battle: Res<Battle>,
    pointer: Res<Pointer>,
    mut badges: Query<(&Badge, &mut Text)>,
    mut prices: Query<(&Price, &mut Text, &mut TextColor), Without<Badge>>,
) {
    if pointer.grid.is_none() || !battle.is_changed() {
        return;
    }
    let side = &battle.snapshot.economy.side[PLAYER as usize];
    for (badge, mut text) in &mut badges {
        let count = match badge.0 {
            Act::Make(kind) => ordered(&battle.snapshot, kind),
            _ => 0,
        };
        let words = match count {
            0 => String::new(),
            n => format!("x{n}"),
        };
        if text.0 != words {
            text.0 = words;
        }
    }
    let view = &battle.snapshot.nation;
    for (act, mut text, mut color) in &mut prices {
        let Some(cost) = act.0.cost_now(view) else {
            continue;
        };
        let locked = act.0.lacks(view).is_some();
        let words = match act.0 {
            _ if locked => "research first".into(),
            Act::Make(_) => short_price(&cost),
            _ => price(&cost),
        };
        if text.0 != words {
            text.0 = words;
        }
        let short =
            !side.can_pay(cost.money, cost.people) || (0..3).any(|g| side.stock[g] < cost.goods[g]);
        color.set_if_neq(TextColor(match (locked, short) {
            (true, _) => DIM,
            (_, true) => LACKING,
            _ => FAINT,
        }));
    }
}
