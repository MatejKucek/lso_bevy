//! Wakes behind ships and tracks behind vehicles (`WaterWakeSystem.cs`). A strip is written once into a buffer on
//! the graphics card, which makes it grow and fade by itself; the oldest strips are written over.

use super::rays;
use super::upload::Uploads;
use super::veil::Veil;
use crate::game::camera::Rig;
use crate::game::{Battle, PLAYER, Stage};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::math::Vec3Swizzles;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bytemuck::{Pod, Zeroable};

pub type TrailMaterial = ExtendedMaterial<StandardMaterial, TrailExtension>;

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct TrailExtension {
    #[storage(100, read_only)]
    strips: Handle<ShaderBuffer>,
    #[storage(120, read_only)]
    air: Handle<ShaderBuffer>,
    /// `rays::LIT` and `rays::WATER_SUN`.
    #[texture(125)]
    lit: Handle<Image>,
    #[texture(126, filterable = false)]
    sun: Handle<Image>,
}

const SHADER: &str = "shaders/trail.wesl";

impl MaterialExtension for TrailExtension {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    /// The bias of the material only says in which order things are drawn; hulls still hide what is behind them.
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = &mut descriptor.depth_stencil {
            depth.bias = default();
        }
        Ok(())
    }
}

/// Layout as in `trail.wesl`.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Strip {
    a: Vec3,
    born_a: f32,
    b: Vec3,
    born_b: f32,
    side_a: u32,
    side_b: u32,
    width: f32,
    way: f32,
}

/// Strips of ships, and behind them in the same buffer those of vehicles.
const WAKES: usize = 4096;
const TRACKS: usize = 12_288;
/// Seconds after which nothing is left of the last one, as in the shader.
const STAYS: f32 = 40.0;
/// Tracks are made only this close to the camera, which must not be higher than that either.
const NEAR: f32 = 380.0;

#[derive(Clone, Copy)]
struct Last {
    at: Vec3,
    side: Vec2,
    when: f32,
    /// Metres since the trail began.
    way: f32,
}

#[derive(Resource)]
pub struct Trails {
    buffer: Handle<ShaderBuffer>,
    /// Where each thing was when it made its last strip.
    last: HashMap<Entity, Last>,
    /// New strips of ships and of vehicles.
    fresh: [Vec<Strip>; 2],
    /// Place of the next one in either part.
    next: [usize; 2],
    tick: u32,
    newest: f32,
}

#[derive(Component)]
pub struct Ribbon;

pub fn setup(
    mut commands: Commands,
    veil: Res<Veil>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut materials: ResMut<Assets<TrailMaterial>>,
) {
    let count = WAKES + TRACKS;
    let corners = [[0.0, -1.0], [1.0, -1.0], [1.0, 1.0], [0.0, 1.0f32]];
    let positions: Vec<[f32; 3]> = (0..count)
        .flat_map(|n| corners.map(|[x, y]| [x, y, n as f32]))
        .collect();
    let indices: Vec<u32> = (0..count as u32)
        .flat_map(|n| [0, 1, 2, 0, 2, 3].map(|i| i + n * 4))
        .collect();
    // The other attributes are only there so that Bevy hands their numbers from corner to pixel.
    let corners = positions.len();
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; corners])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; corners])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32; 4]; corners])
    .with_inserted_indices(Indices::U32(indices));
    let buffer = buffers.add(ShaderBuffer::new(
        vec![Strip::zeroed(); count],
        RenderAssetUsages::RENDER_WORLD,
    ));
    commands.spawn((
        Ribbon,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(TrailMaterial {
            base: StandardMaterial {
                reflectance: 0.2,
                alpha_mode: AlphaMode::Blend,
                double_sided: true,
                cull_mode: None,
                // Over the water, which is transparent, too.
                depth_bias: 1e5,
                ..default()
            },
            extension: TrailExtension {
                strips: buffer.clone(),
                air: veil.buffer.clone(),
                lit: rays::LIT,
                sun: rays::WATER_SUN,
            },
        })),
        NoFrustumCulling,
        NotShadowCaster,
        Visibility::Hidden,
        DespawnOnExit(Stage::Match),
    ));
    commands.insert_resource(Trails {
        buffer,
        last: HashMap::default(),
        fresh: default(),
        next: [0; 2],
        tick: 0,
        newest: -STAYS,
    });
}

