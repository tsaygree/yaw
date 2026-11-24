// Generates theme-following sun/moon logos and the fixed split circle with both symbols.
// FIXED selects the drawing for places Windows cannot switch with the theme.
// Run node scripts/make-icons.mjs to write icon.ico, 32x32.png, 128x128.png,
// sun.ico and moon.ico in src-tauri/icons.
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateSync } from 'node:zlib';
import { isMain } from './lib.mjs';

export const FIXED = 'split';
export const SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256];
export const RUNTIME_SIZES = [16, 20, 24, 32, 40, 48, 64, 128];

const OUT = join(dirname(fileURLToPath(import.meta.url)), '..', 'src-tauri', 'icons');
const DAY = [255, 200, 61];
const NIGHT = [30, 58, 138];

// Fixed-icon glyphs use whole output pixels at the smallest sizes.
function fixedSunPixel(x, y, size) {
  if (size === 16)
    return (
      ((x === 5 || x === 6) && (y === 3 || y === 5 || y === 6 || y === 8)) ||
      ((x === 3 || x === 8) && (y === 5 || y === 6))
    );
  return (
    (x >= 6 && x < 8 && ((y >= 5 && y < 9) || y === 3 || y === 10)) ||
    (y >= 6 && y < 8 && ((x >= 5 && x < 9) || x === 3 || x === 10))
  );
}
function fixedMoonPixel(x, y) {
  return (
    (y === 8 && x === 9) ||
    (y === 9 && x === 8) ||
    (y === 10 && (x === 8 || x === 9)) ||
    (y === 11 && x >= 8 && x <= 12) ||
    (y === 12 && x >= 9 && x <= 11)
  );
}

/** RGBA pixels (row-major, top-down) of the fixed split circle with sun and crescent. */
function split(size) {
  const pixels = new Uint8Array(size * size * 4);
  const samples = 8;
  const rays = Array.from({ length: 8 }, (_, k) => {
    const angle = (k * Math.PI) / 4;
    return [
      11.2 + 3.7 * Math.cos(angle),
      11.2 + 3.7 * Math.sin(angle),
      11.2 + 5.1 * Math.cos(angle),
      11.2 + 5.1 * Math.sin(angle),
    ];
  });
  const inSun = (x, y) =>
    (x - 11.2) ** 2 + (y - 11.2) ** 2 <= 2.5 ** 2 ||
    rays.some(([ax, ay, bx, by]) => {
      const dx = bx - ax,
        dy = by - ay;
      const t = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)));
      return (x - ax - t * dx) ** 2 + (y - ay - t * dy) ** 2 <= 0.6 ** 2;
    });
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let covered = 0;
      const rgb = [0, 0, 0];
      for (let sy = 0; sy < samples; sy++) {
        for (let sx = 0; sx < samples; sx++) {
          const px = ((x + (sx + 0.5) / samples) * 32) / size;
          const py = ((y + (sy + 0.5) / samples) * 32) / size;
          if ((px - 16) ** 2 + (py - 16) ** 2 > 14.72 ** 2) continue;
          covered++;
          const sunGlyph = size <= 20 ? fixedSunPixel(x, y, size) : inSun(px, py);
          const moonGlyph =
            size === 16
              ? fixedMoonPixel(x, y)
              : (px - 20.8) ** 2 + (py - 20.8) ** 2 <= 4.3 ** 2 &&
                (px - 23.29) ** 2 + (py - 18.31) ** 2 > 3.32 ** 2;
          const colour = sunGlyph
            ? [255, 255, 255]
            : moonGlyph
              ? [228, 231, 238]
              : px + py < 32
                ? DAY
                : NIGHT;
          for (let k = 0; k < 3; k++) rgb[k] += colour[k];
        }
      }
      if (!covered) continue;
      const i = (y * size + x) * 4;
      for (let k = 0; k < 3; k++) pixels[i + k] = Math.round(rgb[k] / covered);
      pixels[i + 3] = Math.round((255 * covered) / (samples * samples));
    }
  }
  return pixels;
}

