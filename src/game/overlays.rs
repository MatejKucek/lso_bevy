//! Switches for what is laid over the picture (`StrategicOverlayBarController.cs`): a row of buttons above
//! the map and their keys. `render/overlays.rs` draws it.

use super::menu::Choice;
use super::minimap;
use super::paint::Paint;
use super::select::Pointer;
use super::ui::{
    Button, FAINT, Icon, Press, SMALL, Skin, TEXT, Taps, Tip, bold, button, icon, key_size,
    one_line, plate, row, slab,
};
use super::{Battle, PLAYER};
use crate::sim::buildings::BuildingKind;
use crate::sim::nation::perks::Stat;
use crate::sim::riches::rate;
use crate::sim::runner::Runner;
use bevy::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Ranges,
    Sensors,
    Danger,
    Supply,
    Front,
    Oil,
    Ore,
}

impl Layer {
    pub const ALL: [Layer; 7] = [
        Layer::Ranges,
        Layer::Sensors,
        Layer::Danger,
        Layer::Supply,
        Layer::Front,
        Layer::Oil,
        Layer::Ore,
    ];

    fn code(self) -> KeyCode {
        match self {
            Layer::Ranges => KeyCode::F4,
            Layer::Sensors => KeyCode::F9,
            Layer::Danger => KeyCode::F10,
            Layer::Supply => KeyCode::F11,
            Layer::Front => KeyCode::Backquote,
            Layer::Oil => KeyCode::BracketLeft,
            Layer::Ore => KeyCode::BracketRight,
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
            Layer::Oil => [
                "[",
                "Oil",
                "Where to drill: yellow brings the most, violet little, grey nothing. The deeper the sea, the more",
            ],
            Layer::Ore => [
                "]",
                "Ore",
                "Where to dig: yellow is the richest ground, violet the poorest. Mountains hold the most",
            ],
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
        // Only one of these can be seen at a time.
        match layer {
            Layer::Oil => self.0 &= !(1 << Layer::Ore as u8),
            Layer::Ore => self.0 &= !(1 << Layer::Oil as u8),
            _ => {}
        }
    }
}

/// What the land is coloured by: what the thing in hand looks for, or else what is switched on.
pub fn sought(layers: Layers, pointer: &Pointer) -> Option<Layer> {
    if matches!(
        pointer.building,
        Some(BuildingKind::Refinery | BuildingKind::OilRig)
    ) {
        return Some(Layer::Oil);
    }
    if pointer.staking {
        return Some(Layer::Ore);
    }
    let mut both = [Layer::Oil, Layer::Ore].into_iter();
    both.find(|l| layers.has(*l))
}

/// What the ground under the mouse holds, if somebody wants to know.
pub fn find(battle: &Battle, layers: Layers, pointer: &Pointer) -> Option<String> {
    let (layer, at) = (sought(layers, pointer)?, pointer.ground?);
    let terrain = &*battle.terrain;
    if layer == Layer::Ore {
        let (at, radius) = pointer.pit().unwrap_or((at, 0.0));
        return Some(format!(
            "Ore: {:.1} times the usual",
            terrain.pit_ore(at, radius)
        ));
    }
    let wet = terrain.nature(at) < -0.6;
    let kind = match pointer.building {
        Some(kind) => kind,
        None if wet => BuildingKind::OilRig,
        None => BuildingKind::Refinery,
    };
    if !terrain.has_oil_for(kind, at) {
        return Some("Oil: none".into());
    }
    let own = battle.snapshot.nation.powers.of(PLAYER, Stat::Oil);
    let brings = rate(terrain, kind, at) * own;
    let who = kind.def().name.to_lowercase();
    Some(format!("Oil: {brings:.1} a second for a {who}"))
}

fn sign(layer: Layer) -> Icon {
    match layer {
        Layer::Ranges => Icon::Ranges,
        Layer::Sensors => Icon::Guard,
        Layer::Danger => Icon::Danger,
        Layer::Supply => Icon::Supply,
        Layer::Front => Icon::Front,
        Layer::Oil => Icon::Oil,
        Layer::Ore => Icon::Quarry,
    }
}

pub fn setup(mut commands: Commands) {
    // Above the row of layers: whose colours everything has.
    let node = Node {
        position_type: PositionType::Absolute,
        left: px(0),
        bottom: px(minimap::PLATE + 45.0),
        padding: UiRect::all(px(4)),
        column_gap: px(3),
        ..row(0.0)
    };
    commands.spawn(plate(node)).with_children(|row| {
        let node = slab(130.0, 26.0);
        let tip = Tip("Show everybody in the colour of his team, or in his own".into());
        row.spawn((button(Press::Menu(Choice::View)), Skin::Switch, node, tip))
            .with_child((bold("Team colours", SMALL, TEXT), one_line()));
        for layer in [Layer::Oil, Layer::Ore] {
            switch(row, layer, slab(36.0, 26.0));
        }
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
        for layer in &Layer::ALL[..5] {
            switch(row, *layer, slab(41.0, 32.0));
        }
    });
}

fn switch(row: &mut ChildSpawnerCommands, layer: Layer, node: Node) {
    let [key, name, tip] = layer.words();
    let node = Node {
        column_gap: px(2),
        ..node
    };
    let tip = Tip(format!("{key}  {name}: {tip}").into());
    row.spawn((button(Press::Layer(layer)), Skin::Switch, node, tip))
        .with_children(|cell| {
            cell.spawn(icon(sign(layer), 16.0, TEXT));
            cell.spawn((bold(key, key_size(key, SMALL), FAINT), one_line()));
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
