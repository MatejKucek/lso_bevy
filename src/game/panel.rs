//! The two panels at the bottom: what factories shall make (Tab) and what to build (Space). As in the C# version each
//! cell has a key, and while a panel is open those keys belong to it. They all lie at the left hand; Shift gives
//! each a second meaning.

use super::designer::Bench;
use super::gallery::Gallery;
use super::select::{Pointer, Selection};
use super::ui::{
    self, DARK, FAINT, Icon, LARGE, PLAIN, Part, Parts, Picture, Press, Role, Skin, TEXT, Taps,
    Tile, WARM, bold, button, cap, column, icon, one_line, picture, plate, put, row, slab, text,
    view,
};
use super::works::Tool;
use super::{Battle, PLAYER, presets};
use crate::sim::Building;
use crate::sim::buildings::{BuildingKind, Site};
use crate::sim::economy::Side;
use crate::sim::layouts::{LAYOUTS, Layout};
use crate::sim::nation::{self, perks::Perk, perks::Stat};
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, Snapshot};
use crate::sim::units::{Category, Cost, UnitDef, UnitKind};
use bevy::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grid {
    Units,
    Buildings,
}

/// What a button of the panels stands for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// Opens and closes a panel.
    Open(Grid),
    Page(Grid, usize),
    /// A ready-made unit, or one of the player's own: the next orders are for it.
    Unit(bool, usize),
    /// Puts a new one together, or changes the chosen one.
    New,
    Edit,
    /// Orders some of the chosen units.
    Build(usize),
    Repeat,
    /// The chosen factory makes only one kind, which is picked next, or everything again.
    Only,
    /// Takes back one of those that are ordered.
    Queued(usize),
    Place(BuildingKind),
    Pit,
    Draw(Tool),
    /// A layout of several buildings, by its number.
    Layout(u8),
}

/// The picture of a building, or an icon if none shows what it is.
fn building(kind: BuildingKind) -> Picture {
    use BuildingKind::*;
    Picture::building(match kind {
        Fundraising => 0,
        Enlistment => 1,
        SteelMill => 2,
        Refinery => 3,
        OilRig => 4,
        ResearchLab => 5,
        Storage => 6,
        Barracks => 7,
        VehicleFactory => 8,
        AerialFactory => 9,
        Shipyard => 10,
        Hangar => 11,
        Parking => 12,
        Radar => 13,
        Sonar => 14,
        Bunker => 15,
        AntiAir => 16,
        TradeDepot => 17,
        ChipFactory => return Picture::disc(Icon::Chips),
        SentryGun => return Picture::disc(Icon::Attack),
        MissileSilo => return Picture::disc(Icon::Icbm),
        LaunchPad => return Picture::disc(Icon::Orbit),
        Runway => return Picture::disc(Icon::Road),
        Jammer => return Picture::disc(Icon::Danger),
        SpecialFactory | Headquarters => return Picture::disc(Icon::Home),
        Sandbags | ConcreteWall | BoomBarrier | IronGate => return Picture::disc(Icon::Wall),
    })
}

impl Act {
    fn cost(self) -> Option<&'static Cost> {
        match self {
            Act::Place(kind) => Some(&kind.def().cost),
            Act::Layout(i) => Some(Layout::cost(i as usize)),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Act::Place(kind) => kind.def().name,
            Act::Pit => "Pit",
            Act::Draw(tool) => tool.name(),
            Act::Layout(i) => LAYOUTS[i as usize].name,
            _ => "",
        }
    }

    fn picture(self) -> Option<Picture> {
        Some(match self {
            Act::Place(kind) => building(kind),
            Act::Pit | Act::Draw(Tool::Trench) => Picture::disc(Icon::Quarry),
            Act::Draw(Tool::Road) => Picture::disc(Icon::Road),
            Act::Draw(_) => Picture::disc(Icon::Ground),
            Act::Layout(_) => Picture::disc(Icon::Together),
            _ => return None,
        })
    }

    /// What has to be researched before.
    fn lacks(self, view: &nation::View) -> Option<Perk> {
        match self {
            Act::Place(kind) => view.nations.lacks_to_build(PLAYER, kind),
            _ => None,
        }
    }
}

