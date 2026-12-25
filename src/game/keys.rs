//! All keys in one table (`Hotkeys.cs`): what is pressed, the buttons for the selection and the help (F1) are
//! made from it.

use super::overlays::Layer;
use super::select::Pointer;
use super::ui::{self, FAINT, LIVELY, Press, TEXT, Tap, Taps, Wall, text};
use bevy::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Order {
    Attack,
    Move,
    Stop,
    Hold,
    Patrol,
    Follow,
    Work,
    Rally,
    // From here on only for units that can do it: their buttons do not show otherwise.
    Board,
    Unload,
    Dive,
    Home,
    Altitude,
    Together,
    Front,
    Ferry,
    Plan,
    Stance,
    Ammo,
    Shell,
    LayMines,
    ClearMines,
    Launch,
}

impl Order {
    pub fn is_special(self) -> bool {
        self as u8 > Order::Rally as u8
    }

    /// A line is drawn for it.
    pub fn is_line(self) -> bool {
        matches!(self, Order::Front | Order::Plan)
    }

    /// The next click or drag on the land says where weapons are to be used.
    pub fn is_drawn(self) -> bool {
        self as u8 >= Order::Shell as u8
    }
}

pub struct Key {
    pub order: Order,
    pub code: KeyCode,
    /// Together with Ctrl.
    pub control: bool,
    pub key: &'static str,
    /// On the button, and more about it.
    pub name: &'static str,
    pub tip: &'static str,
}

const fn key(
    order: Order,
    code: KeyCode,
    key: &'static str,
    name: &'static str,
    tip: &'static str,
) -> Key {
    Key {
        order,
        code,
        control: false,
        key,
        name,
        tip,
    }
}

const fn control(key: Key) -> Key {
    Key {
        control: true,
        ..key
    }
}

/// Orders for what is selected.
pub const ORDERS: &[Key] = &[
    key(
        Order::Attack,
        KeyCode::KeyQ,
        "Q",
        "Attack",
        "Go somewhere and fight whoever is on the way",
    ),
    key(
        Order::Move,
        KeyCode::KeyE,
        "E",
        "Move",
        "Go somewhere without stopping to fight",
    ),
    key(
        Order::Stop,
        KeyCode::KeyX,
        "X",
        "Stop",
        "Forget all orders and stay",
    ),
    key(
        Order::Hold,
        KeyCode::KeyC,
        "C",
        "Hold",
        "Stay here: shoot, but follow nobody",
    ),
    key(
        Order::Patrol,
        KeyCode::KeyZ,
        "Z",
        "Patrol",
        "Go to a place and back, again and again, and fight on the way; Shift adds places",
    ),
    key(
        Order::Follow,
        KeyCode::KeyV,
        "V",
        "Guard",
        "Stay with the own unit that is clicked, and fight whoever comes near",
    ),
    key(
        Order::Work,
        KeyCode::KeyG,
        "G",
        "Work",
        "Workers and trucks look for something to do",
    ),
    key(
        Order::Rally,
        KeyCode::KeyR,
        "R",
        "Rally",
        "Where new units go: of the selected factory, or of all",
    ),
    key(
        Order::Board,
        KeyCode::KeyO,
        "O",
        "Get in",
        "Into the nearest own ship or vehicle with free seats",
    ),
    key(
        Order::Unload,
        KeyCode::KeyB,
        "B",
        "Unload",
        "Go to a place, or to the shore next to it, and let everybody out; from planes they jump",
    ),
    key(
        Order::Dive,
        KeyCode::KeyJ,
        "J",
        "Dive",
        "Submarines go under water, or come up",
    ),
    key(
        Order::Home,
        KeyCode::KeyH,
        "H",
        "Fly home",
        "Aircraft go back to their places and get ammunition",
    ),
    key(
        Order::Altitude,
        KeyCode::KeyL,
        "L",
        "Altitude",
        "Aircraft fly higher, and after the highest as low as they can",
    ),
    key(
        Order::Together,
        KeyCode::KeyT,
        "T",
        "As one",
        "The group goes as fast as its slowest and gets there together, or everybody as he can",
    ),
    control(key(
        Order::Front,
        KeyCode::KeyZ,
        "Ctrl Z",
        "Front",
        "Hold a line: drag it, or click its corners and end it with a right click",
    )),
    control(key(
        Order::Plan,
        KeyCode::KeyQ,
        "Ctrl Q",
        "Plan",
        "An operation: draw the way of this group in an attack of several: click where it gathers, the places it passes and the goal; a right click ends it. GO in the list on the left starts all",
    )),
    control(key(
        Order::Ferry,
        KeyCode::KeyT,
        "Ctrl T",
        "Ferry",
        "Click a place: free ships, trucks and helicopters take them there. Click an own factory with trucks or helicopters: they take what it makes to its rally point",
    )),
    key(
        Order::Stance,
        KeyCode::KeyF,
        "F",
        "Stance",
        "Next stance: fire at will, only return fire, no fire, ambush",
    ),
    key(
        Order::Ammo,
        KeyCode::KeyY,
        "Y",
        "Rounds",
        "Next kind of ammunition: smoke, cluster shells, high explosive ...",
    ),
    control(key(
        Order::Shell,
        KeyCode::KeyF,
        "Ctrl F",
        "Shell",
        "Fire at a place, seen or not; a drag shells a whole circle",
    )),
    control(key(
        Order::LayMines,
        KeyCode::KeyR,
        "Ctrl R",
        "Mines",
        "Sappers lay a row of mines: drag a line",
    )),
    control(key(
        Order::ClearMines,
        KeyCode::KeyK,
        "Ctrl K",
        "Clear",
        "Sappers take mines out, guns shoot at the known mine that is clicked",
    )),
    key(
        Order::Launch,
        KeyCode::KeyI,
        "I",
        "ICBM",
        "Launch at the place that is clicked, from the nearest silo or vehicle that is ready",
    ),
];

