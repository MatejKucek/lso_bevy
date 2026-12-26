// Everything that is paved: roads, runways, taxiways and stands, and the paint on them. `render/paving.rs` makes the
// shapes and the grid that tells which of them are near, `render/grain.rs` the pictures.

import super::air::{air, noise, SNOW};

@group(constants::MATERIAL_BIND_GROUP) @binding(121) var<storage, read> shapes: array<vec4<f32>>;
@group(constants::MATERIAL_BIND_GROUP) @binding(122) var<storage, read> cells: array<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(123) var grains: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(124) var grained: sampler;

const ROAD: u32 = 0u;
const RUNWAY: u32 = 1u;
const TAXIWAY: u32 = 2u;
const STAND: u32 = 3u;
const LINE: u32 = 4u;
const ARC: u32 = 5u;

const ASPHALT: i32 = 0;
const CONCRETE: i32 = 1;
const WEAR: i32 = 2;
const DIGITS: i32 = 3;

const FAR: f32 = 1000.0;
const WHITE: vec3<f32> = vec3(0.56, 0.56, 0.53);
const YELLOW: vec3<f32> = vec3(0.58, 0.36, 0.035);

struct Paving {
    color: vec3<f32>,
    // How much of the ground it hides, and how much dust and gravel lies beside it.
    cover: f32,
    dust: f32,
    // Of the surface, along x and z.
    slope: vec2<f32>,
    rough: f32,
    // How thick snow lies on it when it snows.
    snow: f32,
}

// The pixel: its place, how that changes to the next pixels, and about how many metres it covers.
struct Spot {
    p: vec2<f32>,
    dx: vec2<f32>,
    dy: vec2<f32>,
    size: f32,
}

fn grain(s: Spot, side: f32, layer: i32) -> vec4<f32> {
    return textureSampleGrad(grains, grained, s.p / side, layer, s.dx / side, s.dy / side);
}

// The grain in two sizes, so that nobody sees it repeat.
fn surface(s: Spot, side: f32, layer: i32) -> vec4<f32> {
    let k = 1.0 / (side * 3.7);
    let wide = textureSampleGrad(grains, grained, s.p.yx * k + 0.37, layer, s.dx.yx * k, s.dy.yx * k);
    return mix(grain(s, side, layer), wide, vec4(0.4, 0.0, 0.0, 0.3));
}

// How much of the pixel a line covers whose middle is `far` away.
fn stroke(far: f32, half: f32, size: f32) -> f32 {
    return clamp((half - abs(far)) / size + 0.5, 0.0, 1.0) * min(1.0, 2.0 * half / size);
}

fn within(x: f32, lo: f32, hi: f32, size: f32) -> f32 {
    return stroke(x - (lo + hi) * 0.5, (hi - lo) * 0.5, size);
}

fn dashes(x: f32, period: f32, length: f32, size: f32) -> f32 {
    let far = (fract(x / period) - 0.5) * period;
    // From far away single dashes are lost, and what stays is a paler line.
    return mix(within(far, -length * 0.5, length * 0.5, size), length / period, smoothstep(0.3, 0.7, size / period));
}

fn cross2(a: vec2<f32>, b: vec2<f32>) -> f32 {
    return a.x * b.y - a.y * b.x;
}

// Distance to the edge of a rectangle, below 0 inside, and the way out.
fn box(q: vec2<f32>, half: vec2<f32>) -> vec3<f32> {
    let w = abs(q) - half;
    let to = select(vec2(-1.0), vec2(1.0), q >= vec2(0.0));
    if max(w.x, w.y) <= 0.0 {
        return select(vec3(w.y, 0.0, to.y), vec3(w.x, to.x, 0.0), w.x > w.y);
    }
    let out = max(w, vec2(0.0));
    let far = length(out);
    // Around a corner there is no edge that could meet another one.
    let beside = 1.0 - smoothstep(0.0, 0.4, min(out.x, out.y));
    return vec3(far, out / max(far, 1e-5) * to * beside);
}

