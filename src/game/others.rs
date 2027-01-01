//! What there is to say about people at other machines (`net`): whom the match waits for, or why it cannot go on.

use super::ui::{WARM, bold, plate};
use crate::sim::runner::Runner;
use bevy::prelude::*;

/// The plate with the words, and the words.
#[derive(Component)]
pub struct Sign;

#[derive(Component)]
pub struct Line;

pub fn setup(mut commands: Commands, runner: Res<Runner>) {
    if !runner.is_shared() {
        return;
    }
    let across = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: percent(18),
        justify_content: JustifyContent::Center,
        ..default()
    };
    let around = Node {
        padding: UiRect::axes(px(18), px(10)),
        ..default()
    };
    commands
        .spawn((
            across,
            Sign,
            Visibility::Hidden,
            GlobalZIndex(5),
            Pickable::IGNORE,
        ))
        .with_children(|all| {
            all.spawn(plate(around))
                .with_child((bold("", 18.0, WARM), Line));
        });
}

pub fn write(
    runner: Res<Runner>,
    mut sign: Query<&mut Visibility, With<Sign>>,
    mut line: Query<&mut Text, With<Line>>,
) {
    let (Ok(mut seen), Ok(mut line)) = (sign.single_mut(), line.single_mut()) else {
        return;
    };
    let word = runner.word();
    let new = if word.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    seen.set_if_neq(new);
    if !word.is_empty() && line.0 != word {
        line.0 = word;
    }
}
