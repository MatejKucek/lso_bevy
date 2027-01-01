//! Buttons, plates, icons and texts that everything on the screen is made of: olive metal with light edges, and
//! amber for what is chosen and for nothing else. Red is for what goes wrong. What can be pressed stands out of the
//! metal, and numbers to be read lie on dark ground. Texts have one of four sizes, `SMALL` to `HUGE`.

use super::designer::Pick;
use super::keys::Order;
use super::menu::Choice;
use super::nation;
use super::operations::Deed;
use super::orbital;
use super::overlays::Layer;
use super::panel;
use super::works;
use crate::render::models::folder;
use crate::sim::units::UnitKind;
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::ecs::entity::EntityHashSet;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::text::{FontWeight, FontWidth};
use bevy::ui::{ComputedStackIndex, UiGlobalTransform};
use bevy::window::PrimaryWindow;
use std::borrow::Cow;

const fn hex(rgb: u32) -> Color {
    const fn part(rgb: u32) -> f32 {
        (rgb & 255) as f32 / 255.0
    }
    Color::srgb(part(rgb >> 16), part(rgb >> 8), part(rgb))
}

/// Of a button: as it is, under the mouse, chosen, and when it cannot be pressed.
pub const ON: Color = hex(0xf2b632);
const EDGE: Color = hex(0x6b7550);
const EDGE_ON: Color = hex(0xffe3a0);
/// Behind numbers that must stand out from a plate.
pub const DARK: Color = hex(0x191d11);
pub const TEXT: Color = hex(0xece9d8);
pub const FAINT: Color = hex(0xbec1a6);
pub const DIM: Color = hex(0x8e957a);
/// Words on what is chosen.
const INK: Color = hex(0x1a1d10);
/// Bad news, good news, and what will be so later.
pub const WARM: Color = hex(0xff8e75);
pub const LIVELY: Color = hex(0x9bdb5c);
pub const AMBER: Color = hex(0xffc34d);
/// Keys and remarks; names; what is looked for first; and the clock and goods.
pub const SMALL: f32 = 13.0;
pub const PLAIN: f32 = 15.0;
pub const LARGE: f32 = 17.0;
pub const HUGE: f32 = 20.0;

/// Behind bad news.
pub const ALARM: Face = Face {
    back: hex(0x4a2017),
    edge: hex(0xb8553e),
};

/// Pictures all plates and buttons take theirs from. They are loaded once, when the program starts.
/// Plates of olive paint, steel and brass.
const PLATES: [Handle<Image>; 3] = [
    uuid_handle!("5f4f4b5c-27c5-4c0b-8a86-1f0c8a0d7e01"),
    uuid_handle!("5f4f4b5c-27c5-4c0b-8a86-1f0c8a0d7e05"),
    uuid_handle!("5f4f4b5c-27c5-4c0b-8a86-1f0c8a0d7e06"),
];
pub const ICONS: Handle<Image> = uuid_handle!("5f4f4b5c-27c5-4c0b-8a86-1f0c8a0d7e02");

/// Wear of the metal, see-through everywhere else; `tools/metal.js` makes them all. The one for buttons is calmer, since
/// there is something to read on all of it.
const WEAR: [Handle<Image>; 3] = [
    uuid_handle!("5f4f4b5c-27c5-4c0b-8a86-1f0c8a0d7e03"),
    uuid_handle!("5f4f4b5c-27c5-4c0b-8a86-1f0c8a0d7e07"),
    uuid_handle!("5f4f4b5c-27c5-4c0b-8a86-1f0c8a0d7e08"),
];
const SCRATCHES: Handle<Image> = uuid_handle!("5f4f4b5c-27c5-4c0b-8a86-1f0c8a0d7e04");

/// The shape of the buttons of a match, in all their states.
const KEYS: Handle<Image> = uuid_handle!("5f4f4b5c-27c5-4c0b-8a86-1f0c8a0d7e0c");
/// One of them in that picture, which has them twice as large as they are, and how much of it is edge.
const KEY_SIDE: f32 = 48.0;
const KEY_EDGE: f32 = 14.0;
/// Usual, under the mouse, chosen, and not to be pressed.
const STATES: u32 = 4;

/// Pictures in `hud/icons.png`, ten in a row.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Icon {
    Money,
    Men,
    Steel,
    Oil,
    Chips,
    Attack,
    Move,
    Stop,
    Hold,
    Patrol,
    Guard,
    Front,
    Plan,
    Stance,
    Rounds,
    Board,
    More,
    Research,
    Players,
    Orbit,
    Market,
    Stats,
    Menu,
    Pause,
    Minus,
    Plus,
    Warn,
    Check,
    Ranges,
    Danger,
    Supply,
    Quarry,
    Ground,
    Road,
    Wall,
    Left,
    Right,
    Unload,
    Dive,
    Home,
    Altitude,
    Together,
    Mine,
    Icbm,
    Repeat,
    Clear,
    Shift,
}

