// Signs of units and buildings that are too far away to be seen, bars and numbers (`render/icons.rs`). Each is one
// square, and everything in it is drawn here.

import bevy_sprite_render::mesh2d::{
    vertex_output::VertexOutput,
    vertex_input::{Vertex, decompress_vertex},
    view_bindings::view,
};

struct Icon {
    // Middle in pixels from the upper left corner, and diameter
    at: vec2<f32>,
    size: f32,
    // glyph, then the shape from bit 8 on, flags from bit 12 on, a share of 255 from bit 24 on
    look: u32,
    color: u32,
    count: u32,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<storage, read> icons: array<Icon>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var glyphs: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var smooth_sampler: sampler;

const DISC: u32 = 0u;
const DIAMOND: u32 = 1u;
const SHIELD: u32 = 2u;
const SQUARE: u32 = 3u;
const BAR: u32 = 4u;
const BADGE: u32 = 5u;

const PICKED: u32 = 1u;
const FIRES: u32 = 2u;
const BLIP: u32 = 4u;
const UNFINISHED: u32 = 8u;

// The square is wider than the sign: rings, back plates and numbers go over its edge.
const ROOM: f32 = 1.7;

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let number = u32(v.position.y + 0.5);
    let corner = u32(v.position.x + 0.5);
    let icon = icons[number];
    let way = vec2(f32(corner & 1u), f32(corner >> 1u)) * 2.0 - 1.0;
    let half = icon.size * 0.5 * ROOM + 4.0;
    let p = icon.at + way * half;
    let clip = p / view.viewport.zw * 2.0 - 1.0;
    out.position = vec4(clip.x, -clip.y, 0.5, 1.0);
    if icon.size <= 0.0 {
        out.position = vec4(2.0, 2.0, 2.0, 1.0);
    }
    // Pixels from the middle, and which one it is.
    out.world_position = vec4(way * half, f32(number), 0.0);
    out.world_normal = vec3(0.0);
    out.uv = vec2(0.0);
    out.instance_index = vertex_in.instance_index;
    return out;
}

// Distance in pixels to the edge of a shape whose half width is `h`, negative inside.
fn edge(shape: u32, p: vec2<f32>, h: f32) -> f32 {
    if shape == DIAMOND {
        return (abs(p.x) + abs(p.y)) * 0.7071 - h * 0.92;
    }
    if shape == SHIELD {
        // Flat above, a keel below.
        let q = vec2(abs(p.x), p.y);
        let keel = dot(q - vec2(0.0, h * 1.05), normalize(vec2(1.0, 0.75)));
        return max(max(q.x - h * 0.95, -q.y - h * 0.8), keel);
    }
    if shape == SQUARE {
        let q = abs(p) - h * 0.72;
        return length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - h * 0.2;
    }
    return length(p) - h;
}

// `over` leaves colours that have been multiplied by their cover.
fn finish(c: vec4<f32>) -> vec4<f32> {
    return vec4(c.rgb / max(c.a, 1e-3), c.a);
}

fn over(below: vec4<f32>, color: vec3<f32>, cover: f32) -> vec4<f32> {
    let a = clamp(cover, 0.0, 1.0);
    return vec4(mix(below.rgb, color, a), below.a + (1.0 - below.a) * a);
}

// Digits of 3 by 5 points, the uppermost row in the highest bits.
const DIGITS: array<u32, 11> = array<u32, 11>(
    0x7B6Fu, 0x2C97u, 0x73E7u, 0x72CFu, 0x5BC9u, 0x79CFu, 0x79EFu, 0x7249u, 0x7BEFu, 0x7BCFu, 0x0AA8u
);

fn digit(which: u32, p: vec2<i32>) -> f32 {
    if any(p < vec2(0)) || p.x > 2 || p.y > 4 {
        return 0.0;
    }
    return f32((DIGITS[which] >> u32(14 - p.y * 3 - p.x)) & 1u);
}

// How many digits it has.
fn places_of(number: u32) -> i32 {
    var places = 1;
    for (var n = number; n > 9u; n /= 10u) {
        places += 1;
    }
    return places;
}

