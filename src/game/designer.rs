//! The sheet on which a player puts together units of his own: a hull, weapons in the order of its slots, and
//! equipment. The unit is seen from all sides while it changes. Saved ones are in the second row of the production
//! panel (`panel.rs`).

use super::gallery::Gallery;
use super::panel::{self, FIVE, LOW, MIDDLE, OWN, Shown, TOP, five, keyed, pressed};
use super::presets;
use super::select::Pointer;
use super::ui::{
    self, AMBER, DARK, DIM, FAINT, Icon, LIVELY, Metal, Part, Parts, Picture, Press, Role, TEXT,
    Taps, Tile, WARM, bold, button, cap, cell, column, icon, one_line, picture, plate_of, put, row,
    text, view,
};
use super::{Battle, PLAYER};
use crate::render::portrait::{Size, Studio, Wish};
use crate::sim::designs::{self, Design, Module};
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, Snapshot};
use crate::sim::units::{Category, Chassis, UnitDef, UnitKind};
use crate::sim::weapons::{SLOTS, Weapon, layer};
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;

/// What a button of the sheet stands for; lists are in the order in which they are shown.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick {
    Category(usize),
    Hull(usize),
    /// The slot that gets the next weapon.
    Slot(usize),
    Weapon(usize),
    Module(usize),
    Remove,
    Earlier,
    /// Turns the picture while it is held.
    Turn(bool),
    View,
    Name,
    Save,
    /// Takes the unit off the list of own ones.
    Forget,
    Cancel,
}

/// Letters a name can have.
const LONGEST: usize = 16;
/// Most hulls, weapons and pieces of equipment there are to choose from.
const HULLS: usize = 10;
const WEAPONS: usize = 11;
const MODULES: usize = 7;

/// The unit that is being put together.
#[derive(Resource)]
pub struct Bench {
    pub open: bool,
    hull: Chassis,
    /// More than the hull may have room for: another one takes the first that fit.
    weapons: Vec<Weapon>,
    modules: Vec<Module>,
    slot: usize,
    /// Empty as long as nobody has given it one.
    name: String,
    typing: bool,
    /// The own unit that is being changed.
    instead: Option<UnitKind>,
    yaw: f32,
    held: bool,
    /// What the picture shows, or will as soon as it is painted.
    asked: Option<(Design, f32)>,
}

impl Default for Bench {
    fn default() -> Self {
        Self {
            open: false,
            hull: Chassis::Tank,
            weapons: Vec::new(),
            modules: Vec::new(),
            slot: 0,
            name: String::new(),
            typing: false,
            instead: None,
            yaw: 0.6,
            held: false,
            asked: None,
        }
    }
}

impl Bench {
    /// A new unit, on the first hull that can have weapons.
    pub fn begin(&mut self, category: Category) {
        let rows = category.rows().iter().copied();
        let armed = |c: &Chassis| *c != Chassis::Worker && !designs::weapons(*c).is_empty();
        let hull = rows.clone().find(armed).unwrap_or(category.rows()[0]);
        *self = Self {
            open: true,
            hull,
            ..default()
        };
    }

    /// Changes an own unit, or begins with the parts of another one.
    pub fn change(&mut self, state: &Snapshot, kind: UnitKind) {
        let parts = presets::parts(kind);
        let own = &state.designs.own[PLAYER as usize];
        let mine = own.contains(&kind);
        *self = Self {
            open: true,
            hull: parts.chassis,
            weapons: parts.armed().collect(),
            modules: parts.equipped().collect(),
            name: if mine {
                state.designs.name(PLAYER, kind).into()
            } else {
                String::new()
            },
            instead: mine.then_some(kind),
            ..default()
        };
    }

    fn category(&self) -> Category {
        designs::category(self.hull)
    }

    /// The first weapons and pieces of equipment that fit on the hull.
    pub fn design(&self) -> Design {
        let mut design = Design::bare(self.hull);
        self.weapons.iter().for_each(|w| design.arm(*w));
        for module in self.modules.iter().filter(|m| m.fits(self.hull)) {
            if design.equipped().all(|m| m != *module) {
                design.switch(*module);
            }
        }
        design
    }

