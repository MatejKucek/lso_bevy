//! Switches for what is laid over the picture (`StrategicOverlayBarController.cs`): a row of buttons at the lower
//! right and their keys. `render/overlays.rs` draws it.

use super::bar::Orders;
use super::minimap::MARGIN;
use super::ui::{Button, FAINT, Press, TEXT, Taps, Tip, button, card, text};
use crate::sim::runner::Runner;
use bevy::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Ranges,
    Sensors,
    Danger,
    Supply,
    Front,
}

impl Layer {
    pub const ALL: [Layer; 5] = [
        Layer::Ranges,
        Layer::Sensors,
        Layer::Danger,
        Layer::Supply,
        Layer::Front,
    ];

    fn code(self) -> KeyCode {
        match self {
            Layer::Ranges => KeyCode::F4,
            Layer::Sensors => KeyCode::F9,
            Layer::Danger => KeyCode::F10,
            Layer::Supply => KeyCode::F11,
            Layer::Front => KeyCode::Backquote,
        }
    }

    /// Key, name, and what it shows.
    pub fn words(self) -> [&'static str; 3] {
        match self {
            Layer::Ranges => [
                "F4",
                "Ranges",
                "How far weapons and radar of the selection reach",
            ],
            Layer::Sensors => [
                "F9",
                "Sight",
                "What the own side sees, and finds with radar and sonar",
            ],
            Layer::Danger => [
                "F10",
                "Danger",
                "Where known enemy weapons reach, pink those against aircraft",
            ],
            Layer::Supply => ["F11", "Supply", "Who carries which goods where"],
            Layer::Front => ["`", "Front", "Where own land and troops meet the enemy's"],
        }
    }
}

/// Bits of the layers that are on.
#[derive(Resource, Clone, Copy)]
pub struct Layers(u8);

impl Default for Layers {
    /// As in the original one always sees how far the selection shoots.
    fn default() -> Self {
        Self(1 << Layer::Ranges as u8)
    }
}

impl Layers {
    pub fn has(self, layer: Layer) -> bool {
        self.0 >> layer as u8 & 1 != 0
    }

    pub fn flip(&mut self, layer: Layer) {
        self.0 ^= 1 << layer as u8;
    }
}

#[derive(Component)]
pub struct Switches;

pub fn setup(mut commands: Commands) {
    let node = Node {
        position_type: PositionType::Absolute,
        right: px(MARGIN - 2.0),
        bottom: px(MARGIN - 4.0),
        ..default()
    };
    commands.spawn((Switches, node)).with_children(|row| {
        for layer in Layer::ALL {
            let [key, name, tip] = layer.words();
            row.spawn((
                button(Press::Layer(layer)),
                Node {
                    padding: UiRect::axes(px(6), px(3)),
                    ..card(79.0, 24.0)
                },
                Tip(format!("{key}  {name}: {tip}").into()),
            ))
            .with_children(|cell| {
                cell.spawn(text(name, 12.0, TEXT));
                cell.spawn(text(key, 11.0, FAINT));
            });
        }
    });
}

pub fn press(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    runner: Res<Runner>,
    mut layers: ResMut<Layers>,
    orders: Single<(&ComputedNode, &Node), With<Orders>>,
    mut row: Single<&mut Node, (With<Switches>, Without<Orders>)>,
    mut buttons: Query<&mut Button>,
) {
    for layer in Layer::ALL {
        if keys.just_pressed(layer.code()) || taps.has(Press::Layer(layer)) {
            layers.flip(layer);
        }
    }
    runner.show_supply(layers.has(Layer::Supply));
    // They lie on top of the orders, if there are any.
    let (size, node) = *orders;
    let high = match node.display {
        Display::None => 0.0,
        _ => size.size().y * size.inverse_scale_factor() + 4.0,
    };
    let bottom = px((MARGIN - 4.0 + high).round());
    if row.bottom != bottom {
        row.bottom = bottom;
    }
    for mut button in &mut buttons {
        if let Press::Layer(layer) = button.press
            && button.on != layers.has(layer)
        {
            button.on = layers.has(layer);
        }
    }
}
