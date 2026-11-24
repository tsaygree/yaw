// The logo that follows the theme (docs/DESIGN.md §9.4): scripts/make-icons.mjs draws the sun (light) and the
// moon (dark) logos and the fixed icon from one source, and the generated files in src-tauri/icons/ are
// committed and current. The PNG and ICO files are decoded here, independently of the generator; expected
// colours, coordinates and size lists are literals written here. Pixel coordinates are (x, y).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { inflateSync } from 'node:zlib';
import { ROOT, readJson } from '../lib.mjs';

/** Every size of the fixed icon.ico. */
const FIXED_SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256];
/** Every size of the runtime sun.ico and moon.ico. */
const RUNTIME_SIZES = [16, 20, 24, 32, 40, 48, 64, 128];
/** Every file the generator writes into src-tauri/icons/. */
const GENERATED = ['icon.ico', '32x32.png', '128x128.png', 'sun.ico', 'moon.ico'];

const WHITE = [255, 255, 255, 255];
const YELLOW = [255, 200, 61, 255];
const GLYPH = [228, 231, 238, 255];
const BLUE = [30, 58, 138, 255];
/** A moon pixel 63/64 crescent and 1/64 circle, colours averaged. */
const BOUNDARY = [225, 228, 236, 255];

const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

const icon = (name) => readFileSync(join(ROOT, 'src-tauri', 'icons', name));

/** The RGBA pixel at (x, y) of a top-down, row-major RGBA buffer of width `size`. */
function pixel(rgba, size, x, y) {
  const i = (y * size + x) * 4;
  return Array.from(rgba.subarray(i, i + 4));
}

/** The four corners of a `size` square. */
const corners = (size) => [
  [0, 0],
  [size - 1, 0],
  [0, size - 1],
  [size - 1, size - 1],
];

/** (x, y) and its three quarter turns about the centre of a 16 px square: (x, y) -> (15 - y, x). */
function quarterTurns([x, y]) {
  const turns = [[x, y]];
  for (let k = 1; k < 4; k++) {
    const [px, py] = turns[k - 1];
    turns.push([15 - py, px]);
  }
  return turns;
}

/** Equal RGBA buffers, without printing every byte on failure. */
function samePixels(actual, expected, what) {
  assert.equal(actual.length, expected.length, `${what}: RGBA length`);
  assert.ok(Buffer.from(actual).equals(Buffer.from(expected)), `${what}: the pixels differ`);
}

/** A PNG file's size and top-down RGBA pixels: 8-bit RGBA, not interlaced, every row filter 0. */
function decodePng(bytes, what) {
  assert.ok(bytes.subarray(0, 8).equals(PNG_SIGNATURE), `${what}: PNG signature`);
  let at = 8;
  let header;
  const data = [];
  while (at + 12 <= bytes.length) {
    const length = bytes.readUInt32BE(at);
    const type = bytes.toString('latin1', at + 4, at + 8);
    assert.ok(at + 12 + length <= bytes.length, `${what}: chunk ${type} fits in the file`);
    const body = bytes.subarray(at + 8, at + 8 + length);
    if (type === 'IHDR') header = body;
    if (type === 'IDAT') data.push(body);
    at += 12 + length;
    if (type === 'IEND') break;
  }
  assert.ok(header && header.length === 13, `${what}: IHDR`);
  const width = header.readUInt32BE(0);
  const height = header.readUInt32BE(4);
  assert.equal(width, height, `${what}: square`);
  assert.deepEqual(
    [header[8], header[9], header[10], header[11], header[12]],
    [8, 6, 0, 0, 0],
    `${what}: 8-bit RGBA, deflate, no interlace`,
  );
  const raw = inflateSync(Buffer.concat(data));
  const stride = width * 4;
  assert.equal(raw.length, height * (stride + 1), `${what}: inflated length`);
  const rgba = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y++) {
    const row = y * (stride + 1);
    assert.equal(raw[row], 0, `${what}: row ${y} uses filter 0`);
    rgba.set(raw.subarray(row + 1, row + 1 + stride), y * stride);
  }
  return { size: width, rgba };
}

/**
 * An ICO file's entries in directory order: { size, png, rgba }. Checks the header, each directory entry
 * (square, 1 plane, 32 bits, inside the file) and, for a DIB entry, its 40-byte uncompressed 32-bit header
 * and its complete colour and DWORD-aligned mask rows; DIB pixels are bottom-up BGRA, returned top-down RGBA.
 */
