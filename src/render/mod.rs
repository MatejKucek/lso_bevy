//! Everything that turns the simulation into pictures.

pub mod city;
pub mod colors;
pub mod contour;
pub mod dlss;
pub mod doors;
pub mod effects;
pub mod film;
pub mod fires;
pub mod forest;
pub mod grain;
pub mod ground;
pub mod heat;
pub mod icons;
pub mod land;
pub mod launch;
pub mod looks;
pub mod mass;
pub mod models;
pub mod orbital;
pub mod overlays;
pub mod pace;
pub mod paving;
pub mod portrait;
pub mod puffs;
pub mod rays;
pub mod rotors;
pub mod ruins;
pub mod signs;
pub mod things;
pub mod trails;
pub mod units;
pub mod upload;
pub mod veil;
pub mod water;
pub mod weather;
pub mod works;

use crate::game::Stage;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{Backends, InstanceFlags, WgpuSettings};
use bevy::sprite_render::Material2dPlugin;

pub struct PicturePlugin;

impl Plugin for PicturePlugin {
    fn build(&self, app: &mut App) {
        pace::one_by_one(app);
        app.add_plugins((
            upload::UploadPlugin,
            film::FilmPlugin,
            rays::RaysPlugin,
            dlss::DlssPlugin,
            MaterialPlugin::<mass::MassMaterial>::default(),
            MaterialPlugin::<ground::GroundMaterial>::default(),
            MaterialPlugin::<puffs::PuffMaterial>::default(),
            MaterialPlugin::<veil::VeiledMaterial>::default(),
            MaterialPlugin::<water::WaterMaterial>::default(),
            MaterialPlugin::<trails::TrailMaterial>::default(),
            MaterialPlugin::<weather::DropMaterial>::default(),
            Material2dPlugin::<icons::IconMaterial>::default(),
        ))
        .init_resource::<portrait::Studio>()
        .init_resource::<units::Traces>()
        .init_resource::<ground::Shown>()
        .init_resource::<forest::Forest>()
        .init_resource::<city::Town>()
        .init_resource::<things::Scenery>()
        .init_resource::<veil::Veil>()
        .init_resource::<works::Shown>()
        .init_resource::<paving::Paved>()
        .init_resource::<overlays::Sheets>()
        .init_resource::<heat::Heat>()
        .init_resource::<signs::Engineers>()
        .init_gizmo_group::<overlays::Reach>()
        .init_gizmo_group::<overlays::Front>()
        .init_gizmo_group::<overlays::Ways>()
        .insert_resource(GlobalAmbientLight::NONE)
        .add_systems(
            Startup,
            (units::setup, icons::setup, overlays::setup, puffs::setup),
        )
        .add_systems(
            OnEnter(Stage::Match),
            (
                ground::setup,
                water::setup,
                weather::setup,
                trails::setup,
                fires::setup,
            ),
        )
        .add_systems(OnExit(Stage::Match), (forget, overlays::clear))
        .add_systems(
            Update,
            (
                (veil::spread, weather::blow, weather::keep_light).chain(),
                (forest::grow, land::shape, city::build).chain(),
                ground::buildings,
                ground::rise,
                (ruins::fall, doors::swing, signs::find_engineers),
                paving::pave,
                (works::earthworks, works::gates, works::borders),
                trails::leave,
                (overlays::survey, overlays::draw, heat::show).chain(),
                (units::learn, units::draw, fires::shine).chain(),
            )
                .chain()
                .after(crate::game::Controls)
                .run_if(in_state(Stage::Match)),
        );
    }
}

/// Nothing of a match that is over stays in the picture.
fn forget(
    mut commands: Commands,
    mut traces: ResMut<units::Traces>,
    mut shown: ResMut<ground::Shown>,
    mut forest: ResMut<forest::Forest>,
    mut town: ResMut<city::Town>,
    mut works: ResMut<works::Shown>,
    mut paved: ResMut<paving::Paved>,
    mut veil: ResMut<veil::Veil>,
    mut scenery: ResMut<things::Scenery>,
) {
    *traces = default();
    scenery.0.clear();
    scenery.1.clear();
    shown.clear(&mut commands);
    forest.clear(&mut commands);
    *town = default();
    works.clear(&mut commands);
    *paved = default();
    veil.first = true;
}

/// Bevy prepares every draw call here itself, so the graphics library need not check them again on the card.
pub fn plugin() -> RenderPlugin {
    let mut settings = WgpuSettings::default();
    if std::env::var_os("WGPU_BACKEND").is_none() {
        settings.backends = Some(Backends::VULKAN | Backends::METAL);
        settings
            .instance_flags
            .remove(InstanceFlags::VALIDATION_INDIRECT_CALL);
    }
    RenderPlugin {
        render_creation: settings.into(),
        ..default()
    }
}
