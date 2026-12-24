//! Buttons, cards and texts that everything on the screen is made of.

use super::designer::Pick;
use super::keys::Order;
use super::menu::Choice;
use super::nation;
use super::operations::Deed;
use super::orbital;
use super::overlays::Layer;
use crate::sim::units::UnitKind;
use bevy::prelude::*;
use bevy::ui::{ComputedStackIndex, UiGlobalTransform};
use bevy::window::PrimaryWindow;
use std::borrow::Cow;

pub const CARD: Color = Color::srgba(0.06, 0.08, 0.10, 0.88);
pub const HOVERED: Color = Color::srgba(0.16, 0.22, 0.27, 0.95);
pub const ON: Color = Color::srgba(0.10, 0.34, 0.20, 0.95);
pub const SHEET: Color = Color::srgba(0.02, 0.03, 0.04, 0.72);
pub const TEXT: Color = Color::srgb(0.92, 0.95, 0.96);
pub const FAINT: Color = Color::srgb(0.66, 0.72, 0.76);
pub const DIM: Color = Color::srgb(0.38, 0.42, 0.45);
pub const WARM: Color = Color::srgb(1.0, 0.45, 0.36);
pub const LIVELY: Color = Color::srgb(0.55, 0.95, 0.65);

/// What a button stands for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Order(Order),
    Group(usize),
    Kind(UnitKind),
    Alert(usize),
    Menu(Choice),
    Layer(Layer),
    Design(Pick),
    Operation(usize, Deed),
    NewOperation,
    Nation(nation::Act),
    Orbital(orbital::Act),
}

#[derive(Component, Clone, Copy)]
pub struct Button {
    pub press: Press,
    pub on: bool,
    pub off: bool,
}

/// Words that show while the mouse is on a button.
#[derive(Component)]
pub struct Tip(pub Cow<'static, str>);

/// Keeps clicks from what lies behind.
#[derive(Component)]
pub struct Wall;

#[derive(Clone, Copy)]
pub struct Tap {
    pub press: Press,
    /// With the right button.
    pub right: bool,
}

/// Buttons pressed in this frame, and whether the mouse is on any of them or on a wall.
#[derive(Resource, Default)]
pub struct Taps {
    pub list: Vec<Tap>,
    pub over: bool,
}

impl Taps {
    pub fn has(&self, press: Press) -> bool {
        self.list.iter().any(|t| t.press == press)
    }
}

/// The words of the button under the mouse.
#[derive(Component)]
pub struct Words;

/// Finds the button under the mouse, the topmost if there are several.
pub fn touch(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    scale: Res<UiScale>,
    mut taps: ResMut<Taps>,
    mut nodes: Query<
        (
            Entity,
            &ComputedNode,
            &ComputedStackIndex,
            &UiGlobalTransform,
            Option<(&Button, &mut BackgroundColor)>,
            Option<&Tip>,
        ),
        Or<(With<Button>, With<Wall>)>,
    >,
    mut words: Query<(&mut Node, &mut Text), With<Words>>,
) {
    taps.list.clear();
    taps.over = false;
    let at = window.as_ref().and_then(|w| w.physical_cursor_position());
    let mut top: Option<(u32, Entity)> = None;
    if let Some(at) = at {
        for (id, node, stack, place, ..) in &nodes {
            // Nodes that are not displayed have no size and are never hit.
            if node.size().min_element() > 0.0
                && node.contains_point(*place, at)
                && top.is_none_or(|t| t.0 < stack.0)
            {
                top = Some((stack.0, id));
            }
        }
    }
    taps.over = top.is_some();
    let mut tip = None;
    for (id, .., button, words) in &mut nodes {
        let over = top.is_some_and(|t| t.1 == id);
        if over {
            tip = words;
        }
        let Some((button, mut color)) = button else {
            continue;
        };
        if over && !button.off {
            for (key, right) in [(MouseButton::Left, false), (MouseButton::Right, true)] {
                if mouse.just_pressed(key) {
                    taps.list.push(Tap {
                        press: button.press,
                        right,
                    });
                }
            }
        }
        let shade = match (button.on, over && !button.off) {
            (true, _) => ON,
            (_, true) => HOVERED,
            _ => CARD,
        };
        color.set_if_neq(BackgroundColor(shade));
    }
    let Ok((mut node, mut text)) = words.single_mut() else {
        commands.spawn((
            Words,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                max_width: px(360),
                padding: UiRect::axes(px(8), px(5)),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.01, 0.015, 0.02, 0.96)),
            GlobalZIndex(100),
            text("", 13.0, TEXT),
        ));
        return;
    };
    let display = if tip.is_some() {
        Display::Flex
    } else {
        Display::None
    };
    if node.display != display {
        node.display = display;
    }
    if let (Some(tip), Some(window)) = (tip, window)
        && let Some(at) = window.cursor_position()
    {
        if text.0 != tip.0 {
            text.0 = tip.0.to_string();
        }
        // Towards the middle of the picture, so that it is never cut off.
        let (at, size) = (at / scale.0, window.size() / scale.0);
        let right = at.x > size.x * 0.6;
        node.left = if right { Val::Auto } else { px(at.x + 14.0) };
        node.right = if right {
            px(size.x - at.x + 14.0)
        } else {
            Val::Auto
        };
        let low = at.y > size.y * 0.5;
        node.top = if low { Val::Auto } else { px(at.y + 14.0) };
        node.bottom = if low {
            px(size.y - at.y + 14.0)
        } else {
            Val::Auto
        };
    }
}

pub fn text(words: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(words),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

/// Shows something or hides it.
pub fn view(node: &mut Mut<Node>, on: bool) {
    let display = if on { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

/// A box of this size with room for a line or two; `Val::Auto` where 0 is given.
pub fn card(width: f32, height: f32) -> Node {
    let size = |v: f32| if v > 0.0 { px(v) } else { Val::Auto };
    Node {
        width: size(width),
        height: size(height),
        margin: UiRect::all(px(2)),
        padding: UiRect::axes(px(8), px(4)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween,
        border_radius: BorderRadius::all(px(4)),
        ..default()
    }
}

pub fn button(press: Press) -> impl Bundle {
    let button = Button {
        press,
        on: false,
        off: false,
    };
    (button, BackgroundColor(CARD))
}

/// A sheet other things lie on.
pub fn sheet() -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(6)),
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundColor(SHEET),
        Wall,
    )
}
