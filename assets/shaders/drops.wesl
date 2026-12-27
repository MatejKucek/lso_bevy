// Rain and snow near the camera (`render/weather.rs`): where each drop is follows from its number and the time, so
// nobody has to move them. They fill a box in front of the eye; its places are fixed in the world.

import bevy_pbr::render::{
    forward_io::{Vertex, UncompressedVertex, decompress_vertex},
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};
import super::air::{air, DROPS, TIME, WIND};

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) place: vec2<f32>,
    @location(1) @interpolate(flat) cover: f32,
}

fn mixed(v: u32) -> u32 {
    let s = v * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

@vertex
fn vertex(vertex_in: Vertex) -> Out {
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let corner = v.position.xy;
    let a = mixed(u32(v.position.z + 0.5) + 77u);
    let b = mixed(a);
    let c = mixed(b);
    let start = vec3(f32(a >> 8u), f32(b >> 8u), f32(c >> 8u)) / 16777216.0;
    let snows = air(DROPS) > 1.5;
    let time = air(TIME);

    let ahead = -view.world_from_view[2].xyz;
    let eye = view.world_position;
    let size = vec3(90.0, clamp(eye.y + 40.0, 60.0, 260.0), 90.0) * select(1.0, 1.3, snows);
    let middle = vec3(eye.x + ahead.x * size.x * 0.45, max(eye.y - size.y * 0.35, size.y * 0.3), eye.z + ahead.z * size.z * 0.45);
    let speed = select(vec3(5.0, -24.0, 2.0), vec3(2.2, -2.4, 0.9), snows);
    var q = start + speed * time / size - middle / size;
    if snows {
        q += vec3(sin(time + start.x * 40.0), 0.0, cos(time * 0.8 + start.y * 40.0)) * 0.5 / size;
    }
    q = fract(q);
    let position = middle + (q - 0.5) * size;

    var out: Out;
    out.place = corner;
    let clip = position_world_to_clip(position);
    let away = clip.w;
    let pixel = 2.0 * max(away, 0.1) / (view.clip_from_view[1][1] * view.main_pass_viewport.w);
    // They come and go at the sides of the box, and none is right in front of the eye.
    let side = min(min(q.x, 1.0 - q.x), min(q.z, 1.0 - q.z));
    out.cover = clamp(side * 10.0, 0.0, 1.0) * clamp((1.0 - q.y) * 10.0, 0.0, 1.0) * clamp((away - 3.0) / 8.0, 0.0, 1.0);
    if out.cover <= 0.0 {
        out.position = vec4(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    let right = view.world_from_view[0].xyz;
    var corner_at: vec3<f32>;
    if snows {
        let up = view.world_from_view[1].xyz;
        corner_at = position + (right * corner.x + up * corner.y) * max(0.045, 1.2 * pixel);
    } else {
        let along = normalize(speed);
        let aside = normalize(cross(along, eye - position));
        corner_at = position + along * corner.y * 0.55 + aside * corner.x * max(0.012, 0.65 * pixel);
    }
    out.position = position_world_to_clip(corner_at);
    return out;
}

@fragment
fn fragment(in: Out) -> @location(0) vec4<f32> {
    var much = in.cover;
    if air(DROPS) > 1.5 {
        much *= 0.85 * sqrt(clamp(1.0 - dot(in.place, in.place), 0.0, 1.0));
    } else {
        much *= 0.26 * clamp((1.0 - abs(in.place.y)) * 2.5, 0.0, 1.0);
    }
    return vec4(vec3(0.62, 0.66, 0.70) * much, much);
}