    fn name(&self) -> String {
        if self.name.trim().is_empty() {
            let name = match self.category() {
                Category::Infantry => "soldier".into(),
                _ => short(self.hull).to_lowercase(),
            };
            let new = format!("New {name}");
            if new.len() > LONGEST {
                short(self.hull).into()
            } else {
                new
            }
        } else {
            self.name.trim().into()
        }
    }

    /// Changes the weapons as they are now on the hull.
    fn rearm(&mut self, change: impl FnOnce(&mut Vec<Weapon>, &mut usize)) {
        self.weapons = self.design().armed().collect();
        change(&mut self.weapons, &mut self.slot);
    }

    fn pick(&mut self, pick: Pick) {
        let slots = self.design().room().0;
        match pick {
            Pick::Category(i) => {
                if Category::ALL[i] != self.category() {
                    self.begin(Category::ALL[i]);
                }
            }
            Pick::Hull(i) => {
                if let Some(hull) = self.category().rows().get(i) {
                    self.hull = *hull;
                    self.slot = self.slot.min(self.design().room().0.saturating_sub(1));
                }
            }
            Pick::Slot(i) if i < slots => self.slot = i,
            Pick::Weapon(i) => {
                if let Some(weapon) = designs::weapons(self.hull).get(i)
                    && slots > 0
                {
                    self.rearm(|all, slot| {
                        // There are no gaps between them.
                        let at = (*slot).min(all.len());
                        if at < all.len() {
                            all[at] = *weapon;
                        } else {
                            all.push(*weapon);
                        }
                        *slot = (at + 1).min(slots - 1);
                    });
                }
            }
            Pick::Remove => self.rearm(|all, slot| {
                if *slot >= all.len() {
                    *slot = all.len().saturating_sub(1);
                }
                if *slot < all.len() {
                    all.remove(*slot);
                }
            }),
            Pick::Earlier => self.rearm(|all, slot| {
                if *slot > 0 && *slot < all.len() {
                    all.swap(*slot, *slot - 1);
                    *slot -= 1;
                }
            }),
            Pick::Module(i) => {
                let Some(module) = modules(self.hull).nth(i) else {
                    return;
                };
                self.modules = self.design().equipped().collect();
                if self.modules.contains(&module) {
                    self.modules.retain(|m| *m != module);
                } else {
                    // The last one makes room for it.
                    let room = self.design().room().1;
                    self.modules.truncate(room.saturating_sub(1));
                    self.modules.push(module);
                }
            }
            Pick::Cancel => self.open = false,
            _ => {}
        }
    }
}

/// Equipment there is for a hull.
fn modules(hull: Chassis) -> impl Iterator<Item = Module> {
    let room = Design::bare(hull).room().1 > 0;
    let all = Module::ALL.into_iter();
    all.filter(move |m| room && m.fits(hull))
}

/// Letters go into the name while it is being written, and nobody else hears of them. Otherwise keys are those of
/// the sheet, as long as it is open.
pub fn keys(
    mut messages: MessageReader<KeyboardInput>,
    mut keyboard: ResMut<ButtonInput<KeyCode>>,
    mut bench: ResMut<Bench>,
    mut taps: ResMut<Taps>,
) {
    if !bench.open {
        messages.clear();
        return;
    }
    if bench.typing {
        let mut done = false;
        for key in messages.read().filter(|k| k.state.is_pressed()) {
            match key.key_code {
                KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Escape | KeyCode::Tab => {
                    done = true;
                }
                KeyCode::Backspace => {
                    bench.name.pop();
                }
                _ => {
                    let letters = key.text.iter().flat_map(|t| t.chars());
                    for letter in letters.filter(|c| !c.is_control()) {
                        if bench.name.chars().count() < LONGEST {
                            bench.name.push(letter);
                        }
                    }
                }
            }
        }
        if done {
            bench.typing = false;
        }
        keyboard.clear();
        return;
    }
    messages.clear();
    const SLOT: [KeyCode; SLOTS] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
    ];
    let shift = keyboard.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let pick = if let Some(i) = SLOT.iter().position(|k| keyboard.just_pressed(*k)) {
        Some(Pick::Slot(i))
    } else if keyboard.just_pressed(KeyCode::Backquote) {
        Some(if shift { Pick::Earlier } else { Pick::Remove })
    } else if keyboard.just_pressed(KeyCode::Escape) {
        Some(Pick::Cancel)
    } else if keyboard.just_pressed(KeyCode::Space) || keyboard.just_pressed(KeyCode::Enter) {
        Some(Pick::Save)
    } else if let Some(i) = pressed(&keyboard, &TOP) {
        Some(Pick::Weapon(i))
    } else if let Some(i) = pressed(&keyboard, &MIDDLE) {
        Some(Pick::Weapon(i + 10))
    } else {
        pressed(&keyboard, &LOW).map(Pick::Module)
    };
    if let Some(pick) = pick {
        taps.list.push(ui::Tap {
            press: Press::Design(pick),
            right: false,
        });
    }
    // What is held still counts, for the arrows that turn the picture.
    keyboard.clear();
}

