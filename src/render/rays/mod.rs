//! Light found with rays, for graphics cards that can follow them: shadows of the sun that are sharp at the foot of
//! a wall and soft at its top, less light from the sky where something stands close by, and ships and shores in the
//! water. Off at the start; without it nothing here costs anything.
//!
//! After the depths of the picture are known and before anything is painted, three passes (`rays.wesl`) work out for
//! each pixel how much of the sun and the sky it sees. The materials look that up (`lit.wesl`), in place of Bevy's
//! shadow maps, which are empty then.

#[cfg_attr(target_vendor = "apple", path = "without.rs")]
pub mod build;
pub mod scene;

use super::dlss::Dlss;
use super::ground::{self, GroundMaterial};
use super::mass::{Mass, MassMaterial, Solids};
use super::trails::TrailMaterial;
use super::veil::VeiledMaterial;
use super::water::{Sea, WaterMaterial};
use crate::game::camera::{ON_LAND, Rig};
use crate::game::menu::Options;
use crate::game::{Battle, Stage};
use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::MainPassResolutionOverride;
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::prepass::{DepthPrepass, ViewPrepassTextures};
use bevy::core_pipeline::{Core3d, Core3dSystems};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSamplerDescriptor};
use bevy::light::{CascadeShadowConfig, CascadeShadowConfigBuilder};
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::mesh::{RenderMesh, allocator::MeshAllocatorSettings};
use bevy::render::render_asset::{RenderAssets, prepare_assets};
use bevy::render::render_resource::binding_types::*;
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::settings::WgpuFeatures;
use bevy::render::storage::GpuShaderBuffer;
use bevy::render::texture::{FallbackImage, GpuImage};
use bevy::render::view::{ViewUniform, ViewUniformOffset, ViewUniforms};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use scene::Scene;
use std::num::NonZeroU32;
use std::sync::Arc;

const SHADER: &str = "shaders/rays.wesl";
const SHADER_PLACE: &str = "shaders/rays_place.wesl";

/// How much of the sun and the sky each pixel sees, and how far away it is. As large as the picture, or one texel
/// while no rays are followed.
pub const LIT: Handle<Image> = uuid_handle!("6f1f2a3e-2b7e-4d0c-9a51-0d2b7c4e9a10");
/// The same before it is smoothed.
const ROUGH: Handle<Image> = uuid_handle!("6f1f2a3e-2b7e-4d0c-9a51-0d2b7c4e9a11");
/// What the water mirrors, and whether it is anything but the sky.
pub const MIRROR: Handle<Image> = uuid_handle!("6f1f2a3e-2b7e-4d0c-9a51-0d2b7c4e9a12");
/// How much of the sun the water sees.
pub const WATER_SUN: Handle<Image> = uuid_handle!("6f1f2a3e-2b7e-4d0c-9a51-0d2b7c4e9a13");

/// What rays are followed for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Rays {
    #[default]
    Off,
    /// Shadows of the sun.
    Shadows,
    /// Also how much of the sky each place sees.
    Sky,
    /// Also what the water mirrors.
    All,
}

impl Rays {
    pub const ALL: [Rays; 4] = [Rays::Off, Rays::Shadows, Rays::Sky, Rays::All];

    pub fn name(self) -> &'static str {
        match self {
            Rays::Off => "off",
            Rays::Shadows => "shadows",
            Rays::Sky => "shadows and sky",
            Rays::All => "all",
        }
    }

    /// One word for each, for files and the command line.
    pub fn word(self) -> &'static str {
        match self {
            Rays::Sky => "sky",
            other => other.name(),
        }
    }

    pub fn find(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.word() == word)
    }
}

/// Half the width of the sun as a tangent. Twice the real one: from high above one would not see how shadows get softer.
const SUN: f32 = 0.0093;
/// Things farther away than this take no light of the sky from a place.
const REACH: f32 = 9.0;
/// Rays for each pixel, to the sun and to the sky. Sixteen pixels share theirs.
const RAYS: [u32; 2] = [4, 4];

const NEEDS: WgpuFeatures = WgpuFeatures::EXPERIMENTAL_RAY_QUERY
    .union(WgpuFeatures::TEXTURE_BINDING_ARRAY)
    .union(WgpuFeatures::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING);

/// Whether this graphics card can follow rays the way it is done here.
pub fn works(device: &RenderDevice) -> bool {
    device.features().contains(NEEDS) && build::works(device)
}