fn pack(side: Vec2) -> u32 {
    let part = |v: f32| ((v.clamp(-1.0, 1.0) * 32767.0) as i16 as u16) as u32;
    part(side.x) | part(side.y) << 16
}

/// Adds strips behind everything that has moved on since its last one.
pub fn leave(
    battle: Res<Battle>,
    time: Res<Time>,
    camera: Single<(&Transform, &Rig)>,
    mut trails: ResMut<Trails>,
    mut uploads: ResMut<Uploads>,
    mut ribbon: Single<&mut Visibility, With<Ribbon>>,
) {
    let trails = &mut *trails;
    let now = time.elapsed_secs();
    ribbon.set_if_neq(if now - trails.newest < STAYS {
        Visibility::Visible
    } else {
        Visibility::Hidden
    });
    let state = &battle.snapshot;
    if state.tick == trails.tick {
        return;
    }
    trails.tick = state.tick;
    let friends = state.relations.friends[PLAYER as usize];
    let (place, rig) = *camera;
    let eye = place.translation;
    let close = eye.y - battle.terrain.top(eye.xz()) < NEAR;
    for unit in &state.units {
        if !unit.moving || unit.seen.eyes & friends == 0 {
            continue;
        }
        let def = unit.unit.kind.def();
        let ship = unit.unit.kind.sails();
        let leaves = if ship {
            unit.height.now > -1.0
        } else {
            close
                && unit.unit.kind.walks()
                && !unit.unit.kind.is_person()
                && unit.at.distance_squared(rig.focus) < NEAR * NEAR
        };
        if !leaves {
            continue;
        }
        let height = if ship {
            0.03
        } else {
            battle.terrain.top(unit.at)
        };
        let at = unit.at.extend(height).xzy();
        let ahead = Vec2::from_angle(unit.facing.body);
        let fresh = Last {
            at,
            side: ahead.perp(),
            when: now,
            way: 0.0,
        };
        let long = if ship { 7.0 } else { 5.0 };
        let last = trails.last.entry(unit.id).or_insert(fresh);
        let moved = at.distance_squared(last.at);
        if moved < long * long {
            continue;
        }
        let old = std::mem::replace(last, fresh);
        // Something that stood for a while, or came from afar at once, begins anew.
        if now - old.when > 4.0 || moved > 60.0 * 60.0 {
            continue;
        }
        let way = old.way + moved.sqrt();
        last.way = way;
        let width = if ship {
            def.radius * 0.35
        } else {
            -def.radius * 0.55
        };
        trails.fresh[usize::from(!ship)].push(Strip {
            a: old.at,
            born_a: old.when,
            b: at,
            born_b: now,
            side_a: pack(old.side),
            side_b: pack(fresh.side),
            width,
            way,
        });
        trails.newest = now;
    }
    for (part, (first, room)) in [(0, WAKES), (WAKES, TRACKS)].into_iter().enumerate() {
        let fresh = &mut trails.fresh[part];
        let mut list = &fresh[fresh.len().saturating_sub(room)..];
        while !list.is_empty() {
            let at = trails.next[part];
            let (now, rest) = list.split_at(list.len().min(room - at));
            uploads.write_at(&trails.buffer, (first + at) * size_of::<Strip>(), [now]);
            trails.next[part] = (at + now.len()) % room;
            list = rest;
        }
        fresh.clear();
    }
    if trails.last.len() > 2 * TRACKS {
        trails.last.retain(|_, last| now - last.when < STAYS);
    }
}
