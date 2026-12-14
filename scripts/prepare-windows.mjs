import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const hash = bytes => createHash('sha256').update(bytes).digest('hex');

function verifyVsix(file, version, binary) {
  const windows = process.platform === 'win32';
  const command = windows ? join(process.env.SystemRoot, 'System32', 'tar.exe') : 'unzip';
  const read = (args, maxBuffer) => execFileSync(command, args, { maxBuffer, timeout: 10_000, windowsHide: true });
  const entries = read(windows ? ['-tf', file] : ['-Z1', file], 1024 * 1024).toString('utf8').split(/\r?\n/u);
  function member(name, maxBuffer) {
    if (entries.filter(entry => entry === name).length !== 1) throw new Error(`Expected one VSIX member: ${name}`);
    return read([windows ? '-xOf' : '-p', file, name], maxBuffer);
  }
  const pkg = JSON.parse(member('extension/package.json', 64 * 1024).toString('utf8'));
  const identity = member('extension.vsixmanifest', 64 * 1024).toString('utf8').match(/<Identity\s+[^>]+\/>/u)?.[0];
  if (pkg.name !== 'oak' || pkg.publisher !== 'everyonesoftware' || pkg.version !== version ||
      ![`Version="${version}"`, 'Id="oak"', 'Publisher="everyonesoftware"', 'TargetPlatform="win32-x64"']
        .every(attribute => identity?.includes(` ${attribute}`))) {
    throw new Error('VSIX identity does not match the release plan');
  }
  if (!member('extension/bin/oak.exe', binary.length + 1).equals(binary)) {
    throw new Error('VSIX does not contain the exact tested compiler');
  }
}

export function prepare(input, stage, version, sourceSha, tag) {
  if (!/^0\.1\.[1-9][0-9]*$/.test(version) || !/^[a-f0-9]{40}$/.test(sourceSha) || tag !== `v${version}`) {
    throw new Error('Invalid release identity');
  }
  const asset = `oak-${version}-windows-x64.exe`;
  const vsix = `oak-${version}-win32-x64.vsix`;
  const metadata = 'build.windows.json';
  const names = readdirSync(input);
  if (names.length !== 3 || ![asset, vsix, metadata].every(name => names.includes(name))) {
    throw new Error('Unexpected Windows build inventory');
  }
  const record = JSON.parse(readFileSync(join(input, metadata), 'utf8'));
  if (record.version !== version || record.sourceSha !== sourceSha || record.asset !== asset || record.vsix !== vsix) {
    throw new Error('Windows build identity does not match the release plan');
  }
  const binary = readFileSync(join(input, asset));
  const digest = hash(binary);
  if (record.sha256 !== digest) throw new Error('Windows compiler checksum mismatch');
  const pe = binary.length >= 64 ? binary.readUInt32LE(60) : 0;
  if (binary.length < 64 || binary.readUInt16LE(0) !== 0x5a4d || pe < 64 || pe + 26 > binary.length ||
      binary.readUInt32LE(pe) !== 0x4550 || binary.readUInt16LE(pe + 4) !== 0x8664 ||
      binary.readUInt16LE(pe + 24) !== 0x20b || (binary.readUInt16LE(pe + 22) & 0x2002) !== 2) {
    throw new Error('Windows compiler is not an x64 PE executable');
  }
  const vsixPath = join(input, vsix);
  const packageBytes = readFileSync(vsixPath);
  const packageDigest = hash(packageBytes);
  if (record.vsixSha256 !== packageDigest) throw new Error('VSIX checksum mismatch');
  verifyVsix(vsixPath, version, binary);
  const checksum = `${asset}.sha256`;
  writeFileSync(join(stage, asset), binary, { flag: 'wx' });
  writeFileSync(join(stage, checksum), `${digest}  ${asset}\n`, { flag: 'wx' });
  writeFileSync(join(stage, vsix), packageBytes, { flag: 'wx' });
  writeFileSync(join(stage, `${vsix}.sha256`), `${packageDigest}  ${vsix}\n`, { flag: 'wx' });
  copyFileSync(join(input, metadata), join(stage, metadata));
  return { download: asset, checksum };
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  console.log(JSON.stringify(prepare(...process.argv.slice(2))));
}