/// Whether the player can choose rays at all.
#[derive(Resource, Clone, Copy)]
pub struct Able(pub bool);

/// A mesh that rays hit, besides the models of `Mass`.
#[derive(Component)]
pub struct Solid;

pub struct RaysPlugin;

impl Plugin for RaysPlugin {
    fn build(&self, app: &mut App) {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        for (handle, format) in SCREENS {
            images.insert(&handle, screen(UVec2::ONE, format)).ok();
        }
        app.insert_resource(Able(false)).add_systems(
            PostUpdate,
            (switch, resize)
                .chain()
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        );
    }

    fn finish(&self, app: &mut App) {
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        let able = works(render.world().resource::<RenderDevice>());
        if able {
            render
                .world_mut()
                .resource_mut::<MeshAllocatorSettings>()
                .extra_buffer_usages |= BufferUsages::BLAS_INPUT;
            render
                .init_resource::<Frame>()
                .add_systems(RenderStartup, init)
                .add_systems(ExtractSchedule, fetch)
                .add_systems(
                    Render,
                    (
                        scene::forget
                            .in_set(RenderSystems::PrepareAssets)
                            .before(prepare_assets::<RenderMesh>),
                        (scene::prepare, prepare)
                            .chain()
                            .in_set(RenderSystems::PrepareResources),
                    )
                        .run_if(resource_exists::<Scene>),
                )
                .add_systems(
                    Core3d,
                    follow
                        .after(Core3dSystems::Prepass)
                        .before(Core3dSystems::MainPass)
                        .run_if(resource_exists::<Gpu>),
                );
        }
        app.insert_resource(Able(able));
    }
}

const SCREENS: [(Handle<Image>, TextureFormat); 4] = [
    (LIT, TextureFormat::Rgba16Float),
    (ROUGH, TextureFormat::Rgba16Float),
    (MIRROR, TextureFormat::Rgba16Float),
    (WATER_SUN, TextureFormat::R32Float),
];

fn screen(size: UVec2, format: TextureFormat) -> Image {
    let size = Extent3d {
        width: size.x,
        height: size.y,
        depth_or_array_layers: 1,
    };
    let usages = RenderAssetUsages::RENDER_WORLD;
    let mut image = Image::new_uninit(size, TextureDimension::D2, format, usages);
    image.texture_descriptor.usage =
        TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING;
    image
}

/// Makes the choice of the player true: the camera needs the depths of the picture beforehand, and the shadow maps
/// of the sun have nothing in them.
pub(super) fn switch(
    mut commands: Commands,
    mut options: ResMut<Options>,
    able: Res<Able>,
    camera: Single<Entity, With<Rig>>,
    mut suns: Query<(Entity, &mut CascadeShadowConfig), With<DirectionalLight>>,
    fresh: Query<(), Added<DirectionalLight>>,
    mut had: Local<Option<[bool; 2]>>,
) {
    if !able.0 && options.rays != Rays::Off {
        warn!("this graphics card cannot follow rays the way it is done here");
        options.rays = Rays::Off;
    }
    let on = options.rays != Rays::Off;
    // DLSS needs them as well.
    let depths = on || options.dlss != Dlss::Off;
    if *had == Some([on, depths]) && fresh.is_empty() {
        return;
    }
    *had = Some([on, depths]);
    let mut camera = commands.entity(*camera);
    if depths {
        camera.insert(DepthPrepass);
    } else {
        camera.remove::<DepthPrepass>();
    }
    for (sun, mut cascades) in &mut suns {
        let mut sun = commands.entity(sun);
        if on {
            // The camera sees this layer, so the sun shines; but no mesh is on it, so none is drawn into its maps.
            sun.insert(ON_LAND);
            *cascades = CascadeShadowConfigBuilder {
                num_cascades: 1,
                minimum_distance: 0.1,
                maximum_distance: 0.5,
                ..default()
            }
            .build();
        } else {
            sun.remove::<RenderLayers>();
            *cascades = ground::cascades();
        }
    }
}

