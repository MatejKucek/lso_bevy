//! The map in the corner (`MinimapController.cs`): land under its veil, buildings, units and what the camera
//! shows. A click or drag moves the camera there; orders can be given on it as on the land itself.

use super::camera::Rig;
use super::select::Pointer;
use super::{Battle, PLAYER, orbital, ui};
use crate::render::units::COLORS;
use crate::sim::OWNERS;
use crate::sim::terrain::{STEP, Terrain};
use bevy::asset::RenderAssetUsages;
use bevy::math::{ivec2, vec2};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;

/// Pixels along the side.
pub const SIDE: usize = 208;
/// The metal around it, and how wide both are.
const FRAME: f32 = 4.0;
pub const PLATE: f32 = SIDE as f32 + 2.0 * FRAME;
/// Seconds between two pictures. In each of them some rows of the land are made anew, since somebody may have dug
/// there; all at once would hold up the frame.
const EVERY: f32 = 0.08;
const ROWS: usize = 8;
/// A picture is drawn over so many frames, for the same reason: the land first, then some of the units in each.
const PARTS: usize = 4;

#[derive(Resource)]
pub struct Minimap {
    picture: Handle<Image>,
    land: Vec<[u8; 4]>,
    /// The next picture, as far as it is drawn, and the part to be drawn now.
    paper: Vec<[u8; 4]>,
    part: usize,
    since: f32,
    /// The next row to be made anew.
    row: usize,
    dragged: bool,
}

pub fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let size = Extent3d {
        width: SIDE as u32,
        height: SIDE as u32,
        depth_or_array_layers: 1,
    };
    let picture = images.add(Image::new_fill(
        size,
        TextureDimension::D2,
        &[10, 12, 14, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ));
    let frame = Node {
        position_type: PositionType::Absolute,
        left: px(0),
        bottom: px(0),
        padding: UiRect::all(px(FRAME)),
        ..default()
    };
    let node = Node {
        width: px(SIDE as f32),
        height: px(SIDE as f32),
        ..default()
    };
    // It is no wall: a click on the map is meant for the land.
    commands
        .spawn(ui::plate(frame))
        .remove::<ui::Wall>()
        .with_child((ImageNode::new(picture.clone()), node));
    commands.insert_resource(Minimap {
        picture,
        land: Vec::new(),
        paper: vec![[0; 4]; SIDE * SIDE],
        part: 0,
        since: EVERY,
        row: 0,
        dragged: false,
    });
}

fn side_of(terrain: &Terrain) -> f32 {
    (terrain.steps * STEP) as f32
}

/// Where the map begins in the window, and how long its sides are there.
pub fn corner(window: &Window, scale: f32) -> (Vec2, f32) {
    let (frame, side) = (FRAME * scale, SIDE as f32 * scale);
    (vec2(frame, window.height() - frame - side), side)
}

/// Place in the world under this point of the window, if that is on the map.
fn under(window: &Window, scale: f32, at: Vec2, side: f32) -> Option<Vec2> {
    let (corner, wide) = corner(window, scale);
    let share = (at - corner) / wide;
    (share.min_element() >= 0.0 && share.max_element() < 1.0).then(|| share * side)
}

/// On the map the pointer is where the map says, and the left button moves the camera.
pub fn point(
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    scale: Res<UiScale>,
    buttons: Res<ButtonInput<MouseButton>>,
    battle: Res<Battle>,
    mut map: ResMut<Minimap>,
    mut pointer: ResMut<Pointer>,
    mut rig: Single<&mut Rig>,
) {
    let side = side_of(&battle.terrain);
    let place = window.and_then(|w| under(*w, scale.0, w.cursor_position()?, side));
    pointer.on_map = place.is_some();
    if !buttons.pressed(MouseButton::Left) {
        map.dragged = false;
    }
    let Some(place) = place else { return };
    pointer.ground = Some(place);
    pointer.over = None;
    let free = pointer.armed.is_none()
        && !pointer.is_placing()
        && !pointer.staking
        && pointer.orbital.is_none();
    if free && buttons.just_pressed(MouseButton::Left) {
        map.dragged = true;
    }
    if map.dragged {
        rig.focus = place;
    }
}

