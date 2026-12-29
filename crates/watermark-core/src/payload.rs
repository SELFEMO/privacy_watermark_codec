//! 二进制布局按字节偏移列出，多字节整数使用小端序。
//! Layouts use byte offsets and little-endian integers.
//!
//! | 格式 / Format | 起始偏移与字段 / Offsets and fields |
//! | --- | --- |
//! | PWW1 · 32 B | 0 魔数，4 版本，5 盐，21 体长，25 步长，27 强度，28 CRC32 |
//! | PWW1 · 32 B | 0 magic, 4 version, 5 salt, 21 body length, 25 step, 27 strength, 28 CRC32 |
//! | PWW2 · 40 B | 0 魔数，4 版本，5 标志，6 盐，22 体长，26 宽，28 高，30 强度，31 导标，35 配置，36 CRC32 |
//! | PWW2 · 40 B | 0 magic, 4 version, 5 flags, 6 salt, 22 body length, 26 width, 28 height, 30 strength, 31 pilot, 35 profile, 36 CRC32 |
//! | PCP2 明文 | 0 魔数，4 标志，5 分区数，6 宽，8 高，10 指纹，18 文本字节数，20 文本，随后分区与可选帧信息 |
//! | PCP2 plaintext | 0 magic, 4 flags, 5 partition count, 6 width, 8 height, 10 hash, 18 text byte count, 20 text, then partitions and optional frame data |
//! | 密文体 | 0 随机数，12 密文，末尾依次是 16 字节标签与 4 字节 CRC32 |
//! | Encrypted body | 0 nonce, 12 ciphertext, followed by a 16-byte tag and 4-byte CRC32 |
use chrono::Utc;
use crc32fast::Hasher;
use serde::{Deserialize, Serialize};

use crate::{
    crypto::{decrypt, encrypt, NONCE_LEN, SALT_LEN},
    error::{CoreError, Result},
    fingerprint::{PartitionFingerprint, PARTITION_GRID},
    keyfile::WatermarkKey,
};

/// 体长上限包含 nonce、认证标签和 CRC32。
/// The byte limit includes nonce, authentication tag and CRC32.
pub const MAX_BODY_LEN: usize = 65_536;
const MAX_PARTITIONS: usize = (PARTITION_GRID * PARTITION_GRID) as usize;
/// 旧版 DCT 头的四字节标识。
/// Four-byte identifier for legacy DCT headers.
pub const LEGACY_MAGIC: [u8; 4] = *b"PWW1";
/// PWW1 版本字节。
/// Version byte for PWW1.
pub const LEGACY_FORMAT: u8 = 1;
/// 含校验和的固定头字节数。
/// Fixed header size in bytes including checksum.
pub const LEGACY_HEADER_LEN: usize = 32;
/// 旧头路由所需的原始位数。
/// Raw bit count for legacy header routing.
pub const LEGACY_HEADER_BITS: usize = LEGACY_HEADER_LEN * 8;
/// 鲁棒载波公开头的四字节标识。
/// Four-byte identifier for robust public headers.
pub const ROBUST_MAGIC: [u8; 4] = *b"PWW2";
/// PWW2 版本字节。
/// Version byte for PWW2.
pub const ROBUST_FORMAT: u8 = 2;
/// 含校验和的鲁棒头字节数。
/// Robust header size in bytes including checksum.
pub const ROBUST_HEADER_LEN: usize = 40;
/// 重复嵌入前的鲁棒头位数。
/// Robust header bit count before repetition.
pub const ROBUST_HEADER_BITS: usize = ROBUST_HEADER_LEN * 8;
/// 公开头内用于定位的固定四字节序列。
/// Fixed four-byte marker within the public header.
pub const ROBUST_PILOT: [u8; 4] = *b"RG21";
/// 区分紧凑明文和历史 JSON。
/// Distinguishes compact plaintext from legacy JSON.
const COMPACT_MAGIC: [u8; 4] = *b"PCP2";
/// 最低位指示视频帧扩展。
/// Bit zero signals the video frame extension.
const FLAG_VIDEO: u8 = 0x01;

