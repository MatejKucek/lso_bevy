// Writes for each copy of a model where it stands, as the hardware that follows rays wants it (`render/rays/scene.rs`).
// A copy stands exactly where `mass.wesl` draws it.

import super::mass::{Copy, ANIMATED, STRETCHED, CUTOUT};

struct Solid {
    // where the addresses of its shapes begin
    shapes: u32,
    vertices: u32,
    points: u32,
    paint: u32,
    // first corner of its triangles
    first: u32,
    // as `Batch::kind`, and in the highest bit whether rays see it
    kind: u32,
    picture: u32,
    high: f32,
}

struct Thing {
    rows: array<vec4<f32>, 3>,
    kind_and_mask: u32,
    flags: u32,
    shape: vec2<u32>,
}

struct Work {
    land: u32,
    copies: u32,
    stretches: u32,
    seconds: f32,
}

@group(0) @binding(0) var<storage, read> copies: array<Copy>;
// The first copy of each stretch, and its kind; in the highest bit whether it stands still in the wind.
@group(0) @binding(1) var<storage, read> stretches: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read> solids: array<Solid>;
@group(0) @binding(3) var<storage, read> shapes: array<vec2<u32>>;
@group(0) @binding(4) var<storage, read_write> things: array<Thing>;
@group(0) @binding(5) var<uniform> work: Work;

fn kind_of(copy: u32) -> u32 {
    var low = 0u;
    var high = work.stretches;
    while high - low > 1u {
        let middle = (low + high) / 2u;
        if stretches[middle].x <= copy {
            low = middle;
        } else {
            high = middle;
        }
    }
    return stretches[low].y;
}

@compute @workgroup_size(64)
fn place(@builtin(global_invocation_id) id: vec3<u32>) {
    let number = id.x;
    if number >= work.copies {
        return;
    }
    let found = kind_of(number);
    let kind = found & 0x7fffffffu;
    let still = (found >> 31u) == 1u;
    let solid = solids[kind];
    var thing: Thing;
    if (solid.kind >> 31u) == 0u {
        // Without a shape it is not there.
        things[work.land + number] = thing;
        return;
    }
    let copy = copies[number];
    var frame = 0u;
    if (solid.kind & ANIMATED) != 0u {
        // The nearer of the two frames between which it is drawn.
        let share = f32(copy.mix_and_size & 0xffffu) / 65535.0;
        frame = select(copy.frames & 0xffffu, copy.frames >> 16u, share > 0.5);
    }
    let size = f32(copy.mix_and_size >> 16u) / 256.0;
    let ahead = vec3(cos(copy.yaw), 0.0, sin(copy.yaw));
    let lean = unpack2x16snorm(copy.up);
    let y_axis = vec3(lean.x, sqrt(max(1.0 - dot(lean, lean), 0.0)), lean.y);
    let x_axis = normalize(ahead - y_axis * dot(ahead, y_axis));
    let z_axis = cross(x_axis, y_axis);
    var sizes = vec3(size);
    if (solid.kind & STRETCHED) != 0u {
        let wide = unpack2x16float(copy.frames);
        sizes = vec3(wide.x, size, wide.y);
    }
    let x = x_axis * sizes.x;
    var y = y_axis * sizes.y;
    let z = z_axis * sizes.z;
    if (solid.kind & CUTOUT) != 0u && !still {
        // Trees sway. A shape can only lean as a whole, so far that its top is in the right place.
        let phase = dot(copy.position.xz, vec2(0.071, 0.053));
        let much = solid.high * solid.high * size * size * 0.0009
            * (sin(work.seconds * 1.7 + phase) + 0.35 * sin(work.seconds * 3.9 + phase * 1.3));
        y += vec3(0.94, 0.0, 0.34) * (much / max(solid.high, 0.1));
    }
    let p = copy.position;
    thing.rows[0] = vec4(x.x, y.x, z.x, p.x);
    thing.rows[1] = vec4(x.y, y.y, z.y, p.y);
    thing.rows[2] = vec4(x.z, y.z, z.z, p.z);
    thing.kind_and_mask = kind | 0xff000000u;
    thing.shape = shapes[solid.shapes + frame];
    things[work.land + number] = thing;
}
