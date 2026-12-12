// 仅依据可执行文件头判断格式和架构，避免把占位文件或错误架构打入发行包。
// Inspect executable headers so placeholders and wrong architectures cannot enter releases.
export function binaryMatchesPlatform(bytes, platform) {
  const [os, arch] = platform.split('_');
  const arm = arch === 'arm64';
  if (os === 'windows' && bytes.length >= 64 && bytes.toString('ascii', 0, 2) === 'MZ') {
    const offset = bytes.readUInt32LE(60);
    return offset + 6 <= bytes.length && bytes.toString('binary', offset, offset + 4) === 'PE\0\0' && bytes.readUInt16LE(offset + 4) === (arm ? 0xaa64 : 0x8664);
  }
  if (os === 'linux' && bytes.length >= 20 && bytes.subarray(0, 4).equals(Buffer.from([0x7f, 0x45, 0x4c, 0x46])) && bytes[4] === 2 && (bytes[5] === 1 || bytes[5] === 2)) {
    const machine = bytes[5] === 1 ? bytes.readUInt16LE(18) : bytes.readUInt16BE(18);
    return machine === (arm ? 183 : 62);
  }
  if (os === 'macos' && bytes.length >= 8) {
    const magic = bytes.readUInt32BE(0);
    const cpu = arm ? 0x0100000c : 0x01000007;
    if (magic === 0xcffaedfe) return bytes.readUInt32LE(4) === cpu;
    if (magic === 0xfeedfacf) return bytes.readUInt32BE(4) === cpu;
    const fat = magic === 0xcafebabe || magic === 0xcafebabf;
    const littleFat = magic === 0xbebafeca || magic === 0xbfbafeca;
    if (fat || littleFat) {
      const read = littleFat ? Buffer.prototype.readUInt32LE : Buffer.prototype.readUInt32BE;
      const stride = magic === 0xcafebabf || magic === 0xbfbafeca ? 32 : 20;
      const count = read.call(bytes, 4);
      if (count > Math.floor((bytes.length - 8) / stride)) return false;
      for (let i = 0; i < count; i++) if (read.call(bytes, 8 + i * stride) === cpu) return true;
    }
  }
  return false;
}
