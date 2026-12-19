// Tests for PNG chunk metadata, ICO frame inspection, and unsupported raster format rejection.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { crc32, deflateSync } from 'node:zlib';
import { draw, files, ico, png } from '../make-icons.mjs';

function makeChunk(type, data) {
  const body = Buffer.isBuffer(data) ? data : Buffer.from(data);
  const out = Buffer.alloc(12 + body.length);
  out.writeUInt32BE(body.length, 0);
  out.write(type, 4, 'ascii');
  body.copy(out, 8);
  out.writeUInt32BE(crc32(out.subarray(4, 8 + body.length)) >>> 0, 8 + body.length);
  return out;
}

function insertBeforeIend(pngBytes, chunk) {
  const iendStart = pngBytes.length - 12;
  return Buffer.concat([pngBytes.subarray(0, iendStart), chunk, pngBytes.subarray(iendStart)]);
}

test('PNG metadata is checked at chunk boundaries', async () => {
  const { imageFindings } = await import('../check-images.mjs');
  const cleanPng = png(8, draw('split', 8));
  const docPath = 'docs/images/PREVIEW.PNG';

  assert.deepEqual(imageFindings(docPath, cleanPng), [], 'clean PNG passes');

  // Benign ancillary chunk whose payload happens to contain forbidden 4-byte chunk names as data.
  const benign = insertBeforeIend(cleanPng, makeChunk('yaWp', Buffer.from('eXIf tEXt iTXt zTXt', 'ascii')));
  assert.deepEqual(imageFindings(docPath, benign), [], 'unrelated ancillary chunk with text bytes passes');

  const forbidden = [
    ['eXIf', Buffer.from('MM\x00\x2aMARKER_EXIF_101', 'latin1'), 'MARKER_EXIF_101'],
    ['tEXt', Buffer.from('Author\0MARKER_TEXT_102', 'latin1'), 'MARKER_TEXT_102'],
    ['iTXt', Buffer.from('Comment\0\0\0\0\0MARKER_ITXT_103', 'utf8'), 'MARKER_ITXT_103'],
    [
      'zTXt',
      Buffer.concat([Buffer.from('Software\0\0', 'latin1'), deflateSync(Buffer.from('MARKER_ZTXT_104'))]),
      'MARKER_ZTXT_104',
    ],
  ];
  for (const [type, data, marker] of forbidden) {
    const mutated = insertBeforeIend(cleanPng, makeChunk(type, data));
    const out = imageFindings(docPath, mutated);
    assert.ok(out.length > 0, `expected finding for ${type} chunk`);
    assert.ok(!out.join('\n').includes(marker), `${type} diagnostic must not echo body marker`);
  }

  // Structural corruption: truncation, corrupt length, trailing bytes.
  assert.ok(imageFindings(docPath, cleanPng.subarray(0, 6)).length > 0, 'truncated signature');
  assert.ok(imageFindings(docPath, cleanPng.subarray(0, cleanPng.length - 5)).length > 0, 'truncated IEND');
  const badLen = Buffer.from(cleanPng);
  badLen.writeUInt32BE(0x7fffffff, 8);
  assert.ok(imageFindings(docPath, badLen).length > 0, 'corrupt chunk length');
  const trailing = Buffer.concat([cleanPng, Buffer.from([1, 2, 3, 4])]);
  assert.ok(imageFindings(docPath, trailing).length > 0, 'trailing bytes after IEND');
});