type Keys = [(KeyCode, &'static str); 5];
pub const TOP: Keys = [
    (KeyCode::KeyQ, "Q"),
    (KeyCode::KeyW, "W"),
    (KeyCode::KeyE, "E"),
    (KeyCode::KeyR, "R"),
    (KeyCode::KeyT, "T"),
];
pub const MIDDLE: Keys = [
    (KeyCode::KeyA, "A"),
    (KeyCode::KeyS, "S"),
    (KeyCode::KeyD, "D"),
    (KeyCode::KeyF, "F"),
    (KeyCode::KeyG, "G"),
];
pub const LOW: Keys = [
    (KeyCode::KeyZ, "Z"),
    (KeyCode::KeyX, "X"),
    (KeyCode::KeyC, "C"),
    (KeyCode::KeyV, "V"),
    (KeyCode::KeyB, "B"),
];
const PAGES: [(KeyCode, &str); 6] = [
    (KeyCode::Backquote, "~"),
    (KeyCode::Digit1, "1"),
    (KeyCode::Digit2, "2"),
    (KeyCode::Digit3, "3"),
    (KeyCode::Digit4, "4"),
    (KeyCode::Digit5, "5"),
];

/// Which cell of a row was pressed: five keys, and the same with Shift for the next five.
pub fn pressed(keys: &ButtonInput<KeyCode>, row: &Keys) -> Option<usize> {
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let i = row.iter().position(|k| keys.just_pressed(k.0))?;
    Some(if shift { i + 5 } else { i })
}

/// The tile with the key of a cell in such a row.
pub fn keyed(row: &Keys, i: usize) -> Tile {
    Tile {
        key: row[i % 5].1,
        shift: i >= 5,
        ..default()
    }
}

/// Cells for own units in a category, and how many are ordered with one press.
pub const OWN: usize = 9;
const COUNTS: [u32; 4] = [1, 2, 5, 20];
/// Kinds shown in the row of what is ordered.
const QUEUED: usize = 5;
/// Units in the row of ready-made ones.
const READY: usize = 10;

/// Pages of the panel of buildings; each takes the keys from Q and from A on, five in a row.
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

/// Which page of each panel is shown, and the unit that is chosen on each page.
#[derive(Resource)]
pub struct Shown {
    pages: [usize; 2],
    picked: [UnitKind; 6],
    /// The next kind chosen is the only one that this factory shall make.
    only: Option<Entity>,
}

impl Default for Shown {
    fn default() -> Self {
        Self {
            pages: [0; 2],
            picked: Category::ALL.map(|c| presets::of(c)[0]),
            only: None,
        }
    }
}

impl Shown {
    pub fn page(&self, grid: Grid) -> usize {
        self.pages[grid as usize]
    }

    pub fn open(&mut self, grid: Grid, page: usize) {
        self.pages[grid as usize] = page;
    }

    pub fn category(&self) -> Category {
        Category::ALL[self.page(Grid::Units)]
    }

    /// The unit that is ordered next.
    pub fn picked(&self) -> UnitKind {
        self.picked[self.page(Grid::Units)]
    }

    pub fn pick(&mut self, kind: UnitKind) {
        let page = kind.def().category as usize;
        (self.pages[Grid::Units as usize], self.picked[page]) = (page, kind);
    }
}

/// What the player has put together of a category.
pub fn own(state: &Snapshot, category: Category) -> impl Iterator<Item = UnitKind> {
    let all = state.designs.own[PLAYER as usize].iter().copied();
    all.filter(move |k| k.def().category == category).take(OWN)
}

/// The unit in a cell of one of the two rows.
fn unit(state: &Snapshot, category: Category, mine: bool, i: usize) -> Option<UnitKind> {
    if mine {
        own(state, category).nth(i)
    } else {
        presets::of(category).get(i).copied()
    }
}

#[derive(Component)]
pub struct Sheet(Grid);

/// The part of a sheet that belongs to one page.
#[derive(Component)]
pub struct Page(Grid, usize);

/// What is ordered, over the panel of units.
#[derive(Component)]
pub struct Strip;

/// The row of own units, which is there as soon as there are any.
#[derive(Component)]
pub struct Own;

/// Texts that are no buttons.
#[derive(Component, Clone, Copy, PartialEq)]
pub enum Words {
    /// Why nothing is made.
    Stall,
    /// More kinds are ordered than there is room for.
    Rest,
    Title(Grid),
    About(Grid),
    /// Money, people, steel, oil and chips.
    Cost(Grid, usize),
}

/// What there is of money, people, steel, oil and chips, or what something costs.
pub type Five = [i32; 5];
pub const FIVE: [(Icon, &str); 5] = [
    (Icon::Money, "money"),
    (Icon::Men, "people"),
    (Icon::Steel, "steel"),
    (Icon::Oil, "oil"),
    (Icon::Chips, "chips"),
];

pub fn have(side: &Side) -> Five {
    let [steel, oil, chips] = side.stock;
    [side.money as i32, side.people as i32, steel, oil, chips]
}

pub fn five(cost: &Cost) -> Five {
    let [steel, oil, chips] = cost.goods;
    [cost.money, cost.people, steel, oil, chips]
}

/// How many can be paid with what there is, and what runs out first.
pub fn payable(cost: &Five, side: &Side) -> (i32, Icon) {
    let stock = have(side);
    let each = (0..5).filter(|i| cost[*i] > 0);
    let least = each.map(|i| (stock[i].max(0) / cost[i], i)).min();
    least.map_or((i32::MAX, Icon::Money), |(n, i)| (n, FIVE[i].0))
}

/// What the player pays for it now.
pub fn today(cost: &Cost, view: &nation::View) -> Cost {
    let (money, people) = view.powers.price(PLAYER, cost.money, cost.people);
    Cost {
        money,
        people,
        goods: cost.goods,
    }
}

/// Weapons and equipment in a few words.
pub fn contents(def: &UnitDef) -> String {
    let mut parts: Vec<(String, usize)> = Vec::new();
    for weapon in def.armed() {
        let name = weapon.def().name.to_lowercase();
        match parts.iter_mut().find(|p| p.0 == name) {
            Some(part) => part.1 += 1,
            None => parts.push((name, 1)),
        }
    }
    let extras = [
        (def.carries > 0, format!("carries {}", def.carries)),
        (def.radar > 0.0, "radar".into()),
        (def.sonar > 0.0, "sonar".into()),
        (def.jams > 0.0, "jammer".into()),
        (def.flares, "flares".into()),
        (def.repairs, "repairs".into()),
        (def.seats > 0, format!("{} seats", def.seats)),
    ];
    parts.extend(extras.into_iter().filter(|e| e.0).map(|e| (e.1, 1)));
    let words = parts.into_iter().map(|(name, count)| match count {
        1 => name,
        n => format!("{n} {name}"),
    });
    let line = words.collect::<Vec<_>>().join(", ");
    let mut letters = line.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}

struct Ordered {
    kind: UnitKind,
    count: usize,
    /// Of the one that is nearly ready.
    share: f32,
}

/// Everything that is ordered: what is being made first, then in the order of the queue.
fn all_ordered(state: &Snapshot) -> Vec<Ordered> {
    let mut all: Vec<Ordered> = Vec::new();
    let mut add = |kind: UnitKind, share: f32| match all.iter_mut().find(|o| o.kind == kind) {
        Some(o) => (o.count, o.share) = (o.count + 1, o.share.max(share)),
        None => all.push(Ordered {
            kind,
            count: 1,
            share,
        }),
    };
    let time = state.nation.powers.of(PLAYER, Stat::Time);
    for (_, b, _) in state.buildings.iter().filter(|b| b.1.owner == PLAYER) {
        if let Some(kind) = b.making {
            add(
                kind,
                (b.progress / (kind.def().build * time)).clamp(0.02, 1.0),
            );
        }
    }
    let queue = &state.economy.side[PLAYER as usize].queue;
    queue.iter().for_each(|kind| add(*kind, 0.0));
    all
}

/// Why the oldest order is not carried out, and which good it waits for.
pub fn stall(state: &Snapshot) -> Option<(String, Option<Icon>)> {
    let side = &state.economy.side[PLAYER as usize];
    let kind = *side.queue.first()?;
    let name = state.designs.name(PLAYER, kind);
    let mine = |b: &Building| b.owner == PLAYER && b.done && b.kind.can_make(kind);
    if !state.buildings.iter().any(|b| mine(&b.1)) {
        return Some((format!("{name}: no factory makes it"), None));
    }
    let cost = five(&today(&kind.def().cost, &state.nation));
    let (count, lacking) = payable(&cost, side);
    let good = FIVE.iter().find(|f| f.0 == lacking)?.1;
    (count == 0).then(|| (format!("{name} waits for {good}"), Some(lacking)))
}

/// What to know about something before one builds it.
fn describe(act: Act, view: &nation::View) -> String {
    let words: String = match act {
        Act::Place(kind) => {
            let def = kind.def();
            let mut line = format!("{} health", def.health);
            match def.site {
                Site::Land => {}
                Site::Water => line += "\nStands in the water, the deeper the better",
                Site::Coast => line += "\nAt the coast",
            }
            if kind == BuildingKind::Refinery {
                line += "\nOnly where there is oil. Colours show how much";
            }
            line
        }
        Act::Layout(i) => format!(
            "{}\nEach is paid when there is money; a right click takes the last one back",
            LAYOUTS[i as usize].about
        ),
        Act::Pit => {
            "Ore for steel: drag it from edge to edge.\nPoor in flat country, rich in mountains".into()
        }
        Act::Draw(Tool::Road) => {
            "$8 per 100 m. Twice as fast on it, also over water; drag or click, a right click ends it"
                .into()
        }
        Act::Draw(Tool::Trench) => {
            "The chosen infantry digs it, and takes half the damage in it".into()
        }
        Act::Draw(_) => "Workers make a rectangle as high as its first corner".into(),
        _ => String::new(),
    };
    match act.lacks(view) {
        Some(perk) => format!("Research {} first\n{words}", perk.def().name),
        None => words,
    }
}

/// How wide the panels are.
const WIDE: f32 = 1200.0;
/// Cells of units and of buildings, and the pictures on them.
const UNIT: [Vec2; 2] = [Vec2::new(114.8, 88.0), Vec2::new(110.0, 44.0)];
const BUILDING: [Vec2; 2] = [Vec2::new(181.6, 84.0), Vec2::splat(40.0)];
/// The buttons in the row that orders some of a unit.
const BUILD: Vec2 = Vec2::new(128.0, 44.0);

pub fn setup(mut commands: Commands) {
    commands.insert_resource(Shown::default());
    let frame = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        bottom: px(0),
        align_items: AlignItems::Center,
        ..column(3.0)
    };
    commands.spawn(frame).with_children(|frame| {
        strip(frame);
        for grid in [Grid::Units, Grid::Buildings] {
            let node = Node {
                width: px(WIDE),
                padding: UiRect::all(px(8)),
                display: Display::None,
                ..column(5.0)
            };
            frame
                .spawn((Sheet(grid), plate(node)))
                .with_children(|sheet| {
                    tabs(sheet, grid);
                    match grid {
                        Grid::Units => units(sheet),
                        Grid::Buildings => buildings(sheet),
                    }
                });
        }
        bottom(frame);
    });
}

/// The lowest row, which never moves: what there is, and the buttons that open the panels.
fn bottom(frame: &mut ChildSpawnerCommands) {
    let node = Node {
        width: px(WIDE),
        height: px(46),
        padding: UiRect::axes(px(7), px(0)),
        ..row(4.0)
    };
    frame.spawn(plate(node)).with_children(|line| {
        let ground = Node {
            padding: UiRect::horizontal(px(2)),
            border_radius: BorderRadius::all(px(2)),
            ..row(2.0)
        };
        line.spawn((ground, BackgroundColor(DARK)))
            .with_children(super::hud::stocks);
        line.spawn(Node {
            flex_grow: 1.0,
            ..default()
        });
        for (grid, name, wide) in [
            (Grid::Units, "Production", 170.0),
            (Grid::Buildings, "Construction", 164.0),
        ] {
            let press = Press::Panel(Act::Open(grid));
            let node = Node {
                column_gap: px(7),
                ..slab(wide, 36.0)
            };
            line.spawn((button(press), Skin::Switch, node))
                .with_children(|cell| {
                    cap(cell, press);
                    cell.spawn((bold(name, LARGE, TEXT), one_line()));
                    tagged(cell, press, Role::Side, PLAIN);
                });
        }
    });
}

/// What is ordered, and why it is not made.
fn strip(frame: &mut ChildSpawnerCommands) {
    let node = Node {
        width: px(WIDE),
        display: Display::None,
        ..row(4.0)
    };
    frame.spawn((Strip, node)).with_children(|strip| {
        for (act, name, tip) in [
            (Act::Repeat, "Repeat", "Whatever has been made is ordered again"),
            (
                Act::Only,
                "Only",
                "The chosen factory makes only the kind you pick next, and gets only the goods for it; again: \
                 everything",
            ),
        ] {
            let press = Press::Panel(act);
            let node = Node {
                padding: UiRect::axes(px(8), px(0)),
                column_gap: px(6),
                ..slab(0.0, 34.0)
            };
            strip
                .spawn((button(press), Skin::Switch, node, ui::Tip(tip.into())))
                .with_children(|cell| {
                    cap(cell, press);
                    cell.spawn((text(name, PLAIN, TEXT), one_line()));
                });
        }
        for i in 0..QUEUED {
            let press = Press::Panel(Act::Queued(i));
            let node = Node {
                padding: UiRect::new(px(5), px(8), px(0), px(0)),
                column_gap: px(5),
                ..slab(0.0, 34.0)
            };
            let tip = ui::Tip("A click takes one back".into());
            strip
                .spawn((button(press), Skin::Key, node, tip))
                .with_children(|cell| {
                    let sign = Picture::unit(UnitKind::WORKER);
                    cell.spawn((Part(press, Role::Picture), picture(sign, 26.0, 26.0)));
                    let names = (Part(press, Role::Name), text("", PLAIN, TEXT), one_line());
                    cell.spawn(names);
                    let count = (Part(press, Role::Side), bold("", PLAIN, TEXT), one_line());
                    cell.spawn(count);
                    bar(cell, press);
                });
        }
        let node = Node {
            height: px(34),
            padding: UiRect::axes(px(8), px(0)),
            border_radius: BorderRadius::all(px(2)),
            ..row(0.0)
        };
        strip
            .spawn((node.clone(), BackgroundColor(DARK)))
            .with_child((Words::Rest, bold("", PLAIN, TEXT), one_line()));
        let node = Node {
            margin: UiRect::left(Val::Auto),
            overflow: Overflow::clip(),
            ..node
        };
        strip
            .spawn((node, BackgroundColor(DARK)))
            .with_child((Words::Stall, bold("", PLAIN, WARM), one_line()));
    });
}

/// A thin bar along the lower edge of a button.
fn bar(cell: &mut ChildSpawnerCommands, press: Press) {
    let track = Node {
        position_type: PositionType::Absolute,
        left: px(5),
        right: px(5),
        bottom: px(3),
        height: px(3),
        ..default()
    };
    cell.spawn((track, BackgroundColor(DARK))).with_child((
        Part(press, Role::Bar),
        Node::default(),
        BackgroundColor(TEXT),
    ));
}

fn tabs(sheet: &mut ChildSpawnerCommands, grid: Grid) {
    let names: Vec<&str> = match grid {
        Grid::Units => Category::ALL.iter().map(|c| c.name()).collect(),
        Grid::Buildings => BUILDINGS.map(|b| b.0).to_vec(),
    };
    sheet.spawn(row(4.0)).with_children(|tabs| {
        for (i, name) in names.iter().enumerate() {
            let press = Press::Panel(Act::Page(grid, i));
            let node = Node {
                column_gap: px(7),
                padding: UiRect::left(px(8)),
                justify_content: JustifyContent::Start,
                ..slab(194.0, 32.0)
            };
            tabs.spawn((button(press), Skin::Switch, node))
                .with_children(|cell| {
                    cap(cell, press);
                    cell.spawn((bold(*name, PLAIN, TEXT), one_line()));
                    tagged(cell, press, Role::Side, PLAIN);
                });
        }
    });
}

/// Coloured words of a button on dark ground.
fn tagged(parent: &mut ChildSpawnerCommands, press: Press, role: Role, size: f32) {
    parent
        .spawn(ui::tag())
        .with_child((Part(press, role), bold("", size, TEXT), one_line()));
}

/// A cell with a key and a price above, a picture behind, and the name below. Under the price stands how many are
/// ordered or which good is missing.
fn tile(parent: &mut ChildSpawnerCommands, press: Press, [size, drawn]: [Vec2; 2]) {
    let node = Node {
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::SpaceBetween,
        overflow: Overflow::clip(),
        padding: UiRect::new(px(5), px(5), px(5), px(5)),
        ..slab(size.x, size.y)
    };
    let behind = Node {
        position_type: PositionType::Absolute,
        // It ends above the name.
        left: px(0),
        right: px(0),
        top: px(4),
        bottom: px(21),
        justify_content: JustifyContent::Center,
        ..row(0.0)
    };
    parent
        .spawn((button(press), Skin::Key, node))
        .with_children(|cell| {
            cell.spawn(behind).with_children(|cell| {
                let sign = Picture::unit(UnitKind::WORKER);
                cell.spawn((Part(press, Role::Picture), picture(sign, drawn.x, drawn.y)));
            });
            let line = Node {
                width: percent(100),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Start,
                ..default()
            };
            cell.spawn(line).with_children(|line| {
                cap(line, press);
                let side = Node {
                    align_items: AlignItems::End,
                    ..column(1.0)
                };
                line.spawn(side).with_children(|side| {
                    tagged(side, press, Role::Side, PLAIN);
                    note(side, press);
                });
            });
            cell.spawn((Part(press, Role::Name), bold("", PLAIN, TEXT), one_line()));
        });
}

/// A few words with a small icon before them.
fn note(parent: &mut ChildSpawnerCommands, press: Press) {
    parent.spawn(ui::tag()).with_children(|line| {
        line.spawn((Part(press, Role::Mark), icon(Icon::Money, 14.0, TEXT)));
        line.spawn((Part(press, Role::Note), bold("", PLAIN, TEXT), one_line()));
    });
}

/// What something costs besides money, which stands on the buttons.
fn costs(parent: &mut ChildSpawnerCommands, grid: Grid) {
    parent.spawn(row(12.0)).with_children(|line| {
        for (i, (sign, _)) in FIVE.iter().enumerate().skip(1) {
            line.spawn(row(4.0)).with_children(|one| {
                one.spawn(icon(*sign, 16.0, FAINT));
                one.spawn((Words::Cost(grid, i), bold("", PLAIN, TEXT), one_line()));
            });
        }
    });
}

fn units(sheet: &mut ChildSpawnerCommands) {
    let line = || Node {
        justify_content: JustifyContent::Start,
        ..row(4.0)
    };
    sheet.spawn(line()).with_children(|line| {
        (0..READY).for_each(|i| tile(line, Press::Panel(Act::Unit(false, i)), UNIT));
    });
    sheet.spawn((Own, line())).with_children(|line| {
        (0..OWN).for_each(|i| tile(line, Press::Panel(Act::Unit(true, i)), UNIT));
    });
    sheet.spawn(line()).with_children(|line| {
        for (i, count) in COUNTS.into_iter().enumerate() {
            let press = Press::Panel(Act::Build(i));
            let node = Node {
                padding: UiRect::axes(px(7), px(4)),
                justify_content: JustifyContent::SpaceBetween,
                ..slab(BUILD.x, BUILD.y)
            };
            line.spawn((button(press), Skin::Key, node))
                .with_children(|cell| {
                    cell.spawn(row(7.0)).with_children(|line| {
                        cap(line, press);
                        line.spawn((bold(format!("x{count}"), LARGE, TEXT), one_line()));
                    });
                    let side = Node {
                        align_items: AlignItems::End,
                        ..column(0.0)
                    };
                    cell.spawn(side).with_children(|side| {
                        tagged(side, press, Role::Side, PLAIN);
                        note(side, press);
                    });
                });
        }
        let node = Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            margin: UiRect::horizontal(px(10)),
            overflow: Overflow::clip(),
            ..column(3.0)
        };
        line.spawn(node).with_children(|side| {
            let words = (
                Words::About(Grid::Units),
                text("", PLAIN, FAINT),
                one_line(),
            );
            side.spawn(words);
            costs(side, Grid::Units);
        });
        for (act, wide) in [(Act::Edit, 146.0), (Act::New, 118.0)] {
            let press = Press::Panel(act);
            let node = Node {
                column_gap: px(7),
                ..slab(wide, BUILD.y)
            };
            line.spawn((button(press), Skin::Key, node))
                .with_children(|cell| {
                    cap(cell, press);
                    cell.spawn((Part(press, Role::Name), bold("", PLAIN, TEXT), one_line()));
                });
        }
    });
}