/// 16 字节盐后依次是 32 位体长、16 位步长和 8 位十倍强度。
/// The 16-byte salt precedes a 32-bit body length, 16-bit step and 8-bit strength in tenths.
#[derive(Debug, Clone)]
pub struct LegacyHeader {
    pub salt: [u8; SALT_LEN],
    pub body_len: u32,
    pub route_step: u16,
    pub strength_x10: u8,
}

/// 体长为 32 位，原图宽高各 16 位，标志、十倍强度与配置各占一字节。
/// Body length uses 32 bits and each dimension uses 16. Flags, strength in tenths and profile each occupy one byte.
#[derive(Debug, Clone)]
pub struct RobustHeader {
    pub salt: [u8; SALT_LEN],
    pub body_len: u32,
    pub original_width: u16,
    pub original_height: u16,
    pub strength_x10: u8,
    pub flags: u8,
    pub qim_profile: u8,
}

/// 16 字节片段标识配合 32 位零基帧号和总帧数。
/// A 16-byte clip ID accompanies a zero-based 32-bit frame index and 32-bit count.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TemporalPayload {
    pub clip_id_hex: String,
    pub frame_index: u32,
    pub frame_count: u32,
}

/// 明文模型同时表示旧 JSON 和紧凑载荷，指纹以十六进制表示。
/// Plaintext model for legacy JSON and compact payloads, with hexadecimal fingerprints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InnerPayload {
    pub text: String,
    pub fingerprint_hex: String,
    pub width: u32,
    pub height: u32,
    pub created_at: String,
    pub media_kind: String,
    #[serde(default)]
    pub partition_fingerprints: Vec<PartitionFingerprint>,
    #[serde(default)]
    pub temporal: Option<TemporalPayload>,
}

impl InnerPayload {
    /// 记录原图尺寸、指纹、文本及可选帧上下文。
    /// Captures original dimensions, fingerprints, text and optional frame context.
    pub fn new(
        text: String,
        fingerprint: u64,
        width: u32,
        height: u32,
        media_kind: &str,
        partition_fingerprints: Vec<PartitionFingerprint>,
        temporal: Option<TemporalPayload>,
    ) -> Self {
        Self {
            text,
            fingerprint_hex: format!("{fingerprint:016x}"),
            width,
            height,
            created_at: Utc::now().to_rfc3339(),
            media_kind: media_kind.to_owned(),
            partition_fingerprints,
            temporal,
        }
    }

    /// 将十六进制指纹还原为 64 位值。
    /// Restores a 64-bit fingerprint from hexadecimal.
    pub fn fingerprint(&self) -> Result<u64> {
        u64::from_str_radix(&self.fingerprint_hex, 16).map_err(|_| CoreError::PayloadCorrupted)
    }
}

impl LegacyHeader {
    /// PWW1 的 CRC32 覆盖前 28 字节。
    /// PWW1 checksums the first 28 bytes.
    pub fn to_bytes(&self) -> [u8; LEGACY_HEADER_LEN] {
        let mut bytes = [0_u8; LEGACY_HEADER_LEN];
        bytes[0..4].copy_from_slice(&LEGACY_MAGIC);
        bytes[4] = LEGACY_FORMAT;
        bytes[5..21].copy_from_slice(&self.salt);
        bytes[21..25].copy_from_slice(&self.body_len.to_le_bytes());
        bytes[25..27].copy_from_slice(&self.route_step.to_le_bytes());
        bytes[27] = self.strength_x10;
        // 先完成只读 CRC 计算再写回缓冲区，避免同一表达式产生重叠的可变与不可变借用。
        // Computing the CRC before writing it back avoids overlapping mutable and immutable borrows in one expression.
        let checksum = crc32(&bytes[..28]);
        bytes[28..32].copy_from_slice(&checksum.to_le_bytes());
        bytes
    }