function decodeIco(bytes, what) {
  assert.ok(bytes.length >= 6, `${what}: ICO header`);
  assert.equal(bytes.readUInt16LE(0), 0, `${what}: reserved 0`);
  assert.equal(bytes.readUInt16LE(2), 1, `${what}: type 1 (icon)`);
  const count = bytes.readUInt16LE(4);
  assert.ok(count > 0, `${what}: at least one entry`);
  assert.ok(6 + 16 * count <= bytes.length, `${what}: complete directory`);
  const entries = [];
  for (let k = 0; k < count; k++) {
    const e = 6 + 16 * k;
    const width = bytes[e] || 256;
    const height = bytes[e + 1] || 256;
    const where = `${what} entry ${k}`;
    assert.equal(width, height, `${where}: square`);
    assert.equal(bytes.readUInt16LE(e + 4), 1, `${where}: 1 plane`);
    assert.equal(bytes.readUInt16LE(e + 6), 32, `${where}: 32 bits`);
    const length = bytes.readUInt32LE(e + 8);
    const offset = bytes.readUInt32LE(e + 12);
    assert.ok(offset + length <= bytes.length, `${where}: inside the file`);
    const image = bytes.subarray(offset, offset + length);
    if (image.subarray(0, 8).equals(PNG_SIGNATURE)) {
      const decoded = decodePng(image, `${where} (PNG)`);
      assert.equal(decoded.size, width, `${where}: PNG size`);
      entries.push({ size: width, png: true, rgba: decoded.rgba });
      continue;
    }
    const size = width;
    assert.ok(image.length >= 40, `${where}: DIB header fits`);
    assert.equal(image.readUInt32LE(0), 40, `${where}: 40-byte BITMAPINFOHEADER`);
    assert.equal(image.readInt32LE(4), size, `${where}: DIB width`);
    assert.equal(image.readInt32LE(8), 2 * size, `${where}: DIB height (colour + mask)`);
    assert.equal(image.readUInt16LE(12), 1, `${where}: DIB planes`);
    assert.equal(image.readUInt16LE(14), 32, `${where}: DIB bits`);
    assert.equal(image.readUInt32LE(16), 0, `${where}: uncompressed`);
    const colour = size * size * 4;
    const maskRow = Math.ceil(size / 32) * 4;
    assert.ok(40 + colour + maskRow * size <= image.length, `${where}: complete colour and mask rows`);
    const rgba = new Uint8Array(colour);
    for (let y = 0; y < size; y++) {
      for (let x = 0; x < size; x++) {
        const s = 40 + ((size - 1 - y) * size + x) * 4;
        const d = (y * size + x) * 4;
        rgba[d] = image[s + 2];
        rgba[d + 1] = image[s + 1];
        rgba[d + 2] = image[s];
        rgba[d + 3] = image[s + 3];
      }
    }
    entries.push({ size, png: false, rgba });
  }
  return entries;
}

test('sun drawing has the requested colours and round transparency at every size', async () => {
  const { draw } = await import('../make-icons.mjs');
  for (const n of FIXED_SIZES) {
    const sun = draw('sun', n);
    assert.equal(sun.length, n * n * 4, `sun ${n}: RGBA length`);
    const c = n / 2;
    for (const [x, y] of [
      [c - 1, c - 1],
      [c, c - 1],
      [c - 1, c],
      [c, c],
    ]) {
      assert.deepEqual(pixel(sun, n, x, y), WHITE, `sun ${n}: centre (${x}, ${y}) is opaque white`);
    }
    const [x, y] = [Math.floor(0.25 * n), Math.floor(0.35 * n)];
    assert.deepEqual(pixel(sun, n, x, y), YELLOW, `sun ${n}: (${x}, ${y}) is the opaque yellow circle`);
    for (const [cx, cy] of [...corners(n), [0, Math.floor(n / 4)]]) {
      assert.equal(pixel(sun, n, cx, cy)[3], 0, `sun ${n}: (${cx}, ${cy}) outside the circle is transparent`);
    }
  }
});

