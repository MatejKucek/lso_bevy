//! Weather: how thick clouds and haze are, whether the ground is wet or white, and what falls from the sky
//! (`WeatherSystem.cs`, `PrecipitationSystem.cs`). It is only in the picture, the simulation knows nothing of it.

use super::upload::Uploads;
use super::veil::Veil;
use crate::game::camera::Rig;
use crate::game::menu::Options;
use crate::game::{Battle, Stage};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::atmosphere::{Falloff, PhaseFunction, ScatteringMedium, ScatteringTerm};
use bevy::light::light_consts::lux;
use bevy::light::{Atmosphere, EnvironmentMapLight, GeneratedEnvironmentMapLight};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Weather {
    #[default]
    Clear,
    Overcast,
    Rain,
    Snow,
    Fog,
}

impl Weather {
    pub const ALL: [Weather; 5] = [
        Weather::Clear,
        Weather::Overcast,
        Weather::Rain,
        Weather::Snow,
        Weather::Fog,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Weather::Clear => "clear",
            Weather::Overcast => "overcast",
            Weather::Rain => "rain",
            Weather::Snow => "snow",
            Weather::Fog => "fog",
        }
    }

    fn look(self) -> Look {
        let clear = Look {
            clouds: 0.0,
            sun: 1.0,
            cover: 0.52,
            shade: 0.34,
            haze: 1.35e-4,
            height: 800.0,
            power: 1.6,
            wet: 0.0,
            snow: 0.0,
            drops: 0.0,
            beams: 1.0,
        };
        let dull = Look {
            clouds: 1.5,
            sun: 2.8,
            cover: 0.45,
            shade: 0.16,
            haze: 1.8e-4,
            beams: 0.0,
            ..clear
        };
        match self {
            Weather::Clear => clear,
            Weather::Overcast => dull,
            Weather::Rain => Look {
                clouds: 2.0,
                sun: 3.2,
                haze: 2.1e-4,
                power: 1.4,
                wet: 1.0,
                drops: 1.0,
                ..dull
            },
            Weather::Snow => Look {
                haze: 2.1e-4,
                power: 1.4,
                snow: 0.9,
                drops: 2.0,
                ..dull
            },
            Weather::Fog => Look {
                haze: 5.5e-4,
                height: 220.0,
                power: 1.0,
                ..dull
            },
        }
    }
}

/// What a weather is made of.
struct Look {
    /// How thick the layer of clouds high above is: at 1 about a third of the sun's light gets straight through.
    clouds: f32,
    /// How strong the sun is. The eye gets used to a dull day, so it is stronger behind clouds.
    sun: f32,
    /// Shadows of single clouds: how much of the sky is free of them, and how dark they are.
    cover: f32,
    shade: f32,
    /// Haze per metre at the ground, the height at which there is a third of that, and how sudden it comes.
    haze: f32,
    height: f32,
    power: f32,
    wet: f32,
    snow: f32,
    /// 1 for rain, 2 for snow.
    drops: f32,
    /// How much of the sun's own light hangs in the haze before it; none where clouds hide it.
    beams: f32,
}

/// Air with a layer of clouds in it.
pub fn medium(clouds: f32) -> ScatteringMedium {
    let mut air = ScatteringMedium::earth(256, 256);
    if clouds > 0.0 {
        // Clouds hide the blue of the sky above them.
        air.terms[0].scattering *= 0.3;
        air.terms[2].absorption = Vec3::ZERO;
        // 25 to 45 km above the ground, where 1 is the ground and 0 the end of the air at 100 km. Lower ones would be
        // so thick towards the horizon that the numbers of Bevy's sky are no longer exact enough.
        air.terms.push(ScatteringTerm {
            absorption: Vec3::ZERO,
            scattering: Vec3::splat(clouds / 10_000.0),
            falloff: Falloff::Tent {
                center: 0.65,
                width: 0.2,
            },
            phase: PhaseFunction::Mie { asymmetry: 0.5 },
        });
    }
    air
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct DropMaterial {
    #[storage(120, read_only)]
    air: Handle<ShaderBuffer>,
}

const SHADER: &str = "shaders/drops.wesl";

impl Material for DropMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    /// In front of water and smoke, which are transparent, too.
    fn depth_bias(&self) -> f32 {
        2e6
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// All drops or flakes together.
#[derive(Component)]
pub struct Drops;

const DROPS: u32 = 12_000;
/// From higher than this one sees none.
const HIGHEST: f32 = 900.0;

pub fn setup(
    mut commands: Commands,
    veil: Res<Veil>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<DropMaterial>>,
) {
    let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]];
    let positions: Vec<[f32; 3]> = (0..DROPS)
        .flat_map(|n| corners.map(|[x, y]| [x, y, n as f32]))
        .collect();
    let indices: Vec<u32> = (0..DROPS)
        .flat_map(|n| [0, 1, 2, 0, 2, 3].map(|i| i + n * 4))
        .collect();
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_indices(Indices::U32(indices));
    commands.spawn((
        Drops,
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(materials.add(DropMaterial {
            air: veil.buffer.clone(),
        })),
        NoFrustumCulling,
        NotShadowCaster,
        NotShadowReceiver,
        Visibility::Hidden,
        DespawnOnExit(Stage::Match),
    ));
}

