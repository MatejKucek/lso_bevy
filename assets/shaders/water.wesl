// The sea and the lakes (`render/water.rs`): waves, foam where it is shallow, darker and thicker with the depth. The
// sky in it comes from Bevy's light.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
import super::air::{air, noise, seen, MAP, TIME, WET};

// Depth of the water in metres, one texel for each corner of the land.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var depths: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var clamped: sampler;
// Slope of the waves in x and z, and their height, as a picture that repeats.
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var waves: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var repeating: sampler;

struct Waves {
    slope: vec2<f32>,
    height: f32,
}

fn waves_at(p: vec2<f32>, size: f32, turn: vec2<f32>, speed: f32, much: f32) -> Waves {
    let along = vec2(p.x * turn.x + p.y * turn.y, p.y * turn.x - p.x * turn.y);
    let v = textureSample(waves, repeating, along / size + vec2(air(TIME) * speed / size, 0.0)).xyz * 2.0 - 1.0;
    let slope = vec2(v.x * turn.x - v.y * turn.y, v.x * turn.y + v.y * turn.x);
    return Waves(slope * much, v.z);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xyz;
    let map = air(MAP);
    let inside = vec2<f32>(textureDimensions(depths)) - 1.0;
    let measured = textureSample(depths, clamped, (p.xz / map * inside + 0.5) / (inside + 1.0)).r;
    let beyond = max(max(-p.x, p.x - map), max(-p.z, p.z - map));
    // Behind the end of the map the ground falls away.
    let depth = max(measured, 0.0) + max(beyond, 0.0) * 0.1;

    let big = waves_at(p.xz, 173.0, vec2(0.86, 0.51), 4.2, 0.10);
    let middle = waves_at(p.xz, 47.0, vec2(0.55, -0.83), 2.6, 0.13);
    let small = waves_at(p.xz, 13.0, vec2(-0.28, 0.96), 1.5, 0.12 + 0.12 * air(WET));
    // In shallow water the waves are lower.
    let calm = smoothstep(0.0, 5.0, depth) * 0.75 + 0.25;
    let slope = (big.slope + middle.slope + small.slope) * calm;
    let n = normalize(vec3(-slope.x, 1.0, -slope.y));

    // The longer the way of the light through the water, the less is left of the ground and the greener it gets.
    let v = normalize(view.world_position - p);
    let way = depth * (1.0 + 0.8 / max(v.y, 0.25));
    let clear = exp(-way * 0.32);
    let shallow = vec3(0.035, 0.17, 0.17);
    let deep = vec3(0.007, 0.042, 0.068);
    var color = mix(deep, shallow, exp(-depth * 0.35));
    color *= 1.0 + 0.5 * (big.height * 0.6 + middle.height * 0.4) * calm;
    var cover = clamp(1.0 - clear, 0.0, 0.84);
    cover = mix(cover, 1.0, smoothstep(0.0, 60.0, beyond));

    // Foam: a wet edge that swells, lines that roll to the shore, and caps on high waves of the open sea.
    let far = length(fwidth(p.xz));
    let grain = noise(p.xz * 0.9 + small.slope * 9.0) * 0.55 + noise(p.xz * 2.3) * 0.45;
    let swell = 0.35 + 0.20 * sin(air(TIME) * 0.9 + noise(p.xz / 24.0) * 9.0);
    var foam = (1.0 - smoothstep(swell * 0.4, swell + 0.25, depth)) * 0.9;
    let roll = fract(depth * 0.42 + air(TIME) * 0.11 + noise(p.xz / 31.0) * 0.9);
    let line = smoothstep(0.80, 0.97, roll) * (1.0 - smoothstep(0.97, 1.0, roll));
    foam += line * smoothstep(3.2, 0.5, depth) * smoothstep(0.0, 0.3, depth) * 0.8;
    foam *= smoothstep(0.15, 0.62, grain);
    let crest = big.height * 0.5 + middle.height * 0.5 + 0.10 * air(WET);
    foam += smoothstep(0.48, 0.80, crest) * smoothstep(0.35, 0.75, grain) * smoothstep(3.0, 9.0, depth) * 0.35;
    foam *= 1.0 - smoothstep(2.0, 9.0, far) * 0.6;
    foam = clamp(foam, 0.0, 1.0) * (1.0 - smoothstep(-40.0, 0.0, beyond));

    color = mix(color, vec3(0.62, 0.66, 0.67), foam);
    cover = max(cover, foam * 0.92);
    pbr_input.N = n;
    pbr_input.clearcoat_N = n;
    pbr_input.world_normal = n;
    pbr_input.material.base_color = vec4(color, 1.0);
    // Waves too small for a pixel make the mirror dull instead.
    pbr_input.material.perceptual_roughness = mix(mix(0.13, 0.32, smoothstep(0.1, 6.0, far)), 0.9, foam);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    // A mirror covers what is under it.
    let glance = pow(1.0 - clamp(v.y, 0.0, 1.0), 5.0);
    out.color = vec4(seen(out.color.rgb, p), max(cover, glance));
    return out;
}
