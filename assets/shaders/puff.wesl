// Fire, smoke and dust: soft round pictures that always face the camera, and burnt marks that lie on the ground
// (`render/puffs.rs`). The mesh only says which corner of which puff this is.

import bevy_pbr::render::{
    forward_io::{Vertex, UncompressedVertex, decompress_vertex},
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

import super::air::{cloud_light, hazy, SUN, SUNLIGHT};

struct Puff {
    position: vec3<f32>,
    size: f32,
    // colour as square roots, and how much it covers
    color: u32,
    // how bright it is by itself; below zero it is a mark on the ground, -2 is foam on the sea, -3 light on it
    light: f32,
    turn: f32,
    // x and z of the ground's normal; for others 7 bits how worn it is, 1 whether it burns, 8 how long it is
    // stretched, 16 in which direction; if it is not stretched, 8 which pattern it has, and 8 whether it boils
    lean: u32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> puffs: array<Puff>;

// A fire that shines on others (`render/fires.rs`).
struct Lamp {
    at: vec3<f32>,
    // none if it is off
    range: f32,
    // brightness times the square of its radius
    light: vec3<f32>,
    size: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<storage, read> lamps: array<Lamp>;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) place: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) light: f32,
    @location(3) @interpolate(flat) turn: f32,
    @location(4) world: vec3<f32>,
    // how worn, whether it burns, whether it is stretched
    @location(5) @interpolate(flat) kind: vec3<f32>,
    // Zero, or the number of its pattern if it is a part of a boiling ball of fire.
    @location(6) @interpolate(flat) boils: f32,
    // Light of the fires around it.
    @location(7) fires: vec3<f32>,
    // For streaks: which part of the drawn width is their own, and how narrow they may be painted.
    @location(8) @interpolate(flat) width: vec2<f32>,
}

// What the fires around throw on a corner of a puff of this size.
fn firelight(position: vec3<f32>, size: f32) -> vec3<f32> {
    var sum = vec3(0.0);
    for (var i = 0u; i < arrayLength(&lamps); i++) {
        let lamp = lamps[i];
        if lamp.range <= 0.0 {
            break;
        }
        let to = lamp.at - position;
        let far = dot(to, to);
        let part = far / (lamp.range * lamp.range);
        if part >= 1.0 {
            continue;
        }
        // Nobody gets nearer to a fire than its own edge.
        let least = lamp.size + size * 0.5;
        sum += lamp.light * ((1.0 - part) * (1.0 - part) / max(far, least * least));
    }
    return sum;
}