/// Where the round pictures of units and buildings begin.
const UNITS: usize = 60;
const BUILDINGS: usize = 80;
/// Icons that lie on such a disc as well, from `tools/discs.js`, and where those begin.
const DISCS: [Icon; 11] = [
    Icon::Chips,
    Icon::Attack,
    Icon::Icbm,
    Icon::Orbit,
    Icon::Road,
    Icon::Danger,
    Icon::Home,
    Icon::Wall,
    Icon::Quarry,
    Icon::Ground,
    Icon::Together,
];
const ON_DISCS: usize = 100;

/// A part of a picture.
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    pub image: Handle<Image>,
    pub part: Rect,
    /// White, and takes the colour of the words beside it.
    pub plain: bool,
}

impl Picture {
    pub fn cell(image: Handle<Image>, size: Vec2, column: usize, row: usize) -> Self {
        let at = size * Vec2::new(column as f32, row as f32);
        Self {
            image,
            part: Rect::from_corners(at, at + size),
            plain: false,
        }
    }

    fn round(number: usize) -> Self {
        Self::cell(ICONS, Vec2::splat(48.0), number % 10, number / 10)
    }

    /// The round picture of a kind of unit.
    pub fn unit(kind: UnitKind) -> Self {
        Self::round(UNITS + crate::render::icons::sign(kind).0 as usize)
    }

    pub fn building(number: usize) -> Self {
        Self::round(BUILDINGS + number)
    }

    /// An icon that looks like the picture of a building, if there is one.
    pub fn disc(icon: Icon) -> Self {
        let place = DISCS.iter().position(|i| *i == icon);
        place.map_or(icon.into(), |i| Self::round(ON_DISCS + i))
    }
}

impl From<Icon> for Picture {
    fn from(icon: Icon) -> Self {
        Self {
            plain: true,
            ..Self::round(icon as usize)
        }
    }
}

/// What a button stands for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Order(Order),
    /// The other orders there are.
    More,
    Group(usize),
    Kind(UnitKind),
    Alert(usize),
    /// The next worker without work.
    Idle,
    Menu(Choice),
    Layer(Layer),
    Panel(panel::Act),
    Design(Pick),
    Operation(usize, Deed),
    NewOperation,
    /// Opens and closes the market.
    Market,
    /// On the sheets of the market and of a building.
    Works(works::Press),
    Nation(nation::Act),
    Orbital(orbital::Act),
}

#[derive(Component, Clone, Copy)]
pub struct Button {
    pub press: Press,
    pub on: bool,
    pub off: bool,
}

/// The shape of a button of the match, from `tools/buttons.js`; the others are flat. All look the same until they are
/// chosen.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Skin {
    /// Is all amber while it is chosen: what the next click or key is for.
    Key,
    /// Only has a lamp along its edge while it is on: pages, panels and settings.
    Switch,
}

/// Dark ground for coloured words on a button that may be bright. It goes when there is nothing on it.
#[derive(Component)]
pub struct Tag;

pub fn tag() -> impl Bundle {
    let node = Node {
        height: px(18),
        padding: UiRect::axes(px(4), px(0)),
        flex_shrink: 0.0,
        border_radius: BorderRadius::all(px(2)),
        ..row(2.0)
    };
    (Tag, node, BackgroundColor(DARK))
}

pub fn hide_tags(
    mut tags: Query<(&Children, &mut Node), With<Tag>>,
    words: Query<&Text>,
    icons: Query<&Node, (With<ImageNode>, Without<Tag>)>,
) {
    for (children, mut node) in &mut tags {
        let shows = |id: Entity| match words.get(id) {
            Ok(text) => !text.is_empty(),
            Err(_) => icons.get(id).is_ok_and(|n| n.display != Display::None),
        };
        view(&mut node, children.iter().any(shows));
    }
}

/// What sheets are made of. Most are olive; research is steel, and the designer brass like a cartridge.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Metal {
    Olive,
    Steel,
    Brass,
}

/// Colours of one metal.
struct Alloy {
    /// Above and below.
    plate: (u32, u32),
    rim: (u32, u32),
    /// How much of the light a band across the middle throws back.
    sheen: f32,
    line: u32,
    face: Face,
    hovered: Color,
    off: Face,
}

impl Metal {
    const ALL: [Self; 3] = [Self::Olive, Self::Steel, Self::Brass];

    /// The metal a button lies on.
    fn under(press: Press) -> Self {
        match press {
            Press::Nation(nation::Act::Perk(_)) => Self::Steel,
            Press::Design(_) => Self::Brass,
            _ => Self::Olive,
        }
    }

