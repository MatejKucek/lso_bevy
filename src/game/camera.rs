//! Camera of a strategy game (`CameraController.cs`): WASD or arrows move it, the wheel zooms to the pointer,
//! the middle button turns and tilts it.

use super::Battle;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{Exposure, Hdr};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::math::vec3;
use bevy::pbr::AtmosphereSettings;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

pub const FIELD_OF_VIEW: f32 = 45.0;
const NEAREST: f32 = 14.0;
const FARTHEST: f32 = 5200.0;
/// The same on large maps, in lengths of a side: all of the map is in the picture.
const WHOLE: f32 = 1.27;
/// How fast haze swallows what is far away, on a map of 4 km. Larger ones are looked at from farther away.
const HAZE: f32 = 0.00006;
/// What only the camera of the land draws: lines on the ground. The other one would take their metres for pixels.
pub const ON_LAND: RenderLayers = RenderLayers::layer(1);

/// Where the camera looks and from where.
#[derive(Component, Clone, Copy)]
pub struct Rig {
    pub focus: Vec2,
    pub distance: f32,
    /// Distance the wheel asks for.
    pub wanted: f32,
    pub yaw: f32,
    pub pitch: f32,
}

impl Rig {
    pub fn new(focus: Vec2, distance: f32, yaw: f32, pitch: f32) -> Self {
        Self {
            focus,
            distance,
            wanted: distance,
            yaw: yaw.to_radians(),
            pitch: pitch.to_radians(),
        }
    }

    fn place(&self, height: impl Fn(Vec2) -> f32) -> Transform {
        let ground = vec3(self.focus.x, height(self.focus), self.focus.y);
        let (s, c) = self.pitch.sin_cos();
        let back = vec3(self.yaw.sin() * c, s, self.yaw.cos() * c);
        let mut eye = ground + back * self.distance;
        let lowest = height(Vec2::new(eye.x, eye.z)) + 6.0;
        eye.y = eye.y.max(lowest);
        Transform::from_translation(eye).looking_at(ground, Vec3::Y)
    }
}

/// The second camera, for what lies over the picture.
#[derive(Component)]
pub struct Above;

/// Views the player has saved.
#[derive(Resource, Default)]
pub struct Views(pub [Option<Rig>; 4]);

/// Where the picture begins.
#[derive(Resource, Clone, Copy)]
pub struct Start(pub Rig);

/// Puts the camera where the match begins.
pub fn place(
    start: Res<Start>,
    battle: Res<Battle>,
    rig: Single<(&mut Rig, &mut Transform, &mut DistanceFog)>,
    mut views: ResMut<Views>,
) {
    let (mut rig, mut place, mut fog) = rig.into_inner();
    fog.falloff = FogFalloff::Exponential {
        density: HAZE / battle.terrain.scale(),
    };
    *rig = start.0;
    *place = rig.place(|p| battle.terrain.top(p));
    *views = Views::default();
}

pub fn setup(mut commands: Commands, mut lines: ResMut<GizmoConfigStore>) {
    commands.init_resource::<Views>();
    lines
        .config_mut::<DefaultGizmoConfigGroup>()
        .0
        .render_layers = ON_LAND;
    commands.spawn((
        Camera3d::default(),
        Hdr,
        Projection::Perspective(PerspectiveProjection {
            fov: FIELD_OF_VIEW.to_radians(),
            near: 0.5,
            far: 60_000.0,
            ..default()
        }),
        Rig::new(Vec2::ZERO, 400.0, 0.0, 45.0),
        AtmosphereSettings::default(),
        AtmosphereEnvironmentMapLight {
            intensity: 1.2,
            ..default()
        },
        Exposure { ev100: 13.6 },
        Tonemapping::AcesFitted,
        Bloom::NATURAL,
        Msaa::Sample4,
        DistanceFog {
            color: Color::linear_rgb(0.30, 0.40, 0.50),
            falloff: FogFalloff::Exponential { density: HAZE },
            ..default()
        },
        RenderLayers::layer(0).union(&ON_LAND),
    ));
    // Signs and panels are drawn over the finished picture.
    commands.spawn((
        Above,
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        Hdr,
        Tonemapping::None,
        Msaa::Sample4,
        IsDefaultUiCamera,
    ));
}

pub fn steer(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    battle: Res<Battle>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    pointer: Res<super::select::Pointer>,
    camera: Single<(&mut Rig, &mut Transform, &Camera, &GlobalTransform)>,
) {
    let (mut rig, mut transform, camera, place) = camera.into_inner();
    let mut way = Vec2::ZERO;
    for (names, step) in [
        ([KeyCode::KeyA, KeyCode::ArrowLeft], -Vec2::X),
        ([KeyCode::KeyD, KeyCode::ArrowRight], Vec2::X),
        ([KeyCode::KeyW, KeyCode::ArrowUp], -Vec2::Y),
        ([KeyCode::KeyS, KeyCode::ArrowDown], Vec2::Y),
    ] {
        // The letters belong to a grid while one is open.
        let names = if pointer.grid.is_some() {
            &names[1..]
        } else {
            &names[..]
        };
        if keys.any_pressed(names.iter().copied())
            && !keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
        {
            way += step;
        }
    }
    let dt = time.delta_secs().min(0.1);
    let turned = Vec2::from_angle(-rig.yaw).rotate(way.normalize_or_zero());
    let pace = rig.distance * 0.9;
    rig.focus += turned * pace * dt;

    if buttons.pressed(MouseButton::Middle) {
        rig.yaw -= motion.delta.x * 0.005;
        rig.pitch =
            (rig.pitch + motion.delta.y * 0.005).clamp(20f32.to_radians(), 89f32.to_radians());
    }

    let notches = scroll.delta.y
        * if scroll.unit == MouseScrollUnit::Line {
            1.0
        } else {
            0.01
        };
    // With Ctrl the wheel turns what is about to be placed.
    let turns = pointer.building.is_some()
        && keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let notches = if turns { 0.0 } else { notches };
    let size = Vec2::splat((battle.terrain.steps * crate::sim::terrain::STEP) as f32);
    let farthest = FARTHEST.max(size.x * WHOLE);
    rig.wanted = (rig.wanted * 0.75f32.powf(notches)).clamp(NEAREST, farthest);
    let gap = (rig.wanted / rig.distance).ln();
    if gap.abs() > 1e-3 {
        let before = rig.distance;
        rig.distance *= (gap * (1.0 - (-dt / 0.085).exp())).exp();
        // The place under the pointer stays where it is.
        if let Some(window) = window
            && let Some(pointer) = window.cursor_position()
            && let Ok(ray) = camera.viewport_to_world(place, pointer)
            && let Some(hit) = battle.terrain.hit(ray.origin, *ray.direction)
        {
            let share = 1.0 - rig.distance / before;
            let to = hit.xz() - rig.focus;
            rig.focus += to * share;
        }
    }
    rig.focus = rig.focus.clamp(Vec2::ZERO, size);
    *transform = rig.place(|p| battle.terrain.top(p));
}

use bevy::math::Vec3Swizzles;
