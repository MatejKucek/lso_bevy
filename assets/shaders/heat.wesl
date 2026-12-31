// Where oil and ore are, as colours over land and sea (`render/heat.rs`). A single clear texel when nobody asks for it.

import super::air::{air, MAP};

@group(constants::MATERIAL_BIND_GROUP) @binding(110) var heats: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var between: sampler;

// The colour at this place, and how much of what is there it covers.
fn heat_at(place: vec2<f32>) -> vec4<f32> {
    let texels = vec2<f32>(textureDimensions(heats));
    // Only the width of the map is given; the picture has as many texels to the metre both ways.
    let uv = place / (air(MAP) * texels / texels.x);
    let inside = step(0.0, min(uv.x, uv.y)) * step(max(uv.x, uv.y), 1.0);
    return textureSampleLevel(heats, between, uv, 0.0) * vec4(1.0, 1.0, 1.0, inside);
}