fn buildings(sheet: &mut ChildSpawnerCommands) {
    sheet.spawn(row(8.0)).with_children(|parts| {
        for (page, (_, acts)) in BUILDINGS.iter().enumerate() {
            let node = Node {
                display: Display::None,
                height: px(2.0 * BUILDING[0].y + 4.0),
                ..column(4.0)
            };
            parts
                .spawn((Page(Grid::Buildings, page), node))
                .with_children(|body| {
                    for line in acts.chunks(5) {
                        let node = Node {
                            width: px(924),
                            ..row(4.0)
                        };
                        body.spawn(node).with_children(|row| {
                            for act in line {
                                tile(row, Press::Panel(*act), BUILDING);
                            }
                        });
                    }
                });
        }
        let rail = Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            height: px(2.0 * BUILDING[0].y + 4.0),
            padding: UiRect::all(px(8)),
            ..column(6.0)
        };
        parts
            .spawn((rail, BackgroundColor(DARK)))
            .with_children(|rail| {
                rail.spawn((Words::Title(Grid::Buildings), bold("", LARGE, TEXT)));
                rail.spawn((Words::About(Grid::Buildings), text("", PLAIN, FAINT)));
                for some in [0..2, 2..5] {
                    rail.spawn(row(12.0)).with_children(|line| {
                        for i in some {
                            line.spawn(row(4.0)).with_children(|one| {
                                one.spawn(icon(FIVE[i].0, 16.0, FAINT));
                                let words = Words::Cost(Grid::Buildings, i);
                                one.spawn((words, bold("", PLAIN, TEXT), one_line()));
                            });
                        }
                    });
                }
            });
    });
}

