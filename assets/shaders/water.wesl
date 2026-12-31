// The sea and the lakes (`render/water.rs`): waves, foam where it is shallow, darker and thicker with the depth. The
// sky in it comes from Bevy's light.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, calculate_F0_dielectric, main_pass_post_lighting_processing},
    pbr_lighting::F_AB,
};
import super::air::{air, full_size, noise, seen, MAP, TIME, WET};
import super::heat::heat_at;

// Depth of the water in metres, one texel for each corner of the land.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var depths: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var clamped: sampler;
// Slope of the waves in x and z, and their height, as a picture that repeats.
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var waves: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var repeating: sampler;
// What rays have found, pixel by pixel (`rays.wesl`); one texel if none are followed.
@group(constants::MATERIAL_BIND_GROUP) @binding(125) var mirror: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(126) var water_sun: texture_2d<f32>;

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

// Threads of foam with holes between them: where two pictures of waves cross their middle height. They get wider the
// more foam there is, until they close.
fn lace(p: vec2<f32>, much: f32, far: f32) -> f32 {
    let t = air(TIME);
    let a = textureSample(waves, repeating, p / 14.0 + vec2(t * 0.011, t * 0.004)).z * 2.0 - 1.0;
    let b = textureSample(waves, repeating, p.yx / 8.5 + vec2(-t * 0.009, t * 0.013)).z * 2.0 - 1.0;
    let thread = min(abs(a), abs(b) * 1.2);
    let wide = 0.02 + much * much * 0.40;
    let near = 1.0 - smoothstep(wide * 0.5, wide * 1.3 + 0.03, thread);
    // Far away only the mean of it is left, which does not flicker.
    return mix(near, much, smoothstep(0.5, 3.0, far));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.frag_coord = full_size(in.position);
    let p = in.world_position.xyz;
    let inside = vec2<f32>(textureDimensions(depths)) - 1.0;
    // Only the width is given; the picture has as many texels to the metre both ways.
    let map = air(MAP) * inside / inside.x;
    let measured = textureSample(depths, clamped, (p.xz / map * inside + 0.5) / (inside + 1.0)).r;
    let beyond = max(max(-p.x, p.x - map.x), max(-p.z, p.z - map.y));
    // Behind the end of the map the ground falls away.
    let depth = max(measured, 0.0) + max(beyond, 0.0) * 0.1;

    let far = length(fwidth(p.xz));
    let big = waves_at(p.xz, 173.0, vec2(0.86, 0.51), 4.2, 0.10);
    let middle = waves_at(p.xz, 47.0, vec2(0.55, -0.83), 2.6, 0.14);
    let small = waves_at(p.xz, 13.0, vec2(-0.28, 0.96), 1.5, 0.13 + 0.12 * air(WET));
    // Ripples, only to be seen from near.
    let tiny = waves_at(p.xz, 4.3, vec2(0.97, -0.24), 0.9, 0.10 * (1.0 - smoothstep(0.05, 0.3, far)));
    // Wind does not blow everywhere the same: rough and smooth patches, which also hide that the waves repeat.
    let gust = noise(p.xz / 210.0 + air(TIME) * 0.012) * 0.6 + noise(p.xz / 83.0 - air(TIME) * 0.02) * 0.4;
    // In shallow water the waves are lower.
    let calm = smoothstep(0.0, 5.0, depth) * 0.75 + 0.25;
    let slope = (big.slope + (middle.slope + small.slope + tiny.slope) * (0.6 + 0.8 * gust)) * calm;
    let n = normalize(vec3(-slope.x, 1.0, -slope.y));

    // The longer the way of the light through the water, the less is left of the ground and the greener it gets.
    let v = normalize(view.world_position - p);
    let way = depth * (1.0 + 0.8 / max(v.y, 0.25));
    let clear = exp(-way * 0.32);
    let sand = vec3(0.10, 0.36, 0.32);
    let shallow = vec3(0.022, 0.150, 0.170);
    let deep = vec3(0.007, 0.042, 0.068);
    var color = mix(deep, shallow, exp(-depth * 0.16));
    color = mix(color, sand, exp(-depth * 0.75) * 0.8);
    let lift = big.height * 0.6 + middle.height * 0.4;
    color *= 1.0 + 0.5 * lift * calm;
    // Light shines through the tops of the waves.
    color += vec3(0.002, 0.018, 0.018) * smoothstep(0.1, 0.9, lift) * calm;
    // Bright threads of sunlight on the ground of shallow water.
    let bent = p.xz + slope * 14.0;
    let net = abs(waves_at(bent, 17.0, vec2(0.7, 0.71), 0.8, 1.0).height)
        + abs(waves_at(bent, 11.0, vec2(-0.5, 0.87), 0.7, 1.0).height);
    let threads = pow(1.0 - clamp(net, 0.0, 1.0), 4.0) * (1.0 - smoothstep(0.4, 2.0, far));
    color += vec3(0.16, 0.24, 0.20) * threads * smoothstep(0.1, 0.9, depth) * exp(-depth * 0.5);
    var cover = clamp(1.0 - clear, 0.0, 0.84);
    cover = mix(cover, 1.0, smoothstep(0.0, 60.0, beyond));

    // Foam: a wet edge that swells, lines that roll to the shore, and caps on high waves of the open sea.
    let swell = 0.45 + 0.25 * sin(air(TIME) * 0.9 + noise(p.xz / 24.0) * 9.0);
    var much = (1.0 - smoothstep(swell * 0.2, swell + 0.6, depth)) * 0.95;
    let roll = fract(depth * 0.36 + air(TIME) * 0.10 + noise(p.xz / 31.0) * 1.3);
    // Steep in front, and behind it foam that is left over.
    let line = smoothstep(0.35, 0.93, roll) * (1.0 - smoothstep(0.93, 1.0, roll));
    much += line * line * smoothstep(4.2, 0.6, depth) * (0.4 + 0.6 * noise(p.xz / 17.0 + 7.7));
    // Caps are long along the wave and sit where the wind is strong.
    let ridge = waves_at(p.xz * mat2x2(0.86, -0.51 * 0.35, 0.51, 0.86 * 0.35), 24.0, vec2(1.0, 0.0), 3.0, 1.0).height;
    let crest = ridge * 0.55 + big.height * 0.35 + (gust - 0.5) * 0.8 + 0.14 * air(WET);
    much += smoothstep(0.46, 1.0, crest) * smoothstep(3.0, 9.0, depth) * 0.62;
    much = clamp(much, 0.0, 1.0);
    var foam = lace(p.xz + slope * 5.0, much, far) * smoothstep(0.0, 0.25, much) * (0.30 + 0.65 * much);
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

    var mirrored = vec4(0.0);
    let pixel = vec2<i32>(in.position.xy);
    if textureDimensions(mirror).x >= 8u {
        pbr_input.directional_shadow_factor = textureLoad(water_sun, pixel, 0).r;
        let last = min(vec2<i32>(textureDimensions(mirror)), vec2<i32>(view.main_pass_viewport.zw)) - 1;
        // Small waves stir what is mirrored; so a mean of the pixels around does no harm.
        for (var i = 0; i < 9; i++) {
            let at = clamp(pixel + vec2(i % 3, i / 3) - 1, vec2(0), last);
            let one = textureLoad(mirror, at, 0);
            mirrored += vec4(one.rgb * one.a, one.a) / 9.0;
        }
        // There one sees the thing instead of the sky behind it.
        pbr_input.specular_occlusion = 1.0 - mirrored.a;
    }

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    if mirrored.a > 0.0 {
        let much = F_AB(pbr_input.material.perceptual_roughness, max(dot(n, v), 0.0001));
        let shine = calculate_F0_dielectric(pbr_input.material.reflectance) * much.x + much.y;
        out.color = vec4(out.color.rgb + mirrored.rgb * shine, out.color.a);
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    // A mirror covers what is under it.
    let glance = pow(1.0 - clamp(v.y, 0.0, 1.0), 5.0);
    let heat = heat_at(p.xz);
    out.color = vec4(mix(seen(out.color.rgb, p), heat.rgb, heat.a), max(max(cover, glance), heat.a));
    return out;
}
