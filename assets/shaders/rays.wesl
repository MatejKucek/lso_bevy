// Follows rays from what is in the picture: to the sun, to the sky, and from water to what is mirrored in it
// (`render/rays/mod.rs`).

import bevy_render::view::View;
import super::air::{SUN, SUNLIGHT};
import super::mass::{Copy, Skin, CUTOUT, TEXTURED, PAINTED};
import super::rays_place::Solid;

enable wgpu_ray_query;
enable wgpu_binding_array;

struct Settings {
    // Size of the map in metres.
    map: vec2<f32>,
    seconds: f32,
    // Half the width of the sun as a tangent.
    sun: f32,
    // How far away something may be to take light of the sky from a place.
    reach: f32,
    sun_rays: u32,
    sky_rays: u32,
    // How many things are pieces of the land; they come first.
    land: u32,
    // Whether water mirrors them.
    mirrors: u32,
}

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> settings: Settings;
@if(SEVERAL)
@group(0) @binding(2) var depths: texture_depth_multisampled_2d;
@if(!SEVERAL)
@group(0) @binding(2) var depths: texture_depth_2d;

@group(1) @binding(0) var world: acceleration_structure;
@group(1) @binding(1) var<storage, read> copies: array<Copy>;
@group(1) @binding(2) var<storage, read> solids: array<Solid>;
@group(1) @binding(3) var<storage, read> points: array<vec4<u32>>;
@group(1) @binding(4) var<storage, read> paint: array<Skin>;
@group(1) @binding(5) var<storage, read> corners: array<u32>;
@group(1) @binding(6) var pictures: binding_array<texture_2d<f32>>;
@group(1) @binding(7) var repeating: sampler;

// Sun, sky, how far away what hides the sun is (0 if nothing does), and how far away the place is.
@group(2) @binding(0) var rough_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(1) var rough: texture_2d<f32>;
@group(2) @binding(2) var lit_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(3) var mirror_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(4) var water_sun_out: texture_storage_2d<r32float, write>;
@group(2) @binding(5) var sea: texture_2d<f32>;
@group(2) @binding(6) var waves: texture_2d<f32>;
@group(2) @binding(7) var clamped: sampler;

const LAND: u32 = 0xffffffu;
const NOWHERE: f32 = 6.0e4;
// Light of the sky on what is mirrored, as the camera is exposed.
const SKYLIGHT: vec3<f32> = vec3(0.34, 0.42, 0.52);
// Where the first of several samples lies in its pixel.
@if(SEVERAL)
const SAMPLE: vec2<f32> = vec2(0.375, 0.125);
@if(!SEVERAL)
const SAMPLE: vec2<f32> = vec2(0.5, 0.5);

// As many pixels are painted. With DLSS that is only a part of the textures.
fn painted() -> vec2<i32> {
    return vec2<i32>(view.main_pass_viewport.zw);
}

fn depth_at(pixel: vec2<i32>) -> f32 {
    let inside = clamp(pixel, vec2(0), min(painted(), vec2<i32>(textureDimensions(depths))) - 1);
    return textureLoad(depths, inside, 0);
}

// Where one looks through this place of the picture. As long as it takes to get one metre deeper into it.
fn sight(at: vec2<f32>) -> vec3<f32> {
    let share = (at - view.main_pass_viewport.xy) / view.main_pass_viewport.zw;
    // With DLSS each picture is a little shifted.
    let clip = vec2(share.x * 2.0 - 1.0, 1.0 - share.y * 2.0) + view.clip_from_view[2].xy;
    let way = vec3(clip.x / view.clip_from_view[0][0], clip.y / view.clip_from_view[1][1], -1.0);
    return (view.world_from_view * vec4(way, 0.0)).xyz;
}

// From the eye to what is in this pixel; so the numbers stay small on large maps.
fn seen_at(pixel: vec2<i32>) -> vec3<f32> {
    let depth = max(depth_at(pixel), 1e-9);
    return sight(vec2<f32>(pixel) + SAMPLE) * (view.clip_from_view[3][2] / depth);
}

// The side of a surface that one sees. Of the two neighbours on each side the one that is closer in depth belongs to
// the same surface.
fn facing(pixel: vec2<i32>, middle: vec3<f32>) -> vec3<f32> {
    let left = middle - seen_at(pixel - vec2(1, 0));
    let right = seen_at(pixel + vec2(1, 0)) - middle;
    let up = middle - seen_at(pixel - vec2(0, 1));
    let down = seen_at(pixel + vec2(0, 1)) - middle;
    let across = select(right, left, dot(left, left) < dot(right, right));
    let along = select(down, up, dot(up, up) < dot(down, down));
    let n = cross(along, across);
    let long = length(n);
    if long < 1e-12 {
        return vec3(0.0, 1.0, 0.0);
    }
    return n / long * select(1.0, -1.0, dot(n, middle) > 0.0);
}

