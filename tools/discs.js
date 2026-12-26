// Buildings and works without a picture of their own get their icon on the same dark disc as all others, in the rows
// below those of assets/hud/icons.png. May be run again.  Needs ffmpeg.  node tools/discs.js assets/hud/icons.png
const { execFileSync } = require('child_process');
const file = process.argv[2], CELL = 48, ACROSS = 10, WIDE = CELL * ACROSS, HIGH = CELL * 10, DISC = 79, FIRST = 100;
// Numbers of `ui::Icon`, in the order of `ui::DISCS`.
const ICONS = [4, 5, 43, 19, 33, 29, 39, 34, 31, 32, 41], GLYPH = 28;

const run = (args, input) => execFileSync('ffmpeg', ['-loglevel', 'error', '-y', ...args], { input, maxBuffer: 1e9 });
const old = run(['-i', file, '-f', 'rawvideo', '-pix_fmt', 'rgba', '-']).subarray(0, WIDE * HIGH * 4);
const rows = Math.ceil(ICONS.length / ACROSS), out = Buffer.alloc(WIDE * (HIGH + rows * CELL) * 4);
old.copy(out);
const at = (cell, x, y) => (((Math.floor(cell / ACROSS) * CELL + y) * WIDE) + (cell % ACROSS) * CELL + x) * 4;

// How much of the icon lies in a square of the picture that is made smaller.
const share = (cell, x, y) => {
  const step = CELL / GLYPH, from = [x, y].map((v) => (v - (CELL - GLYPH) / 2) * step);
  if (Math.min(...from) < -1e-6 || Math.max(...from) > CELL - step + 1e-6) return 0;
  let sum = 0;
  const N = 6;
  for (let j = 0; j < N; j++) for (let i = 0; i < N; i++) {
    const u = Math.min(CELL - 1, Math.floor(from[0] + ((i + 0.5) / N) * step));
    const v = Math.min(CELL - 1, Math.floor(from[1] + ((j + 0.5) / N) * step));
    sum += old[at(cell, u, v) + 3] / 255;
  }
  return sum / (N * N);
};
ICONS.forEach((icon, n) => {
  for (let y = 0; y < CELL; y++) for (let x = 0; x < CELL; x++) {
    const to = at(FIRST + n, x, y), from = at(DISC, x, y), a = share(icon, x, y);
    for (let k = 0; k < 3; k++) out[to + k] = old[from + k] * (1 - a) + 255 * a;
    out[to + 3] = Math.max(old[from + 3], 255 * a);
  }
});
run(['-f', 'rawvideo', '-pix_fmt', 'rgba', '-s', `${WIDE}x${HIGH + rows * CELL}`, '-i', '-', '-frames:v', '1', file], out);