// Two shapes together, with a round corner of this radius between them where their edges meet at an angle.
fn joined(a: vec3<f32>, b: vec3<f32>, radius: f32) -> vec3<f32> {
    let nearer = select(b, a, a.x < b.x);
    let r = radius * abs(cross2(a.yz, b.yz));
    if r < 0.01 || max(a.x, b.x) >= r {
        return nearer;
    }
    let u = max(vec2(r - a.x, r - b.x), vec2(0.0));
    return vec3(max(r, nearer.x) - length(u), nearer.yz);
}

// A digit in a box that is 0.6 wide and 1 high, y upwards; `scale` is the height in metres.
fn digit(n: i32, q: vec2<f32>, size: f32, scale: f32) -> f32 {
    let uv = vec2((q.x - 0.3) * 0.8 + 0.5, 0.5 - (q.y - 0.5) * 0.8);
    if any(uv < vec2(0.02)) || any(uv > vec2(0.98)) {
        return 0.0;
    }
    let at = (vec2(f32(n % 4), f32(n / 4)) + uv) * 0.25;
    let step = 0.2 * size / scale;
    return textureSampleGrad(grains, grained, at, DIGITS, vec2(step, 0.0), vec2(0.0, step)).r;
}

// Two digits side by side around the middle of q.x.
fn number(n: i32, q: vec2<f32>, size: f32, scale: f32) -> f32 {
    if abs(q.x) > 0.9 || abs(q.y - 0.5) > 0.7 {
        return 0.0;
    }
    return max(digit(n / 10, q + vec2(0.75, 0.0), size, scale), digit(n % 10, q - vec2(0.15, 0.0), size, scale));
}

// Joints of concrete: how much of one is in the pixel, and a number for the slab.
fn slabs(q: vec2<f32>, side: f32, size: f32) -> vec2<f32> {
    let c = q / side;
    let far = abs(fract(c + 0.5) - 0.5) * side;
    let joint = max(stroke(far.x, 0.05, size), stroke(far.y, 0.05, size));
    let i = floor(c);
    return vec2(joint, fract(sin(dot(i, vec2(12.9898, 78.233))) * 43758.547));
}

// Eight places around a pixel, to see whether snow lies beside it.
const AROUND: array<vec2<f32>, 8> = array(
    vec2(1.0, 0.0), vec2(0.7, 0.7), vec2(0.0, 1.0), vec2(-0.7, 0.7),
    vec2(-1.0, 0.0), vec2(-0.7, -0.7), vec2(0.0, -1.0), vec2(0.7, -0.7),
);

// Snow in a lane: wheels keep two tracks clear, slush stays between them. `u` is the way of the road.
fn lane_snow(p: vec2<f32>, u: vec2<f32>, across: f32) -> f32 {
    // The same for all pieces of a straight road, whichever way each of them leads.
    let way = select(-u, u, u.x + u.y * 0.001 > 0.0);
    let along = dot(p, way);
    let off = abs(across) - 4.7;
    let sway = (noise(vec2(along / 17.0, 3.5)) - 0.5) * 0.5;
    let fray = (noise(vec2(along / 2.3, across * 2.0)) - 0.5) * 0.45;
    let track = abs(abs(off + sway) - 1.45) + fray;
    let slush = mix(0.75, 0.30, smoothstep(2.6, 1.2, abs(off))) + 0.2 * (noise(p / 2.7) - 0.5);
    return slush * smoothstep(0.55, 1.15, track);
}

// Snow where they have driven in all directions.
fn scuffed(p: vec2<f32>) -> f32 {
    let q = vec2(p.x * 0.8 - p.y * 0.6, p.x * 0.6 + p.y * 0.8);
    return 0.35 * smoothstep(0.45, 0.75, noise(q / 3.7) * 0.5 + noise(p / 1.9) * 0.3 + noise(q * 1.7) * 0.2);
}