// From a place to where one looks at the same plane one pixel farther on. Nothing if it is seen too flatly.
fn beside(pixel: vec2<i32>, step: vec2<f32>, place: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let way = sight(vec2<f32>(pixel) + SAMPLE + step);
    let slope = dot(way, n);
    if abs(slope) < 0.08 * length(way) {
        return vec3(0.0);
    }
    return way * (dot(place, n) / slope) - place;
}

// Sixteen pixels in a square have numbers of their own, neighbours far from each other.
fn number(pixel: vec2<u32>) -> u32 {
    let x = pixel.x & 3u;
    let y = pixel.y & 3u;
    let mixed = x ^ y;
    return ((mixed & 1u) << 3u) | ((y & 1u) << 2u) | ((mixed & 2u)) | ((y & 2u) >> 1u);
}

// The `i`th of `n` places that fill a disk evenly.
fn on_disk(i: u32, n: u32) -> vec2<f32> {
    let far = sqrt((f32(i) + 0.5) / f32(n));
    let turn = f32(i) * 2.39996323;
    return far * vec2(cos(turn), sin(turn));
}

struct Frame {
    x: vec3<f32>,
    y: vec3<f32>,
}

fn around(n: vec3<f32>) -> Frame {
    let s = select(-1.0, 1.0, n.z >= 0.0);
    let a = -1.0 / (s + n.z);
    let b = n.x * n.y * a;
    return Frame(vec3(1.0 + s * n.x * n.x * a, s * b, -s * n.x), vec3(b, s + n.y * n.y * a, -n.y));
}

// The three corners of a triangle of a model.
fn triangle(solid: Solid, number: u32) -> vec3<u32> {
    let at = solid.first + number * 3u;
    return vec3(corners[at], corners[at + 1u], corners[at + 2u]);
}

fn uv_at(solid: Solid, t: vec3<u32>, b: vec2<f32>) -> vec2<f32> {
    return paint[solid.paint + t.x].uv * (1.0 - b.x - b.y) + paint[solid.paint + t.y].uv * b.x
        + paint[solid.paint + t.z].uv * b.y;
}

// Follows a ray to the first thing in its way. `any` stops at whatever it finds first, which is quicker.
fn follow(start: vec3<f32>, way: vec3<f32>, most: f32, any: bool) -> RayIntersection {
    var query: ray_query;
    let flags = select(RAY_FLAG_NONE, RAY_FLAG_TERMINATE_ON_FIRST_HIT, any);
    rayQueryInitialize(&query, world, RayDesc(flags, 0xffu, 0.0, most, start, way));
    while rayQueryProceed(&query) {
        // Only what has holes comes here: is there a leaf?
        let hit = rayQueryGetCandidateIntersection(&query);
        let solid = solids[hit.instance_custom_data];
        let uv = uv_at(solid, triangle(solid, hit.primitive_index), hit.barycentrics);
        if textureSampleLevel(pictures[solid.picture], repeating, uv, 1.0).a >= 0.5 {
            rayQueryConfirmIntersection(&query);
        }
    }
    return rayQueryGetCommittedIntersection(&query);
}

@compute @workgroup_size(8, 8)
fn trace(@builtin(global_invocation_id) id: vec3<u32>) {
    let pixel = vec2<i32>(id.xy);
    if any(pixel >= painted()) {
        return;
    }
    if depth_at(pixel) <= 0.0 {
        textureStore(rough_out, pixel, vec4(1.0, 1.0, 0.0, NOWHERE));
        return;
    }
    let place = seen_at(pixel);
    let far = length(place);
    let n = facing(pixel, place);
    // A little off the surface and towards the eye, the more the farther away, where depths are less exact and models
    // coarser. At thin edges the side of the surface is a guess, but on this side of it there is nothing for sure.
    let off = 0.012 + far * 0.0005;
    let start = view.world_position + place * (1.0 - off / far) + n * off;
    let own = number(id.xy);
    // Metres from the middle of a pixel to those beside it on this surface, for shadows with smooth edges.
    let across = beside(pixel, vec2(1.0, 0.0), place, n);
    let along = beside(pixel, vec2(0.0, 1.0), place, n);

    var sun = 0.0;
    var hides = 0.0;
    let toward = around(SUN);
    for (var i = 0u; i < settings.sun_rays; i++) {
        let n_th = own + i * 16u;
        let spot = on_disk(n_th, settings.sun_rays * 16u) * settings.sun;
        let way = normalize(SUN + toward.x * spot.x + toward.y * spot.y);
        // Spread evenly over the pixel as well.
        let share = fract(f32(n_th) * vec2(0.7548777, 0.5698403)) - 0.5;
        let hit = follow(start + across * share.x + along * share.y, way, 6000.0, true);
        if hit.kind == RAY_QUERY_INTERSECTION_NONE {
            sun += 1.0;
        } else {
            hides = max(hides, hit.t);
        }
    }
    sun /= f32(settings.sun_rays);

    var sky = 1.0;
    if settings.sky_rays > 0u && far < 3000.0 {
        let sides = around(n);
        sky = 0.0;
        for (var i = 0u; i < settings.sky_rays; i++) {
            let spot = on_disk(own + i * 16u, settings.sky_rays * 16u);
            let way = sides.x * spot.x + sides.y * spot.y + n * sqrt(max(1.0 - dot(spot, spot), 0.0));
            let hit = follow(start, way, settings.reach, false);
            if hit.kind == RAY_QUERY_INTERSECTION_NONE {
                sky += 1.0;
            } else {
                // Something farther away hides less, and sends back some light itself.
                let share = hit.t / settings.reach;
                sky += 0.15 + 0.85 * share * share;
            }
        }
        sky = mix(sky / f32(settings.sky_rays), 1.0, smoothstep(2000.0, 3000.0, far));
    }
    textureStore(rough_out, pixel, vec4(sun, sky, hides, far));
}

