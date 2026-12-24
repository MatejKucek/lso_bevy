// What the player's side does not see is dark (`render/veil.rs`).

// Cells along x and y, metres per cell, 13 numbers of the weather (`air.wesl`), and then one byte for each cell: 255
// is seen, 0 never was.
@group(constants::MATERIAL_BIND_GROUP) @binding(120) var<storage, read> veil: array<u32>;

fn cell(x: i32, y: i32) -> f32 {
    let size = vec2<i32>(vec2(veil[0], veil[1]));
    let q = clamp(vec2(x, y), vec2(0), size - 1);
    let i = u32(q.y * size.x + q.x);
    return f32((veil[16u + i / 4u] >> (8u * (i % 4u))) & 0xffu) / 255.0;
}

// How bright the place is, from 0 to 1.
fn light_at(place: vec2<f32>) -> f32 {
    let size = vec2(f32(veil[0]), f32(veil[1]));
    let q = place / bitcast<f32>(veil[2]) - 0.5;
    let i = vec2<i32>(floor(q));
    let f = smoothstep(vec2(0.0), vec2(1.0), fract(q));
    let light = mix(
        mix(cell(i.x, i.y), cell(i.x + 1, i.y), f.x),
        mix(cell(i.x, i.y + 1), cell(i.x + 1, i.y + 1), f.x),
        f.y,
    );
    // Beyond the end of the map there is nothing to hide.
    let beyond = max(max(-q.x, q.x - size.x), max(-q.y, q.y - size.y));
    return mix(light, max(light, 0.6), smoothstep(0.0, 20.0, beyond));
}

// The colour of something at that place: grey and dark where nobody looks.
fn veiled(color: vec3<f32>, place: vec2<f32>) -> vec3<f32> {
    let light = light_at(place);
    let grey = vec3(dot(color, vec3(0.2126, 0.7152, 0.0722))) * vec3(0.85, 0.95, 1.1);
    return mix(mix(grey, color, 0.35) * 0.9, color, light) * light;
}