/// Carries out what has been pressed, and has the unit painted as it is now.
pub fn act(
    time: Res<Time<Real>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    studio: Res<Studio>,
    pointer: Res<Pointer>,
    mut gallery: ResMut<Gallery>,
    mut shown: ResMut<Shown>,
    mut bench: ResMut<Bench>,
) {
    if !bench.open {
        return;
    }
    if pointer.grid.is_none() {
        bench.open = false;
        return;
    }
    let state = &battle.snapshot;
    let picks = taps.list.iter().filter_map(|t| match t.press {
        Press::Design(pick) => Some(pick),
        _ => None,
    });
    for pick in picks {
        match pick {
            Pick::Name => bench.typing = !bench.typing,
            Pick::View => bench.held = true,
            Pick::Forget => {
                if let Some(kind) = bench.instead {
                    let owner = PLAYER;
                    runner.send(Command::Design(designs::Job::Drop { owner, kind }));
                    shown.pick(presets::of(bench.category())[0]);
                    bench.open = false;
                }
            }
            Pick::Save => {
                let design = bench.design();
                if verdict(&bench, state).1
                    && let Some(kind) = UnitKind::own(&design)
                {
                    runner.send(Command::Design(designs::Job::Keep {
                        owner: PLAYER,
                        design,
                        name: bench.name(),
                        instead: bench.instead,
                    }));
                    shown.pick(kind);
                    bench.open = false;
                }
            }
            pick => bench.pick(pick),
        }
        if pick != Pick::Name {
            bench.typing = false;
        }
    }
    if !mouse.pressed(MouseButton::Left) {
        bench.held = false;
    }
    if bench.held {
        bench.yaw -= motion.delta.x * 0.01;
    }
    let turns = [(true, KeyCode::ArrowLeft), (false, KeyCode::ArrowRight)];
    for (left, key) in turns {
        let press = Press::Design(Pick::Turn(left));
        let held = mouse.pressed(MouseButton::Left) && taps.under == Some(press);
        if held || keyboard.pressed(key) && !bench.typing {
            let way = if left { 1.0 } else { -1.0 };
            bench.yaw += way * 2.0 * time.delta_secs();
        }
    }
    let now = (bench.design(), bench.yaw);
    if bench.asked != Some(now) && !gallery.large.waiting {
        bench.asked = Some(now);
        gallery.large.waiting = true;
        studio.ask(Wish {
            design: now.0,
            size: Size::Large,
            yaw: now.1,
            slots: now.0.room().0,
        });
    }
}

/// What there is to say of the unit, whether it can be saved, and in which colour.
fn verdict(bench: &Bench, state: &Snapshot) -> (String, bool, Color) {
    let design = bench.design();
    let def = UnitDef::of(&design, "");
    let lacks = |hull| state.nation.nations.lacks_for_chassis(PLAYER, hull);
    let count = panel::own(state, bench.category()).count();
    if let Some(fault) = design.fault() {
        (fault.into(), false, WARM)
    } else if bench.instead.is_none() && count >= OWN {
        ("No room for more own units".into(), false, WARM)
    } else if let Some(perk) = lacks(design.chassis) {
        (format!("Research {} first", perk.def().name), true, AMBER)
    } else if load(&design) > 1.0 {
        let slower = 1.0 - def.speed / design.chassis.def().speed;
        let words = format!("Too heavy: {:.0} % slower", slower * 100.0);
        (words, true, AMBER)
    } else {
        ("Ready to build".into(), true, LIVELY)
    }
}

/// As a share of what the hull is made for.
fn load(design: &Design) -> f32 {
    design.mass() / design.chassis.def().class.load()
}

#[derive(Component)]
pub struct Frame;