/// What the keys pressed now stand for, on the page that is open.
fn by_key(keys: &ButtonInput<KeyCode>, grid: Grid, shown: &Shown) -> Option<Act> {
    let count = match grid {
        Grid::Units => Category::ALL.len(),
        Grid::Buildings => BUILDINGS.len(),
    };
    if let Some(i) = PAGES[..count].iter().position(|k| keys.just_pressed(k.0)) {
        return Some(Act::Page(grid, i));
    }
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    match grid {
        Grid::Units => {
            if let Some(i) = pressed(keys, &TOP) {
                return Some(Act::Unit(false, i));
            }
            if let Some(i) = pressed(keys, &MIDDLE) {
                return Some(Act::Unit(true, i));
            }
            if keys.just_pressed(KeyCode::KeyN) {
                return Some(Act::New);
            }
            Some(match pressed(keys, &LOW)? {
                i @ 0..4 => Act::Build(i),
                4 => Act::Edit,
                5 => Act::Repeat,
                6 => Act::Only,
                _ => return None,
            })
        }
        Grid::Buildings if !shift => {
            let i = pressed(keys, &TOP).or_else(|| pressed(keys, &MIDDLE).map(|i| i + 5))?;
            BUILDINGS[shown.page(grid)].1.get(i).copied()
        }
        Grid::Buildings => None,
    }
}

