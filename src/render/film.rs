//! How the finished light becomes a picture: it is measured, brought to a middle brightness within narrow limits, as
//! an eye does that turns from the sea to a dark wood, and gets the contrast of film (`film.wesl`). Bloom, darker
//! corners and the tone curve are Bevy's.

use crate::game::menu::Options;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::core_pipeline::{Core3d, Core3dSystems, FullscreenShader};
use bevy::ecs::system::EntityCommands;
use bevy::post_process::bloom::{Bloom, bloom};
use bevy::post_process::effect_stack::Vignette;
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::binding_types::{
    storage_buffer_read_only_sized, storage_buffer_sized, texture_2d, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ColorGrading, ColorGradingGlobal, ViewTarget};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};

const SHADER: &str = "shaders/film.wesl";
/// Steps of brightness that are counted, see `film.wesl`.
const BINS: u64 = 64;
/// One pixel of so many along each side is counted.
const STRIDE: u32 = 4;
/// The most the measured picture is darkened and brightened by, in stops. Hardly brighter: land under the veil has to
/// stay dark, however much of it is in the picture.
const DARKER: f32 = -1.2;
const BRIGHTER: f32 = 0.2;

/// The looks to choose from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Look {
    /// Nothing is measured, and the tone curve alone makes the contrast.
    Plain,
    Soft,
    #[default]
    Film,
    Dark,
}

/// What makes a look.
struct Recipe {
    /// Brightness the middle of a picture is brought to, in stops below white.
    key: f32,
    /// 1 leaves the light as it is; about 1.6 only makes up for the softness of the tone curve.
    contrast: f32,
    /// The tone curve pales bright colours: this gives some back.
    saturation: f32,
    /// How much darker the corners get, 0 to 1.
    corners: f32,
}

impl Look {
    pub const ALL: [Look; 4] = [Look::Plain, Look::Soft, Look::Film, Look::Dark];

    pub fn name(self) -> &'static str {
        match self {
            Look::Plain => "plain",
            Look::Soft => "soft",
            Look::Film => "film",
            Look::Dark => "dark",
        }
    }

    fn recipe(self) -> Option<Recipe> {
        let (key, contrast, saturation, corners) = match self {
            Look::Plain => return None,
            Look::Soft => (-1.8, 1.6, 1.08, 0.08),
            Look::Film => (-2.0, 1.95, 1.12, 0.16),
            Look::Dark => (-2.4, 2.25, 1.16, 0.28),
        };
        Some(Recipe {
            key,
            contrast,
            saturation,
            corners,
        })
    }

    /// Gives the camera of the land what it needs for such pictures. `glow` is the bloom.
    pub fn put_on(self, camera: &mut EntityCommands, glow: bool) {
        let recipe = self.recipe();
        if glow {
            // Film has its contrast from before the bloom, which would wash it out again.
            let intensity = if recipe.is_some() {
                0.12
            } else {
                Bloom::NATURAL.intensity
            };
            camera.insert(Bloom {
                intensity,
                ..Bloom::NATURAL
            });
        } else {
            camera.remove::<Bloom>();
        }
        let Some(recipe) = recipe else {
            camera
                .remove::<(Film, Vignette)>()
                .insert((Tonemapping::AcesFitted, ColorGrading::default()));
            return;
        };
        camera.insert((
            Film {
                key: recipe.key,
                darker: DARKER,
                brighter: BRIGHTER,
                contrast: recipe.contrast,
                seconds: 0.0,
            },
            Vignette {
                intensity: recipe.corners,
                radius: 1.0,
                smoothness: 1.6,
                ..default()
            },
            Tonemapping::TonyMcMapface,
            ColorGrading {
                global: ColorGradingGlobal {
                    post_saturation: recipe.saturation,
                    ..default()
                },
                ..default()
            },
        ));
    }
}

/// On the camera: what the measured picture may change, in stops. See `film.wesl`.
#[derive(Component, ExtractComponent, ShaderType, Clone, Copy, Debug, Default, PartialEq)]
#[extract_app(RenderApp)]
pub struct Film {
    key: f32,
    /// The most it is darkened and brightened by.
    darker: f32,
    brighter: f32,
    contrast: f32,
    /// Length of a frame.
    seconds: f32,
}

pub struct FilmPlugin;

impl Plugin for FilmPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ExtractComponentPlugin::<Film>::default())
            .add_systems(PostUpdate, follow);
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .add_systems(RenderStartup, init)
            .add_systems(Render, prepare.in_set(RenderSystems::PrepareResources))
            .add_systems(
                Core3d,
                pass.before(bloom).in_set(Core3dSystems::PostProcess),
            );
    }
}

/// The eye follows with the clock of the player, also while the match stands still.
fn follow(time: Res<Time<Real>>, options: Res<Options>, mut cameras: Query<&mut Film>) {
    if options.look != Look::Plain {
        for mut film in &mut cameras {
            film.seconds = time.delta_secs();
        }
    }
}

#[derive(Resource)]
struct FilmGpu {
    uniform: UniformBuffer<Film>,
    /// How many pixels are how bright.
    counts: Buffer,
    /// The correction, in stops. It stays from frame to frame.
    eye: Buffer,
    meter_layout: BindGroupLayoutDescriptor,
    develop_layout: BindGroupLayoutDescriptor,
    meter: [CachedComputePipelineId; 2],
    develop: Option<(TextureFormat, CachedRenderPipelineId)>,
}