/// The picture, and the numbers of the slots on it.
#[derive(Component)]
pub struct Stage;
#[derive(Component)]
pub struct Tag(usize);

/// Texts and bars that are no buttons.
#[derive(Component, Clone, Copy, PartialEq)]
pub enum Words {
    Name,
    Slots,
    Places,
    Place(usize),
    Facts,
    Weight,
    Speed,
    Cost(usize),
    Verdict,
}
#[derive(Component)]
pub enum Bar {
    Weight,
    Speed,
}

const WIDE: f32 = 1168.0;

pub fn setup(mut commands: Commands) {
    commands.insert_resource(Bench::default());
    let whole = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        display: Display::None,
        ..default()
    };
    let sheet = Node {
        width: px(WIDE),
        padding: UiRect::all(px(12)),
        ..column(8.0)
    };
    commands
        .spawn((Frame, whole, GlobalZIndex(10)))
        .with_children(|all| {
            all.spawn(plate_of(Metal::Brass, sheet))
                .with_children(|sheet| {
                    header(sheet);
                    sheet.spawn(row(4.0)).with_children(|line| {
                        for i in 0..HULLS {
                            hull(line, Press::Design(Pick::Hull(i)));
                        }
                    });
                    let node = Node {
                        column_gap: px(12),
                        ..default()
                    };
                    sheet.spawn(node).with_children(|middle| {
                        stage(middle);
                        slots(middle);
                    });
                    let list = |sheet: &mut ChildSpawnerCommands, from: usize, to: usize| {
                        sheet.spawn(row(4.0)).with_children(|line| {
                            for i in from..to {
                                choice(line, Press::Design(Pick::Weapon(i)), 187.0);
                            }
                        });
                    };
                    list(sheet, 0, 6);
                    list(sheet, 6, WEAPONS);
                    sheet.spawn(row(4.0)).with_children(|line| {
                        for i in 0..MODULES {
                            choice(line, Press::Design(Pick::Module(i)), 160.0);
                        }
                    });
                    footer(sheet);
                });
        });
}

fn space(line: &mut ChildSpawnerCommands) {
    line.spawn(Node {
        flex_grow: 1.0,
        ..default()
    });
}

fn header(sheet: &mut ChildSpawnerCommands) {
    sheet.spawn(row(5.0)).with_children(|line| {
        let node = Node {
            margin: UiRect::right(px(14)),
            ..default()
        };
        line.spawn(node)
            .with_child((bold("Unit designer", 22.0, TEXT), one_line()));
        for (i, category) in Category::ALL.into_iter().enumerate() {
            let node = Node {
                justify_content: JustifyContent::Center,
                ..cell(106.0, 32.0)
            };
            line.spawn((button(Press::Design(Pick::Category(i))), node))
                .with_child((bold(category.name(), 15.0, TEXT), one_line()));
        }
        space(line);
        line.spawn(text("Name", 16.0, TEXT));
        let node = Node {
            padding: UiRect::axes(px(8), px(0)),
            ..cell(210.0, 34.0)
        };
        let tip = ui::Tip("Click, then write; Enter ends it".into());
        line.spawn((button(Press::Design(Pick::Name)), node, tip))
            .with_child((Words::Name, bold("", 18.0, TEXT), one_line()));
    });
}

fn hull(line: &mut ChildSpawnerCommands, press: Press) {
    let node = Node {
        flex_direction: FlexDirection::Column,
        padding: UiRect::axes(px(3), px(3)),
        overflow: Overflow::clip(),
        ..cell(110.0, 82.0)
    };
    line.spawn((button(press), node)).with_children(|cell| {
        let sign = Picture::unit(UnitKind::WORKER);
        cell.spawn((Part(press, Role::Picture), picture(sign, 95.0, 38.0)));
        cell.spawn((Part(press, Role::Name), bold("", 14.0, TEXT), one_line()));
        cell.spawn((Part(press, Role::Note), text("", 13.0, FAINT), one_line()));
    });
}