/// Colours of the land seen from above, from this row on.
fn paint(terrain: &Terrain, first: usize, out: &mut [[u8; 4]]) {
    let scale = side_of(terrain) / SIDE as f32;
    for (i, texel) in out.iter_mut().enumerate() {
        let p = (vec2((i % SIDE) as f32, (first + i / SIDE) as f32) + 0.5) * scale;
        let height = terrain.height(p);
        *texel = color(height, terrain.top(p) - height, terrain.normal(p));
    }
}

/// The colour of land at this height, of which so much is under water.
fn color(height: f32, wet: f32, normal: Vec3) -> [u8; 4] {
    if wet > 0.3 {
        let deep = (wet / 12.0).min(1.0);
        return rgb(vec3(0.10, 0.20, 0.27).lerp(vec3(0.04, 0.10, 0.16), deep));
    }
    // Slopes towards the upper left are light.
    let light = 0.75 + (normal.x * -0.5 + normal.z * -0.5) * 1.1;
    let high = (height / 180.0).clamp(0.0, 1.0);
    rgb(vec3(0.25, 0.29, 0.19).lerp(vec3(0.42, 0.40, 0.37), high) * light.clamp(0.35, 1.3))
}

/// The same picture of heights `step` metres apart, `side` in a row.
pub fn shade(heights: &[f32], side: usize, step: f32) -> Vec<[u8; 4]> {
    let at = |x: usize, y: usize| heights[y.min(side - 1) * side + x.min(side - 1)];
    (0..heights.len())
        .map(|i| {
            let (x, y) = (i % side, i / side);
            let across = at(x.saturating_sub(1), y) - at(x + 1, y);
            let down = at(x, y.saturating_sub(1)) - at(x, y + 1);
            let normal = vec3(across, 2.0 * step, down).normalize();
            color(heights[i], -heights[i], normal)
        })
        .collect()
}

fn rgb(color: Vec3) -> [u8; 4] {
    let c = (color.clamp(Vec3::ZERO, Vec3::ONE) * 255.0).as_u8vec3();
    [c.x, c.y, c.z, 255]
}

pub fn draw(
    time: Res<Time<Real>>,
    battle: Res<Battle>,
    camera: Single<(&Camera, &GlobalTransform), With<Rig>>,
    space: Res<orbital::Space>,
    mut map: ResMut<Minimap>,
    mut images: ResMut<Assets<Image>>,
) {
    let map = &mut *map;
    map.since += time.delta_secs();
    if map.part == 0 && map.since < EVERY {
        return;
    }
    let side = side_of(&battle.terrain);
    let scale = SIDE as f32 / side;
    let state = &battle.snapshot;
    if map.part == 0 {
        map.since = 0.0;
        map.part = 1;
        draw_land(&battle, map);
        return;
    }
    let friends = state.relations.friends[PLAYER as usize];
    let colors: [_; OWNERS] = std::array::from_fn(|owner| shine(owner, 1.25));
    let share = |part: usize| state.units.len() * part / (PARTS - 1);
    for u in &state.units[share(map.part - 1)..share(map.part)] {
        if (u.seen.eyes | u.seen.found) & friends != 0 {
            let half = if u.unit.kind.is_person() { 0.5 } else { 0.8 };
            let color = colors[u.unit.owner as usize];
            block(&mut map.paper, u.at * scale, Vec2::splat(half), color);
        }
    }
    map.part = (map.part + 1) % PARTS;
    if map.part != 0 {
        return;
    }
    orbital::on_map(state, &space, scale, |p, color| {
        block(&mut map.paper, p * scale, Vec2::ZERO, color);
    });

    // What the camera shows.
    let (camera, place) = *camera;
    let Some(size) = camera.logical_viewport_size() else {
        return;
    };
    let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|(x, y)| {
        let ray = camera.viewport_to_world(place, size * vec2(x, y)).ok()?;
        let way = ray.direction.as_vec3();
        // Upwards it ends far away.
        let long = if way.y < -0.02 {
            -ray.origin.y / way.y
        } else {
            side * 3.0
        };
        let p = ray.origin + way * long.min(side * 3.0);
        Some(vec2(p.x, p.z) * scale)
    });
    for i in 0..4 {
        if let (Some(a), Some(b)) = (corners[i], corners[(i + 1) % 4]) {
            line(&mut map.paper, a, b);
        }
    }
    if let Some(mut image) = images.get_mut(&map.picture)
        && let Some(data) = image.data.as_mut()
    {
        data.copy_from_slice(map.paper.as_flattened());
    }
}