/// The player's factory that is selected.
fn factory<'a>(state: &'a Snapshot, selection: &Selection) -> Option<&'a (Entity, Building, f32)> {
    let mut all = state.buildings.iter();
    all.find(|b| Some(b.0) == selection.building && b.1.owner == PLAYER && b.1.kind.is_factory())
}

/// Opens and closes the panels, and carries out what is chosen by key or mouse.
pub fn choose(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    mut bench: ResMut<Bench>,
    mut shown: ResMut<Shown>,
    mut pointer: ResMut<Pointer>,
) {
    pointer.on_panel = false;
    let state = &battle.snapshot;
    let factory = factory(state, &selection);
    let mut chosen: Vec<(Act, bool)> = Vec::new();
    for (key, grid) in [
        (KeyCode::Tab, Grid::Units),
        (KeyCode::Space, Grid::Buildings),
    ] {
        if keys.just_pressed(key) {
            chosen.push((Act::Open(grid), false));
        }
    }
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if let Some(act) = pointer.grid.and_then(|grid| by_key(&keys, grid, &shown)) {
        chosen.push((act, control));
    }
    chosen.extend(taps.list.iter().filter_map(|t| match t.press {
        Press::Panel(act) => Some((act, t.right)),
        _ => None,
    }));
    if keys.just_pressed(KeyCode::Escape) {
        pointer.grid = None;
    }
    let owner = PLAYER;
    for (act, back) in chosen {
        if act.lacks(&state.nation).is_some() {
            continue;
        }
        match act {
            Act::Open(grid) => {
                let open = pointer.grid != Some(grid);
                pointer.grid = open.then_some(grid);
                pointer.disarm();
                // A factory shows what it can make.
                if let (Grid::Units, Some((_, b, _))) = (grid, factory) {
                    let makes = |c: Category| b.kind.can_make(presets::of(c)[0]);
                    if !makes(shown.category())
                        && let Some(page) = Category::ALL.into_iter().position(makes)
                    {
                        shown.open(grid, page);
                    }
                }
            }
            Act::Page(grid, page) => shown.open(grid, page),
            Act::Unit(mine, i) => {
                let Some(kind) = unit(state, shown.category(), mine, i) else {
                    continue;
                };
                shown.pick(kind);
                if back {
                    runner.send(Command::Cancel { owner, kind });
                } else if let Some(building) = shown.only.take() {
                    // It has waited to hear what it shall make.
                    let mut all = state.buildings.iter();
                    if all.any(|b| b.0 == building && b.1.kind.can_make(kind)) {
                        runner.send(Command::Only {
                            owner,
                            building,
                            kind: Some(kind),
                        });
                    }
                }
            }
            Act::Build(i) => {
                let kind = shown.picked();
                if state.nation.nations.lacks_for(owner, kind).is_some() {
                    continue;
                }
                let count = COUNTS[i];
                if back {
                    (0..count).for_each(|_| runner.send(Command::Cancel { owner, kind }));
                } else {
                    runner.send(Command::Make { owner, kind, count });
                }
            }
            Act::Queued(i) => {
                if let Some(o) = all_ordered(state).get(i) {
                    let kind = o.kind;
                    runner.send(Command::Cancel { owner, kind });
                }
            }
            Act::New if own(state, shown.category()).count() < OWN => {
                bench.begin(shown.category());
            }
            Act::Edit => bench.change(state, shown.picked()),
            Act::Only => {
                if let Some((building, b, _)) = factory {
                    if b.only.is_some() {
                        runner.send(Command::Only {
                            owner,
                            building: *building,
                            kind: None,
                        });
                    } else {
                        shown.only = shown.only.is_none().then_some(*building);
                    }
                }
            }
            Act::Repeat => runner.send(Command::Repeat {
                owner,
                on: !state.economy.side[owner as usize].repeat,
            }),
            Act::Layout(layout) if back => runner.send(Command::Unlayout { owner, layout }),
            Act::Place(kind) if !back => {
                pointer.disarm();
                if kind.is_wall() {
                    pointer.drawing = Some(Tool::Wall(kind));
                } else {
                    pointer.building = Some(kind);
                }
            }
            Act::Draw(tool) if !back => {
                pointer.disarm();
                pointer.drawing = Some(tool);
            }
            Act::Layout(i) => {
                pointer.disarm();
                pointer.layout = Some(i);
            }
            Act::Pit if !back => {
                pointer.disarm();
                pointer.staking = true;
            }
            _ => {}
        }
    }
    if shown.only.is_some() && (pointer.grid.is_none() || factory.map(|b| b.0) != shown.only) {
        shown.only = None;
    }
}

