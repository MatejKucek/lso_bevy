// Fire, smoke and dust: soft round pictures that always face the camera, and burnt marks that lie on the ground
// (`render/puffs.rs`). The mesh only says which corner of which puff this is.

import bevy_pbr::render::{
    forward_io::{Vertex, UncompressedVertex, decompress_vertex},
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

import super::air::{cloud_light, hazy};

struct Puff {
    position: vec3<f32>,
    size: f32,
    // colour as square roots, and how much it covers
    color: u32,
    // how bright it is by itself; below zero it is a mark on the ground
    light: f32,
    turn: f32,
    // x and z of the ground's normal
    lean: u32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> puffs: array<Puff>;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) place: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) light: f32,
    @location(3) @interpolate(flat) turn: f32,
    @location(4) world: vec3<f32>,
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
    if puff.size <= 0.0 {
        out.position = vec4(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    var position: vec3<f32>;
    if puff.light < 0.0 {
        let lean = unpack2x16snorm(puff.lean);
        let up = vec3(lean.x, sqrt(max(1.0 - dot(lean, lean), 0.0)), lean.y);
        let x = normalize(vec3(1.0, 0.0, 0.0) - up * up.x);
        let z = cross(x, up);
        position = puff.position + (x * corner.x + z * corner.y) * puff.size + up * 0.12;
        // A little closer to the eye, so that the ground does not cut through it.
        position += (view.world_position - position) * 0.004;
    } else {
        let right = view.world_from_view[0].xyz;
        let up = view.world_from_view[1].xyz;
        let away = view.world_position - puff.position;
        // Moved forward by half its size, so that the ground does not cut a straight line into it.
        let near = min(puff.size * 0.6, length(away) * 0.5);
        position = puff.position + (right * corner.x + up * corner.y) * puff.size + normalize(away) * near;
    }
    out.world = position;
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

// Where the sun of `render/ground.rs` stands, and the light of sun and sky as the camera is exposed.
const SUN: vec3<f32> = vec3(0.537, 0.616, 0.577);
const SUNLIGHT: vec3<f32> = vec3(2.3, 2.1, 1.8);
const SKYLIGHT: vec3<f32> = vec3(0.50, 0.60, 0.75);

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    let c = cos(in.turn);
    let s = sin(in.turn);
    let turned = vec2(in.place.x * c - in.place.y * s, in.place.x * s + in.place.y * c);
    let grain = turned * 1.9 + fract(in.turn * 7.31) * 40.0;
    let curls = noise(grain) * 0.6 + noise(grain * 2.3 + 5.1) * 0.4;
    // Curls eat into the edge, so that no two are round.
    let r = length(in.place) + (curls - 0.35) * 0.55;
    let thick = 1.0 - smoothstep(0.25, 0.95, r);
    let edge = 1.0 - smoothstep(0.80, 1.0, length(in.place));
    let cover = thick * edge * in.color.a;
    if cover < 0.004 {
        discard;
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
    let lit = max(dot(normal, SUN) * 0.6 + 0.4, 0.0);
    var color = in.color.rgb * (SUNLIGHT * lit + SKYLIGHT * (0.6 + 0.4 * normal.y)) * (0.75 + 0.5 * curls);
    color *= cloud_light(in.world.xz);
    // Fire is hottest in the middle.
    color += in.color.rgb * in.light * (0.35 + thick * thick * 1.1);
    return vec4(hazy(color, in.world) * cover, cover);
}
