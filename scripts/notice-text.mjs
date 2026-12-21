import { hash, requireMatch } from './notice-io.mjs';
import { COPYRIGHT, LICENSE, MPL_URL, SOURCE } from './notice-review.mjs';

export function sourceInstructions(archiveHash) {
  return `YAW third-party notices

Files below are relative to the install folder containing yaw.exe.
YAW uses the MIT license. Each component retains its own terms.

option-ext 0.2.0
The full unmodified source is included offline at no charge in
${SOURCE}
The Mozilla Public License (MPL-2.0) governs this source. You may use,
modify and redistribute it under the terms in ${LICENSE}.
YAW's MIT terms do not restrict those rights.

Copy the .crate file to an empty folder. In PowerShell, verify its SHA-256
and unpack the gzip-compressed tar archive with these commands.

Get-FileHash -Algorithm SHA256 option-ext-0.2.0.crate
tar -xzf option-ext-0.2.0.crate

Expected SHA-256
${archiveHash}
An identical copy is available without signing in at
${MPL_URL}

NSIS 3.13
The LZMA compression module is under the Common Public License (CPL) 1.0
with the linking exception reproduced below. The corresponding module and
decoder source is in Source/7zip at this revision, accessible without login.
https://github.com/nsis-dev/nsis/tree/a4ba28e60bd9e7c271cd2bfc1558889ce3355653/Source/7zip
https://codeload.github.com/nsis-dev/nsis/tar.gz/a4ba28e60bd9e7c271cd2bfc1558889ce3355653
For a retained copy of either source archive, contact the distributor
through the channel that supplied this installer and give the YAW version.

See ${COPYRIGHT} for Rust library attributions.
The plugin dependency labels describe upstream constraints. The plugin
release does not identify the exact versions used in its build.

Each text below lists the components it covers. A component can have
several entries, including separate attributions and license terms.
`;
}

// Group only identical bytes, adding every applicable label outside the original.
export function formatNotices(components, blocks, intro) {
  const groups = new Map();
  for (const { name, version, selected, parts } of components) {
    for (const id of parts) {
      const bytes = blocks[id];
      requireMatch(Buffer.isBuffer(bytes) && bytes.length);
      const key = hash(bytes);
      if (!groups.has(key)) groups.set(key, { bytes, labels: [] });
      groups.get(key).labels.push(`${name} ${version}  (${selected})`);
    }
  }
  const output = [Buffer.from(intro)];
  for (const { labels, bytes } of groups.values()) {
    output.push(
      Buffer.from(
        `\n----------------------------------------------------------------\n${labels.join('\n')}\n\n`,
      ),
      bytes,
      Buffer.from('\n'),
    );
  }
  return Buffer.concat(output);
}
