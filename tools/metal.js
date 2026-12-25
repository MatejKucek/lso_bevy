// Scratches, chips, rust and grime of painted metal on nothing, so that they go on any colour; repeats on all sides.
// Needs ffmpeg. node tools/metal.js FILE SIDE KIND makes, in assets/hud,
//   metal.png 1024 chips (olive paint), scratches.png 512 (buttons), steel.png 1024 steel, brass.png 1024 brass
const { execFileSync } = require('child_process');
const [, , file, side, kind] = process.argv;
const bare = {
  steel: { light: [222, 230, 236], dark: [8, 10, 13], scratch: [232, 238, 242], stain: [92, 58, 36], stained: 0.2, brushed: 0.42 },
  brass: { light: [255, 226, 130], dark: [24, 18, 2], scratch: [255, 240, 180], stain: [48, 36, 10], stained: 0.22, brushed: 0.09 },
}[kind];
const N = +side, chips = kind === 'chips', share = N / 1024;

let seed = 20261226;
const R = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const between = (a, b) => a + R() * (b - a);
const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));

// Smooth noise with this many cells across 1024 pixels.
const noise = (across, down = across) => {
  const w = Math.max(2, Math.round(across * share)), h = Math.max(2, Math.round(down * share));
  const g = Float32Array.from({ length: w * h }, R);
  const at = (i, j) => g[(((j % h) + h) % h) * w + (((i % w) + w) % w)];
  return (x, y) => {
    const u = (x / N) * w, v = (y / N) * h, i = Math.floor(u), j = Math.floor(v);
    let a = u - i, b = v - j;
    a = a * a * (3 - 2 * a);
    b = b * b * (3 - 2 * b);
    return (at(i, j) * (1 - a) + at(i + 1, j) * a) * (1 - b) + (at(i, j + 1) * (1 - a) + at(i + 1, j + 1) * a) * b;
  };
};
const sum = (...parts) => (x, y) => parts.reduce((t, [n, weight]) => t + n(x, y) * weight, 0);

const C = new Float32Array(N * N * 4); // premultiplied
const over = (x, y, [r, g, b], a) => {
  const k = ((((y % N) + N) % N) * N + (((x % N) + N) % N)) * 4, q = 1 - a;
  C[k] = C[k] * q + r * a;
  C[k + 1] = C[k + 1] * q + g * a;
  C[k + 2] = C[k + 2] * q + b * a;
  C[k + 3] = C[k + 3] * q + a;
};
const everywhere = (f) => { for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) f(x, y); };

const grime = sum([noise(4), 0.35], [noise(9), 0.3], [noise(21), 0.2], [noise(47), 0.15]);
const worn = sum([noise(5), 0.45], [noise(12), 0.3], [noise(33), 0.25]);
const ragged = sum([noise(70), 0.4], [noise(160), 0.35], [noise(380), 0.25]);
const damp = sum([noise(6), 0.5], [noise(17), 0.3], [noise(55), 0.2]);
const grain = noise(1024), brush = bare ? sum([noise(7, 1024), 0.6], [noise(40, 700), 0.4]) : noise(24, 512), blotch = sum([noise(120), 0.5], [noise(300), 0.5]);

// Paint: lighter and darker patches with a fine grain.
everywhere((x, y) => {
  const m = (grime(x, y) - 0.5) * 0.75 + (grain(x, y) - 0.5) * 0.13 + (brush(x, y) - 0.5) * (bare ? bare.brushed : 0.05);
  if (m > 0) over(x, y, bare ? bare.light : [185, 190, 150], Math.min(0.28, m * 0.5));
  else over(x, y, bare ? bare.dark : [6, 8, 3], Math.min(0.5, -m * 1.3));
});

const rusty = (x, y) => {
  const t = blotch(x, y);
  if (bare) return bare.stain.map((c) => c * (0.6 + 0.8 * t));
  return [70 + 85 * t, 34 + 44 * t, 14 + 20 * t];
};
const chipped = (x, y) => ragged(x, y) + (worn(x, y) - 0.5) * 0.75;
const BARE = 0.95;

// Rust: stains where it is damp, darker around bare metal.
everywhere((x, y) => {
  const stain = clamp((damp(x, y) + (ragged(x, y) - 0.5) * 0.7 - 0.76) * 4) * (bare ? bare.stained : chips ? 0.42 : 0.25);
  const rim = chips ? clamp((chipped(x, y) - BARE + 0.13) * 9) * 0.75 : 0;
  const a = Math.max(stain, rim) * (0.55 + 0.45 * grain(x, y));
  if (a > 0.01) over(x, y, rusty(x, y), a);
});

