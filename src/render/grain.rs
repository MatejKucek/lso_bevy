//! Pictures of asphalt and concrete, worked out when a match begins: the grain of both, cracks and stains, and
//! digits to paint on the ground. All but the digits repeat without a seam.

use super::land::spread;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::{IVec2, ivec2, vec2};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

const SIDE: usize = 1024;

/// Two random numbers for this corner of a grid that repeats after `count` corners.
fn dice(p: IVec2, count: i32, seed: u32) -> Vec2 {
    let q = p.rem_euclid(IVec2::splat(count)).as_uvec2();
    let mut h = q.x.wrapping_mul(0x9E37_79B1) ^ q.y.wrapping_mul(0x85EB_CA77) ^ seed;
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    vec2((h & 0xffff) as f32, (h >> 16) as f32) / 65535.0
}

/// Soft noise from 0 to 1 with `count` waves along the side; `p` runs from 0 to 1.
fn noise(p: Vec2, count: i32, seed: u32) -> f32 {
    let q = p * count as f32;
    let i = q.floor();
    let f = q - i;
    let u = f * f * (3.0 - 2.0 * f);
    let at = |x: i32, y: i32| dice(i.as_ivec2() + ivec2(x, y), count, seed).x;
    let upper = at(0, 0) + (at(1, 0) - at(0, 0)) * u.x;
    let lower = at(0, 1) + (at(1, 1) - at(0, 1)) * u.x;
    upper + (lower - upper) * u.y
}

fn layers(p: Vec2, count: i32, seed: u32) -> f32 {
    noise(p, count, seed) * 0.5
        + noise(p, count * 2, seed + 1) * 0.3
        + noise(p, count * 4, seed + 2) * 0.2
}