// Each pixel has followed a sixteenth of all rays; the sixteen around it have followed all of them.
@compute @workgroup_size(8, 8)
fn soften(@builtin(global_invocation_id) id: vec3<u32>) {
    let pixel = vec2<i32>(id.xy);
    let size = painted();
    if any(pixel >= size) {
        return;
    }
    let own = textureLoad(rough, pixel, 0);
    if own.w >= NOWHERE * 0.99 {
        textureStore(lit_out, pixel, vec4(1.0, 1.0, own.w, 1.0));
        return;
    }
    let middle = seen_at(pixel);
    let n = facing(pixel, middle);
    // Metres that a pixel covers.
    let grain = own.w * 2.0 / (view.clip_from_view[1][1] * view.main_pass_viewport.w);
    let flat = grain * 1.5 + 0.03;

    var texels: array<vec4<f32>, 16>;
    var same: array<f32, 16>;
    var hides = 0.0;
    var hidden = 0.0;
    var sky = 0.0;
    var all = 0.0;
    for (var i = 0; i < 16; i++) {
        let at = clamp(pixel + vec2(i % 4, i / 4) - vec2(2, 2), vec2(0), size - 1);
        let texel = textureLoad(rough, at, 0);
        // Only what lies on the same plane.
        let place = normalize(sight(vec2<f32>(at) + SAMPLE)) * texel.w;
        let share = select(0.0, 1.0, abs(dot(place - middle, n)) < flat);
        texels[i] = texel;
        same[i] = share;
        sky += texel.y * share;
        all += share;
        if texel.z > 0.0 {
            hides += texel.z * share;
            hidden += share;
        }
    }
    sky = select(own.y, sky / max(all, 1.0), all > 0.5);

    // How many pixels wide the soft edge of the shadow is: where it is sharp it must stay so.
    let soft = select(0.0, hides / max(hidden, 1.0) * settings.sun * 2.0 / max(grain, 1e-4), hidden > 0.0);
    var sun = own.x;
    var weight = 1.0;
    for (var i = 0; i < 16; i++) {
        let step = vec2<f32>(vec2(i % 4, i / 4) - vec2(2, 2));
        let share = same[i] * clamp(soft * 0.7 + 1.3 - length(step), 0.0, 1.0);
        if any(step != vec2(0.0)) {
            sun += texels[i].x * share;
            weight += share;
        }
    }
    textureStore(lit_out, pixel, vec4(sun / weight, sky, own.w, dot(n, SUN)));
}