    /// 校验 PWW1 标识、校验和、体长、强度及步长。
    /// Checks PWW1 identity, checksum, body length, strength and step.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != LEGACY_HEADER_LEN
            || &bytes[0..4] != LEGACY_MAGIC.as_slice()
            || bytes[4] != LEGACY_FORMAT
        {
            return Err(CoreError::HeaderNotFound);
        }
        let expected = u32::from_le_bytes(bytes[28..32].try_into().unwrap());
        if crc32(&bytes[..28]) != expected {
            return Err(CoreError::HeaderNotFound);
        }
        let header = Self {
            salt: bytes[5..21].try_into().unwrap(),
            body_len: u32::from_le_bytes(bytes[21..25].try_into().unwrap()),
            route_step: u16::from_le_bytes(bytes[25..27].try_into().unwrap()),
            strength_x10: bytes[27],
        };
        if header.body_len < (NONCE_LEN + 16 + 4) as u32
            || header.body_len as usize > MAX_BODY_LEN
            || header.strength_x10 == 0
            || header.route_step < 3
        {
            return Err(CoreError::HeaderNotFound);
        }
        Ok(header)
    }
}

impl RobustHeader {
    /// PWW2 的 CRC32 覆盖前 36 字节。
    /// PWW2 checksums the first 36 bytes.
    pub fn to_bytes(&self) -> [u8; ROBUST_HEADER_LEN] {
        let mut bytes = [0_u8; ROBUST_HEADER_LEN];
        bytes[0..4].copy_from_slice(&ROBUST_MAGIC);
        bytes[4] = ROBUST_FORMAT;
        bytes[5] = self.flags;
        bytes[6..22].copy_from_slice(&self.salt);
        bytes[22..26].copy_from_slice(&self.body_len.to_le_bytes());
        bytes[26..28].copy_from_slice(&self.original_width.to_le_bytes());
        bytes[28..30].copy_from_slice(&self.original_height.to_le_bytes());
        bytes[30] = self.strength_x10;
        bytes[31..35].copy_from_slice(&ROBUST_PILOT);
        // 复用既有保留字节记录 QIM 配置，是为了在不改变 PWW2 头长度和空间路由的情况下升级抗旋转能力，并让旧文件的零值配置自然保持兼容。
        // Reusing the existing reserved byte for the QIM profile upgrades rotation resilience without changing the PWW2 header length or spatial route, while legacy files naturally keep profile zero.
        bytes[35] = self.qim_profile;
        // 先完成只读 CRC 计算再写回缓冲区，避免同一表达式产生重叠的可变与不可变借用。
        // Computing the CRC before writing it back avoids overlapping mutable and immutable borrows in one expression.
        let checksum = crc32(&bytes[..36]);
        bytes[36..40].copy_from_slice(&checksum.to_le_bytes());
        bytes
    }

    /// 检查头结构与字段范围，CRC32 通过不代表正文已认证。
    /// Checks header structure and field ranges. A valid CRC32 does not authenticate the body.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != ROBUST_HEADER_LEN
            || &bytes[0..4] != ROBUST_MAGIC.as_slice()
            || bytes[4] != ROBUST_FORMAT
            || &bytes[31..35] != ROBUST_PILOT.as_slice()
        {
            return Err(CoreError::HeaderNotFound);
        }
        let expected = u32::from_le_bytes(bytes[36..40].try_into().unwrap());
        if crc32(&bytes[..36]) != expected {
            return Err(CoreError::HeaderNotFound);
        }
        let header = Self {
            flags: bytes[5],
            salt: bytes[6..22].try_into().unwrap(),
            body_len: u32::from_le_bytes(bytes[22..26].try_into().unwrap()),
            original_width: u16::from_le_bytes(bytes[26..28].try_into().unwrap()),
            original_height: u16::from_le_bytes(bytes[28..30].try_into().unwrap()),
            strength_x10: bytes[30],
            qim_profile: bytes[35],
        };
        if header.body_len < (NONCE_LEN + 16 + 4) as u32
            || header.body_len as usize > MAX_BODY_LEN
            || header.strength_x10 == 0
            || header.original_width < 256
            || header.original_height < 256
            || header.flags & !FLAG_VIDEO != 0
            || header.qim_profile > crate::dwt_qim::QIM_PROFILE_SYNC
        {
            return Err(CoreError::HeaderNotFound);
        }
        Ok(header)
    }

    /// 仅解释公开标志中的视频位。
    /// Reads only the public video flag.
    pub fn is_video(&self) -> bool {
        self.flags & FLAG_VIDEO != 0
    }
}

/// 按帧上下文是否存在生成标志字节。
/// Builds flags from the presence of frame metadata.
pub fn robust_flags(temporal: Option<&TemporalPayload>) -> u8 {
    if temporal.is_some() {
        FLAG_VIDEO
    } else {
        0
    }
}

