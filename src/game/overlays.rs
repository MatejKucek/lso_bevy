//! Switches for what is laid over the picture (`StrategicOverlayBarController.cs`): a row of buttons above
//! the map and their keys. `render/overlays.rs` draws it.

use super::menu::Choice;
use super::minimap;
use super::paint::Paint;
use super::select::Pointer;
use super::ui::{
    Button, FAINT, Icon, Press, TEXT, Taps, Tip, bold, button, cell, icon, key_size, one_line,
    plate, row,
};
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
            Layer::Front => ["~", "Front", "Where own land and troops meet the enemy's"],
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

fn sign(layer: Layer) -> Icon {
    match layer {
        Layer::Ranges => Icon::Ranges,
        Layer::Sensors => Icon::Guard,
        Layer::Danger => Icon::Danger,
        Layer::Supply => Icon::Supply,
        Layer::Front => Icon::Front,
    }
}

pub fn setup(mut commands: Commands) {
    // Above the row of layers: whose colours everything has.
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(0),
        bottom: px(minimap::PLATE + 45.0),
        padding: UiRect::all(px(4)),
        ..row(0.0)
    };
    commands.spawn(plate(node)).with_children(|row| {
        let node = Node {
            justify_content: JustifyContent::Center,
            ..cell(130.0, 24.0)
        };
        let tip = Tip("Show everybody in the colour of his team, or in his own".into());
        row.spawn((button(Press::Menu(Choice::View)), node, tip))
            .with_child((bold("Team colours", 12.0, TEXT), one_line()));
    });
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(0),
        bottom: px(minimap::PLATE + 3.0),
        width: px(minimap::PLATE),
        height: px(40),
        padding: UiRect::all(px(4)),
        justify_content: JustifyContent::SpaceBetween,
        ..row(0.0)
    };
    commands.spawn(plate(node)).with_children(|row| {
        for layer in Layer::ALL {
            let [key, name, tip] = layer.words();
            let node = Node {
                justify_content: JustifyContent::Center,
                column_gap: px(2),
                ..cell(40.0, 32.0)
            };
            let tip = Tip(format!("{key}  {name}: {tip}").into());
            row.spawn((button(Press::Layer(layer)), node, tip))
                .with_children(|cell| {
                    cell.spawn(icon(sign(layer), 16.0, TEXT));
                    cell.spawn((bold(key, key_size(key, 12.0), FAINT), one_line()));
                });
        }
    });
}

pub fn press(
    keys: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    runner: Res<Runner>,
    pointer: Res<Pointer>,
    mut layers: ResMut<Layers>,
    mut buttons: Query<&mut Button>,
    paint: Res<Paint>,
) {
    for layer in Layer::ALL {
        // An open panel has this key for its first page.
        let taken = layer == Layer::Front && pointer.grid.is_some();
        if keys.just_pressed(layer.code()) && !taken || taps.has(Press::Layer(layer)) {
            layers.flip(layer);
        }
    }
    runner.show_supply(layers.has(Layer::Supply));
    for mut button in &mut buttons {
        if button.press == Press::Menu(Choice::View) && button.on != paint.by_team {
            button.on = paint.by_team;
        }
        if let Press::Layer(layer) = button.press
            && button.on != layers.has(layer)
        {
            button.on = layers.has(layer);
        }
    }
}