fn paving(s: Spot, deck: f32) -> Paving {
    var out: Paving;
    out.rough = 0.95;
    let q = (s.p - vec2(bitcast<f32>(cells[3]), bitcast<f32>(cells[4]))) / bitcast<f32>(cells[2]);
    if any(q < vec2(0.0)) || any(q >= vec2(f32(cells[0]), f32(cells[1])) * 16.0) {
        return out;
    }
    let c = vec2<u32>(q);
    let block = cells[8u + c.y / 16u * cells[0] + c.x / 16u];
    if block == 0u {
        return out;
    }
    let list = cells[block + c.y % 16u * 16u + c.x % 16u];
    let count = list & 0xffu;
    if count == 0u {
        return out;
    }
    let size = max(s.size, 0.004);

    var road = vec3(FAR, 0.0, 0.0);
    var apron = vec3(FAR, 0.0, 0.0);
    var strip = FAR;
    // The road that is nearest: along, across, length and distance; how it ends, and the dashes before it.
    var on = vec4(0.0, 0.0, 0.0, FAR);
    var ends = vec2(0.0);
    var phase = 0.0;
    var lane = vec2(0.0);
    var lane_half = vec2(0.0);
    var slab = vec2(0.0);
    var slab_far = FAR;
    var stand = 0.0;
    var spots = 0.0;
    var white = 0.0;
    var yellow = 0.0;
    let snowy = air(SNOW) > 0.0;
    // Snow that is left where somebody drives, and how much of a crossing this is.
    var driven = 1.0;
    // The same behind the end of a road, which is only seen on the outer side of a bend.
    var rounded = 1.0;
    var beside_road = false;
    var hub = 0.0;
    // Which of the places around are paved, too, one bit for each.
    var beside = 0u;
    let reach = 1.7 + (noise(s.p * 0.9) - 0.5) * 1.6 + (noise(s.p * 3.3) - 0.5) * 0.9;
    for (var i = 0u; i < count; i++) {
        let k = cells[(list >> 8u) + i] * 3u;
        let a = shapes[k];
        let b = shapes[k + 1u];
        switch u32(b.x) {
            case ROAD: {
                let way = a.zw - a.xy;
                let long = length(way);
                let u = way / long;
                let r = s.p - a.xy;
                let along = dot(r, u);
                let across = dot(r, vec2(-u.y, u.x));
                let to = r - u * clamp(along, 0.0, long);
                let far = length(to);
                // Only beside a road, not behind its end, is the corner to another one round.
                let beside = smoothstep(0.0, 3.0, min(along, long - along));
                road = joined(road, vec3(far - b.y, to / max(far, 1e-4) * beside), 9.0);
                if snowy && far < 10.0 {
                    let left = vec2(along, long - along);
                    // Tracks of a road that leads into another one fade there.
                    let waits = b.zw > vec2(0.0);
                    let fade = select(vec2(1.0), smoothstep(vec2(0.0), vec2(7.0), left), waits);
                    let lane = mix(1.0, lane_snow(s.p, u, far), fade.x * fade.y);
                    if min(left.x, left.y) >= 0.0 {
                        driven = min(driven, lane);
                        beside_road = true;
                    } else {
                        rounded = min(rounded, lane);
                    }
                }
                if snowy {
                    let near = 1.0 - smoothstep(b.zw * 0.6, b.zw + 5.0, vec2(length(r), distance(s.p, a.zw)));
                    hub = max(hub, max(select(0.0, near.x, b.z > 0.0), select(0.0, near.y, b.w > 0.0)));
                }
                if far < on.w {
                    on = vec4(along, across, long, far);
                    ends = b.zw;
                    phase = shapes[k + 2u].x;
                }
            }
            case RUNWAY, TAXIWAY, STAND: {
                let r = s.p - a.xy;
                let q = vec2(dot(r, a.zw), dot(r, vec2(-a.w, a.z)));
                let far = box(q, b.yz);
                let out = far.y * a.zw + far.z * vec2(-a.w, a.z);
                // Only outside of both is a corner; inside, the distance has to stay that to the edge.
                apron = joined(apron, vec3(far.x, out), 7.0 * smoothstep(-0.3, 0.3, max(apron.x, far.x)));
                if snowy && far.x < 2.0 && beside != 0xffu {
                    let u = vec2(a.z, a.w) * reach;
                    for (var j = 0u; j < 8u; j++) {
                        let o = AROUND[j];
                        let at = q + vec2(dot(o, u), dot(o, vec2(-u.y, u.x)));
                        beside |= select(0u, 1u << j, all(abs(at) < b.yz));
                    }
                }
                let c = shapes[k + 2u];
                if far.x < slab_far {
                    slab_far = far.x;
                    let r = s.p - c.xy;
                    slab = vec2(dot(r, c.zw), dot(r, vec2(-c.w, c.z)));
                }
                if u32(b.x) == RUNWAY && far.x < strip {
                    strip = far.x;
                    lane = q;
                    lane_half = b.yz;
                    stand = b.w;
                } else if u32(b.x) == STAND && far.x < 0.0 {
                    // Its number stands beside the line, to be read by who rolls in.
                    let n = vec2(-4.3 - q.y, 5.4 - q.x);
                    white = max(white, number(i32(b.w), n / 2.4, size, 2.4));
                    // Eyes to tie aircraft to, and what drips out of them.
                    let eye = length(abs(q) - vec2(4.6, 4.6));
                    spots = max(spots, stroke(eye, 0.16, size));
                    let oil = noise(q * 1.3 + a.xy) * noise(q * 3.1 + a.yx);
                    spots = max(spots, smoothstep(5.5, 0.5, length(q * vec2(0.8, 1.4))) * smoothstep(0.22, 0.5, oil) * 0.6);
                }
            }
            case LINE: {
                let way = a.zw - a.xy;
                let long = length(way);
                let u = way / long;
                let r = s.p - a.xy;
                let along = dot(r, u);
                var much = stroke(dot(r, vec2(-u.y, u.x)), b.y, size) * within(along, 0.0, long, size);
                if b.w > 0.0 {
                    much *= dashes(along, b.w * 2.0, b.w, size);
                }
                if b.z > 0.5 { yellow = max(yellow, much); } else { white = max(white, much); }
            }
            case ARC: {
                let r = s.p - a.xy;
                let far = length(r);
                let much = stroke(far - b.w, b.y, size) * step(shapes[k + 2u].x, dot(r, a.zw) / max(far, 1e-4));
                if b.z > 0.5 { yellow = max(yellow, much); } else { white = max(white, much); }
            }
            default: {}
        }
    }
    let edge = min(road.x, apron.x);
    if edge > 9.0 && deck < 0.5 {
        return out;
    }

    let wide = noise(s.p / 23.0);
    let ragged = (noise(s.p * 0.9) - 0.5) * 0.9 + (noise(s.p * 3.3) - 0.5) * 0.35;
    // A road that ends in the land crumbles there.
    let loose = max(
        select(0.0, smoothstep(7.0, -6.0, on.x), ends.x < 0.0),
        select(0.0, smoothstep(7.0, -6.0, on.z - on.x), ends.y < 0.0),
    );
    let road_edge = road.x + max(ragged, 0.0) * 0.55 + loose * (3.0 + ragged * 6.0);
    let on_road = max(clamp(0.5 - road_edge / max(size, 0.10), 0.0, 1.0), step(0.5, deck));
    let on_apron = clamp(0.5 - (apron.x + max(ragged, 0.0) * 0.12) / max(size, 0.06), 0.0, 1.0);
    let on_strip = clamp(0.5 - strip / max(size, 0.03), 0.0, 1.0);
    out.cover = max(on_road, on_apron);
    let blown = noise(s.p / 3.1) * 1.8 + noise(s.p * 1.7) * 0.8;
    out.dust = max(
        smoothstep(4.6, 0.6, road.x + blown),
        smoothstep(2.6, 0.1, apron.x + blown),
    );
    if out.cover <= 0.0 {
        return out;
    }

    let wear = grain(s, 32.0, WEAR);
    let old = noise(s.p / 61.0 + 11.0);
    var color = vec3(0.0);
    var slope = vec2(0.0);
    var rough = 0.9;
    // Paint that has been driven over lets the ground through.
    var paint_wear = 0.0;
    var snow = 0.0;
    // The plough leaves a bank along the edges, but not where one paved place leads into another.
    let bank = smoothstep(0.0, 3.0, f32(8u - countOneBits(beside)));

    if on_apron < 1.0 || on_strip > 0.0 {
        let tar = surface(s, 5.0, ASPHALT);
        slope = tar.yz * 2.0 - 1.0;
        rough = tar.w;
        color = vec3(0.128, 0.127, 0.128) * tar.x * (0.80 + 0.4 * wide) * mix(0.92, 1.22, wear.z);
        paint_wear = smoothstep(0.35, 0.62, tar.x) * 0.45 + smoothstep(0.5, 0.75, wear.z) * 0.25;
    }
    if on_road > 0.0 && on_strip <= 0.0 {
        // In a crossing traffic goes every way, so there are no tracks.
        let before = select(FAR, on.x - ends.x, ends.x > 0.0);
        let behind = select(FAR, on.z - on.x - ends.y, ends.y > 0.0);
        let open = min(before, behind);
        let tracks = smoothstep(-4.0, 6.0, open) * (1.0 - loose);
        let in_lane = abs(on.y) - 4.7;
        let wheels = exp(-pow((abs(in_lane) - 1.25) / 0.55, 2.0)) * tracks;
        let drips = exp(-pow(in_lane / 0.6, 2.0)) * tracks * (0.6 + 0.6 * noise(vec2(on.x / 7.0, on.y)));
        color *= 1.0 + 0.24 * wheels - 0.20 * drips;
        rough -= 0.14 * wheels;
        // Here and there a piece was laid anew, with tar around it.
        let run = (on.x + phase) / 17.0;
        let turn = fract(sin(floor(run) * 91.7 + floor(on.y / 10.0) * 37.3 + floor(phase)) * 4375.85);
        if turn > 0.80 && tracks > 0.5 && min(on.x, on.z - on.x) > 16.0 {
            let half = vec2(1.6 + (turn - 0.8) * 24.0, 1.5 + fract(turn * 57.0) * 2.0);
            let far = box(vec2((fract(run) - 0.5) * 17.0, in_lane), half).x;
            let inside = clamp(0.5 - far / size, 0.0, 1.0);
            color *= mix(1.0, 0.76 + 0.2 * fract(turn * 131.0), inside);
            color = mix(color, vec3(0.017), stroke(far + 0.06, 0.07, size) * 0.8);
        }
        // The seam between the two lanes, and joints across.
        color = mix(color, vec3(0.018), stroke(on.y - 0.5 - (noise(vec2(on.x * 0.4, 3.0)) - 0.5) * 0.12, 0.035, size) * 0.7 * tracks);
        color = mix(color, vec3(0.018), stroke((fract((on.x + phase) / 43.0) - 0.5) * 43.0 + (noise(vec2(on.y * 0.7, floor((on.x + phase) / 43.0))) - 0.5) * 0.5, 0.04, size) * 0.6 * tracks);
        // Broken along the edges, where nobody drives.
        let brittle = smoothstep(-4.5, -0.5, road.x) * 0.6 + 0.4 * smoothstep(0.35, 0.7, old);
        color *= 1.0 - 0.75 * wear.x * brittle - 0.45 * wear.y * brittle;
        color *= 1.0 - 0.30 * wear.w * tracks;
        // Dust that the wheels leave aside.
        let dusty = smoothstep(-2.4, 0.0, road.x + ragged * 1.1) * 0.55 + loose * 0.8;
        color = mix(color, vec3(0.150, 0.122, 0.088) * (0.8 + 0.4 * wide), clamp(dusty, 0.0, 0.85) * (1.0 - step(0.5, deck) * 0.7));

        let lined = (1.0 - loose) * select(1.0, 0.0, (ends.x < 0.0 && on.x < 1.5) || (ends.y < 0.0 && on.z - on.x < 1.5));
        white = max(white, stroke(road.x + 0.95, 0.13, size) * lined);
        let still = step(open, 22.0);
        let free = within(open, 0.6, 2.0 * FAR, size) * lined;
        white = max(white, stroke(on.y, 0.14, size) * free * mix(dashes(on.x + phase, 12.0, 5.0, size), 1.0, still));
        // Whoever comes to a crossing waits on the right side.
        white = max(white, within(before, -0.4, 0.4, size) * within(-on.y, 0.5, 8.7, size) * step(0.5, ends.x));
        white = max(white, within(behind, -0.4, 0.4, size) * within(on.y, 0.5, 8.7, size) * step(0.5, ends.y));
        paint_wear += 0.35 * wheels + 0.3 * wear.x;
        if snowy {
            let banks = smoothstep(-1.9, -0.7, road.x + ragged * 0.8);
            snow = max(min(select(rounded, driven, beside_road), mix(1.0, scuffed(s.p), hub)), max(loose, banks));
        }
    }
    if on_apron > 0.0 && on_strip < 1.0 {
        let stone = surface(s, 7.0, CONCRETE);
        let joint = slabs(slab, 5.0, size);
        // Every slab was cast on another day, and some had to be replaced.
        let day = 0.90 + 0.20 * joint.y + 0.16 * step(0.93, joint.y);
        var pale = vec3(0.300, 0.290, 0.266) * stone.x * day * mix(0.80, 1.16, wear.z) * (0.86 + 0.28 * wide);
        let cracked = step(0.62, joint.y) * 0.8;
        pale *= 1.0 - 0.6 * wear.x * cracked;
        pale *= 1.0 - 0.30 * wear.w;
        // Dirt gathers in the joints and spreads from them.
        let c = abs(fract(slab / 5.0 + 0.5) - 0.5) * 5.0;
        pale *= 1.0 - 0.22 * exp(-min(c.x, c.y) * 3.0) * (0.4 + wide);
        pale = mix(pale, vec3(0.030, 0.029, 0.027), joint.x * 0.85);
        pale = mix(pale, vec3(0.028, 0.026, 0.024), spots * 0.8);
        // Rubber and dirt under those who roll along the yellow line.
        pale *= 1.0 - 0.10 * smoothstep(0.4, 0.8, noise(slab * vec2(0.05, 0.9)));
        pale = mix(pale, vec3(0.150, 0.122, 0.088), smoothstep(-1.3, 0.0, apron.x + ragged) * 0.5);
        let much = on_apron * (1.0 - on_strip);
        color = mix(color, pale, much);
        slope = mix(slope, (stone.yz * 2.0 - 1.0) * 0.7, much);
        rough = mix(rough, stone.w - 0.2 * spots, much);
        paint_wear = mix(paint_wear, 0.12 + 0.35 * smoothstep(0.45, 0.75, wear.z) + 0.3 * wear.x, much);
        if snowy {
            // Swept, but for thin streaks that the plough has left.
            let left = noise(slab * vec2(0.07, 1.1)) * 0.6 + noise(s.p * 0.8) * 0.4;
            let swept = 0.12 * smoothstep(0.62, 0.82, left);
            snow = mix(snow, max(swept, bank), much);
        }
    }
    if on_strip > 0.0 {
        let inner = lane_half.x - abs(lane.x);
        let to = select(-1.0, 1.0, lane.x > 0.0);
        // Seen by somebody who comes in over this end: y to the right.
        let y = lane.y * -to;
        var dark = color * vec3(0.90, 0.92, 0.95);
        // Lanes of the machine that laid it.
        let machine = abs(fract(lane.y / 5.4 + 0.5) - 0.5) * 5.4;
        dark = mix(dark, vec3(0.017), stroke(machine, 0.04, size) * 0.7);
        dark *= 0.94 + 0.12 * noise(vec2(lane.x / 40.0, floor(lane.y / 5.4 + 0.5) * 5.1));
        dark = mix(dark, vec3(0.018), stroke((fract(lane.x / 36.0) - 0.5) * 36.0, 0.05, size) * 0.6);
        dark *= 1.0 - 0.5 * wear.x * smoothstep(0.4, 0.65, old);
        // Tyres leave rubber where they touch down.
        let streak = noise(vec2(lane.x / 15.0, lane.y * 2.3)) * 0.65 + noise(vec2(lane.x / 6.0, lane.y * 6.1)) * 0.35;
        let gear = exp(-pow((abs(lane.y) - 2.7) / 1.9, 2.0)) + 0.35 * exp(-pow(lane.y / 6.0, 2.0));
        let touch = smoothstep(14.0, 36.0, inner) * smoothstep(84.0, 48.0, inner);
        let rubber = clamp(gear * touch * smoothstep(0.22, 0.62, streak) * 1.15, 0.0, 0.9);
        color = mix(color, dark, on_strip);

        let side = lane_half.y;
        var mark = stroke(abs(lane.y) - (side - 1.3), 0.45, size) * step(2.0, inner);
        // Bars at the threshold, the number, the line in the middle, and where to aim at.
        let bar = abs(lane.y) - 7.6;
        mark = max(mark, within(inner, 4.0, 15.0, size) * dashes(bar, 2.6, 1.5, size) * step(abs(bar), 5.2));
        let both = i32(stand);
        let shown = select(both / 100, both % 100, lane.x > 0.0);
        mark = max(mark, number(shown, vec2(y / 7.5, (inner - 19.0) / 7.5), size, 7.5));
        mark = max(mark, stroke(lane.y, 0.4, size) * dashes(lane.x, 17.0, 10.0, size) * step(31.0, inner));
        mark = max(mark, within(inner, 40.0, 52.0, size) * within(abs(lane.y), 4.6, 7.0, size));
        white = mix(white, mark, on_strip);
        yellow *= 1.0 - on_strip;
        let shabby = clamp(paint_wear + 0.2 * wear.x, 0.0, 0.7);
        color = mix(color, WHITE, white * (1.0 - shabby) * on_strip);
        color = mix(color, vec3(0.020, 0.020, 0.021), rubber * on_strip);
        rough = mix(rough, 0.72, rubber * on_strip);
        if snowy {
            let left = noise(vec2(lane.x / 24.0, lane.y * 0.9)) * 0.65 + noise(vec2(lane.x / 5.0, lane.y * 2.7)) * 0.35;
            let swept = 0.08 * smoothstep(0.62, 0.82, left);
            snow = mix(snow, max(swept, bank), on_strip);
        }
        white *= 1.0 - on_strip;
    }
    let whole = 1.0 - clamp(paint_wear, 0.0, 0.75);
    color = mix(color, WHITE, white * whole);
    // Yellow lines on pale concrete have a dark border.
    color = mix(color, YELLOW, yellow * mix(whole, 1.0, 0.3));
    rough = mix(rough, 0.62, max(white, yellow) * whole);
    // What is clear of snow is wet from it.
    out.color = color * (1.0 - 0.48 * air(SNOW) * (1.0 - snow));
    out.snow = snow;
    out.slope = slope * smoothstep(0.35, 0.04, s.size);
    out.rough = rough;
    return out;
}
