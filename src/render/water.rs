//! The sea and the lakes: one flat sheet whose shader makes waves, foam at the shore and the colour of the depth
//! (`WaterRenderSystem.cs`, `Water.fx`).

use super::rays;
use super::veil::Veil;
use crate::game::{Battle, Stage};
use crate::sim::terrain::Terrain;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::math::{ivec2, vec2};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use rayon::prelude::*;
use std::f32::consts::TAU;

pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExtension>;

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct WaterExtension {
    #[texture(100)]
    #[sampler(101)]
    depths: Handle<Image>,
    #[texture(102)]
    #[sampler(103)]
    waves: Handle<Image>,
    #[storage(120, read_only)]
    air: Handle<ShaderBuffer>,
    /// What rays have found: things that are mirrored, and how much of the sun is seen.
    #[texture(125)]
    mirror: Handle<Image>,
    #[texture(126, filterable = false)]
    sun: Handle<Image>,
    /// `heat`.
    #[texture(110)]
    #[sampler(111)]
    pub heat: Handle<Image>,
}

/// The pictures the water is made from, for the rays that it mirrors.
#[derive(Resource, Clone)]
pub struct Sea {
    pub depths: Handle<Image>,
    pub waves: Handle<Image>,
}

impl MaterialExtension for WaterExtension {
    fn fragment_shader() -> ShaderRef {
        "shaders/water.wesl".into()
    }
}

/// Most texels along the side of the picture of the depth.
const DEPTHS: i32 = 2048;
/// Texels along the side of the picture of the waves.
const WAVES: usize = 256;

pub fn setup(
    mut commands: Commands,
    battle: Res<Battle>,
    veil: Res<Veil>,
    heat: Res<super::heat::Heat>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
) {
    let sea = Sea {
        depths: images.add(depths(&battle.terrain)),
        waves: images.add(waves()),
    };
    commands.insert_resource(sea.clone());
    commands.spawn((
        Mesh3d(meshes.add(super::land::water(&battle.terrain))),
        MeshMaterial3d(materials.add(WaterMaterial {
            base: StandardMaterial {
                reflectance: 0.36,
                alpha_mode: AlphaMode::Blend,
                ..default()
            },
            extension: WaterExtension {
                depths: sea.depths,
                waves: sea.waves,
                air: veil.buffer.clone(),
                mirror: rays::MIRROR,
                sun: rays::WATER_SUN,
                heat: heat.none.clone(),
            },
        })),
        NotShadowCaster,
        DespawnOnExit(Stage::Match),
    ));
}

fn sampler(mode: ImageAddressMode, blend: u16) -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: mode,
        address_mode_v: mode,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: blend,
        ..default()
    })
}

fn area(side: UVec2) -> Extent3d {
    Extent3d {
        width: side.x,
        height: side.y,
        depth_or_array_layers: 1,
    }
}

/// How deep the natural ground lies under the water. Holes that somebody digs stay dry, so this never changes.
fn depths(terrain: &Terrain) -> Image {
    let coarse = (terrain.steps.max_element() / DEPTHS).max(1);
    let side = terrain.steps / coarse + 1;
    let mut bytes = Vec::with_capacity(side.element_product() as usize * 2);
    for y in 0..side.y {
        for x in 0..side.x {
            let c = ivec2(x, y) * coarse;
            let ground = terrain.at_step(c.x, c.y) + terrain.dug(c.x, c.y);
            bytes.extend(half(-ground).to_le_bytes());
        }
    }
    let mut image = Image::new(
        area(side.as_uvec2()),
        TextureDimension::D2,
        bytes,
        TextureFormat::R16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = sampler(ImageAddressMode::ClampToEdge, 1);
    image
}

/// 16 bit float of a depth; what is above the water by more than a little is all the same.
fn half(v: f32) -> u16 {
    let v = v.clamp(-8.0, 500.0);
    let bits = v.to_bits();
    let exponent = (bits >> 23 & 0xff) as i32 - 112;
    let sign = (bits >> 16 & 0x8000) as u16;
    if exponent <= 0 {
        return sign;
    }
    sign | (exponent as u16) << 10 | (bits >> 13 & 0x3ff) as u16
}

/// Slopes and height of the sea, made of waves that fit into the picture a whole number of times.
fn waves() -> Image {
    // The same numbers every time: a wave's direction and shift are taken from its place in the list.
    let mixed = |i: u32| {
        let h = (i + 1).wrapping_mul(0x9E37_79B1);
        ((h ^ h >> 15).wrapping_mul(0x2C1B_3C6D) >> 8) as f32 / (1 << 24) as f32
    };
    let list: Vec<(Vec2, f32, f32)> = (0..56)
        .map(|i| {
            let long = 1.5 + 22.0 * (i as f32 / 56.0).powf(1.6);
            // Most of them go the same way, more or less.
            let turn = (mixed(i * 3) - 0.5) * 2.6;
            let way = (Vec2::from_angle(turn) * long).round();
            (
                way,
                mixed(i * 3 + 1) * TAU,
                1.0 / way.length().max(1.0).powf(1.15),
            )
        })
        .filter(|w| w.0 != Vec2::ZERO)
        .collect();
    let side = WAVES;
    let mut texels = vec![Vec3::ZERO; side * side];
    texels.par_iter_mut().enumerate().for_each(|(i, sum)| {
        let p = vec2((i % side) as f32, (i / side) as f32) / side as f32 * TAU;
        for (way, shift, much) in &list {
            let (sin, cos) = (way.dot(p) + shift).sin_cos();
            *sum += (*way * cos).extend(sin) * *much;
        }
    });
    let most = |part: fn(&Vec3) -> f32| texels.iter().map(|t| part(t).abs()).fold(0.0, f32::max);
    let scale = vec2(most(|t| t.x).max(most(|t| t.y)), most(|t| t.z));
    texels
        .iter_mut()
        .for_each(|t| *t /= vec2(scale.x, scale.x).extend(scale.y));

    let mut bytes = Vec::new();
    let mut size = side;
    let mut levels = 0;
    loop {
        let part = |v: f32| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        bytes.extend(
            texels
                .iter()
                .flat_map(|t| [part(t.x), part(t.y), part(t.z), 255]),
        );
        levels += 1;
        if size == 1 {
            break;
        }
        let old = std::mem::take(&mut texels);
        size /= 2;
        for y in 0..size {
            for x in 0..size {
                let at = |dx: usize, dy: usize| old[(y * 2 + dy) * size * 2 + x * 2 + dx];
                texels.push((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25);
            }
        }
    }
    let mut image = Image::new_uninit(
        area(UVec2::splat(side as u32)),
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = levels;
    image.data = Some(bytes);
    image.sampler = sampler(ImageAddressMode::Repeat, 8);
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The picture repeats without a seam and has all its smaller sizes.
    #[test]
    fn waves_repeat() {
        let image = waves();
        let data = image.data.unwrap();
        let texels: usize = (0..9).map(|i| (WAVES >> i).pow(2)).sum();
        assert_eq!(data.len(), texels * 4);
        let height = |x: usize, y: usize| i32::from(data[(y * WAVES + x) * 4 + 2]);
        for i in 0..WAVES {
            assert!((height(0, i) - height(WAVES - 1, i)).abs() < 40);
            assert!((height(i, 0) - height(i, WAVES - 1)).abs() < 40);
        }
    }

    #[test]
    fn depths_as_half_floats() {
        assert_eq!(half(1.0), 0x3C00);
        assert_eq!(half(-2.0), 0xC000);
        assert_eq!(half(0.0), 0);
        assert_eq!(half(8.5), 0x4840);
    }
}