/// PWW1/PWW2 的公开头未绑定为 AEAD 的 AAD，头部认证留待 PWW3 升级。
/// PWW1/PWW2 omit the public header from AEAD associated data. Header authentication is deferred to PWW3.
/// 加密紧凑明文，对 nonce 和带标签密文计算 CRC32。
/// Encrypts compact plaintext and checksums the nonce and tagged ciphertext.
pub fn create_encrypted_body(payload: &InnerPayload, key: &WatermarkKey) -> Result<Vec<u8>> {
    let plaintext = zeroize::Zeroizing::new(encode_compact_payload(payload)?);
    if NONCE_LEN + plaintext.len() + 16 + 4 > MAX_BODY_LEN {
        return Err(CoreError::InvalidArgument("水印正文超出协议长度上限".into()));
    }
    let (nonce, ciphertext) = encrypt(&plaintext, &key.derived_key)?;
    let mut body = Vec::with_capacity(NONCE_LEN + ciphertext.len() + 4);
    body.extend_from_slice(&nonce);
    body.extend_from_slice(&ciphertext);
    body.extend_from_slice(&crc32(&body).to_le_bytes());
    Ok(body)
}

/// 先用 CRC32 排除传输损坏，认证成功后再解析明文。
/// Screens for corruption with CRC32 before authenticating and parsing plaintext.
pub fn open_encrypted_body(body: &[u8], key: &WatermarkKey) -> Result<InnerPayload> {
    if body.len() < NONCE_LEN + 16 + 4 {
        return Err(CoreError::PayloadCorrupted);
    }
    let data_len = body.len() - 4;
    let expected = u32::from_le_bytes(body[data_len..].try_into().unwrap());
    if crc32(&body[..data_len]) != expected {
        return Err(CoreError::PayloadCorrupted);
    }
    let nonce: [u8; NONCE_LEN] = body[..NONCE_LEN].try_into().unwrap();
    let plaintext = decrypt(&body[NONCE_LEN..data_len], &nonce, &key.derived_key)?;
    if plaintext.starts_with(&COMPACT_MAGIC) {
        decode_compact_payload(&plaintext)
    } else {
        // 保留 JSON 明文回退是为了让升级后的程序仍能读取旧 PWW1 媒体，而不是强迫用户重新编码历史文件。
        // Retaining the JSON plaintext fallback keeps old PWW1 media readable after the upgrade instead of forcing users to re-encode historical files.
        serde_json::from_slice(&plaintext).map_err(|_| CoreError::PayloadCorrupted)
    }
}

fn encode_compact_payload(payload: &InnerPayload) -> Result<Vec<u8>> {
    if payload.partition_fingerprints.len() > MAX_PARTITIONS
        || payload.partition_fingerprints.iter().any(|partition| partition.index >= MAX_PARTITIONS)
    {
        return Err(CoreError::InvalidArgument("分区数量或索引超出网格范围".into()));
    }
    let text = payload.text.as_bytes();
    if text.len() > u16::MAX as usize
        || payload.width > u16::MAX as u32
        || payload.height > u16::MAX as u32
    {
        return Err(CoreError::InvalidArgument(
            "水印文本或图像尺寸超出协议范围".into(),
        ));
    }
    let temporal = payload.temporal.as_ref();
    let mut bytes = Vec::with_capacity(48 + text.len() + payload.partition_fingerprints.len() * 9);
    // 偏移 0 至 9 存标识、标志、分区数和尺寸，10 至 17 存整图指纹。
    // Bytes 0–9 hold magic, flags, count and dimensions. Bytes 10–17 store the image hash.
    bytes.extend_from_slice(&COMPACT_MAGIC);
    bytes.push(robust_flags(temporal));
    bytes.push(payload.partition_fingerprints.len() as u8);
    bytes.extend_from_slice(&(payload.width as u16).to_le_bytes());
    bytes.extend_from_slice(&(payload.height as u16).to_le_bytes());
    bytes.extend_from_slice(&payload.fingerprint()?.to_le_bytes());
    // 偏移 18 的长度按 UTF-8 字节计，文本从偏移 20 起。
    // The length at 18 counts UTF-8 bytes starting at offset 20.
    bytes.extend_from_slice(&(text.len() as u16).to_le_bytes());
    bytes.extend_from_slice(text);
    // 每个分区只需一字节索引和八字节指纹。
    // Each partition needs only a one-byte index and eight-byte hash.
    for partition in &payload.partition_fingerprints {
        let hash = u64::from_str_radix(&partition.hash_hex, 16)
            .map_err(|_| CoreError::InvalidArgument("无效的分区指纹".into()))?;
        bytes.push(partition.index as u8);
        bytes.extend_from_slice(&hash.to_le_bytes());
    }
    // 视频尾部追加 16 字节片段标识和两个小端 u32。
    // Video appends a 16-byte clip ID and two little-endian u32 values.
    if let Some(temporal) = temporal {
        let clip = decode_fixed_hex::<16>(&temporal.clip_id_hex)?;
        if temporal.frame_count == 0 || temporal.frame_index >= temporal.frame_count {
            return Err(CoreError::InvalidArgument("视频帧序号超出总帧数".into()));
        }
        bytes.extend_from_slice(&clip);
        bytes.extend_from_slice(&temporal.frame_index.to_le_bytes());
        bytes.extend_from_slice(&temporal.frame_count.to_le_bytes());
    }
    Ok(bytes)
}