    const fn alloy(self) -> Alloy {
        const fn face(back: u32, edge: u32) -> Face {
            Face {
                back: hex(back),
                edge: hex(edge),
            }
        }
        match self {
            Self::Olive => Alloy {
                plate: (0x2f3722, 0x262d1b),
                rim: (0x9aa779, 0x4c553a),
                sheen: 0.0,
                line: 0x0b0d07,
                face: face(0x353c27, 0x6b7550),
                hovered: hex(0x4a5436),
                off: face(0x262b1c, 0x3a422b),
            },
            Self::Steel => Alloy {
                plate: (0x484d50, 0x33383a),
                rim: (0xdde3e6, 0x767f84),
                sheen: 0.025,
                line: 0x0a0c0d,
                face: face(0x25292b, 0x7d878c),
                hovered: hex(0x3a4145),
                off: face(0x2c3133, 0x4a5154),
            },
            Self::Brass => Alloy {
                plate: (0x6b5a22, 0x4a3d14),
                rim: (0xffe89a, 0xa88a38),
                sheen: 0.075,
                line: 0x0f0a03,
                face: face(0x26210f, 0xa89044),
                hovered: hex(0x433a1b),
                off: face(0x302a16, 0x5f5228),
            },
        }
    }

    pub const fn face(self) -> Face {
        self.alloy().face
    }
}

/// Colours of a flat button that is not like the others, while it is neither chosen nor under the mouse.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
pub struct Face {
    pub back: Color,
    pub edge: Color,
}

impl Default for Face {
    fn default() -> Self {
        Metal::Olive.face()
    }
}

/// Words that show while the mouse is on a button.
#[derive(Component)]
pub struct Tip(pub Cow<'static, str>);

/// Keeps clicks from what lies behind.
#[derive(Component)]
pub struct Wall;

/// A white icon, which has the colour of words.
#[derive(Component)]
pub struct Inked;

/// The small plate a key is written on.
#[derive(Component)]
pub struct Cap;

/// The colour something on a button had before the button was chosen, and the one it got.
#[derive(Component, Clone, Copy)]
pub struct Was(Color, Color);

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
    /// The button under the mouse.
    pub under: Option<Press>,
}

impl Taps {
    pub fn has(&self, press: Press) -> bool {
        self.list.iter().any(|t| t.press == press)
    }
}

/// The words of the button under the mouse.
#[derive(Component)]
pub struct Words;

/// Corners of a plate are cut off by so much.
const CUT: f32 = 9.0;
const PLATE_SIDE: usize = 48;

