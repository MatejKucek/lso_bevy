// Draws many copies of a model with one mesh (`render/mass.rs`). The mesh only says which vertex of which copy
// a corner is; the model and the copies are in buffers. Models of the C# version are finished as its
// `ASSET_CONTRACT.md` says: a colour picture whose alpha is the owner's part, a surface picture, and parts that move.

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};
import super::veil::veil;

import bevy_pbr::render::mesh_view_bindings::view;
@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, UncompressedVertex, decompress_vertex};
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
import bevy_pbr::prepass::bindings::previous_view_uniforms;
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
import bevy_render::globals::Globals;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, UncompressedVertex, VertexOutput, decompress_vertex, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
@if(!PREPASS_PIPELINE)
import super::air::{air, cloud_light, full_size, hazy, seen, weathered, WET};
@if(!PREPASS_PIPELINE)
import super::lit::lit_at;

struct Copy {
    position: vec3<f32>,
    yaw: f32,
    // x and z of the direction that is up for it
    up: u32,
    // owner's colour, and in the highest byte how much it glows by itself; 255 is a burnt wreck
    tint: u32,
    // two frames, how far it is from the first to the second, and its size in 1/256; without animation the way
    // driven, the time since the last shot, and how long it has been turning; if stretched, its width and depth
    frames: u32,
    mix_and_size: u32,
}

struct Batch {
    first: u32,
    count: u32,
    // the model: where its points and colours start, and how many vertices a frame has
    points: u32,
    paint: u32,
    vertices: u32,
    kind: u32,
    unused_a: u32,
    unused_b: u32,
}

struct Skin {
    // square roots of the colour, and whether it is the owner's
    color: u32,
    // roughness, metal, how open to the sky, and the kind of part
    surface: u32,
    uv: vec2<f32>,
    pivot: vec2<f32>,
    pace: f32,
    unused: u32,
}

const STREAK: u32 = 1u;
const ANIMATED: u32 = 2u;
const TEXTURED: u32 = 4u;
const VEILED: u32 = 8u;
const STRETCHED: u32 = 16u;
const PARTS: u32 = 32u;
const CUTOUT: u32 = 64u;

// Textures are painted for the light of the C# version, which is weaker than the sun here.
const PAINTED: f32 = 0.8;
const TURN: f32 = 6.2831853;
// Where the numbers of a copy begin again (`Copy::moved`).
const WAY: f32 = 256.0;
const SHOT_STAYS: f32 = 8.0;
const SPIN: f32 = 60.0;

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> points: array<vec4<u32>>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage, read> paint: array<Skin>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<storage, read> copies: array<Copy>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var<storage, read> batches: array<Batch>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var color_picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var surface_picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var picture_sampler: sampler;
// How far each copy has come since the last picture (`Step`).
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var<storage, read> steps: array<vec2<u32>>;
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
@group(0) @binding(1) var<uniform> globals: Globals;

struct Point {
    position: vec3<f32>,
    normal: vec3<f32>,
}

fn point(at: u32) -> Point {
    let p = points[at];
    return Point(bitcast<vec3<f32>>(p.xyz), unpack4x8snorm(p.w).xyz);
}

struct Shown {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION)
    @location(1) unclipped_depth: f32,
    // Where it is and where it was in the last picture.
    @if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    @location(2) now: vec3<f32>,
    @if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    @location(3) before: vec3<f32>,
    @if(!PREPASS_PIPELINE)
    @location(1) world_position: vec4<f32>,
    @if(!PREPASS_PIPELINE)
    @location(2) world_normal: vec3<f32>,
    // Colour and glow.
    @if(!PREPASS_PIPELINE)
    @location(3) color: vec4<f32>,
    // Colour of the owner as a square root, for where the picture says so.
    @if(!PREPASS_PIPELINE)
    @location(4) @interpolate(flat) owner: vec3<f32>,
    @if(!PREPASS_PIPELINE)
    @location(5) surface: vec3<f32>,
    @if(!PREPASS_PIPELINE)
    @location(6) @interpolate(flat) kind: u32,
    @if(!PREPASS_PIPELINE)
    @location(7) @interpolate(flat) instance_index: u32,
}

fn turned(v: vec2<f32>, turns: f32) -> vec2<f32> {
    let angle = fract(turns) * TURN;
    let s = sin(angle);
    let c = cos(angle);
    return vec2(v.x * c - v.y * s, v.x * s + v.y * c);
}