fn init(
    mut commands: Commands,
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    assets: Res<AssetServer>,
) {
    let picture = || texture_2d(TextureSampleType::Float { filterable: false });
    let meter_layout = BindGroupLayoutDescriptor::new(
        "film_meter",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::COMPUTE,
            (
                (0, uniform_buffer::<Film>(false)),
                (1, picture()),
                (2, storage_buffer_sized(false, None)),
                (3, storage_buffer_sized(false, None)),
            ),
        ),
    );
    let develop_layout = BindGroupLayoutDescriptor::new(
        "film_develop",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            (
                (0, uniform_buffer::<Film>(false)),
                (1, picture()),
                (4, storage_buffer_read_only_sized(false, None)),
            ),
        ),
    );
    // Buffers start out as zeros: no correction.
    let buffer = |label, size| {
        device.create_buffer(&BufferDescriptor {
            label: Some(label),
            size,
            usage: BufferUsages::STORAGE,
            mapped_at_creation: false,
        })
    };
    let meter = ["count", "meter"].map(|entry| {
        cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some(entry.into()),
            layout: vec![meter_layout.clone()],
            shader: assets.load(SHADER),
            entry_point: Some(entry.into()),
            ..default()
        })
    });
    commands.insert_resource(FilmGpu {
        uniform: UniformBuffer::from(Film::default()),
        counts: buffer("film_counts", BINS * 4),
        eye: buffer("film_eye", 4),
        meter_layout,
        develop_layout,
        meter,
        develop: None,
    });
}

fn prepare(
    gpu: Option<ResMut<FilmGpu>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
    assets: Res<AssetServer>,
    corners: Res<FullscreenShader>,
    views: Query<(&ViewTarget, &Film)>,
) {
    let (Some(mut gpu), Some((target, film))) = (gpu, views.iter().next()) else {
        return;
    };
    gpu.uniform.set(*film);
    gpu.uniform.write_buffer(&device, &queue);
    let format = target.main_texture_format();
    if gpu.develop.is_none_or(|(had, _)| had != format) {
        let pipeline = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("film".into()),
            layout: vec![gpu.develop_layout.clone()],
            vertex: corners.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: assets.load(SHADER),
                entry_point: Some("develop".into()),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        });
        gpu.develop = Some((format, pipeline));
    }
}

fn pass(
    view: ViewQuery<&ViewTarget, With<Film>>,
    gpu: Option<Res<FilmGpu>>,
    cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let target = view.into_inner();
    let Some(gpu) = gpu else {
        return;
    };
    let (Some(count), Some(meter), Some(develop), Some(uniform)) = (
        cache.get_compute_pipeline(gpu.meter[0]),
        cache.get_compute_pipeline(gpu.meter[1]),
        gpu.develop
            .and_then(|(_, id)| cache.get_render_pipeline(id)),
        gpu.uniform.binding(),
    ) else {
        return;
    };
    let write = target.post_process_write();
    let device = ctx.render_device().clone();
    let measured = device.create_bind_group(
        "film_meter",
        &cache.get_bind_group_layout(&gpu.meter_layout),
        &BindGroupEntries::with_indices((
            (0, uniform.clone()),
            (1, write.source),
            (2, gpu.counts.as_entire_binding()),
            (3, gpu.eye.as_entire_binding()),
        )),
    );
    let developed = device.create_bind_group(
        "film_develop",
        &cache.get_bind_group_layout(&gpu.develop_layout),
        &BindGroupEntries::with_indices((
            (0, uniform),
            (1, write.source),
            (4, gpu.eye.as_entire_binding()),
        )),
    );
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let size = target.main_texture().size();
    {
        let mut pass = ctx
            .command_encoder()
            .begin_compute_pass(&ComputePassDescriptor {
                label: Some("film_meter"),
                timestamp_writes: None,
            });
        let span = diagnostics.pass_span(&mut pass, "film_meter");
        pass.set_bind_group(0, &measured, &[]);
        pass.set_pipeline(count);
        let groups = |side: u32| side.div_ceil(STRIDE * 8);
        pass.dispatch_workgroups(groups(size.width), groups(size.height), 1);
        pass.set_pipeline(meter);
        pass.dispatch_workgroups(1, 1, 1);
        span.end(&mut pass);
    }
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("film"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: write.destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations::default(),
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let span = diagnostics.pass_span(&mut pass, "film");
    pass.set_render_pipeline(develop);
    pass.set_bind_group(0, &developed, &[]);
    pass.draw(0..3, 0..1);
    span.end(&mut pass);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The veil must not get lighter because much of it is in the picture.
    #[test]
    fn looks_get_darker_in_order() {
        const { assert!(BRIGHTER < 0.5 && DARKER < 0.0) };
        assert!(Look::Plain.recipe().is_none());
        let all: Vec<Recipe> = Look::ALL.iter().filter_map(|l| l.recipe()).collect();
        assert_eq!(all.len(), 3);
        for pair in all.windows(2) {
            assert!(pair[0].key > pair[1].key && pair[0].contrast < pair[1].contrast);
        }
    }
}