test('the 16px sun has separate crisp rays and gaps', async () => {
  const { draw } = await import('../make-icons.mjs');
  const sun = draw('sun', 16);
  assert.equal(sun.length, 1024, 'sun 16: RGBA length');
  for (const start of [
    [7, 2],
    [8, 2],
    [7, 3],
    [8, 3],
  ]) {
    for (const [x, y] of quarterTurns(start)) {
      assert.deepEqual(pixel(sun, 16, x, y), WHITE, `sun 16: ray bar (${x}, ${y}) is opaque white`);
    }
  }
  for (const [x, y] of [
    [4, 4],
    [11, 4],
    [4, 11],
    [11, 11],
  ]) {
    assert.deepEqual(pixel(sun, 16, x, y), WHITE, `sun 16: diagonal ray (${x}, ${y}) is opaque white`);
  }
  for (const start of [
    [7, 4],
    [8, 4],
  ]) {
    for (const [x, y] of quarterTurns(start)) {
      assert.deepEqual(pixel(sun, 16, x, y), YELLOW, `sun 16: gap (${x}, ${y}) is opaque yellow`);
    }
  }
});

test('moon drawing has the requested crescent and colours at every size', async () => {
  const { draw } = await import('../make-icons.mjs');
  for (const n of FIXED_SIZES) {
    const moon = draw('moon', n);
    assert.equal(moon.length, n * n * 4, `moon ${n}: RGBA length`);
    const glyph = [Math.floor(0.36 * n), Math.floor(0.58 * n)];
    assert.deepEqual(pixel(moon, n, ...glyph), GLYPH, `moon ${n}: crescent (${glyph})`);
    const ring = [Math.floor(0.25 * n), Math.floor(0.25 * n)];
    assert.deepEqual(pixel(moon, n, ...ring), BLUE, `moon ${n}: ring (${ring})`);
    const bite = [Math.floor(0.6 * n), Math.floor(0.35 * n)];
    assert.deepEqual(pixel(moon, n, ...bite), BLUE, `moon ${n}: bite (${bite})`);
    for (const [x, y] of corners(n)) {
      assert.equal(pixel(moon, n, x, y)[3], 0, `moon ${n}: corner (${x}, ${y}) is transparent`);
    }
  }

  const expect = (n, points, colour, what) => {
    const moon = draw('moon', n);
    for (const [x, y] of points) {
      assert.deepEqual(pixel(moon, n, x, y), colour, `moon ${n}: ${what} (${x}, ${y})`);
    }
  };
  // Antialiased crescent boundary: 63 of the 64 samples are crescent, one is the blue circle.
  expect(
    16,
    [
      [6, 5],
      [5, 6],
    ],
    BOUNDARY,
    'antialiased crescent boundary',
  );
  expect(
    16,
    [
      [6, 6],
      [5, 7],
      [6, 7],
      [5, 9],
      [7, 9],
    ],
    GLYPH,
    'crescent',
  );
  expect(
    16,
    [
      [8, 6],
      [9, 5],
    ],
    BLUE,
    'bite',
  );
  expect(16, [[3, 3]], BLUE, 'ring');
  expect(
    32,
    [
      [11, 12],
      [12, 12],
      [11, 14],
      [12, 14],
      [11, 18],
      [14, 18],
    ],
    GLYPH,
    'crescent',
  );
  expect(
    32,
    [
      [16, 12],
      [18, 10],
    ],
    BLUE,
    'bite',
  );
  expect(32, [[6, 6]], BLUE, 'ring');
});

test('runtime ICOs contain every dedicated size as DIB pixels of its logo', async () => {
  const { draw, RUNTIME_SIZES: exported } = await import('../make-icons.mjs');
  const files = { sun: icon('sun.ico'), moon: icon('moon.ico') };
  assert.deepEqual(exported, RUNTIME_SIZES, 'RUNTIME_SIZES');
  for (const [logo, bytes] of Object.entries(files)) {
    const entries = decodeIco(bytes, `${logo}.ico`);
    assert.deepEqual(
      entries.map((entry) => entry.size),
      RUNTIME_SIZES,
      `${logo}.ico: sizes in directory order`,
    );
    for (const entry of entries) {
      assert.equal(entry.png, false, `${logo}.ico ${entry.size}: a DIB, not a PNG`);
      samePixels(entry.rgba, draw(logo, entry.size), `${logo}.ico ${entry.size}`);
    }
  }
});

