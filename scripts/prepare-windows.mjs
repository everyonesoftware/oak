import { createHash } from 'node:crypto';
import { copyFileSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

export function prepare(input, stage, version, sourceSha, tag) {
  if (!/^0\.1\.[1-9][0-9]*$/.test(version) || !/^[a-f0-9]{40}$/.test(sourceSha) || tag !== `v${version}`) {
    throw new Error('Invalid release identity');
  }
  const asset = `oak-${version}-windows-x64.exe`;
  const metadata = 'build.windows.json';
  const names = readdirSync(input);
  if (names.length !== 2 || !names.includes(asset) || !names.includes(metadata)) {
    throw new Error('Unexpected Windows build inventory');
  }
  const record = JSON.parse(readFileSync(join(input, metadata), 'utf8'));
  if (record.version !== version || record.sourceSha !== sourceSha || record.asset !== asset) {
    throw new Error('Windows build identity does not match the release plan');
  }
  const binary = readFileSync(join(input, asset));
  const digest = createHash('sha256').update(binary).digest('hex');
  if (record.sha256 !== digest) throw new Error('Windows compiler checksum mismatch');
  const pe = binary.length >= 64 ? binary.readUInt32LE(60) : 0;
  if (binary.length < 64 || binary.readUInt16LE(0) !== 0x5a4d || pe < 64 || pe + 26 > binary.length ||
      binary.readUInt32LE(pe) !== 0x4550 || binary.readUInt16LE(pe + 4) !== 0x8664 ||
      binary.readUInt16LE(pe + 24) !== 0x20b || (binary.readUInt16LE(pe + 22) & 0x2002) !== 2) {
    throw new Error('Windows compiler is not an x64 PE executable');
  }
  const checksum = `${asset}.sha256`;
  writeFileSync(join(stage, asset), binary, { flag: 'wx' });
  writeFileSync(join(stage, checksum), `${digest}  ${asset}\n`, { flag: 'wx' });
  copyFileSync(join(input, metadata), join(stage, metadata));
  return { download: asset, checksum };
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  console.log(JSON.stringify(prepare(...process.argv.slice(2))));
}