// Moves a vertex to where its part is now, and its place in the picture if it belongs to a track.
fn moved(p: Point, skin: Skin, copy: Copy, shift: ptr<function, vec2<f32>>) -> Point {
    var out = p;
    let part = skin.surface >> 24u;
    if part == 0u {
        return out;
    }
    let way = f32(copy.frames & 0xffffu) / 65535.0 * WAY;
    let shot = f32(copy.frames >> 16u) / 65535.0 * SHOT_STAYS;
    let spin = f32(copy.mix_and_size & 0xffffu) / 65535.0 * SPIN;
    let burnt = (copy.tint >> 24u) == 255u;
    let time = select(bitcast<f32>(veil[4]), 0.0, burnt);
    let pivot = skin.pivot;
    if part == 1u {
        // A wheel, as large as its pace, rolls towards +x.
        let turns = -way / (max(skin.pace, 0.05) * TURN);
        out.position = vec3(pivot + turned(p.position.xy - pivot, turns), p.position.z);
        out.normal = vec3(turned(p.normal.xy, turns), p.normal.z);
    } else if part == 2u {
        *shift = fract(pivot * way);
    } else if part == 3u {
        // A barrel is thrown back in 40 ms and runs out again within half a second.
        out.position.x -= skin.pace * saturate(shot * 25.0) * exp(-7.0 * max(shot - 0.04, 0.0));
    } else if part == 4u {
        // Radars and fans.
        let around = turned(p.position.xz - pivot, time * skin.pace);
        out.position = vec3(pivot.x + around.x, p.position.y, pivot.y + around.y);
        let normal = turned(p.normal.xz, time * skin.pace);
        out.normal = vec3(normal.x, p.normal.y, normal.y);
    } else if part == 7u {
        // Flags and antennas sway more the farther they are from where they are fixed.
        let reach = length(p.position.xy - pivot);
        let phase = copy.position.x * 0.41 + copy.position.z * 0.23;
        out.position.z += skin.pace * (1.0 - exp(-0.8 * reach))
            * (0.7 * sin(time * 6.9 - reach * 1.7 + phase) + 0.3 * sin(time * 16.3 - reach * 3.1 + phase * 1.7));
    } else if part == 8u {
        // The wings of a satellite, folded like a fan. Here the way driven says how far: all of it is quite closed.
        let fold = way / WAY * 1.5;
        if fold > 0.0 {
            let side = sign(pivot.x);
            let far = (p.position.x - pivot.x) * side / skin.pace;
            let panel = floor(far);
            let back = (u32(max(panel, 0.0)) & 1u) == 1u;
            let c = cos(fold);
            let rise = select(sin(fold), -sin(fold), back);
            let high = select(far - panel, 1.0 - far + panel, back) * sin(fold);
            let above = p.position.y - pivot.y;
            out.position.x = pivot.x + side * (far * c * skin.pace - rise * above);
            out.position.y = pivot.y + high * skin.pace + c * above;
            let across = p.normal.x * side;
            out.normal = vec3((across * c - rise * p.normal.y) * side, across * rise + c * p.normal.y, p.normal.z);
        }
    } else {
        // Propellers run with the clock of all, barrels of rotary guns as long as they fire.
        let turns = select(spin, time * min(spin, 1.0), part == 5u) * skin.pace;
        out.position = vec3(p.position.x, pivot + turned(p.position.yz - pivot, turns));
        out.normal = vec3(p.normal.x, turned(p.normal.yz, turns));
    }
    return out;
}

// Trees sway, their tops most of all.
fn swaying(high: f32, at: vec3<f32>, time: f32) -> vec3<f32> {
    let much = high * high * 0.0009;
    let phase = dot(at.xz, vec2(0.071, 0.053));
    return vec3(0.94, 0.0, 0.34) * much * (sin(time * 1.7 + phase) + 0.35 * sin(time * 3.9 + phase * 1.3));
}

