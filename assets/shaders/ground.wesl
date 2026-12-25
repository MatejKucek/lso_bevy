// Surface of the land: grass, rock where it is steep or high, sand along the water (`render/ground.rs`).

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    mesh_view_bindings::view,
};
import super::air::{air, seen, weathered, SNOW, WET};
import super::paving::{paving, Spot};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var textures: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var repeating: sampler;

const GRASS: i32 = 0;
const ROCK: i32 = 1;
const SAND: i32 = 2;

// In whole numbers: the same corner of the grid must give the same value in every cell around it.
fn hash(p: vec2<f32>) -> f32 {
    let q = vec2<u32>(vec2<i32>(p));
    var h = (q.x * 0x9E3779B1u) ^ (q.y * 0x85EBCA77u);
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    return f32((h ^ (h >> 13u)) & 0xffffu) / 65535.0;
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
        mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x),
        u.y,
    );
}

fn layers(p: vec2<f32>) -> f32 {
    return noise(p) * 0.5 + noise(p * 2.13 + 7.7) * 0.3 + noise(p * 4.7 + 3.1) * 0.2;
}

// Two sizes of the same picture hide that it repeats.
fn ground(uv: vec2<f32>, layer: i32) -> vec3<f32> {
    let near = textureSample(textures, repeating, uv / 23.0, layer).rgb;
    let far = textureSample(textures, repeating, uv.yx / 141.0 + 0.37, layer).rgb;
    return sqrt(near * far);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xyz;
    let n = normalize(in.world_normal);
    let dx = dpdx(p.xz);
    let dy = dpdy(p.xz);
    // The middle between how wide and how deep the pixel is, since seen flatly it is much deeper.
    let spot = Spot(p.xz, dx, dy, sqrt(max(length(dx), length(dy)) * max(min(length(dx), length(dy)), 1e-4)));
    let wide = layers(p.xz / 210.0);
    let fine = layers(p.xz / 19.0);

    let grass = ground(p.xz, GRASS);
    let sand = ground(p.xz, SAND);
    let wall = ground(vec2(p.x + p.z, p.y * 1.3), ROCK);
    let top = ground(p.xz, ROCK);
    let steep = 1.0 - n.y;
    let rock = mix(top, wall, smoothstep(0.25, 0.5, steep));

    // Dry and lush meadows, and bare earth between them.
    let dry = grass * vec3(1.45, 1.3, 1.05) + vec3(0.012, 0.010, 0.0);
    let lush = grass * vec3(0.95, 0.95, 0.8);
    var color = mix(lush, dry, smoothstep(0.35, 0.65, wide));
    color = mix(color, sand * vec3(0.72, 0.62, 0.48), smoothstep(0.60, 0.75, fine * 0.6 + wide * 0.45));
    let stony = smoothstep(0.16, 0.30, steep + (fine - 0.5) * 0.18)
        + smoothstep(120.0, 230.0, p.y + (fine - 0.5) * 90.0) * 0.8;
    color = mix(color, rock * vec3(0.62, 0.58, 0.54), clamp(stony, 0.0, 1.0));
    color = mix(color, vec3(0.62, 0.65, 0.70), smoothstep(235.0, 290.0, p.y + (fine - 0.5) * 80.0) * smoothstep(0.42, 0.25, steep));
    // Dug ground: brown earth in layers, of which the pale ones hold little and the red ones much ore.
    let dug = smoothstep(0.02, 0.8, in.uv.x);
    let shore = (1.0 - dug) * (1.0 - smoothstep(1.2, 4.0, p.y + (fine - 0.5) * 2.5));
    color = mix(color, sand * 0.95, shore * (1.0 - clamp(stony, 0.0, 1.0)));
    color *= mix(1.0, 0.35, smoothstep(0.3, -2.5, p.y) * (1.0 - dug));
    // Woods: moss and shade near by, from far away the tops of the trees.
    let wood = clamp(-in.uv.x, 0.0, 1.0);
    let away = distance(p, view.world_position);
    let tops = vec3(0.030, 0.052, 0.022) * (0.55 + 0.9 * noise(p.xz / 13.0)) * (0.8 + 0.4 * wide);
    let moss = color * vec3(0.55, 0.62, 0.50);
    color = mix(color, mix(moss, tops, smoothstep(1800.0, 3600.0, away)), smoothstep(0.05, 0.5, wood + (fine - 0.5) * 0.3 * step(0.02, wood)));
    let layer = noise(vec2(p.y * 0.55 + (fine - 0.5) * 2.0, 4.0));
    let earth = mix(vec3(0.27, 0.19, 0.12), vec3(0.24, 0.12, 0.07), smoothstep(0.35, 0.75, layer))
        * (0.55 + 2.2 * mix(sand, rock, 0.5).r) * mix(0.8, 1.15, noise(p.xz / 3.1));
    color = mix(color, earth, dug);
    color *= 0.82 + 0.36 * fine;
    // Nothing is paved at the bottom of a lake; over it leads a bridge.
    let deck = step(0.5, in.uv.y);
    let paved = paving(spot, deck);
    let dry_land = max(deck, smoothstep(0.2, 0.7, p.y));
    let cover_paved = paved.cover * dry_land;
    color = mix(color, sand * vec3(0.66, 0.57, 0.45) * (0.7 + 0.5 * fine), paved.dust * dry_land * 0.85);
    color = mix(color, paved.color, cover_paved);

    // Snow lies in patches on the land, on roads where nobody drives or sweeps, and not at all under water.
    let patches = smoothstep(0.42, 0.72, fine * 0.7 + wide * 0.6);
    let cover = max(deck, smoothstep(0.1, 0.9, p.y)) * mix(patches, paved.snow, cover_paved);
    color = weathered(color, n.y, cover);
    pbr_input.material.base_color = vec4(color, 1.0);
    let rough = mix(0.95, paved.rough, cover_paved);
    pbr_input.material.perceptual_roughness = mix(rough, 0.55, air(WET) * (0.5 + 0.5 * cover_paved));
    // Snow and a film of water hide the grain.
    let grain = paved.slope * cover_paved * (1.0 - 0.6 * max(air(WET), air(SNOW) * cover));
    pbr_input.N = normalize(pbr_input.N + vec3(grain.x, 0.0, grain.y));
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    out.color = vec4(seen(out.color.rgb, p), 1.0);
    return out;
}
