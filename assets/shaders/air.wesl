// What the weather does to things: shadows of clouds, wet ground, snow, and the haze between them and the eye
// (`render/weather.rs`). Its numbers lie in front of the cells of the veil.

import bevy_pbr::render::mesh_view_bindings::view;
@if(ENVIRONMENT_MAP)
import bevy_pbr::render::mesh_view_bindings::{light_probes, environment_map_sampler};
@if(ENVIRONMENT_MAP && MULTIPLE_LIGHT_PROBES_IN_ARRAY)
import bevy_pbr::render::mesh_view_bindings::specular_environment_maps;
@if(ENVIRONMENT_MAP && !MULTIPLE_LIGHT_PROBES_IN_ARRAY)
import bevy_pbr::render::mesh_view_bindings::specular_environment_map;
import super::veil::{veil, veiled};

const BEAMS: u32 = 3u;
const TIME: u32 = 4u;
const MAP: u32 = 5u;
const WIND: u32 = 6u;
const COVER: u32 = 8u;
const SHADE: u32 = 9u;
const HAZE: u32 = 10u;
const WET: u32 = 13u;
const SNOW: u32 = 14u;
const DROPS: u32 = 15u;

// Where the sun of `render/ground.rs` stands, and its light as the camera is exposed.
const SUN: vec3<f32> = vec3(0.537, 0.616, 0.577);
const SUNLIGHT: vec3<f32> = vec3(2.3, 2.1, 1.8);

fn air(at: u32) -> f32 {
    return bitcast<f32>(veil[at]);
}

// Where a pixel would be if the picture were painted as large as it is shown. With DLSS it is smaller, but Bevy looks
// up which lamps shine on a pixel as if it were not.
fn full_size(pixel: vec4<f32>) -> vec4<f32> {
    let corner = view.viewport.xy;
    return vec4(corner + (pixel.xy - corner) * view.viewport.zw / view.main_pass_viewport.zw, pixel.zw);
}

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

// How much of the light gets through the clouds.
fn cloud_light(place: vec2<f32>) -> f32 {
    let shade = air(SHADE);
    if shade <= 0.0 {
        return 1.0;
    }
    let q = (place - vec2(air(WIND), air(WIND + 1u))) / 1300.0;
    let thick = noise(q) * 0.62 + noise(q * 2.7 + 5.3) * 0.26 + noise(q * 7.1 + 1.7) * 0.12;
    return 1.0 - shade * smoothstep(air(COVER) - 0.13, air(COVER) + 0.13, thick);
}

// Light of the sky in this direction as the camera gets it.
@if(ENVIRONMENT_MAP)
fn sky(direction: vec3<f32>, blur: f32) -> vec3<f32> {
    let way = vec3(direction.xy, -direction.z);
    @if(MULTIPLE_LIGHT_PROBES_IN_ARRAY)
    let light = textureSampleLevel(
        specular_environment_maps[max(light_probes.view_cubemap_index, 0)], environment_map_sampler, way, blur).rgb;
    @if(!MULTIPLE_LIGHT_PROBES_IN_ARRAY)
    let light = textureSampleLevel(specular_environment_map, environment_map_sampler, way, blur).rgb;
    return light * light_probes.intensity_for_view * view.exposure;
}
// In the very first frames there is no picture of the sky yet.
@if(!ENVIRONMENT_MAP)
fn sky(direction: vec3<f32>, blur: f32) -> vec3<f32> {
    return vec3(0.30, 0.40, 0.50);
}

// How much of a thing is lost in the haze, which is thick at the ground and thin high above.
fn haze_at(position: vec3<f32>) -> f32 {
    let eye = view.world_position;
    let high = air(HAZE + 1u);
    let rise = (position.y - eye.y) / high;
    // Reckoned from the lower end up. From the upper one down it would be nothing times infinity on large maps, where
    // the eye is a hundred times as high as the haze.
    let lowest = exp(-select(position.y, max(eye.y, 0.0), rise > 0.0) / high);
    let mean = select(lowest * (1.0 - exp(-abs(rise))) / abs(rise), lowest, abs(rise) < 0.001);
    let depth = air(HAZE) * mean * distance(position, eye);
    return 1.0 - exp(-pow(depth, air(HAZE + 2u)));
}

// How much of the light goes on at an angle: forward for a large `k`, everywhere for 0.
fn lobe(cosine: f32, k: f32) -> f32 {
    let d = 1.0 + k * k - 2.0 * k * cosine;
    return (1.0 - k * k) / (12.566 * d * sqrt(d));
}

// Sunlight that the haze before a place sends to the eye: most where one looks towards the sun, and less where clouds
// throw their shadows through the air.
fn sunbeams(way: vec3<f32>, position: vec3<f32>, much: f32) -> vec3<f32> {
    let clear = air(BEAMS);
    if clear <= 0.0 {
        return vec3(0.0);
    }
    let toward = dot(way, SUN);
    let turn = 0.7 * lobe(toward, 0.74) + 0.3 * lobe(toward, 0.25);
    // Hardly anything near by or with the sun behind one: not worth looking for clouds.
    if turn * much < 0.0008 {
        return vec3(0.0);
    }
    var open = 0.0;
    for (var i = 0; i < 3; i++) {
        let place = mix(position.xz, view.world_position.xz, (f32(i) + 0.5) * 0.25);
        open += cloud_light(place);
    }
    // From "all in shadow" to "all in the sun".
    let shade = max(air(SHADE), 0.01);
    let lit = clamp((open / 3.0 - 1.0 + shade) / shade, 0.0, 1.0);
    // Where nothing but haze is left it has the colour of the sky, which has this glow already.
    return SUNLIGHT * (clear * turn * (0.35 + 1.1 * lit) * much * (1.0 - 0.8 * much) * 3.14159);
}

// Haze has the colour of the sky at the horizon behind it, so that far away sea and sky become one.
fn hazy(color: vec3<f32>, position: vec3<f32>) -> vec3<f32> {
    let much = haze_at(position);
    if much < 0.004 {
        return color;
    }
    let way = position - view.world_position;
    let haze = sky(normalize(vec3(way.x, length(way.xz) * 0.03, way.z)), 1.0);
    return mix(color, haze, much) + sunbeams(normalize(way), position, much);
}

// The picture of something lit at that place of land or water.
fn seen(color: vec3<f32>, position: vec3<f32>) -> vec3<f32> {
    return hazy(veiled(color * cloud_light(position.xz), position.xz), position);
}

// Rain makes things darker, snow lies on what faces up.
fn weathered(color: vec3<f32>, up: f32, much: f32) -> vec3<f32> {
    let wet = color * (1.0 - 0.38 * air(WET));
    return mix(wet, vec3(0.58, 0.61, 0.66), air(SNOW) * much * smoothstep(0.55, 0.85, up));
}