test('every ICO frame is inspected', async () => {
  const { imageFindings } = await import('../check-images.mjs');

  for (const [name, bytes] of Object.entries(files())) {
    assert.deepEqual(imageFindings(`src-tauri/icons/${name}`, bytes), [], `generated ${name} passes`);
  }

  // Mixed DIB (16px) and PNG (256px) ICO.
  const mixed = ico('split', [16, 256]);
  assert.deepEqual(imageFindings('src-tauri/icons/mixed.ico', mixed), [], 'clean mixed ICO passes');

  // Inject forbidden PNG metadata chunk into the final (256px PNG) frame and update its directory length.
  const entryOffset = 6 + 16 * 1;
  const frameLen = mixed.readUInt32LE(entryOffset + 8);
  const frameOff = mixed.readUInt32LE(entryOffset + 12);
  const dirtyPng = insertBeforeIend(
    mixed.subarray(frameOff, frameOff + frameLen),
    makeChunk('tEXt', Buffer.from('Software\0MARKER_ICO_PNG_201', 'latin1')),
  );
  const dirtyIco = Buffer.concat([mixed.subarray(0, frameOff), dirtyPng]);
  dirtyIco.writeUInt32LE(dirtyPng.length, entryOffset + 8);
  const dirtyOut = imageFindings('src-tauri/icons/mixed.ico', dirtyIco);
  assert.ok(dirtyOut.length > 0, 'forbidden PNG chunk inside ICO frame is caught');
  assert.ok(!dirtyOut.join('\n').includes('MARKER_ICO_PNG_201'), 'ICO diagnostic must not echo marker');

  // Corrupt ICO variants must return findings without throwing RangeError.
  const truncatedDir = Buffer.from([0, 0, 1, 0, 2, 0, 16, 16, 0, 0]);
  assert.ok(imageFindings('src-tauri/icons/bad.ico', truncatedDir).length > 0, 'truncated directory');

  const oobFrame = Buffer.from(mixed);
  oobFrame.writeUInt32LE(mixed.length + 500, 6 + 12);
  assert.ok(imageFindings('src-tauri/icons/bad.ico', oobFrame).length > 0, 'out-of-bounds frame');

  const badDib = Buffer.from(mixed);
  const dibOff = badDib.readUInt32LE(6 + 12);
  badDib.writeUInt32LE(12, dibOff); // wrong DIB header size (expected 40)
  assert.ok(imageFindings('src-tauri/icons/bad.ico', badDib).length > 0, 'bad DIB header');

  const incompleteFrame = Buffer.from(mixed);
  incompleteFrame.writeUInt32LE(20, 6 + 8); // frame shorter than 40-byte DIB header
  assert.ok(imageFindings('src-tauri/icons/bad.ico', incompleteFrame).length > 0, 'incomplete frame');
});

test('unsupported raster types fail closed', async () => {
  const { imageFindings } = await import('../check-images.mjs');

  const jpeg = Buffer.concat([
    Buffer.from([0xff, 0xd8, 0xff, 0xe1, 0x00, 0x18]),
    Buffer.from('Exif\0\0MARKER_JPEG_301', 'latin1'),
    Buffer.from([0xff, 0xd9]),
  ]);
  for (const name of ['docs/images/shot.jpg', 'docs/images/shot.JPEG']) {
    const out = imageFindings(name, jpeg);
    assert.ok(out.length > 0, `rejects ${name}`);
    assert.ok(!out.join('\n').includes('MARKER_JPEG_301'), `does not echo payload for ${name}`);
  }

  const webpBody = Buffer.concat([Buffer.from('WEBPEXIF', 'ascii'), Buffer.from('MARKER_WEBP_302', 'ascii')]);
  const webp = Buffer.alloc(8 + webpBody.length);
  webp.write('RIFF', 0, 'ascii');
  webp.writeUInt32LE(webpBody.length, 4);
  webpBody.copy(webp, 8);
  const webpOut = imageFindings('docs/images/shot.webp', webp);
  assert.ok(webpOut.length > 0, 'rejects WebP');
  assert.ok(!webpOut.join('\n').includes('MARKER_WEBP_302'), 'does not echo WebP payload');

  for (const ext of ['gif', 'bmp', 'jxr', 'tif', 'tiff', 'avif', 'heic']) {
    const marker = `MARKER_EXT_${ext.toUpperCase()}`;
    const out = imageFindings(`docs/images/sample.${ext}`, Buffer.from(`HDR_${marker}`, 'ascii'));
    assert.ok(out.length > 0, `rejects unsupported .${ext}`);
    assert.ok(!out.join('\n').includes(marker), `does not echo payload for .${ext}`);
  }

  const wrongSig = imageFindings('docs/images/corrupt.png', Buffer.from('BAD_PNG_MARKER_309', 'ascii'));
  assert.ok(wrongSig.length > 0, 'rejects wrong PNG signature');
  assert.ok(!wrongSig.join('\n').includes('BAD_PNG_MARKER_309'), 'does not echo wrong PNG bytes');

  const validPng = png(8, draw('split', 8));
  const validIco = ico('split', [16]);
  assert.ok(
    imageFindings('docs/images/mismatch.ico', validPng).length > 0,
    'rejects PNG with .ico extension',
  );
  assert.ok(
    imageFindings('docs/images/mismatch.png', validIco).length > 0,
    'rejects ICO with .png extension',
  );
});
