import { test } from 'node:test';
import assert from 'node:assert/strict';
import { binaryMatchesPlatform } from './binary-platform.mjs';

test('recognizes executable headers and rejects wrong architecture and LFS pointers', () => {
  const pe = Buffer.alloc(128); pe.write('MZ'); pe.writeUInt32LE(64, 60); pe.write('PE\0\0', 64); pe.writeUInt16LE(0x8664, 68);
  assert.equal(binaryMatchesPlatform(pe, 'windows_x64'), true);
  assert.equal(binaryMatchesPlatform(pe, 'windows_arm64'), false);
  const elf = Buffer.alloc(64); Buffer.from([0x7f, 0x45, 0x4c, 0x46, 2, 1]).copy(elf); elf.writeUInt16LE(183, 18);
  assert.equal(binaryMatchesPlatform(elf, 'linux_arm64'), true);
  assert.equal(binaryMatchesPlatform(elf, 'linux_x64'), false);
  const mach = Buffer.alloc(64); mach.writeUInt32BE(0xcffaedfe); mach.writeUInt32LE(0x0100000c, 4);
  assert.equal(binaryMatchesPlatform(mach, 'macos_arm64'), true);
  assert.equal(binaryMatchesPlatform(mach, 'macos_x64'), false);
  assert.equal(binaryMatchesPlatform(Buffer.from('version https://git-lfs.github.com/spec/v1'), 'linux_x64'), false);
});