/// Keeps the pictures of the passes as large as the picture itself.
fn resize(
    options: Res<Options>,
    camera: Single<&Camera, With<Rig>>,
    mut images: ResMut<Assets<Image>>,
    mut masses: ResMut<Assets<MassMaterial>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    mut veiled: ResMut<Assets<VeiledMaterial>>,
    mut waters: ResMut<Assets<WaterMaterial>>,
    mut trails: ResMut<Assets<TrailMaterial>>,
    mut had: Local<Option<UVec2>>,
) {
    let size = match camera.physical_viewport_size() {
        Some(size) if options.rays != Rays::Off => size.max(UVec2::splat(8)),
        _ => UVec2::ONE,
    };
    if had.unwrap_or(UVec2::ONE) == size {
        return;
    }
    *had = Some(size);
    for (handle, format) in SCREENS {
        images.insert(&handle, screen(size, format)).ok();
    }
    // Materials hold on to the old pictures until they are touched.
    masses.iter_mut().for_each(|_| ());
    grounds.iter_mut().for_each(|_| ());
    veiled.iter_mut().for_each(|_| ());
    waters.iter_mut().for_each(|_| ());
    trails.iter_mut().for_each(|_| ());
}

/// What the renderer knows of the game in this frame.
#[derive(Resource, Default)]
pub struct Frame {
    rays: Rays,
    pub solids: Option<Arc<Solids>>,
    /// First copy of each stretch of copies of one kind, and the kind.
    pub stretches: Vec<[u32; 2]>,
    pub copies: u32,
    pub land: Vec<(AssetId<Mesh>, Affine3A)>,
    pub seconds: f32,
    map: Vec2,
    sea: Option<Sea>,
}

impl Frame {
    pub fn on(&self) -> bool {
        self.rays != Rays::Off
    }
}

fn fetch(
    mut frame: ResMut<Frame>,
    options: Extract<Res<Options>>,
    stage: Extract<Res<State<Stage>>>,
    time: Extract<Res<Time>>,
    mass: Extract<Option<Res<Mass>>>,
    battle: Extract<Option<Res<Battle>>>,
    sea: Extract<Option<Res<Sea>>>,
    land: Extract<Query<(&Mesh3d, &GlobalTransform), With<Solid>>>,
) {
    let frame = &mut *frame;
    frame.rays = Rays::Off;
    frame.land.clear();
    let (Some(mass), Some(battle)) = (&*mass, &*battle) else {
        return;
    };
    if options.rays == Rays::Off || *stage.get() != Stage::Match {
        return;
    }
    frame.rays = options.rays;
    if frame.solids.is_none() {
        frame.solids = mass.solids.clone();
    }
    frame.stretches.clone_from(&mass.stretches);
    frame.copies = mass.copied;
    let land = land.iter().map(|(mesh, place)| (mesh.id(), place.affine()));
    frame.land.extend(land);
    frame.seconds = time.elapsed_secs();
    frame.map = battle.terrain.size();
    frame.sea = sea.as_deref().cloned();
}

/// Layout as in `rays.wesl`.
#[derive(ShaderType, Clone, Copy, Default)]
struct Settings {
    map: Vec2,
    seconds: f32,
    sun: f32,
    reach: f32,
    sun_rays: u32,
    sky_rays: u32,
    land: u32,
    mirrors: u32,
}

#[derive(Resource)]
struct Gpu {
    settings: UniformBuffer<Settings>,
    /// The view and its depths; the same with several samples for each pixel; the things; and what each pass writes.
    view: [BindGroupLayoutDescriptor; 2],
    targets: [BindGroupLayoutDescriptor; 3],
    /// Passes for a picture with one sample for each pixel and with several.
    passes: HashMap<bool, [CachedComputePipelineId; 3]>,
    things: Option<(u32, BindGroupLayoutDescriptor, BindGroup)>,
    samplers: [Sampler; 2],
}

const PASSES: [&str; 3] = ["trace", "soften", "mirror"];