// A number whose digits are 4 points apart.
fn number(at: vec2<i32>, value: u32) -> f32 {
    let places = places_of(value);
    let place = at.x / 4;
    if value == 0u || at.x < 0 || place >= places {
        return 0.0;
    }
    var n = value;
    for (var i = place + 1; i < places; i++) {
        n /= 10u;
    }
    return digit(n % 10u, vec2(at.x - place * 4, at.y));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let icon = icons[u32(in.world_position.z + 0.5)];
    let p = in.world_position.xy;
    let shape = (icon.look >> 8u) & 15u;
    let flags = (icon.look >> 12u) & 255u;
    let share = f32(icon.look >> 24u) / 255.0;
    let owner = unpack4x8unorm(icon.color).rgb;
    let color = owner * owner;
    let bright = mix(color, vec3(1.0), 0.25);
    let h = icon.size * 0.5;
    var out = vec4(0.0);

    if shape == BAR {
        // As wide as the size says and four pixels high.
        let q = abs(p) - vec2(h, 2.0);
        let cover = 0.5 - max(q.x, q.y);
        out = over(out, vec3(0.005), cover + 1.0);
        let filled = step(p.x, h * (share * 2.0 - 1.0));
        let shade = mix(vec3(0.8, 0.05, 0.02), vec3(0.1, 0.75, 0.08), smoothstep(0.25, 0.65, share));
        out = over(out, mix(vec3(0.03), shade, filled), cover);
        return finish(out);
    }

    if shape == BADGE {
        // As wide as the size says and 17 pixels high: a picture, and to the right of it the number.
        let q = abs(p) - vec2(h, 8.5) + 3.0;
        let d = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - 3.0;
        out = over(out, vec3(0.004), 1.5 - d);
        out = over(out, vec3(0.006) + color * 0.06, 0.5 - d);
        let uv = (p + vec2(h - 8.5, 0.0)) / 14.0 + 0.5;
        let glyph = textureSampleLevel(glyphs, smooth_sampler, uv, i32(icon.look & 255u), 2.0).r;
        if all(uv > vec2(0.0)) && all(uv < vec2(1.0)) {
            out = over(out, color, glyph);
        }
        let at = vec2<i32>(floor((p - vec2(17.0 - h, -5.0)) * 0.5));
        out = over(out, vec3(1.0), number(at, icon.count));
        return finish(out);
    }

    if (flags & BLIP) != 0u {
        // Radar tells no more than that something is there.
        let d = abs(edge(shape, p, h * 0.62));
        out = over(out, vec3(0.0), 2.2 - d);
        out = over(out, bright, 1.2 - d);
        out = over(out, bright, 2.4 - length(p));
        return finish(out);
    }

    if icon.count > 1u {
        // Two more plates behind the first: a pile.
        for (var i = 2; i > 0; i--) {
            let d = edge(shape, p - vec2(1.0, -1.0) * icon.size * 0.145 * f32(i), h);
            out = over(out, vec3(0.004), 1.5 - d);
            out = over(out, color * 0.6, 0.5 - d);
        }
    }
    let d = edge(shape, p, h);
    if (flags & PICKED) != 0u {
        out = over(out, vec3(0.06, 1.0, 0.14), 4.0 - d);
    }
    out = over(out, vec3(0.004), 1.6 - d);
    out = over(out, bright, 0.5 - d);
    var plate = mix(vec3(0.008, 0.010, 0.014), color * 0.55, 0.75) * mix(1.35, 0.8, (p.y + h) / (2.0 * h));
    if (flags & UNFINISHED) != 0u {
        plate = vec3(0.10);
    }
    out = over(out, plate, 0.5 - (d + 1.6));
    let uv = p / (icon.size * 0.74) + 0.5;
    let glyph = textureSampleLevel(glyphs, smooth_sampler, uv, i32(icon.look & 255u), max(log2(64.0 / icon.size), 0.0)).r;
    if all(uv > vec2(0.0)) && all(uv < vec2(1.0)) {
        out = over(out, vec3(0.94, 0.96, 1.0), glyph);
    }
    if (flags & FIRES) != 0u {
        let r = max(2.5, icon.size * 0.12);
        let dot_ = length(p - vec2(0.7, -0.7) * h) - r;
        out = over(out, vec3(0.004), 1.5 - dot_);
        out = over(out, vec3(1.0, 0.05, 0.02), 0.5 - dot_);
    }
    if icon.count > 1u {
        // The number on a dark sign under the plate.
        let wide = f32(places_of(icon.count) + 1) * 8.0 + 2.0;
        let q = p - vec2(-wide * 0.5, h * 0.62);
        if all(q > vec2(0.0)) && q.x < wide && q.y < 14.0 {
            out = over(out, vec3(0.004), 0.9);
            let at = vec2<i32>(floor(q * 0.5)) - vec2(1, 1);
            out = over(out, vec3(1.0), digit(10u, at) + number(at - vec2(4, 0), icon.count));
        }
    }
    return finish(out);
}