fn decode_compact_payload(bytes: &[u8]) -> Result<InnerPayload> {
    // 入口已识别魔数，从偏移 4 开始读取。
    // The caller matched the magic, so parsing starts at offset 4.
    let mut cursor = 4_usize;
    let flags = take_u8(bytes, &mut cursor)?;
    let partition_count = take_u8(bytes, &mut cursor)? as usize;
    if partition_count > MAX_PARTITIONS {
        return Err(CoreError::PayloadCorrupted);
    }
    let width = take_u16(bytes, &mut cursor)? as u32;
    let height = take_u16(bytes, &mut cursor)? as u32;
    let fingerprint = take_u64(bytes, &mut cursor)?;
    let text_len = take_u16(bytes, &mut cursor)? as usize;
    let text_slice = take(bytes, &mut cursor, text_len)?;
    let text = String::from_utf8(text_slice.to_vec()).map_err(|_| CoreError::PayloadCorrupted)?;
    let mut partitions = Vec::with_capacity(partition_count);
    for _ in 0..partition_count {
        let index = take_u8(bytes, &mut cursor)? as usize;
        if index >= MAX_PARTITIONS {
            return Err(CoreError::PayloadCorrupted);
        }
        let hash = take_u64(bytes, &mut cursor)?;
        // 按原图行优先网格编号重建边界，相邻端点使用同一整数除法。
        // Reconstruct row-major cells in original coordinates using identical integer division for shared boundaries.
        let gx = index as u32 % PARTITION_GRID;
        let gy = index as u32 / PARTITION_GRID;
        let x = gx * width / PARTITION_GRID;
        let y = gy * height / PARTITION_GRID;
        let next_x = (gx + 1) * width / PARTITION_GRID;
        let next_y = (gy + 1) * height / PARTITION_GRID;
        partitions.push(PartitionFingerprint {
            index,
            x,
            y,
            width: next_x.saturating_sub(x).max(1),
            height: next_y.saturating_sub(y).max(1),
            hash_hex: format!("{hash:016x}"),
        });
    }
    let temporal = if flags & FLAG_VIDEO != 0 {
        let clip: [u8; 16] = take(bytes, &mut cursor, 16)?.try_into().unwrap();
        let frame_index = take_u32(bytes, &mut cursor)?;
        let frame_count = take_u32(bytes, &mut cursor)?;
        if frame_count == 0 || frame_index >= frame_count {
            return Err(CoreError::PayloadCorrupted);
        }
        Some(TemporalPayload {
            clip_id_hex: bytes_to_hex(&clip),
            frame_index,
            frame_count,
        })
    } else {
        None
    };
    if cursor != bytes.len() || width < 256 || height < 256 || flags & !FLAG_VIDEO != 0 {
        return Err(CoreError::PayloadCorrupted);
    }
    Ok(InnerPayload {
        text,
        fingerprint_hex: format!("{fingerprint:016x}"),
        width,
        height,
        // 紧凑格式省略时间戳以节约容量，解码时保留空值。
        // Compact payloads omit timestamps to save space. Decoding leaves this field empty.
        created_at: String::new(),
        media_kind: if temporal.is_some() {
            "video_frame".into()
        } else {
            "image".into()
        },
        partition_fingerprints: partitions,
        temporal,
    })
}

