// Draws many copies of a model with one mesh (`render/mass.rs`). The mesh only says which vertex of which copy
// a corner is; the model and the copies are in buffers.

import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, UncompressedVertex, VertexOutput, decompress_vertex};
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    forward_io::{Vertex, UncompressedVertex, VertexOutput, decompress_vertex, FragmentOutput},
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};
@if(!PREPASS_PIPELINE)
import super::air::{cloud_light, hazy, weathered};

struct Copy {
    position: vec3<f32>,
    yaw: f32,
    // x and z of the direction that is up for it
    up: u32,
    // owner's colour, and in the highest byte how much it glows by itself
    tint: u32,
    // two frames, how far it is from the first to the second, and its size in 1/256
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
    // tracers are as long as the copy's `up` says
    kind: u32,
    unused_a: u32,
    unused_b: u32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<storage, read> points: array<vec4<u32>>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<storage, read> paint: array<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<storage, read> copies: array<Copy>;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var<storage, read> batches: array<Batch>;

struct Point {
    position: vec3<f32>,
    normal: vec3<f32>,
}

fn point(at: u32) -> Point {
    let p = points[at];
    return Point(bitcast<vec3<f32>>(p.xyz), unpack4x8snorm(p.w).xyz);
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let instance = vertex_in.instance_index;
    let v = decompress_vertex(vertex_in, instance);
    let batch = batches[mesh_functions::get_tag(instance)];
    let corner = u32(v.position.x + 0.5);
    let number = u32(v.position.y + 0.5);

    var position = vec3(0.0);
    var normal = vec3(0.0, 1.0, 0.0);
    var color = vec4(0.0);
    if number < batch.count {
        let copy = copies[batch.first + number];
        let a = point(batch.points + (copy.frames & 0xffffu) * batch.vertices + corner);
        var local = a.position;
        var local_normal = a.normal;
        let share = f32(copy.mix_and_size & 0xffffu) / 65535.0;
        if share > 0.0 {
            let b = point(batch.points + (copy.frames >> 16u) * batch.vertices + corner);
            local = mix(local, b.position, share);
            local_normal = mix(local_normal, b.normal, share);
        }
        let size = f32(copy.mix_and_size >> 16u) / 256.0;
        let ahead = vec3(cos(copy.yaw), 0.0, sin(copy.yaw));
        var x_axis = ahead;
        var y_axis = vec3(0.0, 1.0, 0.0);
        if batch.kind == 1u {
            // From `position` along `ahead`, `up.x` holds the length and `up.y` the rise.
            let stretch = unpack2x16float(copy.up);
            x_axis = normalize(vec3(ahead.x, stretch.y, ahead.z));
            y_axis = normalize(cross(cross(x_axis, vec3(0.0, 1.0, 0.0)), x_axis));
            local = vec3(local.x * stretch.x, local.yz * size);
        } else {
            let lean = unpack2x16snorm(copy.up);
            y_axis = vec3(lean.x, sqrt(max(1.0 - dot(lean, lean), 0.0)), lean.y);
            x_axis = normalize(ahead - y_axis * dot(ahead, y_axis));
            local *= size;
        }
        let z_axis = cross(x_axis, y_axis);
        position = copy.position + x_axis * local.x + y_axis * local.y + z_axis * local.z;
        normal = normalize(x_axis * local_normal.x + y_axis * local_normal.y + z_axis * local_normal.z);
        let own = unpack4x8unorm(paint[batch.paint + corner]);
        let tint = unpack4x8unorm(copy.tint);
        // Colours are stored as square roots.
        color = vec4(own.rgb * own.rgb * mix(vec3(1.0), tint.rgb * tint.rgb, own.a), tint.a);
    }

    out.world_position = vec4(position, 1.0);
    out.position = position_world_to_clip(position);
    if number >= batch.count {
        out.position = vec4(2.0, 2.0, 2.0, 1.0);
    }
    @if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.unclipped_depth = out.position.z;
        out.position.z = min(out.position.z, 1.0);
    }
    @if(!PREPASS_PIPELINE)
    out.world_normal = normal;
    @if(PREPASS_PIPELINE && NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = normal;
    @if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = out.world_position;
    @if(VERTEX_COLORS)
    out.color = color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = instance;
    return out;
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = vec4(weathered(in.color.rgb, pbr_input.N.y, 0.5), 1.0);
    var out: FragmentOutput;
    if in.color.a > 0.0 {
        out.color = vec4(in.color.rgb * in.color.a * 12.0, 1.0);
    } else {
        out.color = apply_pbr_lighting(pbr_input);
        out.color = vec4(out.color.rgb * cloud_light(in.world_position.xz), 1.0);
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    out.color = vec4(hazy(out.color.rgb, in.world_position.xyz), 1.0);
    return out;
}
