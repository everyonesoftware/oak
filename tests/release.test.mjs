import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { prepare } from '../scripts/prepare-windows.mjs';

const version = '0.1.37';
const sha = 'a'.repeat(40);
const asset = `oak-${version}-windows-x64.exe`;
const hash = data => createHash('sha256').update(data).digest('hex');

function fixture(t, change = () => {}) {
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
  const stamp = { version, sourceSha: sha, asset, sha256: hash(exe) };
  change(exe, stamp);
  writeFileSync(join(input, asset), exe);
  writeFileSync(join(input, 'build.windows.json'), JSON.stringify(stamp));
  return { input, stage, exe, run: () => prepare(input, stage, version, sha, `v${version}`) };
}

test('stages the exact checked bytes and a checksum', t => {
  const { stage, exe, run } = fixture(t);
  assert.deepEqual(run(), { download: asset, checksum: `${asset}.sha256` });
  assert.deepEqual(readFileSync(join(stage, asset)), exe);
  assert.equal(readFileSync(join(stage, `${asset}.sha256`), 'utf8'), `${hash(exe)}  ${asset}\n`);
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
