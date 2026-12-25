// Buttons with a shape of their own, worked out as a height for every point and lit from above, twice as large as on
// the screen: cockpit keys for whatever is ordered, and riveted hatches of an old aircraft for groups and tabs. A picture
// has four rows: usual, under the mouse, chosen, off; hatches have three columns, each weathered in its own way.
// Needs ffmpeg and the scratches of tools/metal.js.  node tools/buttons.js assets/hud
const { execFileSync } = require('child_process');
const dir = process.argv[2], SCALE = 2;
const run = (args, input) => execFileSync('ffmpeg', ['-loglevel', 'error', '-y', ...args], { input, maxBuffer: 1e9 });
const wear = (name, side) => ({ side, data: run(['-i', `${dir}/${name}.png`, '-f', 'rawvideo', '-pix_fmt', 'rgba', '-']) });
const SCRATCHES = wear('scratches', 512);

const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
const smooth = (a, b, v) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };
const bump = (at, wide, v) => Math.exp(-(((v - at) / wide) ** 2));
const hex = (c) => [c >> 16, (c >> 8) & 255, c & 255];
const mix = (a, b, t) => a.map((c, i) => c * (1 - t) + b[i] * t);
const box = (x, y, w, h, r) => {
  const a = Math.abs(x - w / 2) - w / 2 + r, b = Math.abs(y - h / 2) - h / 2 + r;
  return r - Math.hypot(Math.max(a, 0), Math.max(b, 0)) - Math.min(Math.max(a, b), 0);
};
const chance = (a, b) => { const s = Math.sin(a * 127.1 + b * 311.7) * 43758.5453; return s - Math.floor(s); };
const noise = (x, y) => {
  const i = Math.floor(x), j = Math.floor(y), u = smooth(0, 1, x - i), v = smooth(0, 1, y - j);
  const row = (j) => chance(i, j) * (1 - u) + chance(i + 1, j) * u;
  return row(j) * (1 - v) + row(j + 1) * v;
};

// Points at even distances along a box with round corners.
function around(w, h, inset, r, step) {
  const W = w - 2 * inset, H = h - 2 * inset, arc = (Math.PI * r) / 2;
  const quarter = (x, y, from) => [arc, (t) => [x + r * Math.cos(from + t / r), y + r * Math.sin(from + t / r)]];
  const parts = [
    [W - 2 * r, (t) => [r + t, 0]], quarter(W - r, r, -Math.PI / 2),
    [H - 2 * r, (t) => [W, r + t]], quarter(W - r, H - r, 0),
    [W - 2 * r, (t) => [W - r - t, H]], quarter(r, H - r, Math.PI / 2),
    [H - 2 * r, (t) => [0, H - r - t]], quarter(r, r, Math.PI),
  ];
  const long = parts.reduce((sum, p) => sum + p[0], 0), count = Math.round(long / step);
  return Array.from({ length: count }, (_, n) => {
    let t = ((n + 0.5) * long) / count, k = 0;
    while (t > parts[k][0] && k < parts.length - 1) t -= parts[k++][0];
    return parts[k][1](t).map((v) => v + inset);
  });
}

// A black cap in its frame, hollowed for the finger.
const key = (w, h) => ({
  size: [w, h], columns: 1, bases: [0x202427, 0x343b3f, 0xf0b02a, 0x181b1c], worn: 0.18, shine: 0.3,
  inside: (x, y) => box(x, y, w, h, 5),
  look() {
    return {
      height: (x, y) => {
        const d = box(x, y, w, h, 5), a = (x - w / 2) / (w / 2), b = (y - h / 2) / (h / 2);
        return 0.8 * (1 - smooth(0.6, 2, d)) + 3.4 * smooth(2.4, 5.6, d) + 1.7 * clamp(a * a + b * b, 0, 1.2);
      },
      shade: (x, y) => 1 - 0.85 * bump(2.4, 0.8, box(x, y, w, h, 5)),
      paint: (x, y, color) => color,
    };
  },
});