/// A plate: a dark line, a light edge and the metal, with two corners cut off.
fn plate_picture(metal: Metal) -> Image {
    let alloy = metal.alloy();
    let side = PLATE_SIDE as f32;
    let rgb = |c: Color| c.to_srgba().to_vec3();
    let mix = |a: u32, b: u32, share: f32| rgb(hex(a)).lerp(rgb(hex(b)), share.clamp(0.0, 1.0));
    let texel = |i: usize| {
        let p = Vec2::new((i % PLATE_SIDE) as f32, (i / PLATE_SIDE) as f32) + 0.5;
        let far = side - p;
        let cut = |p: Vec2| (p.x + p.y - CUT) * std::f32::consts::FRAC_1_SQRT_2;
        let depth = p.min(far).min_element().min(cut(p)).min(cut(far));
        let high = p.y / side;
        let metal = mix(alloy.plate.0, alloy.plate.1, high);
        let band = (-((high - 0.42) / 0.1).powi(2)).exp() * alloy.sheen;
        let metal = metal * (1.0 + band / metal.max_element());
        let edge = mix(alloy.rim.0, alloy.rim.1, high * 2.0);
        let color = edge.lerp(metal, (depth - 2.5).clamp(0.0, 1.0));
        let color = rgb(hex(alloy.line)).lerp(color, (depth - 1.5).clamp(0.0, 1.0));
        let [r, g, b] = (color * 255.0).round().to_array().map(|v| v as u8);
        [r, g, b, ((depth + 0.5).clamp(0.0, 1.0) * 252.0) as u8]
    };
    Image::new(
        Extent3d {
            width: PLATE_SIDE as u32,
            height: PLATE_SIDE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        (0..PLATE_SIDE * PLATE_SIDE).flat_map(texel).collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Windows brings a narrow font along that is easy to read. It is not ours to give away, so it is read from where it
/// is; elsewhere texts have the font of Bevy.
const FONT: &str = "C:/Windows/Fonts/bahnschrift.ttf";

fn read(name: &str) -> Image {
    let path = format!("{}/hud/{name}.png", folder());
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let image = Image::from_buffer(
        &bytes,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    image.unwrap_or_else(|e| panic!("{path}: {e}"))
}

pub fn load(mut images: ResMut<Assets<Image>>, mut fonts: ResMut<Assets<Font>>) {
    if let Ok(bytes) = std::fs::read(FONT) {
        fonts
            .insert(AssetId::default(), Font::from_bytes(bytes))
            .ok();
    }
    images.insert(&ICONS, read("icons")).ok();
    for (metal, name) in Metal::ALL.into_iter().zip(["metal", "steel", "brass"]) {
        images.insert(&WEAR[metal as usize], read(name)).ok();
        images
            .insert(&PLATES[metal as usize], plate_picture(metal))
            .ok();
    }
    images.insert(&SCRATCHES, read("scratches")).ok();
    images.insert(&KEYS, read("key")).ok();
}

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
            Option<(
                &Button,
                &mut BackgroundColor,
                &mut BorderColor,
                Option<&Face>,
                Has<Skin>,
            )>,
            Option<&Tip>,
        ),
        Or<(With<Button>, With<Wall>)>,
    >,
    mut words: Query<(&mut Node, &mut Text), With<Words>>,
) {
    taps.list.clear();
    taps.under = None;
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
        let Some((button, mut color, mut border, face, skinned)) = button else {
            continue;
        };
        if over {
            taps.under = Some(button.press);
        }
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
        if skinned {
            color.set_if_neq(BackgroundColor(Color::NONE));
            border.set_if_neq(BorderColor::all(Color::NONE));
            continue;
        }
        let alloy = Metal::under(button.press).alloy();
        let face = face.copied().unwrap_or(alloy.face);
        let (back, edge) = match (button.on, button.off, over) {
            (true, ..) => (ON, EDGE_ON),
            (_, true, _) => (alloy.off.back, alloy.off.edge),
            (.., true) => (alloy.hovered, face.edge),
            _ => (face.back, face.edge),
        };
        color.set_if_neq(BackgroundColor(back));
        border.set_if_neq(BorderColor::all(edge));
    }
    let Ok((mut node, mut text)) = words.single_mut() else {
        commands.spawn((
            Words,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                max_width: px(360),
                padding: UiRect::axes(px(9), px(5)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(2)),
                ..default()
            },
            BackgroundColor(DARK),
            BorderColor::all(EDGE),
            GlobalZIndex(100),
            self::text("", PLAIN, TEXT),
        ));
        return;
    };
    view(&mut node, tip.is_some());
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

/// Words on a chosen button are dark, or amber if it is a switch, and those on one that cannot be pressed dim,
/// whatever colour they had. Those on a tag stay as they are.
pub fn ink(
    mut commands: Commands,
    buttons: Query<(&Button, &Children, Option<&Skin>)>,
    inside: Query<&Children, Without<Button>>,
    mut texts: Query<(&mut TextColor, Option<&mut Was>), Without<ImageNode>>,
    mut icons: Query<(&mut ImageNode, Option<&mut Was>), With<Inked>>,
    mut caps: Query<&mut BackgroundColor, (With<Cap>, Without<Button>)>,
    changed: Query<Entity, With<Was>>,
    tags: Query<(), With<Tag>>,
) {
    let mut inked = EntityHashSet::default();
    let mut rest = Vec::new();
    for (button, children, skin) in &buttons {
        let switch = skin == Some(&Skin::Switch);
        let shade = match (button.on, button.off) {
            (true, _) => Some(if switch { ON } else { INK }),
            (_, true) => Some(DIM),
            _ => None,
        };
        rest.extend(children);
        while let Some(id) = rest.pop() {
            if tags.contains(id) {
                continue;
            }
            if let Ok(mut cap) = caps.get_mut(id) {
                let back = if button.on && !switch {
                    hex(0xffd77a)
                } else {
                    DARK
                };
                cap.set_if_neq(BackgroundColor(back));
            }
            if let Ok(children) = inside.get(id) {
                rest.extend(children);
            }
            let Some(shade) = shade else {
                continue;
            };
            let mut paint = |now: Color, was: Option<Mut<Was>>| {
                inked.insert(id);
                if now == shade {
                    return false;
                }
                match was {
                    // It was inked before, if this is not a colour it has just been given.
                    Some(mut was) if now == was.1 => was.1 = shade,
                    Some(mut was) => *was = Was(now, shade),
                    None => {
                        commands.entity(id).insert(Was(now, shade));
                    }
                }
                true
            };
            if let Ok((mut color, was)) = texts.get_mut(id) {
                if paint(color.0, was) {
                    color.0 = shade;
                }
            } else if let Ok((mut icon, was)) = icons.get_mut(id)
                && paint(icon.color, was)
            {
                icon.color = shade;
            }
        }
    }
    for id in &changed {
        if inked.contains(&id) {
            continue;
        }
        // Whoever has given it another colour since then is right.
        if let Ok((mut color, Some(was))) = texts.get_mut(id) {
            if color.0 == was.1 {
                color.0 = was.0;
            }
        } else if let Ok((mut icon, Some(was))) = icons.get_mut(id)
            && icon.color == was.1
        {
            icon.color = was.0;
        }
        commands.entity(id).remove::<Was>();
    }
}

fn written(size: f32, weight: u16) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        weight: FontWeight(weight),
        width: FontWidth(0.8),
        ..default()
    }
}