@vertex
fn vertex(vertex_in: Vertex) -> Shown {
    var out: Shown;
    let instance = vertex_in.instance_index;
    let v = decompress_vertex(vertex_in, instance);
    let batch = batches[mesh_functions::get_tag(instance)];
    let corner = u32(v.position.x + 0.5);
    let number = u32(v.position.y + 0.5);

    var position = vec3(0.0);
    var before = vec3(0.0);
    var normal = vec3(0.0, 1.0, 0.0);
    var color = vec4(0.0);
    var owner = vec3(0.0);
    var surface = vec3(0.0);
    if number < batch.count {
        let copy = copies[batch.first + number];
        let skin = paint[batch.paint + corner];
        out.uv = skin.uv;
        let animated = (batch.kind & ANIMATED) != 0u;
        let frame = select(0u, copy.frames & 0xffffu, animated);
        var own = point(batch.points + frame * batch.vertices + corner);
        if animated {
            let share = f32(copy.mix_and_size & 0xffffu) / 65535.0;
            if share > 0.0 {
                let b = point(batch.points + (copy.frames >> 16u) * batch.vertices + corner);
                own.position = mix(own.position, b.position, share);
                own.normal = mix(own.normal, b.normal, share);
            }
        } else if (batch.kind & PARTS) != 0u {
            var shift = vec2(0.0);
            own = moved(own, skin, copy, &shift);
            out.uv += shift;
        }
        var local = own.position;
        var local_normal = own.normal;
        let size = f32(copy.mix_and_size >> 16u) / 256.0;
        let ahead = vec3(cos(copy.yaw), 0.0, sin(copy.yaw));
        var x_axis = ahead;
        var y_axis = vec3(0.0, 1.0, 0.0);
        if (batch.kind & STREAK) != 0u {
            // From `position` along `ahead`, `up.x` holds the length and `up.y` the rise.
            let stretch = unpack2x16float(copy.up);
            x_axis = normalize(vec3(ahead.x, stretch.y, ahead.z));
            y_axis = normalize(cross(cross(x_axis, vec3(0.0, 1.0, 0.0)), x_axis));
            local = vec3(local.x * stretch.x, local.yz * size);
        } else {
            let lean = unpack2x16snorm(copy.up);
            y_axis = vec3(lean.x, sqrt(max(1.0 - dot(lean, lean), 0.0)), lean.y);
            x_axis = normalize(ahead - y_axis * dot(ahead, y_axis));
            if (batch.kind & STRETCHED) != 0u {
                let wide = unpack2x16float(copy.frames);
                let sizes = vec3(wide.x, size, wide.y);
                local *= sizes;
                local_normal /= sizes;
            } else {
                local *= size;
            }
        }
        let z_axis = cross(x_axis, y_axis);
        let off = x_axis * local.x + y_axis * local.y + z_axis * local.z;
        position = copy.position + off;
        let time = bitcast<f32>(veil[4]);
        let sways = (batch.kind & CUTOUT) != 0u;
        if sways {
            position += swaying(local.y, copy.position, time);
        }
        @if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
            // Turned back, and back where it came from. What wheels and legs did meanwhile is left out.
            let step = steps[batch.first + number];
            let along = unpack2x16float(step.x);
            let up_and_turn = unpack2x16float(step.y);
            let c = cos(up_and_turn.y);
            let s = sin(up_and_turn.y);
            before = copy.position - vec3(along.x, up_and_turn.x, along.y)
                + vec3(off.x * c + off.z * s, off.y, off.z * c - off.x * s);
            if sways {
                before += swaying(local.y, copy.position, time - globals.delta_time);
            }
        }
        normal = normalize(x_axis * local_normal.x + y_axis * local_normal.y + z_axis * local_normal.z);
        let tint = unpack4x8unorm(copy.tint);
        // Colours are stored as square roots.
        let look = unpack4x8unorm(skin.color);
        color = vec4(look.rgb * look.rgb * mix(vec3(1.0), tint.rgb * tint.rgb, look.a), tint.a);
        owner = tint.rgb;
        surface = unpack4x8unorm(skin.surface).xyz;
    }

    out.position = position_world_to_clip(position);
    if number >= batch.count {
        out.position = vec4(2.0, 2.0, 2.0, 1.0);
    }
    @if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.unclipped_depth = out.position.z;
        out.position.z = min(out.position.z, 1.0);
    }
    @if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
        out.now = position;
        out.before = before;
    }
    @if(!PREPASS_PIPELINE) {
        out.world_position = vec4(position, 1.0);
        out.world_normal = normal;
        out.color = color;
        out.owner = owner;
        out.surface = surface;
        out.kind = batch.kind;
        out.instance_index = instance;
    }
    return out;
}

@if(PREPASS_PIPELINE && MAY_DISCARD)
fn hole(uv: vec2<f32>) -> bool {
    return textureSampleBias(color_picture, picture_sampler, uv, view.mip_bias).a < 0.5;
}

// Only what has holes needs this, for its shadow.
@if(PREPASS_PIPELINE && PREPASS_FRAGMENT && UNCLIPPED_DEPTH_ORTHO_EMULATION)
@fragment
fn fragment(in: Shown) -> @builtin(frag_depth) f32 {
    @if(MAY_DISCARD)
    if hole(in.uv) {
        discard;
    }
    return in.unclipped_depth;
}
// How far a pixel has moved in the picture, for DLSS; as in Bevy's `prepass.wesl`.
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS && !UNCLIPPED_DEPTH_ORTHO_EMULATION)
@fragment
fn fragment(in: Shown) -> @location(1) vec2<f32> {
    @if(MAY_DISCARD)
    if hole(in.uv) {
        discard;
    }
    let now = view.unjittered_clip_from_world * vec4(in.now, 1.0);
    let before = previous_view_uniforms.unjittered_clip_from_world * vec4(in.before, 1.0);
    return (now.xy / now.w - before.xy / before.w) * vec2(0.5, -0.5);
}
@if(PREPASS_PIPELINE && !MOTION_VECTOR_PREPASS && !(PREPASS_FRAGMENT && UNCLIPPED_DEPTH_ORTHO_EMULATION))
@fragment
fn fragment(in: Shown) {
    @if(MAY_DISCARD)
    if hole(in.uv) {
        discard;
    }
}