/// The land, darker where nobody looks, with its pits and buildings.
fn draw_land(battle: &Battle, map: &mut Minimap) {
    if map.land.is_empty() {
        map.land.resize(SIDE * SIDE, [0; 4]);
        paint(&battle.terrain, 0, &mut map.land);
    } else {
        let rows = map.row * SIDE..(map.row + ROWS) * SIDE;
        paint(&battle.terrain, map.row, &mut map.land[rows]);
        map.row = (map.row + ROWS) % SIDE;
    }
    let state = &battle.snapshot;
    let friends = state.relations.friends[PLAYER as usize];
    let cells = state.cells.as_uvec2();
    let (wide, high) = (cells.x as usize, cells.y as usize);
    for (y, row) in map.paper.chunks_exact_mut(SIDE).enumerate() {
        let land = &map.land[y * SIDE..(y + 1) * SIDE];
        for (x, texel) in row.iter_mut().enumerate() {
            let cell = y * high / SIDE * wide + x * wide / SIDE;
            let light = match (state.visible.get(cell), state.known.get(cell)) {
                (Some(v), _) if v & friends != 0 => 256,
                (_, Some(k)) if k & friends != 0 => 140,
                (None, _) => 256,
                _ => 72,
            };
            let c = land[x].map(|v| ((u32::from(v) * light) >> 8) as u8);
            *texel = [c[0], c[1], c[2], 255];
        }
    }
    let scale = SIDE as f32 / side_of(&battle.terrain);
    for pit in &state.pits {
        let half = Vec2::splat(pit.radius * 0.7 * scale);
        block(&mut map.paper, pit.at * scale, half, [92, 66, 44, 255]);
    }
    for (_, b, _) in &state.buildings {
        if b.noticed & friends != 0 {
            let half = (b.kind.def().half * scale).max(Vec2::splat(1.5));
            let color = shine(b.owner as usize, 0.85);
            block(&mut map.paper, b.at * scale, half, color);
        }
    }
}

/// The colour of an owner, lighter or darker.
fn shine(owner: usize, glow: f32) -> [u8; 4] {
    let c = COLORS[owner];
    rgb(vec3(c.x.sqrt(), c.y.sqrt(), c.z.sqrt()) * glow + (glow - 1.0) * 0.5)
}

/// Fills a rectangle, at least one pixel.
fn block(texels: &mut [[u8; 4]], middle: Vec2, half: Vec2, color: [u8; 4]) {
    let lo = (middle - half).round().as_ivec2();
    let hi = (middle + half).round().as_ivec2().max(lo + 1);
    let most = SIDE as i32;
    for y in lo.y.max(0)..hi.y.min(most) {
        for x in lo.x.max(0)..hi.x.min(most) {
            texels[y as usize * SIDE + x as usize] = color;
        }
    }
}

fn line(texels: &mut [[u8; 4]], a: Vec2, b: Vec2) {
    let steps = (b - a).abs().max_element().ceil().min(4000.0) as i32;
    for i in 0..=steps {
        let p = a.lerp(b, i as f32 / steps.max(1) as f32).round().as_ivec2();
        if p.cmpge(ivec2(0, 0)).all() && p.cmplt(IVec2::splat(SIDE as i32)).all() {
            texels[p.y as usize * SIDE + p.x as usize] = [235, 240, 245, 255];
        }
    }
}

use bevy::math::vec3;