fn stage(middle: &mut ChildSpawnerCommands) {
    let size = Size::Large.pixels().as_vec2();
    middle.spawn(column(4.0)).with_children(|side| {
        let node = Node {
            width: px(size.x),
            height: px(size.y),
            ..default()
        };
        let face = ui::Face {
            back: DARK,
            edge: DARK,
        };
        side.spawn((button(Press::Design(Pick::View)), face, node))
            .with_children(|view| {
                let node = Node {
                    position_type: PositionType::Absolute,
                    width: px(size.x),
                    height: px(size.y),
                    ..default()
                };
                view.spawn((Stage, ImageNode::default(), node));
                for (left, sign) in [(true, Icon::Left), (false, Icon::Right)] {
                    let edge = |on: bool| if on { px(6) } else { Val::Auto };
                    let node = Node {
                        position_type: PositionType::Absolute,
                        left: edge(left),
                        right: edge(!left),
                        top: px(size.y * 0.5 - 22.0),
                        justify_content: JustifyContent::Center,
                        ..cell(40.0, 44.0)
                    };
                    view.spawn((button(Press::Design(Pick::Turn(left))), node))
                        .with_child(icon(sign, 24.0, TEXT));
                }
                for i in 0..SLOTS {
                    let node = Node {
                        position_type: PositionType::Absolute,
                        justify_content: JustifyContent::Center,
                        ..cell(26.0, 26.0)
                    };
                    view.spawn((Tag(i), button(Press::Design(Pick::Slot(i))), node))
                        .with_child((bold((i + 1).to_string(), 17.0, TEXT), one_line()));
                }
            });
        side.spawn((Words::Facts, text("", 15.0, FAINT), one_line()));
    });
}

fn slots(middle: &mut ChildSpawnerCommands) {
    let node = Node {
        flex_grow: 1.0,
        ..column(4.0)
    };
    middle.spawn(node).with_children(|side| {
        side.spawn(row(5.0)).with_children(|line| {
            line.spawn((Words::Slots, bold("", 17.0, TEXT), one_line()));
            space(line);
            for (pick, words) in [(Pick::Remove, "Remove"), (Pick::Earlier, "Earlier")] {
                let press = Press::Design(pick);
                let node = Node {
                    padding: UiRect::axes(px(5), px(0)),
                    column_gap: px(5),
                    ..cell(0.0, 28.0)
                };
                line.spawn((button(press), node)).with_children(|cell| {
                    cap(cell, press);
                    cell.spawn((text(words, 14.0, TEXT), one_line()));
                });
            }
        });
        for i in 0..SLOTS {
            let press = Press::Design(Pick::Slot(i));
            let node = Node {
                padding: UiRect::axes(px(6), px(0)),
                column_gap: px(8),
                ..cell(0.0, 34.0)
            };
            side.spawn((button(press), node)).with_children(|cell| {
                cap(cell, press);
                cell.spawn((Part(press, Role::Name), bold("", 16.0, TEXT), one_line()));
                space(cell);
                cell.spawn((Part(press, Role::Side), text("", 15.0, FAINT), one_line()));
            });
        }
        let node = Node {
            margin: UiRect::top(px(8)),
            ..default()
        };
        side.spawn(node)
            .with_child((Words::Places, bold("", 17.0, TEXT), one_line()));
        side.spawn(row(8.0)).with_children(|line| {
            for i in 0..2 {
                line.spawn((Words::Place(i), text("", 16.0, FAINT), one_line()));
            }
        });
        space(side);
        for (words, bar) in [(Words::Weight, Bar::Weight), (Words::Speed, Bar::Speed)] {
            side.spawn(Node::default()).with_children(|line| {
                line.spawn(ui::ground())
                    .with_child((words, text("", 15.0, TEXT), one_line()));
            });
            let track = Node {
                height: px(10),
                padding: UiRect::all(px(2)),
                ..default()
            };
            let full = Node {
                width: percent(0),
                ..default()
            };
            side.spawn((track, BackgroundColor(DARK))).with_child((
                bar,
                full,
                BackgroundColor(LIVELY),
            ));
        }
    });
}

/// A weapon or a piece of equipment to choose, with its key.
fn choice(line: &mut ChildSpawnerCommands, press: Press, width: f32) {
    let node = Node {
        padding: UiRect::axes(px(5), px(0)),
        column_gap: px(7),
        justify_content: JustifyContent::Start,
        overflow: Overflow::clip(),
        ..cell(width, 46.0)
    };
    line.spawn((button(press), node)).with_children(|cell| {
        cap(cell, press);
        cell.spawn(column(0.0)).with_children(|words| {
            words.spawn((Part(press, Role::Name), bold("", 15.0, TEXT), one_line()));
            words.spawn((Part(press, Role::Note), text("", 13.0, FAINT), one_line()));
        });
    });
}