fn init(world: &mut World) {
    let scene = Scene::from_world(world);
    let device = world.resource::<RenderDevice>();
    let view = [false, true].map(|several| {
        let depth = if several {
            texture_depth_2d_multisampled()
        } else {
            texture_depth_2d()
        };
        BindGroupLayoutDescriptor::new(
            "rays_view",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::COMPUTE,
                (
                    uniform_buffer::<ViewUniform>(true),
                    uniform_buffer::<Settings>(false),
                    depth,
                ),
            ),
        )
    });
    let picture = || texture_2d(TextureSampleType::Float { filterable: true });
    let write = |format| texture_storage_2d(format, StorageTextureAccess::WriteOnly);
    let wide = TextureFormat::Rgba16Float;
    let layout =
        |entries: &[BindGroupLayoutEntry]| BindGroupLayoutDescriptor::new("rays_targets", entries);
    let stage = ShaderStages::COMPUTE;
    let smooth = || sampler(SamplerBindingType::Filtering);
    let targets = [
        layout(&BindGroupLayoutEntries::with_indices(
            stage,
            ((0, write(wide)),),
        )),
        layout(&BindGroupLayoutEntries::with_indices(
            stage,
            ((1, picture()), (2, write(wide))),
        )),
        layout(&BindGroupLayoutEntries::with_indices(
            stage,
            (
                (3, write(wide)),
                (4, write(TextureFormat::R32Float)),
                (5, picture()),
                (6, picture()),
                (7, smooth()),
            ),
        )),
    ];
    let make = |mode: ImageAddressMode| {
        device.create_sampler(
            &ImageSamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                mipmap_filter: ImageFilterMode::Linear,
                ..default()
            }
            .as_wgpu(),
        )
    };
    let samplers = [
        make(ImageAddressMode::Repeat),
        make(ImageAddressMode::ClampToEdge),
    ];
    world.insert_resource(Gpu {
        settings: UniformBuffer::from(Settings::default()),
        view,
        targets,
        passes: HashMap::default(),
        things: None,
        samplers,
    });
    world.insert_resource(scene);
}

fn prepare(
    mut gpu: ResMut<Gpu>,
    frame: Res<Frame>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
) {
    if !frame.on() {
        return;
    }
    let sky = matches!(frame.rays, Rays::Sky | Rays::All);
    gpu.settings.set(Settings {
        map: frame.map,
        seconds: frame.seconds,
        sun: SUN,
        reach: REACH,
        sun_rays: RAYS[0],
        sky_rays: if sky { RAYS[1] } else { 0 },
        land: frame.land.len() as u32,
        mirrors: u32::from(frame.rays == Rays::All),
    });
    gpu.settings.write_buffer(&device, &queue);
}

/// The things rays hit and all that is needed to know what they look like there.
fn things(
    scene: &Scene,
    solids: &Solids,
    device: &RenderDevice,
    cache: &PipelineCache,
    buffers: &RenderAssets<GpuShaderBuffer>,
    images: &RenderAssets<GpuImage>,
    fallback: &FallbackImage,
    sampler_: &Sampler,
) -> Option<(BindGroupLayoutDescriptor, BindGroup)> {
    let pictures: Vec<&wgpu::TextureView> = solids
        .pictures
        .iter()
        .map(|p| match images.get(p) {
            Some(image) => &*image.texture_view,
            None => &*fallback.d2.texture_view,
        })
        .collect();
    let list = || storage_buffer_read_only_sized(false, None);
    let layout = BindGroupLayoutDescriptor::new(
        "rays_things",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                acceleration_structure(),
                list(),
                list(),
                list(),
                list(),
                list(),
                texture_2d(TextureSampleType::Float { filterable: true })
                    .count(NonZeroU32::new(pictures.len() as u32)?),
                sampler(SamplerBindingType::Filtering),
            ),
        ),
    );
    let buffer = |handle: &Handle<_>| Some(&buffers.get(handle)?.buffer);
    let group = device.create_bind_group(
        "rays_things",
        &cache.get_bind_group_layout(&layout),
        &BindGroupEntries::sequential((
            scene.tlas.as_ref()?.as_binding(),
            buffer(&solids.copies)?.as_entire_binding(),
            scene.kinds.as_ref()?.as_entire_binding(),
            buffer(&solids.points)?.as_entire_binding(),
            buffer(&solids.paint)?.as_entire_binding(),
            buffer(&solids.indices)?.as_entire_binding(),
            pictures.as_slice(),
            sampler_,
        )),
    );
    Some((layout, group))
}