function segment(x, y, ax, ay, bx, by) {
  const dx = bx - ax,
    dy = by - ay;
  const t = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)));
  return (x - ax - t * dx) ** 2 + (y - ay - t * dy) ** 2 <= 1;
}
function sun(x, y, size) {
  const small = { 16: [4, 2, 3, 1, 2.8], 20: [5, 3, 3, 2, 3.4], 24: [6, 3, 4, 2, 4] }[size];
  if (small) {
    const [d, l, e, k, r] = small,
      c = size / 2;
    const px = (x * size) / 32 - c,
      py = (y * size) / 32 - c;
    if (px * px + py * py <= r * r) return true;
    const bar = (a, b) => a >= -1 && a < 1 && b >= -d - l && b < -d;
    const dot = (a) => (a >= -e - k && a < -e) || (a >= e && a < e + k);
    return bar(px, py) || bar(-py, px) || bar(-px, -py) || bar(py, -px) || (dot(px) && dot(py));
  }
  return (
    (x - 16) ** 2 + (y - 16) ** 2 <= 5.4 ** 2 ||
    [
      [16, 4.6, 16, 7],
      [16, 25, 16, 27.4],
      [4.6, 16, 7, 16],
      [25, 16, 27.4, 16],
      [7.9, 7.9, 9.6, 9.6],
      [22.4, 22.4, 24.1, 24.1],
      [7.9, 24.1, 9.6, 22.4],
      [22.4, 9.6, 24.1, 7.9],
    ].some((p) => segment(x, y, ...p))
  );
}
/** Top-down straight-alpha RGBA at the requested dedicated size. */
export function draw(logo, size) {
  if (logo === 'split') return split(size);
  const pixels = new Uint8Array(size * size * 4),
    samples = 8;
  const bg = logo === 'sun' ? DAY : NIGHT,
    fg = logo === 'sun' ? [255, 255, 255] : [228, 231, 238];
  for (let y = 0; y < size; y++)
    for (let x = 0; x < size; x++) {
      let covered = 0,
        glyph = 0;
      for (let sy = 0; sy < samples; sy++)
        for (let sx = 0; sx < samples; sx++) {
          const px = ((x + (sx + 0.5) / samples) * 32) / size,
            py = ((y + (sy + 0.5) / samples) * 32) / size;
          if ((px - 16) ** 2 + (py - 16) ** 2 > 14.72 ** 2) continue;
          covered++;
          if (
            logo === 'sun'
              ? sun(px, py, size)
              : (px - 15.9976) ** 2 + (py - 16.0224) ** 2 <= 7.04 ** 2 &&
                (px - 20.0719) ** 2 + (py - 11.9481) ** 2 > 5.44 ** 2
          )
            glyph++;
        }
      if (!covered) continue;
      const i = (y * size + x) * 4;
      for (let k = 0; k < 3; k++)
        pixels[i + k] = Math.round((fg[k] * glyph + bg[k] * (covered - glyph)) / covered);
      pixels[i + 3] = Math.round((255 * covered) / (samples * samples));
    }
  return pixels;
}

const CRC_TABLE = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(bytes) {
  let c = 0xffffffff;
  for (const b of bytes) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const out = Buffer.alloc(12 + data.length);
  out.writeUInt32BE(data.length, 0);
  out.write(type, 4, 'ascii');
  Buffer.from(data).copy(out, 8);
  out.writeUInt32BE(crc32(out.subarray(4, 8 + data.length)), 8 + data.length);
  return out;
}

/** A PNG file (RGBA, 8 bits per channel). */
export function png(size, pixels) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const raw = Buffer.alloc(size * (size * 4 + 1));
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0; // filter: none
    Buffer.from(pixels.buffer, y * size * 4, size * 4).copy(raw, y * (size * 4 + 1) + 1);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

/** A 32-bit DIB icon image (BGRA rows bottom-up, then an all-zero AND mask). */
function dib(size, pixels) {
  const maskRow = Math.ceil(size / 32) * 4;
  const out = Buffer.alloc(40 + size * size * 4 + maskRow * size);
  out.writeUInt32LE(40, 0);
  out.writeInt32LE(size, 4);
  out.writeInt32LE(size * 2, 8); // colour rows + mask rows
  out.writeUInt16LE(1, 12);
  out.writeUInt16LE(32, 14);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const s = (y * size + x) * 4;
      const d = 40 + ((size - 1 - y) * size + x) * 4;
      out[d] = pixels[s + 2];
      out[d + 1] = pixels[s + 1];
      out[d + 2] = pixels[s];
      out[d + 3] = pixels[s + 3];
    }
  }
  return out;
}

/** An .ico file: DIB images below 256 px, PNG at 256 px. */
export function ico(logo, sizes) {
  const images = sizes.map((size) =>
    size >= 256 ? png(size, draw(logo, size)) : dib(size, draw(logo, size)),
  );
  const header = Buffer.alloc(6 + 16 * sizes.length);
  header.writeUInt16LE(1, 2); // type: icon
  header.writeUInt16LE(sizes.length, 4);
  let offset = header.length;
  sizes.forEach((size, n) => {
    const e = 6 + 16 * n;
    header[e] = size >= 256 ? 0 : size;
    header[e + 1] = size >= 256 ? 0 : size;
    header.writeUInt16LE(1, e + 4); // planes
    header.writeUInt16LE(32, e + 6); // bits per pixel
    header.writeUInt32LE(images[n].length, e + 8);
    header.writeUInt32LE(offset, e + 12);
    offset += images[n].length;
  });
  return Buffer.concat([header, ...images]);
}

export function files() {
  return {
    'icon.ico': ico(FIXED, SIZES),
    '32x32.png': png(32, draw(FIXED, 32)),
    '128x128.png': png(128, draw(FIXED, 128)),
    'sun.ico': ico('sun', RUNTIME_SIZES),
    'moon.ico': ico('moon', RUNTIME_SIZES),
  };
}
if (isMain(import.meta.url)) {
  mkdirSync(OUT, { recursive: true });
  for (const [name, bytes] of Object.entries(files())) writeFileSync(join(OUT, name), bytes);
}