// One scratch: the hand is not steady, the pressure comes and goes, and now and then it jumps.
const STEEL = bare ? bare.scratch : [198, 200, 178], DEEP = [9, 10, 5];
const scratch = (x, y, length, width, strength, { angle = R() * 6.283, rust = 0, dark = false } = {}) => {
  const hit = new Map();
  // However long, it turns by no more than this.
  const drift = (between(-0.35, 0.35) * R()) / (length * 2), shake = between(0.01, 0.05);
  const start = between(0.02, 0.35), end = between(0.1, 0.7);
  let press = between(0.5, 1), aim = press, gap = 0;
  const steps = Math.ceil(length * 2);
  for (let i = 0; i < steps; i++) {
    const t = i / steps;
    angle += drift + (R() - 0.5) * shake;
    if (R() < 0.004) angle += between(-0.3, 0.3);
    if (R() < 0.05) aim = between(0.1, 1);
    if (R() < 0.012) gap = Math.floor(between(2, 14));
    press += (aim - press) * 0.12;
    x += Math.cos(angle) * 0.5;
    y += Math.sin(angle) * 0.5;
    if (gap-- > 0) continue;
    const force = press * clamp(t / start) * clamp((1 - t) / end) * between(0.75, 1);
    const wide = width * (0.45 + 0.75 * force);
    for (let j = -3; j <= 3; j++) for (let k = -3; k <= 3; k++) {
      const X = Math.floor(x) + k, Y = Math.floor(y) + j;
      const v = clamp(wide / 2 + 0.55 - Math.hypot(X + 0.5 - x, Y + 0.5 - y)) * force;
      const key = (Y + 8192) * 65536 + X + 8192;
      if (v > (hit.get(key) || 0)) hit.set(key, v);
    }
  }
  const each = (f) => hit.forEach((v, key) => f((key % 65536) - 8192, Math.floor(key / 65536) - 8192, v));
  if (rust) each((X, Y, v) => {
    for (const [i, j] of [[0, 0], [1, 0], [-1, 0], [0, 1], [0, 2]]) {
      over(X + i, Y + j, rusty((X + N * 9) % N, (Y + N * 9) % N), v * rust * 0.35 * grain((X + N * 9) % N, (Y + N * 9) % N));
    }
  });
  if (!dark) each((X, Y, v) => over(X, Y + 1, DEEP, v * strength * 0.6));
  each((X, Y, v) => over(X, Y, dark ? DEEP : STEEL, v * strength));
};
const often = (n, f) => { for (let i = 0; i < n * share * share; i++) f(between(0, N), between(0, N)); };

// Hairlines and nicks lie where the metal is worn, most of them short.
often(3600, (x, y) => {
  if (worn(x, y) < between(0.38, 0.62)) return;
  scratch(x, y, 4 + 90 * R() ** 3, between(0.3, 0.9), between(0.15, 0.55), { dark: R() < 0.25 });
});
// Something rough rubbed along here: a bundle, but no two alike.
often(16, (x, y) => {
  const angle = R() * 6.283, spread = between(10, 34);
  for (let i = between(5, 16); i > 0; i--) {
    scratch(x + between(-1, 1) * spread, y + between(-1, 1) * spread, 6 + 75 * R() ** 2, between(0.3, 1), between(0.15, 0.5), {
      angle: angle + between(-0.45, 0.45) + (R() < 0.15 ? between(-1.5, 1.5) : 0),
    });
  }
});
// Single ones that somebody remembers.
often(kind ? 60 : 44, (x, y) => scratch(x, y, 30 + 300 * R() ** 2, between(0.5, 1.4), between(0.3, 0.75), { rust: R() < 0.4 ? 1 : 0 }));
if (chips) often(9, (x, y) => scratch(x, y, between(25, 130), between(1.6, 2.6), 0.75, { rust: 1 }));

// Paint has come off down to the metal.
if (chips) everywhere((x, y) => {
  const v = chipped(x, y);
  if (v > BARE - 0.03) over(x, y, [18, 13, 7], clamp((v - BARE + 0.03) / 0.025) * 0.5);
  if (v <= BARE) return;
  const g = grain(y, x) * 45, t = clamp((blotch(x, y) - 0.45) * 5);
  const steel = [122 + g, 122 + g, 106 + g].map((c, i) => c * (1 - t) + rusty(x, y)[i] * t);
  over(x, y, steel, clamp((v - BARE) / 0.02) * 0.6);
});

const out = Buffer.alloc(N * N * 4);
for (let i = 0; i < N * N; i++) {
  const a = C[i * 4 + 3];
  for (let k = 0; k < 3; k++) out[i * 4 + k] = a ? Math.min(255, C[i * 4 + k] / a) : 0;
  out[i * 4 + 3] = Math.min(255, a * 255);
}
const to = ['-loglevel', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgba', '-s', `${N}x${N}`, '-i', '-', '-frames:v', '1', file];
execFileSync('ffmpeg', to, { input: out, maxBuffer: 1e9 });