fn footer(sheet: &mut ChildSpawnerCommands) {
    sheet.spawn(row(6.0)).with_children(|line| {
        for (i, (sign, _)) in FIVE.iter().enumerate() {
            line.spawn(ui::ground()).with_children(|one| {
                one.spawn(icon(*sign, 20.0, FAINT));
                one.spawn((Words::Cost(i), bold("", 18.0, TEXT), one_line()));
            });
        }
        space(line);
        line.spawn(ui::ground())
            .with_child((Words::Verdict, bold("", 18.0, TEXT), one_line()));
        for (pick, words, wide) in [
            (Pick::Forget, "Delete", 90.0),
            (Pick::Cancel, "Cancel", 120.0),
            (Pick::Save, "Save unit", 160.0),
        ] {
            let press = Press::Design(pick);
            let node = Node {
                padding: UiRect::axes(px(8), px(0)),
                column_gap: px(8),
                justify_content: JustifyContent::Center,
                ..cell(wide, 42.0)
            };
            line.spawn((button(press), node)).with_children(|cell| {
                if pick != Pick::Forget {
                    cap(cell, press);
                }
                cell.spawn((bold(words, 17.0, TEXT), one_line()));
            });
        }
    });
}

/// The name of a hull without what can be seen anyway.
fn short(hull: Chassis) -> &'static str {
    let name = hull.def().name;
    let name = name.trim_end_matches(" plane").trim_end_matches(" vehicle");
    name.trim_end_matches(" infantry")
}

/// Kilometres from a thousand metres on.
fn far(metres: f32) -> String {
    match metres {
        m if m >= 10_000.0 => "whole map".into(),
        m if m >= 1000.0 => format!("{:.1} km", m / 1000.0),
        m => format!("{m:.0} m"),
    }
}

fn hits(def: &UnitDef) -> String {
    let names = [
        (layer::GROUND, "ground"),
        (layer::AIR, "air"),
        (layer::SURFACE, "ships"),
        (layer::SUBMERGED, "submarines"),
    ];
    let some = names.iter().filter(|n| def.hits & n.0 != 0);
    some.map(|n| n.1).collect::<Vec<_>>().join(", ")
}

/// Corners of the numbers in the picture; one that would cover another moves to its side.
fn apart(spots: &[Vec2], size: Vec2) -> Vec<Vec2> {
    const WIDE: f32 = 26.0;
    let mut places: Vec<Vec2> = Vec::new();
    for spot in spots {
        let mut at = (*spot * size - WIDE * 0.5).round();
        while let Some(other) = places
            .iter()
            .find(|p| (**p - at).abs().max_element() < WIDE)
        {
            at.x = other.x - WIDE - 3.0;
        }
        places.push(at);
    }
    places
}