pub fn text(words: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (Text::new(words), written(size, 550), TextColor(color))
}

/// Numbers and names that have to be seen first.
pub fn bold(words: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (Text::new(words), written(size, 700), TextColor(color))
}

/// Never broken into lines.
pub fn one_line() -> TextLayout {
    TextLayout::no_wrap()
}

pub fn picture(picture: impl Into<Picture>, width: f32, height: f32) -> impl Bundle {
    let picture = picture.into();
    (
        ImageNode {
            image: picture.image,
            rect: Some(picture.part),
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        Node {
            width: px(width),
            height: px(height),
            flex_shrink: 0.0,
            ..default()
        },
    )
}

/// An icon in the colour of words.
pub fn icon(icon: Icon, size: f32, color: Color) -> impl Bundle {
    let part = Picture::from(icon);
    (
        Inked,
        ImageNode {
            color,
            image: part.image,
            rect: Some(part.part),
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        Node {
            width: px(size),
            height: px(size),
            flex_shrink: 0.0,
            ..default()
        },
    )
}

/// Shows something or hides it.
pub fn view(node: &mut Mut<Node>, on: bool) {
    let display = if on { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

/// Writes only what is new, since every change is laid out again.
pub fn put(text: &mut Mut<Text>, words: impl AsRef<str> + Into<String>) {
    if text.0 != words.as_ref() {
        text.0 = words.into();
    }
}

/// A box of this size with room for a line or two; `Val::Auto` where 0 is given.
pub fn card(width: f32, height: f32) -> Node {
    let size = |v: f32| if v > 0.0 { px(v) } else { Val::Auto };
    Node {
        width: size(width),
        height: size(height),
        margin: UiRect::all(px(2)),
        padding: UiRect::axes(px(7), px(3)),
        border: UiRect::all(px(1)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween,
        border_radius: BorderRadius::all(px(2)),
        ..default()
    }
}

/// The same without room around it or within.
pub fn cell(width: f32, height: f32) -> Node {
    Node {
        margin: UiRect::ZERO,
        padding: UiRect::ZERO,
        flex_shrink: 0.0,
        ..card(width, height)
    }
}

/// A button with a skin, which brings its own edge.
pub fn slab(width: f32, height: f32) -> Node {
    Node {
        border: UiRect::ZERO,
        justify_content: JustifyContent::Center,
        ..cell(width, height)
    }
}

pub fn row(gap: f32) -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: px(gap),
        ..default()
    }
}

pub fn column(gap: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(gap),
        ..default()
    }
}

pub fn button(press: Press) -> impl Bundle {
    let button = Button {
        press,
        on: false,
        off: false,
    };
    let face = Metal::under(press).face();
    (
        button,
        BackgroundColor(face.back),
        BorderColor::all(face.edge),
    )
}

/// All of what it lies in but a margin; a picture on that node itself would leave its padding out.
fn whole(margin: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(margin),
        right: px(margin),
        top: px(margin),
        bottom: px(margin),
        ..default()
    }
}

/// Scratches on a button or a plate, and how much one sees of them.
#[derive(Component)]
pub struct Worn(f32);

/// Those of the sheets one looks at for a while, and those of the plates that are always there.
const ROUGH: f32 = 0.75;
const CALM: f32 = 0.22;

fn worn(image: Handle<Image>, share: f32) -> impl Bundle {
    let image = ImageNode {
        image,
        image_mode: NodeImageMode::Stretch,
        ..default()
    };
    (Worn(share), image)
}

/// The picture of a button with a skin.
#[derive(Component)]
pub struct Shape;

/// Puts the shape or scratches on new buttons, under all that is written on them.
pub fn scratch(
    mut commands: Commands,
    buttons: Query<(Entity, &Button, Has<Skin>), Added<Button>>,
) {
    for (id, button, skinned) in &buttons {
        // The window with the unit in it, the round places on the map of the first screen, and the news.
        if matches!(
            button.press,
            Press::Design(Pick::View)
                | Press::Menu(Choice::Place(_) | Choice::Channel(..))
                | Press::Alert(_)
        ) {
            continue;
        }
        let wear = if skinned {
            // It gets its picture as soon as its size is known.
            let image = ImageNode {
                image_mode: NodeImageMode::Stretch,
                ..default()
            };
            commands.spawn((Shape, image, whole(0.0))).id()
        } else {
            commands.spawn((worn(SCRATCHES, ROUGH), whole(0.0))).id()
        };
        commands.entity(id).insert_children(0, &[wear]);
    }
}

/// Each shows another piece of the metal, as large as it is itself, and a chosen button only a little of it.
pub fn cut(
    buttons: Query<&Button>,
    mut worn: Query<(Entity, &Worn, &ChildOf, &ComputedNode, &mut ImageNode)>,
) {
    for (id, share, parent, node, mut image) in &mut worn {
        if node.is_empty() {
            continue;
        }
        let side = if image.image == SCRATCHES {
            512.0
        } else {
            1024.0
        };
        let size = node.size() * node.inverse_scale_factor();
        let size = size * (side / size.max_element()).min(1.0);
        let chance = |salt: u32| {
            let mixed = (id.index_u32() ^ salt).wrapping_mul(0x9e37_79b1);
            (mixed >> 16) as f32 / 65536.0
        };
        let from = ((side - size) * Vec2::new(chance(0), chance(0x5bd1))).floor();
        let rect = Some(Rect::from_corners(from, from + size));
        let on = buttons.get(parent.parent()).is_ok_and(|b| b.on);
        let color = Color::WHITE.with_alpha(if on { 0.4 } else { share.0 });
        if image.rect != rect || image.color != color {
            image.rect = rect;
            image.color = color;
        }
    }
}

/// The pictures of all states of a button of this size, one below the other: corners keep their size, and what is
/// between them is stretched. Made here once, since the renderer would draw nine pieces for each button instead.
fn fitted(keys: &Image, skin: Skin, size: UVec2, corner: f32) -> Option<Image> {
    let texels = keys.data.as_ref()?;
    let across = keys.width() as usize;
    let linear: Vec<f32> = (0..=255u8)
        .map(|v| Color::srgb_u8(v, v, v).to_linear().red)
        .collect();
    // For each pixel the two texels it lies between, and how near it is to the second.
    let along = |length: u32| -> Vec<(usize, usize, f32)> {
        let length = length as f32;
        let corner = corner.min(length * 0.5);
        let place = |i: u32| {
            let at = i as f32 + 0.5;
            let from = if at < corner {
                at * KEY_EDGE / corner
            } else if at > length - corner {
                KEY_SIDE - (length - at) * KEY_EDGE / corner
            } else {
                let share = (at - corner) / (length - 2.0 * corner);
                KEY_EDGE + share * (KEY_SIDE - 2.0 * KEY_EDGE)
            };
            let from = (from - 0.5).clamp(0.0, KEY_SIDE - 1.0);
            let first = from as usize;
            (first, (first + 1).min(KEY_SIDE as usize - 1), from.fract())
        };
        (0..length as u32).map(place).collect()
    };
    let (columns, rows) = (along(size.x), along(size.y));
    let left = if skin == Skin::Switch {
        KEY_SIDE as usize
    } else {
        0
    };
    let texel = |x: usize, y: usize| {
        let at = (y * across + left + x) * 4;
        let [r, g, b, a] = [0, 1, 2, 3].map(|i| texels[at + i]);
        let [r, g, b] = [r, g, b].map(|v| linear[v as usize]);
        Vec4::new(r, g, b, f32::from(a))
    };
    let mut data = Vec::with_capacity((size.x * size.y * STATES * 4) as usize);
    for state in 0..STATES as usize {
        let top = state * KEY_SIDE as usize;
        for &(y, below, down) in &rows {
            for &(x, beside, right) in &columns {
                let upper = texel(x, top + y).lerp(texel(beside, top + y), right);
                let lower = texel(x, top + below).lerp(texel(beside, top + below), right);
                let mixed = upper.lerp(lower, down);
                let color = Color::linear_rgb(mixed.x, mixed.y, mixed.z).to_srgba();
                data.extend(color.to_u8_array_no_alpha());
                data.push(mixed.w.round() as u8);
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: size.x,
            height: size.y * STATES,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    Some(image)
}

/// The picture that fits the button, and the part of it that fits what the button is now.
pub fn skin(
    taps: Res<Taps>,
    buttons: Query<(&Button, &Skin)>,
    mut shapes: Query<(&ChildOf, &ComputedNode, &mut ImageNode), With<Shape>>,
    mut images: ResMut<Assets<Image>>,
    mut made: Local<HashMap<(UVec2, bool), Handle<Image>>>,
    mut scale: Local<f32>,
) {
    for (parent, node, mut image) in &mut shapes {
        let Ok((button, skin)) = buttons.get(parent.parent()) else {
            continue;
        };
        let size = node.size().round().as_uvec2();
        if size.min_element() == 0 {
            continue;
        }
        // Another size of the window: none of the pictures fits any more.
        if *scale != node.inverse_scale_factor() {
            *scale = node.inverse_scale_factor();
            made.clear();
        }
        let row = match (button.on, button.off) {
            (true, _) => 2.0,
            (_, true) => 3.0,
            _ if taps.under == Some(button.press) => 1.0,
            _ => 0.0,
        };
        let kind = (size, *skin == Skin::Switch);
        let picture = match made.get(&kind) {
            Some(picture) => picture.clone(),
            None => {
                let corner = KEY_EDGE * 0.5 / node.inverse_scale_factor();
                let new = images
                    .get(&KEYS)
                    .and_then(|keys| fitted(keys, *skin, size, corner));
                let Some(new) = new else {
                    continue;
                };
                let picture = images.add(new);
                made.insert(kind, picture.clone());
                picture
            }
        };
        let size = size.as_vec2();
        let from = Vec2::new(0.0, size.y * row);
        let rect = Some(Rect::from_corners(from, from + size));
        if image.rect != rect || image.image != picture {
            image.rect = rect;
            image.image = picture;
        }
    }
}

/// Dark ground for coloured words that would be hard to read on bright metal.
pub fn ground() -> impl Bundle {
    let node = Node {
        padding: UiRect::axes(px(7), px(2)),
        align_items: AlignItems::Center,
        column_gap: px(5),
        flex_shrink: 0.0,
        border_radius: BorderRadius::all(px(2)),
        ..default()
    };
    (node, BackgroundColor(DARK))
}

/// The metal other things lie on; the node comes with it.
pub fn plate(node: Node) -> impl Bundle {
    worn_plate(Metal::Olive, CALM, node)
}

pub fn plate_of(metal: Metal, node: Node) -> impl Bundle {
    worn_plate(metal, ROUGH, node)
}

fn worn_plate(metal: Metal, share: f32, node: Node) -> impl Bundle {
    let slicer = TextureSlicer {
        border: BorderRect::all(14.0),
        ..default()
    };
    let back = ImageNode {
        image: PLATES[metal as usize].clone(),
        image_mode: NodeImageMode::Sliced(slicer),
        ..default()
    };
    // Inside the edge, and rounded where the corners are cut off.
    let within = Node {
        border_radius: BorderRadius {
            top_left: px(8).into(),
            bottom_right: px(8).into(),
            ..default()
        },
        ..whole(3.0)
    };
    let wear = (worn(WEAR[metal as usize].clone(), share), within);
    (node, Wall, children![(back, whole(0.0)), wear])
}

/// A sheet other things lie on.
pub fn sheet() -> impl Bundle {
    plate(sheet_node())
}

pub fn sheet_of(metal: Metal) -> impl Bundle {
    plate_of(metal, sheet_node())
}

fn sheet_node() -> Node {
    Node {
        padding: UiRect::all(px(8)),
        ..column(0.0)
    }
}

/// What a button shows whose words change.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    /// The key, and the arrow that stands for Shift.
    Key,
    Shift,
    Name,
    /// At the right or below, in its own colour.
    Side,
    Note,
    /// A small icon beside the note.
    Mark,
    Picture,
    /// How far it is.
    Bar,
}

#[derive(Component, Clone, Copy)]
pub struct Part(pub Press, pub Role);

/// What a button looks like now.
#[derive(Clone, PartialEq, Debug)]
pub struct Tile {
    pub on: bool,
    pub off: bool,
    pub key: &'static str,
    pub shift: bool,
    pub name: String,
    pub side: (String, Color),
    pub note: (String, Color),
    pub mark: Option<Icon>,
    pub picture: Option<Picture>,
    pub bar: f32,
    pub face: Option<Face>,
}

impl Default for Tile {
    fn default() -> Self {
        Self {
            on: false,
            off: false,
            key: "",
            shift: false,
            name: String::new(),
            side: (String::new(), TEXT),
            note: (String::new(), TEXT),
            mark: None,
            picture: None,
            bar: 0.0,
            face: None,
        }
    }
}

/// The tilde is so flat that it looks like a minus unless it is larger than the letters, and a full stop is lost.
pub fn key_size(words: &str, usual: f32) -> f32 {
    if matches!(words, "~" | ".") {
        26.0
    } else {
        usual
    }
}

/// The small plate with the key of a button.
pub fn cap(parent: &mut ChildSpawnerCommands, press: Press) {
    let node = Node {
        height: px(18),
        min_width: px(18),
        padding: UiRect::axes(px(4), px(0)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        flex_shrink: 0.0,
        border_radius: BorderRadius::all(px(2)),
        ..default()
    };
    parent
        .spawn((Cap, node, BackgroundColor(DARK)))
        .with_children(|cap| {
            cap.spawn((Part(press, Role::Shift), icon(Icon::Shift, 12.0, FAINT)));
            cap.spawn((Part(press, Role::Key), bold("", SMALL, TEXT), one_line()));
        });
}

/// The same for a key that never changes.
pub fn key(parent: &mut ChildSpawnerCommands, words: &str) {
    let node = Node {
        height: px(18),
        min_width: px(18),
        padding: UiRect::axes(px(5), px(0)),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        border_radius: BorderRadius::all(px(2)),
        ..default()
    };
    parent
        .spawn((Cap, node, BackgroundColor(DARK)))
        .with_child((bold(words, key_size(words, SMALL), TEXT), one_line()));
}

/// Everything `dress` writes to.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Parts<'w, 's> {
    commands: Commands<'w, 's>,
    buttons: Query<
        'w,
        's,
        (
            Entity,
            &'static mut Button,
            &'static mut Node,
            Option<&'static Face>,
        ),
    >,
    texts: Query<
        'w,
        's,
        (
            &'static Part,
            &'static mut Text,
            &'static mut TextColor,
            &'static mut TextFont,
            Option<&'static Was>,
        ),
    >,
    images: Query<
        'w,
        's,
        (
            &'static Part,
            &'static mut ImageNode,
            &'static mut Node,
            Option<&'static Was>,
        ),
        Without<Button>,
    >,
    bars: Query<
        'w,
        's,
        (&'static Part, &'static mut Node),
        (Without<Button>, Without<ImageNode>, Without<Text>),
    >,
}

impl Parts<'_, '_> {
    /// Where a button is.
    pub fn node(
        &mut self,
        id: Entity,
    ) -> Result<Mut<'_, Node>, bevy::ecs::query::QueryEntityError> {
        self.buttons.get_mut(id).map(|b| b.2)
    }
}

/// Gives the buttons of `is` their looks; those without one are hidden.
pub fn dress(parts: &mut Parts, is: impl Fn(Press) -> bool, look: impl Fn(Press) -> Option<Tile>) {
    // Only of those that are shown, since every part looks for its own among them.
    let mut tiles: Vec<(Press, Tile)> = Vec::new();
    for (id, mut button, mut node, face) in &mut parts.buttons {
        if !is(button.press) {
            continue;
        }
        let tile = look(button.press);
        view(&mut node, tile.is_some());
        if let Some(tile) = tile {
            if (button.on, button.off) != (tile.on, tile.off) {
                (button.on, button.off) = (tile.on, tile.off);
            }
            if face != tile.face.as_ref() {
                match tile.face {
                    Some(face) => parts.commands.entity(id).insert(face),
                    None => parts.commands.entity(id).remove::<Face>(),
                };
            }
            tiles.push((button.press, tile));
        }
    }
    let find = |press: Press| {
        let mine = is(press).then(|| tiles.iter().find(|t| t.0 == press));
        mine.flatten().map(|t| &t.1)
    };
    // A colour that has been covered by ink stays so until the button is let go.
    let tint = |now: Color, was: Option<&Was>, to: Color| {
        (now != to && was.is_none_or(|w| w.0 != to || w.1 != now)).then_some(to)
    };
    for (part, mut text, mut color, mut font, was) in &mut parts.texts {
        let Some(tile) = find(part.0) else { continue };
        let (words, shade) = match part.1 {
            Role::Key => (tile.key, TEXT),
            Role::Name => (tile.name.as_str(), TEXT),
            Role::Side => (tile.side.0.as_str(), tile.side.1),
            Role::Note => (tile.note.0.as_str(), tile.note.1),
            _ => continue,
        };
        put(&mut text, words);
        if part.1 == Role::Key {
            let size = FontSize::Px(key_size(words, SMALL));
            if font.font_size != size {
                font.font_size = size;
            }
        }
        if let Some(new) = tint(color.0, was, shade) {
            color.0 = new;
        }
    }
    for (part, mut image, mut node, was) in &mut parts.images {
        let Some(tile) = find(part.0) else { continue };
        let shown = match part.1 {
            Role::Shift => {
                view(&mut node, tile.shift);
                continue;
            }
            Role::Mark => tile.mark.map(Picture::from),
            Role::Picture => tile.picture.clone(),
            _ => continue,
        };
        view(&mut node, shown.is_some());
        let Some(shown) = shown else { continue };
        if part.1 == Role::Picture {
            let color = if shown.plain { TEXT } else { Color::WHITE };
            if image.color != color {
                image.color = color;
            }
        }
        if image.image != shown.image || image.rect != Some(shown.part) {
            image.image = shown.image;
            image.rect = Some(shown.part);
        }
        if part.1 == Role::Mark
            && let Some(new) = tint(image.color, was, tile.note.1)
        {
            image.color = new;
        }
    }
    for (part, mut node) in &mut parts.bars {
        if part.1 != Role::Bar {
            continue;
        }
        let Some(tile) = find(part.0) else { continue };
        let wide = percent((tile.bar * 100.0).round());
        if node.width != wide {
            node.width = wide;
        }
    }
}