/// 每字节从最高位到最低位展开，保持字节顺序。
/// Expands each byte most significant bit first without reordering bytes.
pub fn bytes_to_bits(bytes: &[u8]) -> Vec<bool> {
    let mut bits = Vec::with_capacity(bytes.len() * 8);
    for &byte in bytes {
        for shift in (0..8).rev() {
            bits.push(((byte >> shift) & 1) == 1);
        }
    }
    bits
}

/// 每八位按最高位在前打包，舍弃末尾不足八位的部分。
/// Packs groups of eight most significant bit first and discards a trailing partial byte.
pub fn bits_to_bytes(bits: &[bool]) -> Vec<u8> {
    bits.chunks_exact(8)
        .map(|chunk| {
            chunk
                .iter()
                .fold(0_u8, |value, bit| (value << 1) | u8::from(*bit))
        })
        .collect()
}

fn take<'a>(bytes: &'a [u8], cursor: &mut usize, len: usize) -> Result<&'a [u8]> {
    let end = cursor.checked_add(len).ok_or(CoreError::PayloadCorrupted)?;
    let value = bytes.get(*cursor..end).ok_or(CoreError::PayloadCorrupted)?;
    *cursor = end;
    Ok(value)
}

fn take_u8(bytes: &[u8], cursor: &mut usize) -> Result<u8> {
    Ok(take(bytes, cursor, 1)?[0])
}
fn take_u16(bytes: &[u8], cursor: &mut usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        take(bytes, cursor, 2)?.try_into().unwrap(),
    ))
}
fn take_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        take(bytes, cursor, 4)?.try_into().unwrap(),
    ))
}
fn take_u64(bytes: &[u8], cursor: &mut usize) -> Result<u64> {
    Ok(u64::from_le_bytes(
        take(bytes, cursor, 8)?.try_into().unwrap(),
    ))
}

fn decode_fixed_hex<const N: usize>(value: &str) -> Result<[u8; N]> {
    if value.len() != N * 2 || !value.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return Err(CoreError::PayloadCorrupted);
    }
    let mut output = [0_u8; N];
    for (index, byte) in output.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16)
            .map_err(|_| CoreError::PayloadCorrupted)?;
    }
    Ok(output)
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn crc32(data: &[u8]) -> u32 {
    let mut hasher = Hasher::new();
    hasher.update(data);
    hasher.finalize()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyfile::{KeyMode, WatermarkKey};

    #[test]
    fn robust_header_preserves_qim_profile_and_accepts_legacy_zero() {
        let mut header = RobustHeader {
            salt: [3; 16],
            body_len: 64,
            original_width: 640,
            original_height: 480,
            strength_x10: 100,
            flags: 0,
            qim_profile: crate::dwt_qim::QIM_PROFILE_PYRAMID,
        };
        let decoded = RobustHeader::from_bytes(&header.to_bytes()).unwrap();
        assert_eq!(decoded.qim_profile, crate::dwt_qim::QIM_PROFILE_PYRAMID);

        header.qim_profile = crate::dwt_qim::QIM_PROFILE_LEGACY;
        let legacy = RobustHeader::from_bytes(&header.to_bytes()).unwrap();
        assert_eq!(legacy.qim_profile, crate::dwt_qim::QIM_PROFILE_LEGACY);
    }

    #[test]
    fn compact_temporal_payload_round_trip() {
        let key = WatermarkKey::random(KeyMode::Independent);
        let payload = InnerPayload::new(
            "timeline".into(),
            42,
            640,
            480,
            "video_frame",
            Vec::new(),
            Some(TemporalPayload {
                clip_id_hex: "00112233445566778899aabbccddeeff".into(),
                frame_index: 7,
                frame_count: 30,
            }),
        );
        let opened =
            open_encrypted_body(&create_encrypted_body(&payload, &key).unwrap(), &key).unwrap();
        assert_eq!(opened.text, payload.text);
        assert_eq!(opened.temporal, payload.temporal);
    }
}
