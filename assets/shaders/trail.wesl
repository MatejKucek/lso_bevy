// What moving things leave behind: the wake of a ship and the tracks of vehicles (`render/trails.rs`). Each strip
// goes from where something was to where it was a little later.

import bevy_pbr::render::{
    forward_io::{Vertex, UncompressedVertex, VertexOutput, decompress_vertex, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    view_transformations::position_world_to_clip,
};
import super::air::{air, full_size, noise, seen, weathered, SNOW, TIME};
import super::lit::lit_at;

struct Strip {
    a: vec3<f32>,
    born_a: f32,
    b: vec3<f32>,
    born_b: f32,
    // directions to the side at both ends
    side_a: u32,
    side_b: u32,
    // half the width of what made it; below zero for tracks
    width: f32,
    // metres from the place where the trail begins to `b`
    way: f32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> strips: array<Strip>;
@group(constants::MATERIAL_BIND_GROUP) @binding(126) var water_sun: texture_2d<f32>;

const WAKE: f32 = 26.0;
const TRACK: f32 = 40.0;
// How wide a wake gets for each metre behind the bow: any ship's makes the same angle.
const OPENS: f32 = 0.34;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let strip = strips[u32(v.position.z + 0.5)];
    let along = v.position.x;
    let age = air(TIME) - mix(strip.born_a, strip.born_b, along);
    let lasts = select(WAKE, TRACK, strip.width < 0.0);
    // Age of a strip that was never used is as large as the time.
    if strip.width == 0.0 || age > lasts || age < -1.0 {
        out.position = vec4(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    let side = normalize(mix(unpack2x16snorm(strip.side_a), unpack2x16snorm(strip.side_b), along));
    var half_width = -strip.width;
    if strip.width > 0.0 {
        let speed = distance(strip.a, strip.b) / max(strip.born_b - strip.born_a, 0.05);
        half_width = strip.width * 1.1 + min(speed * age * OPENS, 70.0);
    }
    var p = mix(strip.a, strip.b, along) + vec3(side.x, 0.0, side.y) * v.position.y * half_width;
    // A little closer to the eye along the same line of sight, so that the ground does not cut it.
    if strip.width < 0.0 {
        p += normalize(view.world_position - p) * 1.3;
    }
    out.world_position = vec4(p, 1.0);
    out.position = position_world_to_clip(p);
    out.world_normal = vec3(0.0, 1.0, 0.0);
    out.uv = vec2(v.position.y * half_width, half_width);
    let way = strip.way - distance(strip.a, strip.b) * (1.0 - along);
    out.color = vec4(strip.width, age, way, 1.0);
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.frag_coord = full_size(in.position);
    let p = in.world_position.xyz;
    let age = max(in.color.y, 0.0);
    let aside = abs(in.uv.x);
    // The low sun would make white foam yellow.
    var color = vec3(0.66, 0.84, 1.0);
    var cover = 0.0;
    if in.color.x > 0.0 {
        let old = age / WAKE;
        // Eddies pull the foam about.
        let eddy = vec2(noise(p.xz * 0.21), noise(p.zx * 0.21 + 9.1)) * 5.0;
        let churn = p.xz + eddy;
        let web = 1.0 - abs(noise(churn * 0.8 + 2.7) * 2.0 - 1.0);
        let grain = noise(churn * 0.55) * 0.35 + web * web * 0.35 + noise(p.xz * 1.9 + 3.3) * 0.2 + noise(p.xz * 4.1 + 1.3) * 0.1;
        // White water behind the screws, which spreads slowly, breaks up and gets thin.
        let middle = in.color.x * (0.7 + 1.3 * old);
        let strong = (1.0 - old) * (1.0 - old) * exp(-age * 0.03);
        let ragged = aside + (grain - 0.5) * middle * 1.1;
        let holes = smoothstep(0.18 + old * 0.35, 0.55 + old * 0.35, grain);
        cover = (1.0 - smoothstep(0.0, middle, ragged)) * mix(holes, 1.0, 0.45 * strong * strong) * strong;
        // Air in the water makes it light green long after the foam is gone.
        let milk = (1.0 - smoothstep(0.2 * middle, middle * 1.15, aside)) * (1.0 - old) * 0.30;
        color = mix(vec3(0.10, 0.42, 0.44), color, clamp(cover / (cover + milk + 0.001), 0.0, 1.0));
        cover = max(cover, milk);
        // The two waves that run away from the bow.
        let from_edge = in.uv.y - aside + (grain - 0.5) * 2.5;
        let arm = smoothstep(0.0, 1.0, from_edge) * (1.0 - smoothstep(1.0, 2.6 + age * 0.35, from_edge));
        let bow = arm * smoothstep(0.30, 0.70, grain) * exp(-age * 0.16) * 0.9;
        color = mix(color, vec3(0.66, 0.84, 1.0), clamp(bow * 1.5, 0.0, 1.0));
        cover += bow * smoothstep(20.0, 80.0, in.color.z);
        cover *= smoothstep(0.0, 30.0, in.color.z);
    } else {
        let half_width = in.uv.y;
        let rut = smoothstep(0.28, 0.12, abs(aside / half_width - 0.68));
        let grain = noise(p.xz * 2.1);
        cover = rut * (0.35 + 0.4 * grain) * (1.0 - age / TRACK);
        color = mix(vec3(0.065, 0.050, 0.034), vec3(0.30, 0.29, 0.28), air(SNOW));
    }
    if cover < 0.01 {
        discard;
    }
    pbr_input.material.base_color = vec4(color, 1.0);
    pbr_input.material.perceptual_roughness = 1.0;
    if in.color.x > 0.0 {
        if textureDimensions(water_sun).x >= 8u {
            pbr_input.directional_shadow_factor = textureLoad(water_sun, vec2<i32>(in.position.xy), 0).r;
        }
    } else {
        pbr_input.directional_shadow_factor = lit_at(in.position, p, vec3(0.0, 1.0, 0.0)).sun;
    }
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    out.color = vec4(seen(out.color.rgb, p), clamp(cover, 0.0, 1.0));
    return out;
}