/// Stones: how far it is to the nearest one, to the edge between it and the next, both in cells, and its number.
fn stones(p: Vec2, count: i32, seed: u32) -> (f32, f32, f32) {
    let q = p * count as f32;
    let i = q.floor().as_ivec2();
    let (mut first, mut second, mut number) = (f32::MAX, f32::MAX, 0.0);
    for y in -1..=1 {
        for x in -1..=1 {
            let c = i + ivec2(x, y);
            let roll = dice(c, count, seed);
            let far = (c.as_vec2() + roll).distance(q);
            if far < first {
                (second, first, number) = (first, far, roll.y);
            } else {
                second = second.min(far);
            }
        }
    }
    (first, second - first, number)
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Rows of texels, made by all threads.
fn rows(job: impl Fn(usize, usize) -> [f32; 4] + Sync) -> Vec<[f32; 4]> {
    spread(SIDE, |y| (0..SIDE).map(|x| job(x, y)).collect::<Vec<_>>()).concat()
}

fn place(x: usize, y: usize) -> Vec2 {
    (vec2(x as f32, y as f32) + 0.5) / SIDE as f32
}

/// Brightness, slope along x and y, and roughness, from the first and the last of these and the height.
fn relief(texels: Vec<[f32; 4]>, steep: f32) -> Vec<[f32; 4]> {
    let height = |x: usize, y: usize| texels[(y % SIDE) * SIDE + x % SIDE][1];
    rows(|x, y| {
        let [tone, _, _, rough] = texels[y * SIDE + x];
        let slope = vec2(
            height(x + SIDE - 1, y) - height(x + 1, y),
            height(x, y + SIDE - 1) - height(x, y + 1),
        );
        let slope = (slope * steep * 0.5 + 0.5).clamp(Vec2::ZERO, Vec2::ONE);
        [tone, slope.x, slope.y, rough]
    })
}

/// Small stones in tar.
fn asphalt() -> Vec<[f32; 4]> {
    let texels = rows(|x, y| {
        let p = place(x, y);
        let (near, _, number) = stones(p, 150, 11);
        let (small, _, other) = stones(p, 290, 12);
        let stone = smooth(0.55, 0.25, near) * smooth(0.25, 0.45, number);
        let grit = smooth(0.5, 0.2, small) * 0.5;
        let height = stone.max(grit) + layers(p, 40, 13) * 0.3;
        let tone = 0.34 + stone * (0.12 + 0.4 * number) + grit * 0.25 * other
            - 0.10 * smooth(0.55, 0.75, layers(p, 9, 14));
        [tone, height, 0.0, 0.92 - stone * 0.22]
    });
    relief(texels, 1.6)
}

/// Fine sand, brushed across, with small holes.
fn concrete() -> Vec<[f32; 4]> {
    let texels = rows(|x, y| {
        let p = place(x, y);
        let (near, _, number) = stones(p, 90, 21);
        let hole = smooth(0.22, 0.1, near) * smooth(0.72, 0.8, number);
        let brush = noise(vec2(p.x, p.y * 0.125), 512, 22);
        let sand = noise(p, 400, 23);
        let cloud = layers(p, 6, 24);
        let height = sand * 0.35 + brush * 0.25 - hole * 1.4;
        let tone = 0.42 + cloud * 0.22 + sand * 0.07 + brush * 0.04 - hole * 0.28;
        [tone, height, 0.0, 0.80 + sand * 0.12]
    });
    relief(texels, 0.9)
}

/// Cracks, a net of finer ones, stains, and spots of oil.
fn wear() -> Vec<[f32; 4]> {
    rows(|x, y| {
        let p = place(x, y);
        let bend = vec2(layers(p, 12, 31), layers(p, 12, 41)) - 0.5;
        let fray = vec2(noise(p, 90, 33), noise(p, 90, 34)) - 0.5;
        let q = p + bend * 0.07 + fray * 0.006;
        let (_, edge, number) = stones(q, 6, 35);
        let broken = smooth(0.42, 0.58, layers(p, 8, 36) + (number - 0.5) * 0.2);
        let crack = smooth(0.022, 0.006, edge) * broken;
        let (_, edge, _) = stones(q, 34, 37);
        let net = smooth(0.10, 0.03, edge) * smooth(0.60, 0.72, layers(p, 7, 38));
        let (near, _, number) = stones(p + fray * 0.004, 22, 39);
        // A few large ones and many small ones, more in some places than in others.
        let size = 0.05 + 0.34 * (number * 7.3).fract().powi(3);
        let often = 0.72 - 0.35 * smooth(0.45, 0.7, layers(p, 4, 42));
        let oil = smooth(size, size * 0.3, near) * smooth(often, often + 0.2, number);
        [crack, net, layers(p, 5, 40), oil]
    })
}

/// The strokes of each digit in a box that is 0.6 wide and 1 high, y upwards.
fn strokes(digit: usize) -> Vec<Vec<Vec2>> {
    let bow = |x: f32, y: f32, wide: f32, high: f32, from: f32, to: f32| -> Vec<Vec2> {
        (0..=24)
            .map(|i| {
                let way = Vec2::from_angle((from + (to - from) * i as f32 / 24.0).to_radians());
                vec2(x, y) + way * vec2(wide, high)
            })
            .collect()
    };
    let line = |points: &[(f32, f32)]| points.iter().map(|p| Vec2::from(*p)).collect::<Vec<_>>();
    match digit {
        0 => vec![bow(0.3, 0.5, 0.27, 0.5, 0.0, 360.0)],
        1 => vec![line(&[(0.1, 0.8), (0.33, 1.0), (0.33, 0.0)])],
        2 => {
            let mut all = bow(0.3, 0.72, 0.27, 0.28, 170.0, -40.0);
            all.extend(line(&[(0.02, 0.0), (0.6, 0.0)]));
            vec![all]
        }
        3 => vec![
            bow(0.28, 0.76, 0.25, 0.24, 150.0, -90.0),
            bow(0.28, 0.26, 0.29, 0.26, 90.0, -150.0),
        ],
        4 => vec![line(&[(0.45, 0.0), (0.45, 1.0), (0.0, 0.3), (0.62, 0.3)])],
        5 => {
            let mut all = line(&[(0.55, 1.0), (0.09, 1.0), (0.06, 0.54)]);
            all.extend(bow(0.28, 0.31, 0.29, 0.31, 130.0, -150.0));
            vec![all]
        }
        6 => vec![
            bow(0.3, 0.3, 0.27, 0.3, 0.0, 360.0),
            line(&[(0.03, 0.32), (0.08, 0.62), (0.22, 0.86), (0.46, 1.0)]),
        ],
        7 => vec![line(&[(0.0, 1.0), (0.6, 1.0), (0.2, 0.0)])],
        8 => vec![
            bow(0.3, 0.76, 0.23, 0.24, 0.0, 360.0),
            bow(0.3, 0.27, 0.28, 0.27, 0.0, 360.0),
        ],
        _ => {
            let turned = |stroke: Vec<Vec2>| stroke.iter().map(|p| vec2(0.6, 1.0) - *p).collect();
            strokes(6).into_iter().map(turned).collect()
        }
    }
}

/// Ten digits in squares, four in a row; each is 0.8 of its square high.
fn digits() -> Vec<[f32; 4]> {
    let all: Vec<_> = (0..10).map(strokes).collect();
    rows(|x, y| {
        let square = SIDE / 4;
        let digit = y / square * 4 + x / square;
        let Some(strokes) = all.get(digit) else {
            return [0.0; 4];
        };
        let q = (vec2((x % square) as f32, (y % square) as f32) + 0.5) / square as f32;
        let p = vec2((q.x - 0.5) / 0.8 + 0.3, (0.5 - q.y) / 0.8 + 0.5);
        let far = strokes
            .iter()
            .flat_map(|s| s.windows(2))
            .map(|w| crate::sim::works::roads::distance(w[0], w[1], p))
            .fold(f32::MAX, f32::min);
        [smooth(0.085, 0.07, far), 0.0, 0.0, 0.0]
    })
}

/// All of them as layers of one texture, with all smaller sizes.
pub fn picture() -> Image {
    let all = [asphalt(), concrete(), wear(), digits()];
    let count = all.len() as u32;
    let mut data = Vec::with_capacity(SIDE * SIDE * 4 * 4 * 4 / 3 + 64);
    for mut level in all {
        let mut size = SIDE;
        loop {
            let bytes = level.iter().flatten();
            data.extend(bytes.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
            if size == 1 {
                break;
            }
            let half = size / 2;
            level = (0..half * half)
                .map(|i| {
                    let (x, y) = (i % half * 2, i / half * 2);
                    let at = |dx: usize, dy: usize| level[(y + dy) * size + x + dx];
                    let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                    std::array::from_fn(|c| four.iter().map(|t| t[c]).sum::<f32>() * 0.25)
                })
                .collect();
            size = half;
        }
    }
    let mut image = Image::new_uninit(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: count,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = SIDE.ilog2() + 1;
    image.data = Some(data);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    image
}