/// Seconds after which the light of the sky is worked out anew, and how long that goes on.
const LIGHT_EVERY: f32 = 10.0;
const LIGHT_WORKS: f32 = 0.5;

/// Makes light and air those of the chosen weather, and tells the shaders.
#[expect(clippy::too_many_arguments, reason = "everything the weather touches")]
pub fn blow(
    options: Res<Options>,
    time: Res<Time>,
    battle: Res<Battle>,
    mut veil: ResMut<Veil>,
    mut uploads: ResMut<Uploads>,
    mut media: ResMut<Assets<ScatteringMedium>>,
    mut skies: Query<&mut Atmosphere>,
    mut suns: Query<&mut DirectionalLight>,
    mut drops: Query<&mut Visibility, With<Drops>>,
    camera: Single<&Transform, With<Rig>>,
    mut now: Local<Option<Weather>>,
) {
    let look = options.weather.look();
    let fresh = skies.iter().any(|sky| !media.contains(&sky.medium))
        || skies.iter_mut().any(|s| s.is_added());
    if *now != Some(options.weather) || fresh {
        *now = Some(options.weather);
        for mut sky in &mut skies {
            sky.medium = media.add(medium(look.clouds));
        }
        for mut sun in &mut suns {
            sun.illuminance = lux::RAW_SUNLIGHT * look.sun;
        }
    }
    let falls = look.drops > 0.0 && camera.translation.y < HIGHEST;
    for mut shown in &mut drops {
        shown.set_if_neq(if falls {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
    }
    let seconds = time.elapsed_secs();
    let wind = Vec2::new(11.0, 4.0) * seconds;
    let numbers = [
        look.beams,
        seconds,
        battle.terrain.size().x,
        wind.x,
        wind.y,
        look.cover,
        look.shade,
        // Large maps are looked at from farther away.
        look.haze / battle.terrain.scale(),
        look.height,
        look.power,
        look.wet,
        look.snow,
        look.drops,
    ];
    veil.weather(&numbers, &mut uploads);
}

/// The light that falls from the whole sky on everything. The engine works it out in every frame, one of its dearest
/// steps, but it only changes with the weather and a little with the height of the camera: keep what it found, and
/// let it look again now and then.
pub fn keep_light(
    mut commands: Commands,
    options: Res<Options>,
    time: Res<Time<Real>>,
    camera: Single<(Entity, Option<&GeneratedEnvironmentMapLight>), With<EnvironmentMapLight>>,
    mut kept: Local<Option<GeneratedEnvironmentMapLight>>,
    mut state: Local<(Option<Weather>, f32)>,
) {
    let (camera, working) = *camera;
    let (weather, since) = &mut *state;
    // Several frames in any case, however long they are.
    *since += time.delta_secs().min(0.05);
    if *weather != Some(options.weather) || *since > LIGHT_EVERY {
        // At the very start the shaders for it may still be in the making.
        *since = if weather.is_none() { -3.0 } else { 0.0 };
        *weather = Some(options.weather);
    }
    match working {
        Some(light) if *since > LIGHT_WORKS => {
            *kept = Some(light.clone());
            commands
                .entity(camera)
                .remove::<GeneratedEnvironmentMapLight>();
        }
        None if *since <= LIGHT_WORKS => {
            if let Some(light) = kept.take() {
                commands.entity(camera).insert(light);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The curve of the clouds lies inside the air, or the sky would stay blue.
    #[test]
    fn clouds_are_in_the_air() {
        assert_eq!(medium(0.0).terms.len(), 3);
        let clouds = &medium(1.0).terms[3];
        assert_eq!(clouds.falloff.sample(0.65), 1.0);
        assert_eq!(clouds.falloff.sample(1.0), 0.0);
        for weather in Weather::ALL {
            let look = weather.look();
            assert!(look.haze * look.height < 0.3, "one sees nothing from above");
        }
    }
}