@vertex
fn vertex(vertex_in: Vertex) -> Out {
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let corner = v.position.xy;
    let puff = puffs[u32(v.position.z + 0.5)];
    var out: Out;
    out.place = corner;
    out.light = puff.light;
    out.turn = puff.turn;
    let color = unpack4x8unorm(puff.color);
    out.color = vec4(color.rgb * color.rgb, color.a);
    let long = (puff.lean >> 8u) & 255u;
    out.kind = vec3(f32(puff.lean & 127u) / 127.0, f32((puff.lean >> 7u) & 1u), f32(min(long, 1u)));
    out.boils = select(0.0, f32((puff.lean >> 16u) & 255u) + 1.0, long == 0u && (puff.lean >> 24u) > 0u);
    if puff.light < 0.0 {
        out.kind = vec3(0.0);
        out.boils = 0.0;
    }
    if puff.size <= 0.0 {
        out.position = vec4(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    var position: vec3<f32>;
    out.width = vec2(1.0, 0.01);
    if puff.light < 0.0 {
        let lean = unpack2x16snorm(puff.lean);
        let up = vec3(lean.x, sqrt(max(1.0 - dot(lean, lean), 0.0)), lean.y);
        let x = normalize(vec3(1.0, 0.0, 0.0) - up * up.x);
        // The front has to point along the normal, or the graphics card leaves it out.
        let z = cross(up, x);
        position = puff.position + (x * corner.x + z * corner.y) * puff.size + up * 0.12;
        // A little closer to the eye, so that the ground does not cut through it.
        position += (view.world_position - position) * 0.004;
    } else if long > 0u {
        let flat_way = unpack4x8unorm(puff.lean).zw * 2.0 - 1.0;
        var axis = vec3(flat_way.x, 1.0 - abs(flat_way.x) - abs(flat_way.y), flat_way.y);
        if axis.y < 0.0 {
            let folded = (1.0 - abs(axis.zx)) * select(vec2(-1.0), vec2(1.0), axis.xz >= vec2(0.0));
            axis = vec3(folded.x, axis.y, folded.y);
        }
        axis = normalize(axis);
        let side = normalize(cross(view.world_position - puff.position, axis) + vec3(0.0, 1e-5, 0.0));
        let half_length = puff.size * exp2(f32(long - 1u) / 25.5);
        position = puff.position + axis * corner.x * half_length;
        var half_width = puff.size;
        if view.mip_bias < 0.0 {
            // DLSS has one sample for each pixel and tears up what is narrower than that.
            let away = -(view.view_from_world * vec4(position, 1.0)).z;
            let pixel = 2.0 * max(away, 0.1) / (view.clip_from_view[1][1] * view.main_pass_viewport.w);
            half_width = max(half_width, pixel * 1.5);
            out.width = vec2(puff.size / half_width, max(pixel * 1.2 / half_width, 0.01));
        }
        position += side * corner.y * half_width;
    } else {
        let right = view.world_from_view[0].xyz;
        let up = view.world_from_view[1].xyz;
        let away = view.world_position - puff.position;
        // Moved forward by half its size, so that the ground does not cut a straight line into it.
        let near = min(puff.size * 0.6, length(away) * 0.5);
        position = puff.position + (right * corner.x + up * corner.y) * puff.size + normalize(away) * near;
    }
    out.world = position;
    // Marks lie on the ground, which Bevy's lights shine on, and streaks shine themselves.
    if puff.light >= 0.0 && long == 0u {
        out.fires = firelight(position, puff.size);
    }
    out.position = position_world_to_clip(position);
    return out;
}

fn hash(p: vec2<f32>) -> f32 {
    let q = vec2<u32>(vec2<i32>(p) + 4096);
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

// Light of the sky as the camera is exposed.
const SKYLIGHT: vec3<f32> = vec3(0.50, 0.60, 0.75);

// Colour of something that glows: white hot, then its own, then dark red.
fn glow(color: vec3<f32>, heat: f32) -> vec3<f32> {
    return pow(color, vec3(mix(1.5, 0.55, clamp(heat, 0.0, 1.0))));
}

// Light of burning gas: dark red, orange, yellow, and at last nearly white.
fn blaze(heat: f32) -> vec3<f32> {
    let h = clamp(heat, 0.0, 1.45);
    let h2 = h * h;
    return vec3(7.0, 0.75 + 2.1 * h2, 0.30 * h2 * h2 * h2) * h2;
}

// A part of a large ball of fire: bulges of soot, and between them cracks through which the fire inside is seen.
// Here `light` is how hot it is, about 1 when it is orange.
fn boiling(in: Out) -> vec4<f32> {
    let c = cos(in.turn);
    let s = sin(in.turn);
    let turned = vec2(in.place.x * c - in.place.y * s, in.place.x * s + in.place.y * c);
    // Coarse and fine ones move against each other, so that cracks open and close.
    let seed = vec2(in.boils * 7.3, in.boils * 3.1);
    let bent = noise(turned * 1.7 + seed + in.turn * 1.5) - 0.5;
    let p = turned * 2.1 + seed + bent * 0.9;
    let one = noise(p);
    let two = noise(p * 2.2 - in.turn * 1.1 + 5.1);
    let three = noise(p * 5.1 + in.turn * 1.7 + 1.7);
    let curls = one * 0.5 + two * 0.31 + three * 0.19;
    let r = length(in.place) + (curls - 0.35) * 0.75;
    let thick = 1.0 - smoothstep(0.35, 0.92, r);
    let edge = 1.0 - smoothstep(0.80, 1.0, length(in.place));
    let cover = thick * edge * in.color.a;
    if cover < 0.004 {
        discard;
    }
    let cracks = (1.0 - abs(one * 2.0 - 1.0)) * 0.42 + (1.0 - abs(two * 2.0 - 1.0)) * 0.36 + three * 0.22;
    let heat = in.light * mix(0.12, 1.55, smoothstep(0.30, 0.92, cracks)) * mix(0.55, 1.0, thick);
    let flat_part = in.place + (curls - 0.5) * 0.9;
    let deep = sqrt(max(1.0 - dot(in.place, in.place), 0.0));
    let normal = normalize(
        view.world_from_view[0].xyz * flat_part.x
        + view.world_from_view[1].xyz * flat_part.y
        + view.world_from_view[2].xyz * (deep + 0.25),
    );
    let lit = max(dot(normal, SUN) * 0.6 + 0.4, 0.0);
    var color = in.color.rgb * (SUNLIGHT * lit + SKYLIGHT * (0.6 + 0.4 * normal.y)) * (0.6 + 0.8 * curls);
    color = color * cloud_light(in.world.xz) + blaze(heat);
    return vec4(hazy(color, in.world) * cover, cover);
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    if in.kind.z > 0.0 {
        // A streak: thick and hot at its head, thin and faint at its tail.
        let x = in.place.x * 0.5 + 0.5;
        let wide = mix(0.25, 1.0, x) * sqrt(max(1.0 - pow(max(x - 0.85, 0.0) / 0.15, 2.0), 0.0));
        let own = wide * in.width.x;
        let painted = max(own, in.width.y);
        let core = 1.0 - smoothstep(0.0, painted, abs(in.place.y));
        // What is painted wider than it is has to be fainter.
        let faint = select(1.0, own / painted, in.width.y > 0.01);
        let cover = core * smoothstep(0.0, 0.7, x) * in.color.a * faint;
        if cover < 0.004 {
            discard;
        }
        let shine = in.color.rgb * SKYLIGHT + glow(in.color.rgb, core * x * 1.2) * in.light;
        return vec4(hazy(shine, in.world) * cover, cover);
    }
    if in.boils > 0.0 {
        return boiling(in);
    }
    if in.light < -2.5 {
        // It is only added to what is there.
        let far = 1.0 - min(length(in.place), 1.0);
        return vec4(in.color.rgb * in.color.a * far * far * 3.0, 0.0);
    }
    let c = cos(in.turn);
    let s = sin(in.turn);
    let turned = vec2(in.place.x * c - in.place.y * s, in.place.x * s + in.place.y * c);
    let grain = turned * 1.9 + fract(in.turn * 7.31) * 40.0;
    let coarse = noise(grain);
    let curls = coarse * 0.52 + noise(grain * 2.3 + 5.1) * 0.31 + noise(grain * 5.3 + 1.7) * 0.17;
    // Curls eat into the edge, so that no two are round.
    let worn = in.kind.x;
    let r = length(in.place) + (curls - 0.35) * (0.60 + 0.9 * worn) + worn * 0.10;
    let thick = 1.0 - smoothstep(0.25, 0.95, r);
    let edge = 1.0 - smoothstep(0.80, 1.0, length(in.place));
    let cover = thick * edge * in.color.a;
    if cover < 0.004 {
        discard;
    }
    if in.light < -1.5 {
        let web = 1.0 - abs(noise(grain * 3.1) * 2.0 - 1.0);
        let foam = cover * smoothstep(0.35, 0.8, web * 0.6 + thick * 0.45);
        return vec4(hazy(in.color.rgb * (SUNLIGHT * 0.45 + SKYLIGHT), in.world) * foam, foam);
    }
    if in.light < 0.0 {
        return vec4(hazy(in.color.rgb * SUNLIGHT * 0.5, in.world) * cover, cover);
    }
    let flat_part = clamp(in.place, vec2(-1.0), vec2(1.0));
    let deep = sqrt(max(1.0 - dot(flat_part, flat_part), 0.0));
    let normal = normalize(
        view.world_from_view[0].xyz * (flat_part.x + (curls - 0.5) * 0.8)
        + view.world_from_view[1].xyz * (flat_part.y + (curls - 0.5) * 0.8)
        + view.world_from_view[2].xyz * (deep + 0.25),
    );
    // Curls throw shadows on each other: is there more smoke on the way to the sun?
    let sun = vec2(dot(SUN, view.world_from_view[0].xyz), dot(SUN, view.world_from_view[1].xyz)) * 0.45;
    let toward = noise(grain + vec2(sun.x * c - sun.y * s, sun.x * s + sun.y * c));
    let shaded = clamp(1.0 + (coarse - toward) * 0.9, 0.45, 1.5);
    let lit = max(dot(normal, SUN) * 0.6 + 0.4, 0.0) * shaded;
    let own = mix(in.color.rgb, vec3(0.05, 0.045, 0.042), in.kind.y);
    var color = own * (SUNLIGHT * lit + SKYLIGHT * (0.6 + 0.4 * normal.y)) * (0.75 + 0.5 * curls);
    color *= cloud_light(in.world.xz);
    // Light goes far into smoke and comes out again: even soot is not black in it.
    color += (own * 0.3 + 0.04) * in.fires * (0.6 + 0.8 * curls);
    // Fire is hottest in the middle, and goes out first where the curls are thin.
    let heat = clamp(thick * thick * (1.25 - 0.8 * curls) * (1.0 - 0.6 * worn), 0.0, 1.0);
    color += mix(in.color.rgb, glow(in.color.rgb, heat), in.kind.y) * in.light * (0.12 + heat * 1.35);
    return vec4(hazy(color, in.world) * cover, cover);
}