// A hatch: rivets painted over, a hinge below, a slotted screw on the left and a leaking bolt on the right.
const OLIVE = [0x4a5434, 0x606c46, 0xeeb02c, 0x33392a], SAND = [0xc0a878, 0xd6c092, 0xf2b430, 0x857a62];
const hatch = (w, h, bases, small = 1) => {
  const low = h < 50, r = Math.min(17, h * 0.32), inside = (x, y) => box(x, y, w, h, r), hinge = low ? 0 : w * 0.3;
  const corner = 12 * small, side = low ? 9 : corner, level = low ? h / 2 : corner;
  const screw = [side, level], bolt = [w - side, level], far = (p, x, y) => Math.hypot(x - p[0], y - p[1]);
  const rivets = around(w, h, low ? 5 : 6.2 * small, Math.max(r - 6, 3), low ? 10.5 : 11.5).filter(([x, y]) =>
    far(screw, x, y) > 7 && far(bolt, x, y) > 7 && (low ? Math.min(x, w - x) < 20 : y < h - 8 || Math.abs(x - w / 2) > hinge));
  return {
    size: [w, h], columns: 3, bases, worn: 0.28, shine: 0.12, inside,
    look(column) {
      const seed = w * 7 + h + column * 53, turn = chance(seed, 1) * 3.1, leak = 7.5 + 4.5 * chance(seed, 2);
      const head = 3.5 * small, nut = 3.9 * small, bare = 4.6 * small + 1.4 * chance(seed, 3);
      return {
        height(x, y) {
          let v = 1.9 * smooth(0.4, 3, inside(x, y));
          for (const [a, b] of rivets) {
            const d = Math.hypot(x - a, y - b);
            if (d < 1.9) v += 1.15 * Math.sqrt(1 - (d / 1.95) ** 2);
          }
          let d = far(screw, x, y);
          if (d < head - 0.1) {
            v += 1.1 * Math.sqrt(1 - (d / head) ** 2);
            v -= 1.2 * bump(0, 0.6, (x - screw[0]) * Math.sin(turn) + (y - screw[1]) * Math.cos(turn));
          }
          d = far(bolt, x, y);
          if (d < nut - 0.1) v += 2.3 * Math.sqrt(1 - (d / nut) ** 2) * (0.75 + 0.5 * noise(x * 1.6 + seed, y * 1.6));
          if (Math.abs(x - w / 2) < hinge) v += 1.6 * Math.sqrt(clamp(1 - ((y - h + 3.2) / 2.4) ** 2));
          return v;
        },
        shade(x, y) {
          let s = 1;
          for (const [a, b] of rivets) s *= 1 - 0.3 * bump(2.3, 0.6, Math.hypot(x - a, y - b));
          if (hinge > 0 && Math.abs(x - w / 2) < hinge + 0.6) {
            const link = ((x - w / 2 + hinge) / ((hinge * 2) / 7)) % 1;
            s *= 1 - 0.55 * bump(h - 6, 0.7, y);
            if (y > h - 6) s *= 1 - 0.6 * (bump(0, 0.05, link) + bump(1, 0.05, link));
          }
          return s;
        },
        paint(x, y, color) {
          // Sun and dirt.
          let c = mix(color, color.map((v) => v * 0.8), 0.55 * noise(x / 38 + seed, y / 26));
          let d = far(bolt, x, y);
          const edge = leak + 3 * noise(x / 4 + seed, y / 4);
          c = mix(c, [64, 40, 24], 0.5 * (1 - smooth(4, edge, d)) + 0.12 * bump(edge, 0.8, d));
          if (d < nut) c = [52, 40, 32];
          d = far(screw, x, y);
          if (d < bare + 1.4 * noise(x * 0.9 + seed, y * 0.9)) c = mix(c, [134, 140, 136], 0.7);
          if (d < head) c = [104, 78, 58];
          return c;
        },
      };
    },
  };
};

const SKINS = {
  key: key(82, 47),
  group: hatch(98, 62, OLIVE, 0.75),
  open: hatch(180, 38, SAND),
  page: hatch(193, 32, SAND),
  building: key(181, 86),
  unit: key(108, 86),
  build: key(150, 46),
};

const light = [-0.3, -0.72, 0.62], half = [-0.166, -0.4, 0.9];
for (const [name, skin] of Object.entries(SKINS)) {
  const [w, h] = skin.size, W = w * SCALE, H = h * SCALE, wide = W * skin.columns, out = Buffer.alloc(wide * H * 4 * 4);
  for (let column = 0; column < skin.columns; column++) {
    const look = skin.look(column);
    for (let j = 0; j < H; j++) for (let i = 0; i < W; i++) {
      const x = (i + 0.5) / SCALE, y = (j + 0.5) / SCALE, e = 0.25, inside = skin.inside(x, y);
      if (inside < -0.5) continue;
      const dx = (look.height(x + e, y) - look.height(x - e, y)) / (2 * e);
      const dy = (look.height(x, y + e) - look.height(x, y - e)) / (2 * e);
      const n = 1 / Math.hypot(dx, dy, 1);
      const lit = clamp((-dx * light[0] - dy * light[1] + light[2]) * n, 0, 1.25) / light[2];
      const flash = Math.max(clamp((-dx * half[0] - dy * half[1] + half[2]) * n) ** 40 - 0.9 ** 40, -0.2);
      const dark = look.shade(x, y) * (0.35 + 0.65 * lit) * (1.08 - 0.16 * (y / h));
      // A dark line where it ends.
      const rim = smooth(0, 1.1, inside), side = SCRATCHES.side;
      const at = (((j + 137 + column * 171) % side) * side + ((i + 61 + column * 97) % side)) * 4;
      // The same wear in all four rows, or it would jump under the mouse.
      for (let row = 0; row < 4; row++) {
        const a = (SCRATCHES.data[at + 3] / 255) * skin.worn * (row === 2 ? 0.5 : 1);
        const color = look.paint(x, y, mix(hex(skin.bases[row]), [...SCRATCHES.data.subarray(at, at + 3)], a));
        const k = ((row * H + j) * wide + column * W + i) * 4;
        for (let q = 0; q < 3; q++) out[k + q] = clamp((color[q] * dark + 255 * skin.shine * flash * 0.6) * rim + 8 * (1 - rim), 0, 255);
        out[k + 3] = clamp(inside + 0.5) * 255;
      }
    }
  }
  run(['-f', 'rawvideo', '-pix_fmt', 'rgba', '-s', `${wide}x${H * 4}`, '-i', '-', '-frames:v', '1', `${dir}/${name}.png`], out);
}
