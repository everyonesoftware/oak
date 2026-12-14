import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { prepare } from '../scripts/prepare-windows.mjs';

const version = '0.1.37';
const sha = 'a'.repeat(40);
const asset = `oak-${version}-windows-x64.exe`;
const vsix = `oak-${version}-win32-x64.vsix`;
const hash = data => createHash('sha256').update(data).digest('hex');

function fixture(t, change = () => {}, { bundled, packageVersion = version, target = 'win32-x64' } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'oak-package-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const input = mkdirSync(join(root, 'input'), { recursive: true });
  const stage = mkdirSync(join(root, 'stage'), { recursive: true });
  // Minimal PE header fixture for publisher validation, not a runnable binary.
  const exe = Buffer.alloc(110);
  exe.writeUInt16LE(0x5a4d);
  exe.writeUInt32LE(64, 60);
  exe.writeUInt32LE(0x4550, 64);
  exe.writeUInt16LE(0x8664, 68);
  exe.writeUInt16LE(2, 86);
  exe.writeUInt16LE(0x20b, 88);
  mkdirSync(join(root, 'extension', 'bin'), { recursive: true });
  writeFileSync(join(root, 'extension', 'bin', 'oak.exe'), bundled ?? exe);
  writeFileSync(join(root, 'extension', 'package.json'), JSON.stringify({ name: 'oak', publisher: 'everyonesoftware', version: packageVersion }));
  writeFileSync(join(root, 'extension.vsixmanifest'), `<Identity Id="oak" Version="${packageVersion}" Publisher="everyonesoftware" TargetPlatform="${target}"/>`);
  const members = ['extension/package.json', 'extension/bin/oak.exe', 'extension.vsixmanifest'];
  const archive = join(input, vsix);
  if (process.platform === 'win32') {
    execFileSync(join(process.env.SystemRoot, 'System32', 'tar.exe'), ['--format', 'zip', '-cf', archive, ...members], { cwd: root });
  } else {
    execFileSync('zip', ['-q', archive, ...members], { cwd: root });
  }
  const packageBytes = readFileSync(archive);
  const stamp = { version, sourceSha: sha, asset, sha256: hash(exe), vsix, vsixSha256: hash(packageBytes) };
  change(exe, stamp);
  writeFileSync(join(input, asset), exe);
  writeFileSync(join(input, 'build.windows.json'), JSON.stringify(stamp));
  return { input, stage, exe, packageBytes, run: () => prepare(input, stage, version, sha, `v${version}`) };
}

test('stages the exact checked bytes and a checksum', t => {
  const { stage, exe, packageBytes, run } = fixture(t);
  assert.deepEqual(run(), { download: asset, checksum: `${asset}.sha256` });
  assert.deepEqual(readFileSync(join(stage, asset)), exe);
  assert.equal(readFileSync(join(stage, `${asset}.sha256`), 'utf8'), `${hash(exe)}  ${asset}\n`);
  assert.deepEqual(readFileSync(join(stage, vsix)), packageBytes);
  assert.equal(readFileSync(join(stage, `${vsix}.sha256`), 'utf8'), `${hash(packageBytes)}  ${vsix}\n`);
});

test('rejects a compiler from a different source', t => {
  const { run } = fixture(t, (_, stamp) => { stamp.sourceSha = 'b'.repeat(40); });
  assert.throws(run, /identity does not match/);
});

test('rejects changed bytes', t => {
  const { run } = fixture(t, exe => { exe[100] = 42; });
  assert.throws(run, /checksum mismatch/);
});

test('rejects a different architecture even when its checksum matches', t => {
  const { run } = fixture(t, (exe, stamp) => {
    exe.writeUInt16LE(0xaa64, 68);
    stamp.sha256 = hash(exe);
  });
  assert.throws(run, /not an x64 PE executable/);
});

test('rejects unexpected artifacts', t => {
  const { input, run } = fixture(t);
  writeFileSync(join(input, 'extra.dll'), 'not part of the release');
  assert.throws(run, /Unexpected Windows build inventory/);
});

test('rejects a new release stage without a VSIX', t => {
  const { input, run } = fixture(t);
  rmSync(join(input, vsix));
  assert.throws(run, /Unexpected Windows build inventory/);
});

test('rejects a changed VSIX', t => {
  const { input, run } = fixture(t);
  writeFileSync(join(input, vsix), 'different archive');
  assert.throws(run, /VSIX checksum mismatch/);
});

test('rejects a valid archive that bundles a different compiler', t => {
  const { run } = fixture(t, undefined, { bundled: Buffer.alloc(110, 1) });
  assert.throws(run, /exact tested compiler/);
});

test('rejects a valid archive for the wrong platform or version', t => {
  assert.throws(fixture(t, undefined, { target: 'win32-arm64' }).run, /VSIX identity/);
  assert.throws(fixture(t, undefined, { packageVersion: '0.1.99' }).run, /VSIX identity/);
});
