// Measures how bright the picture is, corrects the exposure within the limits of `film.rs`, and gives the light
// the contrast of film.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Film {
    key: f32,
    darker: f32,
    brighter: f32,
    contrast: f32,
    seconds: f32,
}

@group(0) @binding(0) var<uniform> film: Film;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var<storage, read_write> counts: array<atomic<u32>, 64>;
/// The correction in stops, for the passes that measure and for the one that uses it.
@group(0) @binding(3) var<storage, read_write> eye: f32;
@group(0) @binding(4) var<storage, read> stops: f32;

const LUMA: vec3<f32> = vec3(0.2126, 0.7152, 0.0722);
const BINS: u32 = 64u;
/// The darkest light that is counted, and how much brighter each step is, in stops.
const DARKEST: f32 = -13.0;
const STEP: f32 = 0.3;
/// As `STRIDE` in film.rs.
const STRIDE: u32 = 4u;
/// Pixels are shared out between two steps in such parts, or the measure would jump.
const PARTS: f32 = 64.0;
/// The brightest parts lie no more than so far over the middle, in stops.
const HEADROOM: f32 = 2.6;
const MIDDLE: f32 = 0.18;
/// Share of what is too bright or too dark that is put right: pale sand should still look pale.
const SHARE: f32 = 0.6;
/// Darker than this the curve goes on straight, too: a little of what is in the shadows can still be seen.
const TOE: f32 = 0.004;

@compute @workgroup_size(8, 8)
fn count(@builtin(global_invocation_id) id: vec3<u32>) {
    let pixel = id.xy * STRIDE;
    if any(pixel >= textureDimensions(picture)) { return; }
    let light = dot(textureLoad(picture, pixel, 0).rgb, LUMA);
    // Written so that what is no number counts as dark.
    let known = select(1e-6, light, light > 1e-6);
    let place = clamp((log2(known) - DARKEST) / STEP - 0.5, 0.0, f32(BINS - 1u));
    let bin = u32(place);
    let upper = u32((place - f32(bin)) * PARTS + 0.5);
    atomicAdd(&counts[bin], u32(PARTS) - upper);
    atomicAdd(&counts[min(bin + 1u, BINS - 1u)], upper);
}

fn stops_of(bin: u32) -> f32 {
    return DARKEST + (f32(bin) + 0.5) * STEP;
}

/// The mean of all but the darkest and the very brightest parts, and empties the counts for the next frame.
@compute @workgroup_size(1)
fn meter() {
    var shares: array<f32, 64>;
    var total = 0.0;
    for (var bin = 0u; bin < BINS; bin++) {
        shares[bin] = f32(atomicExchange(&counts[bin], 0u));
        total += shares[bin];
    }
    if total <= 0.0 { return; }
    var below = 0.0;
    var weight = 0.0;
    var sum = 0.0;
    var bright = DARKEST;
    for (var bin = 0u; bin < BINS; bin++) {
        let share = max(min(below + shares[bin], 0.92 * total) - max(below, 0.35 * total), 0.0);
        weight += share;
        sum += share * stops_of(bin);
        if below < 0.97 * total { bright = stops_of(bin); }
        below += shares[bin];
    }
    let middle = max(sum / max(weight, 1e-6), bright - HEADROOM);
    let goal = clamp(SHARE * (film.key - middle), film.darker, film.brighter);
    // The eye closes faster than it opens.
    let time = select(1.6, 0.5, goal < eye);
    eye += (goal - eye) * (1.0 - exp(-film.seconds / time));
}

@fragment
fn develop(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let seen = textureLoad(picture, vec2<i32>(in.position.xy), 0);
    var color = max(seen.rgb, vec3(0.0)) * exp2(stops);
    // About middle grey, and by brightness alone: colours keep their hue. Over white the curve goes on straight.
    let light = clamp(dot(color, LUMA), TOE, 1.0);
    color *= pow(light / MIDDLE, film.contrast - 1.0);
    return vec4(color, seen.a);
}