pub fn write(
    battle: Res<Battle>,
    bench: Res<Bench>,
    gallery: Res<Gallery>,
    mut frame: Single<&mut Node, (With<Frame>, Without<ui::Button>, Without<Part>)>,
    mut parts: Parts,
    mut words: Query<(&Words, &mut Text, &mut TextColor), (Without<Part>, Without<panel::Words>)>,
    mut bars: Query<
        (&Bar, &mut Node, &mut BackgroundColor),
        (Without<Frame>, Without<ui::Button>, Without<Part>),
    >,
    tags: Query<(&Tag, Entity)>,
    mut stage: Single<&mut ImageNode, (With<Stage>, Without<Part>)>,
) {
    view(&mut frame, bench.open);
    if !bench.open {
        return;
    }
    let state = &battle.snapshot;
    let side = &state.economy.side[PLAYER as usize];
    let design = bench.design();
    let def = UnitDef::of(&design, "");
    let (room, extras) = design.room();
    let weapons = designs::weapons(bench.hull);
    let category = bench.category();
    // Nobody carries tons; for soldiers it is just a number.
    let unit = if category == Category::Infantry {
        ""
    } else {
        " t"
    };
    let said = verdict(&bench, state);
    let look = |press: Press| -> Option<Tile> {
        let Press::Design(pick) = press else {
            return None;
        };
        Some(match pick {
            Pick::Category(i) => Tile {
                on: Category::ALL[i] == category,
                ..default()
            },
            Pick::Hull(i) => {
                let hull = *category.rows().get(i)?;
                let slots = Design::bare(hull).room().0;
                Tile {
                    on: hull == bench.hull,
                    name: short(hull).into(),
                    note: match (slots, designs::weapons(hull).is_empty()) {
                        (_, true) => ("no weapons".into(), FAINT),
                        (1, _) => ("1 slot".into(), FAINT),
                        (n, _) => (format!("{n} slots"), FAINT),
                    },
                    picture: gallery.of(&presets::hull(hull)),
                    ..default()
                }
            }
            Pick::Slot(i) => {
                if i >= room || weapons.is_empty() {
                    return None;
                }
                let weapon = design.armed().nth(i);
                Tile {
                    on: i == bench.slot,
                    key: ["1", "2", "3", "4", "5", "6"][i],
                    name: weapon.map_or("Empty", |w| w.def().name).into(),
                    side: (
                        weapon.map_or(String::new(), |w| format!("{:.1}{unit}", w.def().mass)),
                        FAINT,
                    ),
                    ..default()
                }
            }
            Pick::Weapon(i) => {
                let w = weapons.get(i)?.def();
                let range = if w.range > 0.0 {
                    format!("{}   ", far(w.range))
                } else {
                    String::new()
                };
                let row = if i < 10 { &TOP } else { &MIDDLE };
                Tile {
                    name: w.name.into(),
                    note: (format!("{range}{:.1}{unit}", w.mass), FAINT),
                    ..keyed(row, i % 10)
                }
            }
            Pick::Module(i) => {
                let module = modules(bench.hull).nth(i)?;
                Tile {
                    on: design.equipped().any(|m| m == module),
                    name: module.name().into(),
                    note: (format!("{:.0} t", module.mass()), FAINT),
                    ..keyed(&LOW, i)
                }
            }
            Pick::Remove => Tile {
                off: design.armed().count() == 0,
                key: "~",
                ..default()
            },
            Pick::Earlier => Tile {
                off: bench.slot == 0 || bench.slot >= design.armed().count(),
                key: "~",
                shift: true,
                ..default()
            },
            Pick::Turn(_) | Pick::View => Tile {
                face: (pick == Pick::View).then_some(ui::Face {
                    back: DARK,
                    edge: DARK,
                }),
                ..default()
            },
            Pick::Name => Tile {
                on: bench.typing,
                ..default()
            },
            Pick::Save => Tile {
                off: !said.1,
                key: "Space",
                ..default()
            },
            Pick::Cancel => Tile {
                key: "Esc",
                ..default()
            },
            Pick::Forget => {
                bench.instead?;
                Tile::default()
            }
        })
    };
    ui::dress(&mut parts, |p| matches!(p, Press::Design(_)), look);

    let large = &gallery.large;
    if stage.image != large.image {
        stage.image = large.image.clone();
    }
    let size = Size::Large.pixels().as_vec2();
    let places = apart(&large.spots, size);
    for (tag, id) in &tags {
        let (Some(at), Ok(mut node)) = (places.get(tag.0), parts.node(id)) else {
            continue;
        };
        if (node.left, node.top) != (px(at.x), px(at.y)) {
            (node.left, node.top) = (px(at.x), px(at.y));
        }
    }

    let cost = five(&panel::today(&def.cost, &state.nation));
    let stock = panel::have(side);
    let fast = (def.speed / design.chassis.def().speed).min(1.0);
    let heavy = load(&design);
    for (what, mut text, mut color) in &mut words {
        let (line, shade) = match *what {
            Words::Name => (
                match (bench.typing, bench.name.is_empty()) {
                    (true, _) => format!("{}_", bench.name),
                    _ => bench.name(),
                },
                TEXT,
            ),
            Words::Slots if weapons.is_empty() => ("Carries no weapons".into(), TEXT),
            Words::Slots => {
                let what = if category == Category::Naval {
                    "Turrets"
                } else {
                    "Weapon slots"
                };
                (format!("{what}  {} / {room}", design.armed().count()), TEXT)
            }
            Words::Places if extras == 0 => ("No place for equipment".into(), TEXT),
            Words::Places => {
                let line = format!("Equipment  {} / {extras}", design.equipped().count());
                (line, TEXT)
            }
            Words::Place(i) => match design.equipped().nth(i) {
                Some(module) => (module.name().into(), LIVELY),
                None if i < extras => ("Empty".into(), FAINT),
                None => default(),
            },
            Words::Facts => {
                let mut line = format!("Health {}", def.health);
                for (there, words) in [
                    (def.seats > 0, format!("Seats {}", def.seats)),
                    (def.carries > 0, format!("Carries {}", def.carries)),
                    (def.hits != 0, format!("Hits {}", hits(&def))),
                    (true, format!("Sight {}", far(def.vision))),
                    (def.radar > 0.0, format!("Radar {}", far(def.radar))),
                    (true, format!("Built in {:.0} s", def.build)),
                ] {
                    if there {
                        line += "     ";
                        line += &words;
                    }
                }
                (line, TEXT)
            }
            Words::Weight => {
                let most = design.chassis.def().class.load();
                let shade = if heavy > 1.0 { AMBER } else { TEXT };
                (
                    format!("Weight  {:.1} / {most:.0}{unit}", design.mass()),
                    shade,
                )
            }
            Words::Speed => (format!("Speed  {:.0} km/h", def.speed * 3.6), TEXT),
            Words::Cost(i) => {
                let shade = match cost[i] {
                    0 => DIM,
                    n if n > stock[i] => WARM,
                    _ => TEXT,
                };
                (cost[i].to_string(), shade)
            }
            Words::Verdict => (said.0.clone(), said.2),
        };
        put(&mut text, line);
        color.set_if_neq(TextColor(shade));
    }
    for (bar, mut node, mut color) in &mut bars {
        let (share, shade) = match bar {
            Bar::Weight if heavy > 1.0 => (1.0, AMBER),
            Bar::Weight => (heavy, LIVELY),
            Bar::Speed if fast < 0.75 => (fast, AMBER),
            Bar::Speed => (fast, LIVELY),
        };
        let wide = percent((share * 100.0).round());
        if node.width != wide {
            node.width = wide;
        }
        color.set_if_neq(BackgroundColor(shade));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapons_go_into_slots_one_after_the_other() {
        let mut bench = Bench::default();
        bench.begin(Category::TacticalAir);
        let hull = |chassis: Chassis| {
            let rows = Category::TacticalAir.rows();
            Pick::Hull(rows.iter().position(|c| *c == chassis).unwrap())
        };
        bench.pick(hull(Chassis::Jet));
        let list = designs::weapons(Chassis::Jet);
        (0..4).for_each(|i| bench.pick(Pick::Weapon(i)));
        assert!(bench.design().armed().eq(list[..4].iter().copied()));
        // The last slot stays marked, and gets another one.
        bench.pick(Pick::Weapon(5));
        let last = |b: &Bench| b.design().armed().last();
        assert_eq!(last(&bench), Some(list[5]));
        bench.pick(Pick::Earlier);
        assert_eq!(bench.design().weapons[2], list[5]);
        // Another hull has room for the first ones only, and nothing is lost on the way back.
        bench.pick(hull(Chassis::LightFighter));
        assert!(bench.design().armed().eq(list[..2].iter().copied()));
        bench.pick(hull(Chassis::Jet));
        assert_eq!(bench.design().armed().count(), 4);
        bench.pick(Pick::Slot(0));
        bench.pick(Pick::Remove);
        assert_eq!(bench.design().weapons[0], list[1]);
        assert_eq!(bench.design().armed().count(), 3);
    }

    #[test]
    fn numbers_do_not_cover_each_other() {
        let size = Size::Large.pixels().as_vec2();
        let places = apart(&[Vec2::splat(0.5); SLOTS], size);
        for (i, a) in places.iter().enumerate() {
            let far = |b: &Vec2| (*a - *b).abs().max_element() >= 26.0;
            assert!(places[..i].iter().all(far));
        }
    }

    #[test]
    fn equipment_makes_room_for_what_is_chosen_last() {
        let mut bench = Bench::default();
        bench.begin(Category::TacticalAir);
        bench.hull = Chassis::Jet;
        let all: Vec<Module> = modules(Chassis::Jet).collect();
        (0..3).for_each(|i| bench.pick(Pick::Module(i)));
        let has = |b: &Bench, m: Module| b.design().equipped().any(|e| e == m);
        assert!(has(&bench, all[2]) && bench.design().equipped().count() == 2);
        bench.pick(Pick::Module(2));
        assert!(!has(&bench, all[2]));
    }
}
