// What rays have found out about the light at a pixel (`render/rays`), for the materials of all that is not transparent.

import bevy_pbr::render::mesh_view_bindings::view;
import super::air::SUN;

@group(constants::MATERIAL_BIND_GROUP) @binding(125) var lit: texture_2d<f32>;

struct Lit {
    // How much of the sun is to be seen from there, and how much of the sky.
    sun: f32,
    sky: f32,
}

// `normal` is the one of the surface, without the slopes of its picture.
fn lit_at(pixel: vec4<f32>, position: vec3<f32>, normal: vec3<f32>) -> Lit {
    let size = vec2<i32>(textureDimensions(lit));
    // No rays are followed.
    if size.x < 8 {
        return Lit(1.0, 1.0);
    }
    // Only this part of it is painted.
    let last = min(size, vec2<i32>(view.main_pass_viewport.zw)) - 1;
    // How far away it is, and how much it faces the sun: enough to tell a roof from the wall below it.
    let own = vec2(distance(position, view.world_position), dot(normalize(normal), SUN));
    let scale = vec2(1.0 / (own.x * 0.004 + 0.05), 4.0);
    let middle = clamp(vec2<i32>(pixel.xy), vec2(0), last);
    var best = textureLoad(lit, middle, 0);
    var gap = length((best.zw - own) * scale);
    // At edges several things share a pixel, but only one of them was looked at. The others find theirs beside it.
    if gap > 1.0 {
        for (var i = 0; i < 9; i++) {
            let other = textureLoad(lit, clamp(middle + vec2(i % 3, i / 3) - 1, vec2(0), last), 0);
            let other_gap = length((other.zw - own) * scale);
            if other_gap < gap {
                best = other;
                gap = other_gap;
            }
        }
    }
    // The passes have not run yet.
    if best.z == 0.0 {
        return Lit(1.0, 1.0);
    }
    return Lit(best.x, best.y);
}
