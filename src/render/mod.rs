//! Everything that turns the simulation into pictures.

pub mod airfield;
pub mod city;
pub mod effects;
pub mod forest;
pub mod ground;
pub mod icons;
pub mod land;
pub mod looks;
pub mod mass;
pub mod models;
pub mod orbital;
pub mod puffs;
pub mod units;
pub mod upload;
pub mod veil;
pub mod works;

use crate::game::Stage;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{Backends, InstanceFlags, WgpuSettings};
use bevy::sprite_render::Material2dPlugin;

pub struct PicturePlugin;

impl Plugin for PicturePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            upload::UploadPlugin,
            MaterialPlugin::<mass::MassMaterial>::default(),
            MaterialPlugin::<ground::GroundMaterial>::default(),
            MaterialPlugin::<puffs::PuffMaterial>::default(),
            MaterialPlugin::<veil::VeiledMaterial>::default(),
            Material2dPlugin::<icons::IconMaterial>::default(),
        ))
        .init_resource::<units::Traces>()
        .init_resource::<ground::Shown>()
        .init_resource::<forest::Forest>()
        .init_resource::<city::Town>()
        .init_resource::<veil::Veil>()
        .init_resource::<works::Shown>()
        .init_resource::<airfield::Paved>()
        .insert_resource(GlobalAmbientLight::NONE)
        .add_systems(Startup, (units::setup, icons::setup, puffs::setup))
        .add_systems(OnEnter(Stage::Match), ground::setup)
        .add_systems(OnExit(Stage::Match), forget)
        .add_systems(
            Update,
            (
                veil::spread,
                (forest::grow, land::shape, city::build).chain(),
                ground::buildings,
                ground::rise,
                airfield::pave,
                (works::earthworks, works::gates, works::borders),
                (units::learn, units::draw).chain(),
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
    mut paved: ResMut<airfield::Paved>,
    mut veil: ResMut<veil::Veil>,
) {
    *traces = default();
    shown.clear(&mut commands);
    forest.clear(&mut commands);
    town.clear(&mut commands);
    works.clear(&mut commands);
    paved.clear(&mut commands);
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