test('fixed assets follow the chosen F1 split drawing', async () => {
  const { FIXED, SIZES, draw } = await import('../make-icons.mjs');
  assert.ok(['sun', 'moon', 'split'].includes(FIXED), 'FIXED selects one logo');
  assert.equal(FIXED, 'split', 'FIXED is the F1 split');
  assert.deepEqual(pixel(draw('split', 32), 32, 11, 11), WHITE, 'split 32: F1 sun core (11, 11)');
  assert.deepEqual(SIZES, FIXED_SIZES, 'SIZES');

  const entries = decodeIco(icon('icon.ico'), 'icon.ico');
  assert.deepEqual(
    entries.map((entry) => entry.size),
    FIXED_SIZES,
    'icon.ico: sizes in directory order',
  );
  for (const entry of entries) {
    assert.equal(entry.png, entry.size >= 256, `icon.ico ${entry.size}: DIB below 256, PNG at 256`);
    samePixels(entry.rgba, draw(FIXED, entry.size), `icon.ico ${entry.size}`);
  }
  for (const [name, n] of [
    ['32x32.png', 32],
    ['128x128.png', 128],
  ]) {
    const decoded = decodePng(icon(name), name);
    assert.equal(decoded.size, n, `${name}: size`);
    samePixels(decoded.rgba, draw(FIXED, n), name);
  }
});

// F1, the fixed icon: the diagonal split circle with a sun in its yellow half and a crescent in its blue half.
// Pixel-snapped symbols at 16 px (both) and 20 px (sun); the reference geometry from 24 px.

/** The 16 px sun: core, then its four two-pixel bars. */
const F1_SUN_16 = [
  [5, 5],
  [6, 5],
  [5, 6],
  [6, 6],
  [5, 3],
  [6, 3],
  [5, 8],
  [6, 8],
  [3, 5],
  [3, 6],
  [8, 5],
  [8, 6],
];
/** The 16 px crescent. */
const F1_MOON_16 = [
  [9, 8],
  [8, 9],
  [8, 10],
  [9, 10],
  [8, 11],
  [9, 11],
  [10, 11],
  [11, 11],
  [12, 11],
  [9, 12],
  [10, 12],
  [11, 12],
];
/** The 20 px sun, every pixel. */
const F1_SUN_20 = [
  [6, 3],
  [7, 3],
  [6, 5],
  [7, 5],
  [3, 6],
  [5, 6],
  [6, 6],
  [7, 6],
  [8, 6],
  [10, 6],
  [3, 7],
  [5, 7],
  [6, 7],
  [7, 7],
  [8, 7],
  [10, 7],
  [6, 8],
  [7, 8],
  [6, 10],
  [7, 10],
];

test('fixed F1 matches the reference and keeps round split fields', async () => {
  const { draw } = await import('../make-icons.mjs');
  // A pixel of each field: [yellow, blue].
  const fields = {
    16: [
      [2, 7],
      [13, 7],
    ],
    20: [
      [3, 9],
      [16, 10],
    ],
    24: [
      [4, 15],
      [19, 15],
    ],
    32: [
      [6, 20],
      [26, 20],
    ],
    40: [
      [8, 25],
      [33, 25],
    ],
    48: [
      [9, 30],
      [39, 30],
    ],
    64: [
      [13, 41],
      [53, 41],
    ],
    128: [
      [26, 82],
      [106, 82],
    ],
    256: [
      [52, 164],
      [212, 164],
    ],
  };
  for (const n of FIXED_SIZES) {
    const split = draw('split', n);
    assert.equal(split.length, n * n * 4, `split ${n}: RGBA length`);
    for (const [x, y] of [...corners(n), [0, Math.floor(n / 4)]]) {
      assert.equal(pixel(split, n, x, y)[3], 0, `split ${n}: (${x}, ${y}) outside the circle is transparent`);
    }
    const [yellow, blue] = fields[n];
    assert.deepEqual(pixel(split, n, ...yellow), YELLOW, `split ${n}: yellow field (${yellow.join(', ')})`);
    assert.deepEqual(pixel(split, n, ...blue), BLUE, `split ${n}: blue field (${blue.join(', ')})`);
  }

  // From 24 px: [sun, crescent, bite].
  const symbols = [
    [24, [8, 8], [13, 16], [16, 14]],
    [32, [11, 11], [18, 22], [22, 19]],
    [40, [14, 14], [23, 28], [28, 24]],
    [48, [17, 17], [27, 33], [33, 29]],
    [64, [23, 23], [37, 45], [45, 39]],
    [128, [46, 46], [74, 90], [90, 78]],
    [256, [92, 92], [148, 180], [180, 156]],
  ];
  for (const [n, sun, crescent, bite] of symbols) {
    const split = draw('split', n);
    assert.deepEqual(pixel(split, n, ...sun), WHITE, `split ${n}: F1 sun core (${sun.join(', ')})`);
    assert.deepEqual(pixel(split, n, ...crescent), GLYPH, `split ${n}: F1 crescent (${crescent.join(', ')})`);
    assert.deepEqual(pixel(split, n, ...bite), BLUE, `split ${n}: F1 crescent bite (${bite.join(', ')})`);
  }

  // At 256 px each of the eight rays, and the top ray once more.
  const split = draw('split', 256);
  for (const [x, y] of [
    [124, 89],
    [114, 114],
    [89, 124],
    [64, 114],
    [54, 89],
    [64, 64],
    [89, 54],
    [114, 64],
    [89, 44],
  ]) {
    assert.deepEqual(pixel(split, 256, x, y), WHITE, `split 256: F1 sun ray (${x}, ${y})`);
  }
});

