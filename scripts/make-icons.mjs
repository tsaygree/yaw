// Draws YAW's placeholder app and tray icon in code and writes src-tauri/icons/ (icon.ico, 32x32.png,
// 128x128.png). A circle split diagonally: a warm "day" half and a deep blue "night" half, readable
// on both light and dark taskbars. No external assets; run it again after changing the drawing:
//   node scripts/make-icons.mjs
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateSync } from 'node:zlib';

const OUT = join(dirname(fileURLToPath(import.meta.url)), '..', 'src-tauri', 'icons');
const DAY = [255, 200, 61];
const NIGHT = [30, 58, 138];
const SAMPLES = 4; // 4x4 supersampling per pixel for smooth edges

/** RGBA pixels (row-major, top-down) of the icon at size x size. */
export function draw(size) {
  const pixels = new Uint8Array(size * size * 4);
  const r = size * 0.46;
  const c = size / 2;
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let day = 0;
      let night = 0;
      for (let sy = 0; sy < SAMPLES; sy++) {
        for (let sx = 0; sx < SAMPLES; sx++) {
          const px = x + (sx + 0.5) / SAMPLES - c;
          const py = y + (sy + 0.5) / SAMPLES - c;
          if (px * px + py * py > r * r) continue;
          // The split runs from top right to bottom left; day is the upper-left half.
          if (px + py < 0) day++;
          else night++;
        }
      }
      const covered = day + night;
      const i = (y * size + x) * 4;
      if (!covered) continue;
      for (let k = 0; k < 3; k++) pixels[i + k] = Math.round((DAY[k] * day + NIGHT[k] * night) / covered);
      pixels[i + 3] = Math.round((255 * covered) / (SAMPLES * SAMPLES));
    }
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
export function ico(sizes) {
  const images = sizes.map((size) => (size >= 256 ? png(size, draw(size)) : dib(size, draw(size))));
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

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, 'icon.ico'), ico([16, 20, 24, 32, 40, 48, 64, 256]));
  writeFileSync(join(OUT, '32x32.png'), png(32, draw(32)));
  writeFileSync(join(OUT, '128x128.png'), png(128, draw(128)));
  console.log(`icons written to ${OUT}`);
}