// What something looks like where a ray hits it.
fn look(hit: RayIntersection, place: vec3<f32>) -> vec3<f32> {
    var color = vec3(0.0);
    var n = vec3(0.0, 1.0, 0.0);
    if hit.instance_custom_data == LAND {
        // About as `ground.wesl` paints it: sand at the shore, then grass.
        color = mix(vec3(0.33, 0.27, 0.18), vec3(0.085, 0.10, 0.035), smoothstep(1.5, 5.0, place.y));
    } else {
        let solid = solids[hit.instance_custom_data];
        let copy = copies[hit.instance_index - settings.land];
        let t = triangle(solid, hit.primitive_index);
        let skin = paint[solid.paint + t.x];
        let tint = unpack4x8unorm(copy.tint);
        let base = unpack4x8unorm(skin.color);
        color = base.rgb * base.rgb * mix(vec3(1.0), tint.rgb * tint.rgb, base.a);
        if (solid.kind & TEXTURED) != 0u {
            let picture = textureSampleLevel(pictures[solid.picture], repeating, uv_at(solid, t, hit.barycentrics), 3.0);
            color *= picture.rgb;
            if (solid.kind & CUTOUT) != 0u {
                color *= tint.rgb * tint.rgb;
            } else {
                let light = dot(sqrt(picture.rgb), vec3(0.2126, 0.7152, 0.0722));
                let owner = tint.rgb * min(0.55 + light, 1.3);
                color = mix(color, owner * owner, picture.a) * PAINTED;
            }
        }
        if tint.a > 0.998 {
            color *= 0.16;
        }
        let own = unpack4x8snorm(points[solid.points + t.x].w).xyz * (1.0 - hit.barycentrics.x - hit.barycentrics.y)
            + unpack4x8snorm(points[solid.points + t.y].w).xyz * hit.barycentrics.x
            + unpack4x8snorm(points[solid.points + t.z].w).xyz * hit.barycentrics.y;
        n = normalize(hit.object_to_world * vec4(own, 0.0) + vec3(0.0, 1e-5, 0.0));
    }
    return color * (SUNLIGHT * max(dot(n, SUN), 0.0) + SKYLIGHT * (0.65 + 0.35 * n.y));
}

// Slope of the waves as in `water.wesl`, seen from so far that a pixel is `grain` metres wide.
fn waves_at(p: vec2<f32>, size: f32, turn: vec2<f32>, speed: f32, much: f32, grain: f32) -> vec3<f32> {
    let along = vec2(p.x * turn.x + p.y * turn.y, p.y * turn.x - p.x * turn.y);
    let level = log2(max(grain * f32(textureDimensions(waves).x) / size, 1.0));
    let uv = along / size + vec2(settings.seconds * speed / size, 0.0);
    let v = textureSampleLevel(waves, repeating, uv, level).xyz * 2.0 - 1.0;
    return vec3(vec2(v.x * turn.x - v.y * turn.y, v.x * turn.y + v.y * turn.x) * much, v.z);
}

@compute @workgroup_size(8, 8)
fn mirror(@builtin(global_invocation_id) id: vec3<u32>) {
    let pixel = vec2<i32>(id.xy);
    if any(pixel >= painted()) {
        return;
    }
    textureStore(mirror_out, pixel, vec4(0.0));
    textureStore(water_sun_out, pixel, vec4(1.0));
    let eye = view.world_position;
    let way = sight(vec2<f32>(pixel) + 0.5);
    // Water always lies at the height 0.
    if way.y >= -1e-5 || eye.y <= 0.0 {
        return;
    }
    let deep = -eye.y / way.y;
    if view.clip_from_view[3][2] / max(depth_at(pixel), 1e-9) < deep * 0.998 {
        return;
    }
    let p = vec3(eye.x + way.x * deep, 0.0, eye.z + way.z * deep);
    let inside = vec2<f32>(textureDimensions(sea)) - 1.0;
    let measured = textureSampleLevel(sea, clamped, (p.xz / settings.map * inside + 0.5) / (inside + 1.0), 0.0).r;
    let beyond = max(max(-p.x, p.x - settings.map.x), max(-p.z, p.z - settings.map.y));
    if beyond > 0.0 || measured < -0.3 {
        return;
    }
    let up = p + vec3(0.0, 0.06, 0.0);
    let sun = follow(up, SUN, 6000.0, true);
    textureStore(water_sun_out, pixel, vec4(select(0.0, 1.0, sun.kind == RAY_QUERY_INTERSECTION_NONE)));

    if settings.mirrors == 0u {
        return;
    }

    let v = normalize(way);
    let grain = deep * length(way) * 2.0 / (view.clip_from_view[1][1] * view.main_pass_viewport.w)
        / sqrt(max(-v.y, 0.05));
    let big = waves_at(p.xz, 173.0, vec2(0.86, 0.51), 4.2, 0.10, grain);
    let middle = waves_at(p.xz, 47.0, vec2(0.55, -0.83), 2.6, 0.14, grain);
    let small = waves_at(p.xz, 13.0, vec2(-0.28, 0.96), 1.5, 0.13, grain);
    let calm = smoothstep(0.0, 5.0, measured) * 0.75 + 0.25;
    let slope = (big.xy + middle.xy + small.xy) * calm;
    let n = normalize(vec3(-slope.x, 1.0, -slope.y));
    var back = reflect(v, n);
    // A wave that would throw it down into the water sends it along it.
    back = normalize(vec3(back.x, max(back.y, 0.02), back.z));
    let hit = follow(up, back, 6000.0, false);
    if hit.kind == RAY_QUERY_INTERSECTION_NONE {
        return;
    }
    let place = up + back * hit.t;
    textureStore(mirror_out, pixel, vec4(look(hit, place), 1.0 - smoothstep(2000.0, 6000.0, hit.t)));
}