test('fixed F1 symbols are crisp at 16px', async () => {
  const { draw } = await import('../make-icons.mjs');
  const split = draw('split', 16);
  for (const [x, y] of F1_SUN_16) {
    assert.deepEqual(pixel(split, 16, x, y), WHITE, `split 16: crisp sun (${x}, ${y})`);
  }
  for (const [x, y] of F1_MOON_16) {
    assert.deepEqual(pixel(split, 16, x, y), GLYPH, `split 16: crisp crescent (${x}, ${y})`);
  }
  for (const [x, y] of [
    [5, 4],
    [6, 4],
    [4, 5],
    [4, 6],
    [7, 5],
    [7, 6],
    [5, 7],
    [6, 7],
  ]) {
    assert.deepEqual(pixel(split, 16, x, y), YELLOW, `split 16: gap around the sun (${x}, ${y})`);
  }
});

test('fixed F1 has a crisp 20px sun and a reference crescent', async () => {
  const { draw } = await import('../make-icons.mjs');
  const split = draw('split', 20);
  for (const [x, y] of F1_SUN_20) {
    assert.deepEqual(pixel(split, 20, x, y), WHITE, `split 20: crisp sun (${x}, ${y})`);
  }
  for (const [x, y] of [
    [6, 4],
    [7, 4],
    [4, 6],
    [4, 7],
    [9, 6],
    [9, 7],
    [6, 9],
    [7, 9],
  ]) {
    assert.deepEqual(pixel(split, 20, x, y), YELLOW, `split 20: gap around the sun (${x}, ${y})`);
  }
  for (const [x, y] of [
    [11, 12],
    [11, 13],
    [12, 13],
    [12, 14],
    [13, 14],
  ]) {
    assert.deepEqual(pixel(split, 20, x, y), GLYPH, `split 20: crescent (${x}, ${y})`);
  }
});

test('all generated icon files are committed and current', async () => {
  const { files } = await import('../make-icons.mjs');
  assert.equal(typeof files, 'function', 'files export');
  const generated = files();
  assert.deepEqual(Object.keys(generated).sort(), [...GENERATED].sort(), 'the generated file names');
  for (const name of GENERATED) {
    assert.ok(Buffer.isBuffer(generated[name]), `${name}: a Buffer`);
    assert.ok(generated[name].equals(icon(name)), `${name}: the committed file is current`);
  }
});

test('the real bundle and NSIS executables use the generated fixed assets', async () => {
  const { files } = await import('../make-icons.mjs');
  const conf = readJson(join(ROOT, 'src-tauri', 'tauri.conf.json'));
  const nsis = conf.bundle?.windows?.nsis;
  assert.equal(nsis?.installerIcon, 'icons/icon.ico', 'bundle.windows.nsis.installerIcon');
  assert.equal(nsis?.uninstallerIcon, 'icons/icon.ico', 'bundle.windows.nsis.uninstallerIcon');
  assert.deepEqual(
    conf.bundle?.icon,
    ['icons/32x32.png', 'icons/128x128.png', 'icons/icon.ico'],
    'bundle.icon',
  );
  const generated = files();
  for (const path of [nsis.installerIcon, nsis.uninstallerIcon, ...conf.bundle.icon]) {
    const name = path.split('/').at(-1);
    assert.ok(Object.hasOwn(generated, name), `${path} is generated`);
  }
});