// The slope in the picture as a direction in the world. The models carry no tangents: how the place in the world
// and in the picture change from pixel to pixel says the same.
@if(!PREPASS_PIPELINE)
fn sloped(normal: vec3<f32>, position: vec3<f32>, uv: vec2<f32>, slope: vec2<f32>) -> vec3<f32> {
    let across = dpdx(position);
    let down = dpdy(position);
    let uv_across = dpdx(uv);
    let uv_down = dpdy(uv);
    let a = cross(down, normal);
    let b = cross(normal, across);
    let tangent = a * uv_across.x + b * uv_down.x;
    let other = -(a * uv_across.y + b * uv_down.y);
    let sign = select(1.0, -1.0, dot(across, a) < 0.0);
    let scale = sign * inverseSqrt(max(max(dot(tangent, tangent), dot(other, other)), 1e-20));
    let up = sqrt(saturate(1.0 - dot(slope, slope)));
    return normalize(tangent * (slope.x * scale) + other * (slope.y * scale) + normal * up);
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: Shown, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var plain: VertexOutput;
    plain.position = in.position;
    plain.world_position = in.world_position;
    plain.world_normal = in.world_normal;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    plain.instance_index = in.instance_index;
    var pbr_input = pbr_input_from_standard_material(plain, is_front);
    pbr_input.frag_coord = full_size(in.position);

    // Without pictures these are white, and nothing is made of them.
    let picture = textureSampleBias(color_picture, picture_sampler, in.uv, view.mip_bias);
    let map = textureSampleBias(surface_picture, picture_sampler, in.uv, view.mip_bias);
    let bent = sloped(pbr_input.N, in.world_position.xyz, in.uv, map.ag * 2.0 - 1.0);

    var color = in.color.rgb;
    var rough = in.surface.x;
    var metal = in.surface.y;
    let open = in.surface.z;
    if (in.kind & TEXTURED) != 0u {
        color *= picture.rgb;
        rough = map.r;
        metal = map.b;
        pbr_input.N = bent;
        if (in.kind & CUTOUT) != 0u {
            color *= in.owner * in.owner;
            @if(MAY_DISCARD)
            if picture.a < 0.5 {
                discard;
            }
        } else {
            // The owner's colour keeps the light and dark of the picture.
            let light = dot(sqrt(picture.rgb), vec3(0.2126, 0.7152, 0.0722));
            let owner = in.owner * min(0.55 + light, 1.3);
            color = mix(color, owner * owner, picture.a) * PAINTED;
        }
    }
    let veiled = (in.kind & VEILED) != 0u;
    let burnt = in.color.a > 0.998;
    if burnt {
        color *= 0.16;
        rough = 0.9;
        metal = 0.0;
    }
    // Little snow stays on what moves, or nobody would see it on white ground.
    color = weathered(color, pbr_input.world_normal.y, select(0.12, 0.9, veiled));
    pbr_input.material.base_color = vec4(color, 1.0);
    pbr_input.material.perceptual_roughness = clamp(mix(rough, rough * 0.5, air(WET)), 0.09, 1.0);
    pbr_input.material.metallic = metal;
    let lit = lit_at(in.position, in.world_position.xyz, pbr_input.world_normal);
    pbr_input.directional_shadow_factor = lit.sun;
    pbr_input.diffuse_occlusion = vec3(min(open, lit.sky));
    pbr_input.specular_occlusion = min(open, lit.sky);

    var out: FragmentOutput;
    let glows = in.color.a > 0.0 && !burnt;
    if glows {
        out.color = vec4(in.color.rgb * in.color.a * 12.0, 1.0);
    } else {
        out.color = apply_pbr_lighting(pbr_input);
        if !veiled {
            out.color = vec4(out.color.rgb * cloud_light(in.world_position.xz), 1.0);
        }
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    if veiled {
        out.color = vec4(seen(out.color.rgb, in.world_position.xyz), 1.0);
    } else {
        out.color = vec4(hazy(out.color.rgb, in.world_position.xyz), 1.0);
    }
    return out;
}