/// What is about to be built.
fn is_on(act: Act, pointer: &Pointer) -> bool {
    match act {
        Act::Place(kind) => {
            pointer.building == Some(kind) || pointer.drawing == Some(Tool::Wall(kind))
        }
        Act::Draw(tool) => pointer.drawing == Some(tool),
        Act::Pit => pointer.staking,
        Act::Layout(i) => pointer.layout == Some(i),
        _ => false,
    }
}

/// Shows the panel that is open, with prices in the colour of what can be paid.
pub fn write(
    battle: Res<Battle>,
    pointer: Res<Pointer>,
    selection: Res<Selection>,
    shown: Res<Shown>,
    bench: Res<Bench>,
    gallery: Res<Gallery>,
    taps: Res<Taps>,
    mut parts: Parts,
    mut boxes: ParamSet<(
        Query<(&Sheet, &mut Node), (Without<ui::Button>, Without<Part>)>,
        Query<(&Page, &mut Node), (Without<ui::Button>, Without<Part>)>,
        Single<&mut Node, (With<Strip>, Without<ui::Button>, Without<Part>)>,
        Single<&mut Node, (With<Own>, Without<ui::Button>, Without<Part>)>,
    )>,
    mut words: Query<(&Words, &mut Text, &mut TextColor, &ChildOf), Without<Part>>,
    mut frames: Query<
        &mut Node,
        (
            Without<ui::Button>,
            Without<Sheet>,
            Without<Page>,
            Without<Strip>,
            Without<Own>,
            Without<Part>,
        ),
    >,
) {
    let grid = pointer.grid.filter(|_| !bench.open);
    for (sheet, mut node) in &mut boxes.p0() {
        view(&mut node, grid == Some(sheet.0));
    }
    for (page, mut node) in &mut boxes.p1() {
        view(&mut node, shown.page(page.0) == page.1);
    }
    let state = &battle.snapshot;
    view(&mut boxes.p2(), grid == Some(Grid::Units));
    // On every page alike, or the tabs would jump up and down.
    let any = !state.designs.own[PLAYER as usize].is_empty();
    view(&mut boxes.p3(), any);
    let side = &state.economy.side[PLAYER as usize];
    let nation = &state.nation;
    let factory = factory(state, &selection);
    let queue = all_ordered(state);
    let picked = shown.picked();
    let picked_cost = five(&today(&picked.def().cost, nation));
    let locked = nation.nations.lacks_for(PLAYER, picked);
    let in_category = |c: Category| -> usize {
        let some = queue.iter().filter(|o| o.kind.def().category == c);
        some.map(|o| o.count).sum()
    };
    let count = |n: usize, before: &str| match n {
        0 => default(),
        n => (format!("{before}{n}"), TEXT),
    };
    let look = |press: Press| -> Option<Tile> {
        let Press::Panel(act) = press else {
            return None;
        };
        let units = grid == Some(Grid::Units);
        Some(match act {
            Act::Open(which) => Tile {
                on: grid == Some(which),
                key: ["Tab", "Space"][which as usize],
                side: match which {
                    Grid::Units => count(queue.iter().map(|o| o.count).sum(), ""),
                    Grid::Buildings => default(),
                },
                ..default()
            },
            Act::Page(which, i) => Tile {
                on: shown.page(which) == i,
                key: PAGES[i].1,
                side: match which {
                    Grid::Units => count(in_category(Category::ALL[i]), ""),
                    Grid::Buildings => default(),
                },
                ..default()
            },
            Act::Repeat if units => Tile {
                on: side.repeat,
                ..keyed(&LOW, 5)
            },
            Act::Only if units => Tile {
                on: shown.only.is_some() || factory?.1.only.is_some(),
                ..keyed(&LOW, 6)
            },
            Act::Queued(i) if units => {
                let o = queue.get(i)?;
                Tile {
                    name: state.designs.name(PLAYER, o.kind).into(),
                    side: count(o.count, "x"),
                    picture: Some(Picture::unit(o.kind)),
                    bar: o.share,
                    ..default()
                }
            }
            Act::Unit(mine, i) if units => {
                let kind = unit(state, shown.category(), mine, i)?;
                let cost = five(&today(&kind.def().cost, nation));
                let (now, lacking) = payable(&cost, side);
                let some = queue.iter().find(|o| o.kind == kind).map_or(0, |o| o.count);
                // Those that cannot be paid show what they wait for.
                let (price, note, mark) = match nation.nations.lacks_for(PLAYER, kind) {
                    Some(_) => (("Locked".into(), WARM), default(), None),
                    None if now > 0 => {
                        let price = (format!("${}", cost[0]), TEXT);
                        (price, count(some, "x"), None)
                    }
                    None => {
                        let price = (format!("${}", cost[0]), WARM);
                        (price, (count(some, "x").0, WARM), Some(lacking))
                    }
                };
                Tile {
                    on: kind == picked,
                    name: state.designs.name(PLAYER, kind).into(),
                    side: price,
                    note,
                    mark,
                    picture: Some({
                        let painted = gallery.of(&presets::parts(kind));
                        painted.unwrap_or_else(|| Picture::unit(kind))
                    }),
                    ..keyed(if mine { &MIDDLE } else { &TOP }, i)
                }
            }
            Act::New if units => Tile {
                off: own(state, shown.category()).count() >= OWN,
                key: "N",
                name: "New unit".into(),
                ..default()
            },
            Act::Edit if units => Tile {
                name: if own(state, shown.category()).any(|k| k == picked) {
                    "Edit".into()
                } else {
                    "Copy and edit".into()
                },
                ..keyed(&LOW, 4)
            },
            Act::Build(i) if units => {
                let many = COUNTS[i] as i32;
                let (now, lacking) = payable(&picked_cost, side);
                // Only what is not there yet needs words.
                let (words, mark) = match now {
                    _ if locked.is_some() => ("Locked".into(), None),
                    n if n >= many => (String::new(), None),
                    0 => ("waits".into(), Some(lacking)),
                    n => (format!("{n} now"), Some(lacking)),
                };
                let shade = if now < many || locked.is_some() {
                    WARM
                } else {
                    TEXT
                };
                Tile {
                    off: locked.is_some(),
                    side: (format!("${}", picked_cost[0] * many), shade),
                    note: (words, shade),
                    mark,
                    ..keyed(&LOW, i)
                }
            }
            Act::Place(_) | Act::Pit | Act::Draw(_) | Act::Layout(_) => {
                if grid != Some(Grid::Buildings) {
                    return None;
                }
                let acts = BUILDINGS[shown.page(Grid::Buildings)].1;
                let i = acts.iter().position(|a| *a == act)?;
                let mut tile = Tile {
                    on: is_on(act, &pointer),
                    name: act.name().into(),
                    picture: act.picture(),
                    key: if i < 5 { TOP[i].1 } else { MIDDLE[i - 5].1 },
                    ..default()
                };
                if act.lacks(nation).is_some() {
                    (tile.off, tile.side) = (true, ("Research".into(), WARM));
                } else if let Some(cost) = act.cost() {
                    let cost = five(&today(cost, nation));
                    let (n, lacking) = payable(&cost, side);
                    let shade = if n > 0 { TEXT } else { WARM };
                    tile.side = (format!("${}", cost[0]), shade);
                    if n == 0 {
                        (tile.mark, tile.note.1) = (Some(lacking), WARM);
                    }
                }
                tile
            }
            _ => return None,
        })
    };
    ui::dress(&mut parts, |p| matches!(p, Press::Panel(_)), look);

    let under = match taps.under {
        Some(Press::Panel(act)) => Some(act),
        _ => None,
    };
    let many = match under {
        Some(Act::Build(i)) => COUNTS[i] as i32,
        _ => 1,
    };
    let building = under.filter(|a| !a.name().is_empty()).or_else(|| {
        let mut all = BUILDINGS.iter().flat_map(|b| b.1).copied();
        all.find(|a| is_on(*a, &pointer))
    });
    let stock = have(side);
    let some = |n: i32| {
        if n == 0 { String::new() } else { n.to_string() }
    };
    for (what, mut text, mut color, parent) in &mut words {
        let (line, shade) = match *what {
            Words::Stall => {
                let line = stall(state).filter(|_| grid == Some(Grid::Units));
                (line.map(|l| l.0).unwrap_or_default(), WARM)
            }
            Words::Rest => match queue.len().saturating_sub(QUEUED) {
                n if n > 0 && grid == Some(Grid::Units) => (format!("+{n}"), TEXT),
                _ => default(),
            },
            Words::About(Grid::Units) => match locked {
                Some(perk) => (format!("Research {} first", perk.def().name), WARM),
                None => (contents(picked.def()), FAINT),
            },
            Words::Cost(Grid::Units, i) => {
                let sum = picked_cost[i] * many;
                let shade = if sum > stock[i] { WARM } else { TEXT };
                (some(sum), shade)
            }
            Words::Title(_) => match building {
                Some(act) => (act.name().into(), TEXT),
                None => ("Pick a building".into(), FAINT),
            },
            Words::About(_) => match building {
                Some(act) => (describe(act, nation), FAINT),
                None => ("Its key or a click, then a place on the land".into(), FAINT),
            },
            Words::Cost(_, i) => {
                let cost = building
                    .and_then(Act::cost)
                    .map(|c| five(&today(c, nation)));
                match cost.map_or(0, |c| c[i]) {
                    0 => default(),
                    n if i == 0 => (format!("{n}"), if n > stock[i] { WARM } else { TEXT }),
                    n => (
                        format!("{n} / {}", stock[i]),
                        if n > stock[i] { WARM } else { TEXT },
                    ),
                }
            }
        };
        // Nothing is shown where there is nothing to say.
        if matches!(what, Words::Stall | Words::Rest | Words::Cost(..))
            && let Ok(mut node) = frames.get_mut(parent.parent())
        {
            view(&mut node, !line.is_empty());
        }
        put(&mut text, line);
        color.set_if_neq(TextColor(shade));
    }
}