/// Builds what rays search, and follows them.
fn follow(
    view: ViewQuery<(
        &ViewUniformOffset,
        &ViewPrepassTextures,
        &Msaa,
        Option<&MainPassResolutionOverride>,
    )>,
    mut scene: ResMut<Scene>,
    mut gpu: ResMut<Gpu>,
    frame: Res<Frame>,
    uniforms: Res<ViewUniforms>,
    (buffers, images): (
        Res<RenderAssets<GpuShaderBuffer>>,
        Res<RenderAssets<GpuImage>>,
    ),
    fallback: Res<FallbackImage>,
    cache: Res<PipelineCache>,
    assets: Res<AssetServer>,
    mut ctx: RenderContext,
) {
    let (offset, depths, msaa, smaller) = view.into_inner();
    if !frame.on() || !scene.ready() {
        return;
    }
    let (Some(solids), Some(depth), Some(eye)) = (
        &frame.solids,
        depths.depth_only_view(),
        uniforms.uniforms.binding(),
    ) else {
        return;
    };
    let gpu = &mut *gpu;
    let device = ctx.render_device().clone();
    let Some(copies) = buffers.get(&solids.copies) else {
        return;
    };
    if !scene.build(&copies.buffer, &cache, &mut ctx) {
        return;
    }
    if gpu.things.as_ref().is_none_or(|t| t.0 != scene.version) {
        let made = things(
            &scene,
            solids,
            &device,
            &cache,
            &buffers,
            &images,
            &fallback,
            &gpu.samplers[0],
        );
        let Some((layout, group)) = made else {
            return;
        };
        gpu.things = Some((scene.version, layout, group));
    }
    let Some((_, layout, things)) = &gpu.things else {
        return;
    };
    let several = msaa.samples() > 1;
    let passes = *gpu.passes.entry(several).or_insert_with(|| {
        std::array::from_fn(|i| {
            cache.queue_compute_pipeline(ComputePipelineDescriptor {
                label: Some(PASSES[i].into()),
                layout: vec![
                    gpu.view[usize::from(several)].clone(),
                    layout.clone(),
                    gpu.targets[i].clone(),
                ],
                shader: assets.load(SHADER),
                shader_defs: if several {
                    vec!["SEVERAL".into()]
                } else {
                    vec![]
                },
                entry_point: Some(PASSES[i].into()),
                ..default()
            })
        })
    });
    let [Some(trace), Some(soften), Some(mirror)] = passes.map(|p| cache.get_compute_pipeline(p))
    else {
        return;
    };
    let Some(settings) = gpu.settings.binding() else {
        return;
    };
    let [Some(lit), Some(rough), Some(mirrored), Some(water_sun)] =
        SCREENS.map(|(handle, _)| images.get(&handle))
    else {
        return;
    };
    let eye = device.create_bind_group(
        "rays_view",
        &cache.get_bind_group_layout(&gpu.view[usize::from(several)]),
        &BindGroupEntries::sequential((eye, settings, depth)),
    );
    let target = |i: usize| cache.get_bind_group_layout(&gpu.targets[i]);
    let mut jobs = vec![
        (
            trace,
            "rays_trace",
            device.create_bind_group(
                "rays_trace",
                &target(0),
                &BindGroupEntries::with_indices(((0, &rough.texture_view),)),
            ),
        ),
        (
            soften,
            "rays_soften",
            device.create_bind_group(
                "rays_soften",
                &target(1),
                &BindGroupEntries::with_indices(((1, &rough.texture_view), (2, &lit.texture_view))),
            ),
        ),
    ];
    let sea = frame.sea.as_ref();
    let sea = sea.and_then(|sea| Some((images.get(&sea.depths)?, images.get(&sea.waves)?)));
    if let Some((depths, waves)) = sea {
        jobs.push((
            mirror,
            "rays_mirror",
            device.create_bind_group(
                "rays_mirror",
                &target(2),
                &BindGroupEntries::with_indices((
                    (3, &mirrored.texture_view),
                    (4, &water_sun.texture_view),
                    (5, &depths.texture_view),
                    (6, &waves.texture_view),
                    (7, &gpu.samplers[1]),
                )),
            ),
        ));
    }
    // With DLSS only a part of the textures is used.
    let size = lit.texture_descriptor.size;
    let size = smaller.map_or(UVec2::new(size.width, size.height), |s| s.0);
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    for (pipeline, name, group) in jobs {
        let mut pass = ctx
            .command_encoder()
            .begin_compute_pass(&ComputePassDescriptor {
                label: Some(name),
                timestamp_writes: None,
            });
        let span = diagnostics.pass_span(&mut pass, name);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &eye, &[offset.offset]);
        pass.set_bind_group(1, things, &[]);
        pass.set_bind_group(2, &group, &[]);
        pass.dispatch_workgroups(size.x.div_ceil(8), size.y.div_ceil(8), 1);
        span.end(&mut pass);
    }
}
