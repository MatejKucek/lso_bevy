//! DLSS of NVIDIA, for its RTX cards: the land is painted smaller than it is shown, each time shifted by a part of a
//! pixel, and a trained network makes one large and smooth picture of it and of those before. Off at the start, and
//! only there if the game was built with the feature `dlss` (docs/parts/look.md).
//!
//! To know where things were in the last picture it asks for a pass that writes down how far each pixel has moved;
//! `mass.wesl` does that for all units, with what `Step` says. What is soft or transparent is not in there.

use super::mass::Mass;
use crate::game::camera::{Above, Rig};
use crate::game::menu::Options;
#[cfg(feature = "dlss")]
use bevy::anti_alias::dlss as nvidia;
use bevy::camera::CameraMainTextureUsages;
use bevy::camera::visibility::VisibilitySystems;
use bevy::core_pipeline::prepass::MotionVectorPrepass;
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
use bevy::render::render_resource::TextureUsages;

/// How large the picture is that DLSS makes the one on the screen of.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Dlss {
    #[default]
    Off,
    /// As large as the screen; it only gets smoother. NVIDIA calls that DLAA.
    Native,
    Quality,
    Balanced,
    Performance,
}

impl Dlss {
    pub const ALL: [Dlss; 5] = [
        Dlss::Off,
        Dlss::Native,
        Dlss::Quality,
        Dlss::Balanced,
        Dlss::Performance,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Dlss::Off => "off",
            Dlss::Native => "DLAA",
            Dlss::Quality => "quality",
            Dlss::Balanced => "balanced",
            Dlss::Performance => "performance",
        }
    }

    /// One word for each, for files and the command line.
    pub fn word(self) -> &'static str {
        match self {
            Dlss::Native => "dlaa",
            other => other.name(),
        }
    }

    pub fn find(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.word() == word)
    }

    /// Width of the picture that is painted, as a share of the one that is shown. NVIDIA's library decides that by
    /// itself; here it is only needed to know how sharp textures have to be.
    fn share(self) -> f32 {
        match self {
            Dlss::Off | Dlss::Native => 1.0,
            Dlss::Quality => 1.0 / 1.5,
            Dlss::Balanced => 0.58,
            Dlss::Performance => 0.5,
        }
    }

    #[cfg(feature = "dlss")]
    fn mode(self) -> Option<nvidia::DlssPerfQualityMode> {
        use nvidia::DlssPerfQualityMode as Mode;
        Some(match self {
            Dlss::Off => return None,
            Dlss::Native => Mode::Dlaa,
            Dlss::Quality => Mode::Quality,
            Dlss::Balanced => Mode::Balanced,
            Dlss::Performance => Mode::Performance,
        })
    }
}

/// Whether the player can choose it at all.
#[derive(Resource, Clone, Copy)]
pub struct Able(pub bool);

/// Tells NVIDIA's library who asks. This has to come before Bevy's own plugins.
pub fn announce(app: &mut App) {
    #[cfg(feature = "dlss")]
    app.insert_resource(nvidia::DlssProjectId(bevy::asset::uuid::Uuid::from_u128(
        0x4c51_0b0e_93f4_4d7e_8f5b_1f0a_6a2c_7d31,
    )));
    #[cfg(not(feature = "dlss"))]
    let _ = app;
}

pub struct DlssPlugin;

impl Plugin for DlssPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Able(false)).add_systems(
            PostUpdate,
            // `rays::switch` knows from the options whether depths are still needed.
            switch
                .before(super::rays::switch)
                .before(VisibilitySystems::VisibilityPropagate),
        );
        #[cfg(feature = "dlss")]
        app.add_systems(PostUpdate, cut.after(switch));
    }

    #[cfg(feature = "dlss")]
    fn finish(&self, app: &mut App) {
        let world = app.world_mut();
        let able = world.contains_resource::<nvidia::DlssSuperResolutionSupported>();
        world.insert_resource(Able(able));
    }
}

/// Makes the choice of the player true.
fn switch(
    mut commands: Commands,
    mut options: ResMut<Options>,
    able: Res<Able>,
    mass: Option<ResMut<Mass>>,
    land: Single<Entity, With<Rig>>,
    cameras: Query<Entity, Or<(With<Rig>, With<Above>)>>,
    mut had: Local<Dlss>,
) {
    if !able.0 && options.dlss != Dlss::Off {
        warn!("DLSS is not there: it needs an RTX card and a build with the feature `dlss`");
        options.dlss = Dlss::Off;
    }
    let new = options.dlss;
    let on = new != Dlss::Off;
    if let Some(mut mass) = mass
        && mass.follows != on
    {
        mass.follows = on;
    }
    if *had == new {
        return;
    }
    *had = new;
    for camera in &cameras {
        let mut camera = commands.entity(camera);
        // Signs and panels go into the same textures as the land, so both cameras must want the same ones.
        let usages = CameraMainTextureUsages::default();
        if on {
            // It takes a picture with one sample for each pixel. `menu::apply` does the same, but maybe a frame later.
            camera.insert((Msaa::Off, usages.with(TextureUsages::STORAGE_BINDING)));
        } else {
            camera.insert(usages);
        }
    }
    let mut land = commands.entity(*land);
    if on {
        // As NVIDIA recommends. Bevy would work that out, too, but forgets it after one frame.
        land.insert(MipBias(new.share().log2() - 1.0));
    } else {
        land.remove::<(MipBias, TemporalJitter, MotionVectorPrepass)>();
    }
    #[cfg(feature = "dlss")]
    match new.mode() {
        Some(perf_quality_mode) => {
            land.insert(nvidia::Dlss::<nvidia::DlssSuperResolutionFeature> {
                perf_quality_mode,
                reset: true,
                ..default()
            });
        }
        None => {
            land.remove::<nvidia::Dlss<nvidia::DlssSuperResolutionFeature>>();
        }
    }
}

/// Lets the last pictures be forgotten when the camera jumps somewhere else; or they would shine through.
#[cfg(feature = "dlss")]
fn cut(
    camera: Single<(
        &Rig,
        &Transform,
        &mut nvidia::Dlss<nvidia::DlssSuperResolutionFeature>,
    )>,
    mut last: Local<Transform>,
) {
    let (rig, place, mut dlss) = camera.into_inner();
    if jumped(&last, place, rig.distance) {
        dlss.reset = true;
    }
    *last = *place;
}

/// Whether nobody could steer from one to the other within a frame.
#[cfg(any(feature = "dlss", test))]
fn jumped(from: &Transform, to: &Transform, distance: f32) -> bool {
    let way = from.translation.distance(to.translation);
    way > distance * 0.3 || from.forward().dot(*to.forward()) < 0.94
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_find_their_way_back() {
        for dlss in Dlss::ALL {
            assert_eq!(Dlss::find(dlss.word()), Some(dlss));
        }
        assert_eq!(Dlss::find("best"), None);
    }

    #[test]
    fn steering_is_no_jump() {
        let from = Transform::from_xyz(0.0, 400.0, 400.0).looking_at(Vec3::ZERO, Vec3::Y);
        let mut to = from;
        to.translation.x += 36.0;
        assert!(!jumped(&from, &to, 400.0));
        to.translation.x += 200.0;
        assert!(jumped(&from, &to, 400.0));
        let turned = from.looking_at(Vec3::new(300.0, 0.0, 0.0), Vec3::Y);
        assert!(jumped(&from, &turned, 400.0));
    }
}