/// Everything else there is to know.
const OTHERS: [(&str, &[(&str, &str)]); 4] = [
    (
        "Selection",
        &[
            ("Left click, drag", "one unit, or all in a box"),
            ("Double click", "all of a kind in the picture"),
            ("Shift", "adds to the selection"),
            ("Ctrl+1 ... 0", "makes a group, Shift: adds to it"),
            ("the same with a factory", "its new units join the group"),
            ("1 ... 0", "selects a group, twice: shows it"),
            (".", "next worker without work"),
            (",", "next army unit without orders, Ctrl: all"),
            ("F2", "the whole army"),
            ("F3", "next factory"),
        ],
    ),
    (
        "Orders",
        &[
            ("Right click", "go there, attack, work, get in"),
            ("Right drag", "line up along the drawn front"),
            ("Shift + right click", "one place after the other"),
        ],
    ),
    (
        "Camera",
        &[
            ("W A S D, arrows", "moves"),
            ("Wheel", "nearer and farther"),
            ("Middle button", "turns and tilts"),
            ("Ctrl+F5 ... F8", "remembers a view, F5 ... F8 goes there"),
            ("Backspace", "to the last alert"),
            ("Home", "to the base"),
        ],
    ),
    (
        "Match",
        &[
            (
                "Tab",
                "production: a letter takes a unit, Z X C V order 1, 2, 5, 20",
            ),
            ("N, B", "there: a new unit of your own, or a change to one"),
            (
                "Shift+Z, Shift+X",
                "there: repeat all orders; this factory makes only one",
            ),
            ("Space", "construction: ~ 1 2 3 4 turn the page"),
            ("M", "market"),
            ("N", "research and regime"),
            ("U", "players: war, peace, alliances, gifts"),
            ("K", "launch pads and satellites"),
            ("P, Pause", "stops and goes on"),
            ("+  -", "speed"),
            ("F1, Ctrl+F1", "this help, numbers about the program"),
            ("Esc", "cancels, or opens the menu"),
        ],
    ),
];

/// Keys that stand for a button.
pub fn read(keys: Res<ButtonInput<KeyCode>>, pointer: Res<Pointer>, mut taps: ResMut<Taps>) {
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    if pointer.grid.is_some() {
        return;
    }
    let pressed = |k: &&Key| k.control == control && keys.just_pressed(k.code);
    for key in ORDERS.iter().filter(pressed) {
        taps.list.push(Tap {
            press: Press::Order(key.order),
            right: false,
        });
    }
}

#[derive(Component)]
pub struct Help;

/// F1 shows and hides the table.
pub fn help(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    shown: Query<Entity, With<Help>>,
) {
    let close = keys.just_pressed(KeyCode::Escape);
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let toggle = !control && keys.any_just_pressed([KeyCode::F1, KeyCode::F12]);
    if let Ok(old) = shown.single() {
        if close || toggle {
            commands.entity(old).despawn();
        }
        return;
    }
    if !toggle {
        return;
    }
    let whole = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    let shade = BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55));
    let column = || Node {
        flex_direction: FlexDirection::Column,
        margin: UiRect::all(px(14)),
        ..default()
    };
    let line = |list: &mut ChildSpawnerCommands, key: &str, what: &str| {
        list.spawn(Node {
            margin: UiRect::vertical(px(2)),
            ..default()
        })
        .with_children(|line| {
            line.spawn((
                Node {
                    width: px(170),
                    ..default()
                },
                text(key, 14.0, LIVELY),
            ));
            line.spawn(text(what, 14.0, TEXT));
        });
    };
    commands
        .spawn((Help, whole, shade, Wall, GlobalZIndex(60)))
        .with_children(|all| {
            all.spawn(ui::sheet()).with_children(|sheet| {
                sheet.spawn(Node::default()).with_children(|columns| {
                    columns.spawn(column()).with_children(|list| {
                        list.spawn(text("Orders for the selection", 17.0, FAINT));
                        for key in ORDERS {
                            line(list, key.key, key.tip);
                        }
                        let (name, keys) = OTHERS[1];
                        list.spawn(text(name, 17.0, FAINT));
                        keys.iter().for_each(|(key, what)| line(list, key, what));
                    });
                    columns.spawn(column()).with_children(|list| {
                        for i in [0, 2, 3] {
                            let (name, keys) = OTHERS[i];
                            list.spawn(text(name, 17.0, FAINT));
                            keys.iter().for_each(|(key, what)| line(list, key, what));
                        }
                        list.spawn(text("Over the picture", 17.0, FAINT));
                        for [key, _, what] in Layer::ALL.map(Layer::words) {
                            line(list, key, what);
                        }
                    });
                });
            });
        });
}
