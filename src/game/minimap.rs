//! The map in the corner (`MinimapController.cs`): land under its veil, buildings, units and what the camera
//! shows. A click or drag moves the camera there; orders can be given on it as on the land itself.

use super::camera::Rig;
use super::select::Pointer;
use super::{Battle, PLAYER, orbital};
use crate::render::units::COLORS;
use crate::sim::terrain::{STEP, Terrain};
use bevy::asset::RenderAssetUsages;
use bevy::math::{ivec2, vec2};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;

/// Pixels along the side.
pub const SIDE: usize = 256;
pub const MARGIN: f32 = 12.0;
/// Seconds between two pictures, and between two of the land alone.
const EVERY: f32 = 0.08;
const LAND_EVERY: f32 = 3.0;

#[derive(Resource)]
pub struct Minimap {
    picture: Handle<Image>,
    land: Vec<[u8; 4]>,
    since: f32,
    since_land: f32,
    dragged: bool,
}

#[derive(Component)]
pub struct Corner;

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
    commands.spawn((
        Corner,
        ImageNode::new(picture.clone()),
        Node {
            position_type: PositionType::Absolute,
            left: px(MARGIN - 2.0),
            bottom: px(MARGIN - 2.0),
            width: px(SIDE as f32 + 4.0),
            height: px(SIDE as f32 + 4.0),
            border: UiRect::all(px(2)),
            ..default()
        },
        BorderColor::all(Color::srgba(0.35, 0.42, 0.48, 0.9)),
    ));
    commands.insert_resource(Minimap {
        picture,
        land: Vec::new(),
        since: EVERY,
        since_land: LAND_EVERY,
        dragged: false,
    });
}

fn side_of(terrain: &Terrain) -> f32 {
    (terrain.steps * STEP) as f32
}

/// Place in the world under this point of the window, if that is on the map.
fn under(window: &Window, at: Vec2, side: f32) -> Option<Vec2> {
    let corner = vec2(MARGIN, window.height() - MARGIN - SIDE as f32);
    let share = (at - corner) / SIDE as f32;
    (share.min_element() >= 0.0 && share.max_element() < 1.0).then(|| share * side)
}

/// On the map the pointer is where the map says, and the left button moves the camera.
pub fn point(
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    buttons: Res<ButtonInput<MouseButton>>,
    battle: Res<Battle>,
    mut map: ResMut<Minimap>,
    mut pointer: ResMut<Pointer>,
    mut rig: Single<&mut Rig>,
) {
    let side = side_of(&battle.terrain);
    let place = window.and_then(|w| under(*w, w.cursor_position()?, side));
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

/// Colours of the land seen from above.
fn paint(terrain: &Terrain, out: &mut Vec<[u8; 4]>) {
    let scale = side_of(terrain) / SIDE as f32;
    out.clear();
    out.extend((0..SIDE * SIDE).map(|i| {
        let p = (vec2((i % SIDE) as f32, (i / SIDE) as f32) + 0.5) * scale;
        let height = terrain.height(p);
        color(height, terrain.top(p) - height, terrain.normal(p))
    }));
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
    map.since_land += time.delta_secs();
    if map.since < EVERY {
        return;
    }
    map.since = 0.0;
    if map.since_land > LAND_EVERY || map.land.is_empty() {
        map.since_land = 0.0;
        paint(&battle.terrain, &mut map.land);
    }
    let Some(mut image) = images.get_mut(&map.picture) else {
        return;
    };
    let Some(data) = image.data.as_mut() else {
        return;
    };
    let (texels, _) = data.as_chunks_mut::<4>();
    let state = &battle.snapshot;
    let friends = state.relations.friends[PLAYER as usize];
    let side = side_of(&battle.terrain);
    let scale = SIDE as f32 / side;

    // The land, darker where nobody looks.
    let cells = state.cells.as_uvec2();
    let (wide, high) = (cells.x as usize, cells.y as usize);
    for (y, row) in texels.chunks_exact_mut(SIDE).enumerate() {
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
    let mut block = |middle: Vec2, half: Vec2, color: [u8; 4]| {
        let lo = ((middle - half) * scale).round().as_ivec2();
        let hi = ((middle + half) * scale).round().as_ivec2().max(lo + 1);
        let most = SIDE as i32;
        for y in lo.y.max(0)..hi.y.min(most) {
            for x in lo.x.max(0)..hi.x.min(most) {
                texels[y as usize * SIDE + x as usize] = color;
            }
        }
    };
    let shade = |owner: u8, glow: f32| {
        let c = COLORS[owner as usize];
        rgb(vec3(c.x.sqrt(), c.y.sqrt(), c.z.sqrt()) * glow + (glow - 1.0) * 0.5)
    };
    for pit in &state.pits {
        block(pit.at, Vec2::splat(pit.radius * 0.7), [92, 66, 44, 255]);
    }
    for (_, b, _) in &state.buildings {
        if b.noticed & friends != 0 {
            let half = b.kind.def().half.max(Vec2::splat(1.5 / scale));
            block(b.at, half, shade(b.owner, 0.85));
        }
    }
    for u in &state.units {
        if (u.seen.eyes | u.seen.found) & friends != 0 {
            let half = if u.unit.kind.is_person() { 0.5 } else { 0.8 };
            block(u.at, Vec2::splat(half / scale), shade(u.unit.owner, 1.25));
        }
    }
    orbital::on_map(state, &space, scale, |p, color| {
        block(p, Vec2::ZERO, color);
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
            line(texels, a, b);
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
