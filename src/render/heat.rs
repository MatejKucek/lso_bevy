//! Where the oil and the ore are, as colours over land, sea and the small map: violet is little, yellow is the most, and
//! grey is nothing at all. One can switch it on, and it comes by itself while one looks for a place to drill or dig.

use super::ground::GroundMaterial;
use super::water::WaterMaterial;
use crate::game::Battle;
use crate::game::minimap::{Fit, SIDE};
use crate::game::overlays::{Layer, Layers, sought};
use crate::game::select::Pointer;
use crate::sim::buildings::BuildingKind;
use crate::sim::riches::{DRY, Riches, rate};
use crate::sim::terrain::Terrain;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::math::{ivec2, vec2, vec3};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use rayon::prelude::*;
use std::sync::Arc;

/// Metres to a texel at least, and most texels along a side.
const FINE: f32 = 8.0;
const MOST: f32 = 1024.0;
/// What is violet and what is yellow: oil per second, and how many times the usual ore.
const OIL: [f32; 2] = [0.1, 10.0];
const ORE: [f32; 2] = [0.4, 4.2];

struct Sheet {
    picture: Handle<Image>,
    small: Vec<[u8; 4]>,
}

#[derive(Resource)]
pub struct Heat {
    /// A picture of nothing.
    pub none: Handle<Image>,
    of: Option<Arc<Riches>>,
    made: [Option<Sheet>; 2],
    shown: Option<usize>,
}

impl FromWorld for Heat {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        Self {
            none: images.add(picture(UVec2::ONE, vec![0; 4])),
            of: None,
            made: [None, None],
            shown: None,
        }
    }
}

impl Heat {
    /// Its colours for the small map, if it is on.
    pub fn small(&self) -> Option<&[[u8; 4]]> {
        Some(&self.made[self.shown?].as_ref()?.small)
    }
}

fn picture(side: UVec2, texels: Vec<u8>) -> Image {
    let size = Extent3d {
        width: side.x,
        height: side.y,
        depth_or_array_layers: 1,
    };
    let mut image = Image::new(
        size,
        TextureDimension::D2,
        texels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

/// From little to much, 0 to 1.
fn ramp(share: f32) -> Vec3 {
    const STOPS: [Vec3; 5] = [
        vec3(0.22, 0.08, 0.42),
        vec3(0.52, 0.12, 0.50),
        vec3(0.86, 0.26, 0.32),
        vec3(0.98, 0.60, 0.16),
        vec3(1.0, 0.96, 0.52),
    ];
    let at = share.clamp(0.0, 1.0) * 4.0;
    let i = (at as usize).min(3);
    STOPS[i].lerp(STOPS[i + 1], at - i as f32)
}

/// Colour of a place, and how much it covers.
fn shade(terrain: &Terrain, layer: Layer, p: Vec2) -> [u8; 4] {
    let (much, [low, high], nothing) = if layer == Layer::Oil {
        let wet = terrain.nature(p) < -0.6;
        let kind = [BuildingKind::Refinery, BuildingKind::OilRig][usize::from(wet)];
        (rate(terrain, kind, p), OIL, !wet && terrain.oil(p) < DRY)
    } else {
        (terrain.ore(p), ORE, terrain.nature(p) < 0.0)
    };
    if nothing {
        return [40, 44, 50, 150];
    }
    // A rig can bring a hundred times as much as another one. Ore does not differ as much, and in the mountains the veins
    // are to be seen.
    let share = match layer {
        Layer::Oil => (much / low).max(1.0).ln() / (high / low).ln(),
        _ => ((much - low) / (high - low)).max(0.0).powf(0.75),
    };
    let share = share.min(1.0);
    let c = ramp(share) * 255.0;
    [
        c.x as u8,
        c.y as u8,
        c.z as u8,
        (165.0 + 45.0 * share) as u8,
    ]
}

fn sheet(terrain: &Terrain, layer: Layer, images: &mut Assets<Image>) -> Sheet {
    let size = terrain.size();
    let texel = FINE.max(size.max_element() / MOST);
    let side = (size / texel).round().as_ivec2();
    let texels = (0..side.x * side.y).into_par_iter().flat_map_iter(|i| {
        let c = ivec2(i % side.x, i / side.x).as_vec2() + 0.5;
        shade(terrain, layer, c / side.as_vec2() * size)
    });
    let picture = images.add(picture(side.as_uvec2(), texels.collect()));
    let fit = Fit::new(size, SIDE);
    let small = (0..SIDE * SIDE).map(|i| {
        let pixel = vec2((i % SIDE) as f32, (i / SIDE) as f32) + 0.5;
        fit.place(pixel)
            .map_or([0; 4], |p| shade(terrain, layer, p))
    });
    Sheet {
        small: small.collect(),
        picture,
    }
}

/// Gives the land and the sea the picture of what is looked for.
pub fn show(
    battle: Res<Battle>,
    layers: Res<Layers>,
    pointer: Res<Pointer>,
    mut heat: ResMut<Heat>,
    mut images: ResMut<Assets<Image>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    mut waters: ResMut<Assets<WaterMaterial>>,
) {
    let terrain = &*battle.terrain;
    if !heat
        .of
        .as_ref()
        .is_some_and(|of| Arc::ptr_eq(of, &terrain.riches))
    {
        (heat.of, heat.made) = (Some(terrain.riches.clone()), [None, None]);
    }
    let layer = sought(*layers, &pointer);
    let shown = layer.map(|l| usize::from(l == Layer::Ore));
    if heat.shown != shown {
        heat.shown = shown;
    }
    let want = match (layer, shown) {
        (Some(layer), Some(i)) => {
            if heat.made[i].is_none() {
                heat.made[i] = Some(sheet(terrain, layer, &mut images));
            }
            heat.made[i].as_ref().map(|s| s.picture.clone())
        }
        _ => None,
    };
    let want = want.unwrap_or_else(|| heat.none.clone());
    // Touching a material makes it anew, so only when something changes.
    let others = grounds.iter().filter(|(_, m)| m.extension.heat != want);
    for id in others.map(|(id, _)| id).collect::<Vec<_>>() {
        if let Some(mut material) = grounds.get_mut(id) {
            material.extension.heat = want.clone();
        }
    }
    let others = waters.iter().filter(|(_, m)| m.extension.heat != want);
    for id in others.map(|(id, _)| id).collect::<Vec<_>>() {
        if let Some(mut material) = waters.get_mut(id) {
            material.extension.heat = want.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// More is always lighter, so that it can be told without knowing the colours.
    #[test]
    fn the_ramp_gets_lighter() {
        let light = |c: Vec3| c.dot(vec3(0.21, 0.72, 0.07));
        let all: Vec<f32> = (0..=20).map(|i| light(ramp(i as f32 / 20.0))).collect();
        assert!(all.windows(2).all(|w| w[1] > w[0]), "{all:?}");
    }
}
