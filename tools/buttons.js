// The one shape all buttons of the match have, worked out as a height for every point and lit from above: a plate of
// dark paint with the two cut corners of the sheets it lies on. The game stretches its middle to any size, so nothing
// is drawn there. Columns: a key, which is filled when it is chosen, and a switch, which gets a lamp along its lower
// edge. Rows: usual, under the mouse, chosen, off. Twice as large as on the screen.
// Needs ffmpeg.  node tools/buttons.js assets/hud
const { execFileSync } = require('child_process');
const dir = process.argv[2], SCALE = 2, SIDE = 24, CUT = 5;

const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
const smooth = (a, b, v) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };
const hex = (c) => [c >> 16, (c >> 8) & 255, c & 255];
const mix = (a, b, t) => a.map((c, i) => c * (1 - t) + b[i] * t);

/// How far inside a point is.
const inside = (x, y) => {
  const cut = (u, v) => (u + v - CUT) * Math.SQRT1_2;
  return Math.min(x, y, SIDE - x, SIDE - y, cut(x, y), cut(SIDE - x, SIDE - y));
};
const height = (x, y, steep) => steep * smooth(1.2, 3.4, inside(x, y));

const AMBER = 0xf2b632, LAMP = [0xff, 0xc9, 0x4a], LINE = [9, 11, 6];
// Colour, and how far it stands out.
const LOOKS = [
  [[0x23291a, 1.5], [0x3a4429, 1.7], [AMBER, 1.3], [0x272d1c, 0.35]],
  [[0x23291a, 1.5], [0x3a4429, 1.7], [0x313a22, 1.1], [0x272d1c, 0.35]],
];
const light = [-0.25, -0.75, 0.61];
const W = SIDE * SCALE, wide = W * 2, out = Buffer.alloc(wide * W * 4 * 4);
LOOKS.forEach((rows, column) => rows.forEach(([color, steep], row) => {
  for (let j = 0; j < W; j++) for (let i = 0; i < W; i++) {
    const x = (i + 0.5) / SCALE, y = (j + 0.5) / SCALE, e = 0.25, d = inside(x, y);
    const dx = (height(x + e, y, steep) - height(x - e, y, steep)) / (2 * e);
    const dy = (height(x, y + e, steep) - height(x, y - e, steep)) / (2 * e);
    const lit = clamp((-dx * light[0] - dy * light[1] + light[2]) / Math.hypot(dx, dy, 1), 0, 1.3) / light[2];
    // A little lighter above than below.
    let c = hex(color).map((v) => v * (0.25 + 0.75 * lit) * (1.07 - 0.14 * (y / SIDE)) + 16 * Math.max(lit - 1, 0));
    if (column === 1 && row === 2) {
      const lamp = smooth(-0.3, 0.3, 1.5 - Math.abs(y - (SIDE - 4))) * smooth(4.2, 4.8, Math.min(x, SIDE - x));
      c = mix(c, LAMP, lamp);
    }
    c = mix(LINE, c, smooth(0.7, 1.4, d));
    const k = ((row * W + j) * wide + column * W + i) * 4;
    for (let q = 0; q < 3; q++) out[k + q] = clamp(c[q], 0, 255);
    out[k + 3] = clamp(d * SCALE + 0.5) * 255;
  }
}));
const to = ['-loglevel', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgba', '-s', `${wide}x${W * 4}`, '-i', '-', '-frames:v', '1', `${dir}/key.png`];
execFileSync('ffmpeg', to, { input: out, maxBuffer: 1e9 });
