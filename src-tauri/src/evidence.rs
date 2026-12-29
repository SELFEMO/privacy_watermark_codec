use std::{
    fs,
    io::{self, Read},
    path::Path,
};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use watermark_core::{KeyMode, WatermarkKey};
use zeroize::Zeroizing;

use crate::{models::MediaType, release::ReleaseMetadata};

/// 每项记录原件、输出和可选密钥文件的摘要，以及对应媒体质量指标。
/// Record original, output and optional key-file digests alongside media quality metrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceEntry {
    pub input_path: String,
    pub output_path: String,
    pub media_type: MediaType,
    pub original_sha256: String,
    pub output_sha256: String,
    pub key_file_sha256: Option<String>,
    pub psnr: Option<f64>,
    pub frame_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worst_frame_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worst_frame_psnr_db: Option<f64>,
}

/// 签名覆盖整个结构的紧凑 JSON。缺失的派生参数保持省略，以复现旧清单的字节序列。
/// Sign the compact JSON of this entire structure. Omit absent derivation fields to reproduce legacy manifest bytes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnsignedEvidenceManifest {
    generated_at: String,
    hash_algorithm: String,
    signature_algorithm: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    salt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    kdf_algorithm: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    iterations: Option<u32>,
    release: ReleaseMetadata,
    entries: Vec<EvidenceEntry>,
}

/// 签名与被签字段在 JSON 同层，签名本身排除在计算范围外。
/// The signature sits alongside the signed fields in JSON and is excluded from its own calculation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EvidenceManifest {
    #[serde(flatten)]
    unsigned: UnsignedEvidenceManifest,
    manifest_signature: String,
}

/// 以 64 KiB 分块读取文件，返回小写十六进制 SHA-256。
/// Read in 64 KiB blocks and return the SHA-256 digest in lowercase hex.
pub fn file_sha256(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    // 证据摘要与分块方式无关，固定缓冲区可以避免为大视频额外分配整文件大小的内存。
    // Evidence digests are independent of chunk boundaries, so a fixed buffer avoids an extra whole-video allocation.
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// 用派生密钥对紧凑 JSON 计算 HMAC-SHA256，再把签名和清单格式化写出。
/// Compute HMAC-SHA256 over compact JSON with the derived key, then write the formatted signed manifest.
pub fn write_evidence_manifest(
    path: &Path,
    entries: Vec<EvidenceEntry>,
    signing_key: &WatermarkKey,
    release: ReleaseMetadata,
) -> io::Result<()> {
    let custom = signing_key.mode == KeyMode::Custom;
    let unsigned = UnsignedEvidenceManifest {
        generated_at: Utc::now().to_rfc3339(),
        hash_algorithm: "sha256".into(),
        signature_algorithm: "hmac-sha256".into(),
        salt: Some(hex_bytes(&signing_key.salt)),
        kdf_algorithm: custom.then(|| "PBKDF2-HMAC-SHA256".into()),
        iterations: custom.then_some(signing_key.iterations),
        release,
        entries,
    };
    let unsigned_json = serde_json::to_vec(&unsigned).map_err(json_error)?;
    let manifest = EvidenceManifest {
        unsigned,
        manifest_signature: hex_bytes(&hmac_sha256(&signing_key.derived_key, &unsigned_json)),
    };
    let content = serde_json::to_string_pretty(&manifest).map_err(json_error)?;

    // 清单签名绑定派生密钥而不写出密钥本身，使原文件哈希、输出哈希与持钥者形成可验证的证据链。
    // The manifest signature is bound to the derived key without writing the key, linking original hashes, output hashes, and key possession into an evidence chain.
    fs::write(path, content)
}

/// 文件比对依次检查原件与输出，未选文件时标记为 not_checked。
/// Check originals before outputs and report not_checked when no file was selected.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceVerifyResult {
    /// 清单签名状态，不包含所选文件的校验结果。
    /// Manifest signature status, independent of the selected file check.
    pub manifest_status: String,
    pub selected_file_status: String,
    pub selected_file_sha256: Option<String>,
}

/// 优先使用文件密钥，口令分支只接受 100,000 至 10,000,000 轮 PBKDF2。
/// Prefer a file key. Password verification accepts 100,000 through 10,000,000 PBKDF2 iterations.
pub fn verify_evidence_manifest(
    path: &Path,
    key: Option<&WatermarkKey>,
    password: Option<&str>,
    selected_file: Option<&Path>,
) -> io::Result<EvidenceVerifyResult> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut content = Vec::new();
    fs::File::open(path)?.take(LIMIT + 1).read_to_end(&mut content)?;
    if content.len() as u64 > LIMIT {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "证据清单超过 16 MiB"));
    }
    let manifest: EvidenceManifest = serde_json::from_slice(&content).map_err(json_error)?;
    let observed_signature = manifest.manifest_signature;
    let unsigned = manifest.unsigned;
    let unsigned_json = serde_json::to_vec(&unsigned).map_err(json_error)?;
    let derived;
    let key = if let Some(key) = key {
        &key.derived_key
    } else {
        let password = password.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "需要密钥文件或密码"))?;
        if unsigned.kdf_algorithm.as_deref() != Some("PBKDF2-HMAC-SHA256") { return Err(io::Error::new(io::ErrorKind::InvalidData, "不支持的清单密钥派生算法")); }
        let salt = unsigned.salt.as_deref().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "旧清单需要密钥文件"))?;
        let salt: [u8; 16] = decode_hex(salt)?.try_into().map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "无效盐值"))?;
        let iterations = unsigned.iterations.filter(|value| (100_000..=10_000_000).contains(value)).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "无效迭代次数"))?;
        derived = Zeroizing::new(watermark_core::crypto::derive_key(password.as_bytes(), &salt, iterations));
        &*derived
    };
    let expected_signature = match unsigned.signature_algorithm.as_str() {
        "hmac-sha256" => hmac_sha256(key, &unsigned_json),
        "key-bound-sha256" => {
            let mut material = Zeroizing::new(unsigned_json);
            material.extend_from_slice(key);
            Sha256::digest(&*material).into()
        },
        _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "不支持的清单认证算法")),
    };
    let valid = observed_signature.len() == 64 && decode_hex(&observed_signature).is_ok_and(|signature| {
        bool::from(expected_signature[..].ct_eq(&signature))
    });
    let manifest_status = if valid { "ok" } else { "mismatch" };
    // 仅在清单签名有效时比对所选文件与清单中的摘要。
    // Compare the selected file against manifest digests only when the signature is valid.
    let selected_file_sha256 = selected_file.map(file_sha256).transpose()?;
    let selected_file_status = match &selected_file_sha256 {
        None => "not_checked",
        Some(_) if !valid => "unverified",
        Some(hash) if unsigned.entries.iter().any(|entry| &entry.original_sha256 == hash) => "matches_original",
        Some(hash) if unsigned.entries.iter().any(|entry| &entry.output_sha256 == hash) => "matches_output",
        Some(_) => "mismatch",
    };
    Ok(EvidenceVerifyResult { manifest_status: manifest_status.into(), selected_file_status: selected_file_status.into(), selected_file_sha256 })
}

// 只接受成对的 ASCII 十六进制数字，避免按字节切开多字节字符。
// Require pairs of ASCII hex digits so byte boundaries cannot split multibyte characters.
fn decode_hex(value: &str) -> io::Result<Vec<u8>> {
    if value.len() % 2 != 0 || !value.is_ascii() { return Err(io::Error::new(io::ErrorKind::InvalidData, "无效十六进制")); }
    value.as_bytes().chunks_exact(2).map(|pair| {
        let digit = |b: u8| (b as char).to_digit(16).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "无效十六进制"));
        Ok((digit(pair[0])? * 16 + digit(pair[1])?) as u8)
    }).collect()
}

// 每字节固定两位小写十六进制，保留盐值前导零。
// Use two lowercase hex digits per byte to preserve leading zeroes in the salt.
fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

// RFC 2104：32 字节派生密钥补零至 SHA-256 的 64 字节块长后，分别与内外填充异或。
// RFC 2104: zero-pad the 32-byte derived key to SHA-256's 64-byte block size and XOR with each pad.
fn hmac_sha256(key: &[u8; 32], message: &[u8]) -> [u8; 32] {
    let mut ipad = Zeroizing::new([0x36_u8; 64]);
    let mut opad = Zeroizing::new([0x5c_u8; 64]);
    for (index, &byte) in key.iter().enumerate() {
        ipad[index] ^= byte;
        opad[index] ^= byte;
    }
    let mut inner = Sha256::new();
    inner.update(&ipad[..]);
    inner.update(message);
    let inner_digest = Zeroizing::<[u8; 32]>::new(inner.finalize().into());
    let mut outer = Sha256::new();
    outer.update(&opad[..]);
    outer.update(&inner_digest[..]);
    outer.finalize().into()
}

// 保留 JSON 错误详情，统一归入无效数据。
// Preserve JSON error details under the invalid-data I/O category.
fn json_error(error: serde_json::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use watermark_core::KeyFile;

    #[test]
    fn password_and_legacy_key_verify_manifest_and_selected_files() {
        // RFC 4231 用例 1 的 20 字节密钥补零至接口要求的 32 字节。
        // Zero-pad the 20-byte key from RFC 4231 case 1 to the required 32 bytes.
        let mut vector_key = [0; 32];
        vector_key[..20].fill(0x0b);
        assert_eq!(
            hex_bytes(&hmac_sha256(&vector_key, b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );

        let dir = std::env::temp_dir().join(format!("pwc-evidence-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let original = dir.join("original.bin");
        let output = dir.join("output.bin");
        fs::write(&original, b"original").unwrap();
        fs::write(&output, b"watermarked").unwrap();
        let key = WatermarkKey::from_password("a long test password", Some([9; 16])).unwrap();
        let entry = EvidenceEntry {
            input_path: original.display().to_string(), output_path: output.display().to_string(),
            media_type: MediaType::Image, original_sha256: file_sha256(&original).unwrap(),
            output_sha256: file_sha256(&output).unwrap(), key_file_sha256: None,
            psnr: None, frame_count: None, worst_frame_index: None, worst_frame_psnr_db: None,
        };
        let manifest = dir.join("new.json");
        write_evidence_manifest(&manifest, vec![entry.clone()], &key, crate::release::current_release_metadata()).unwrap();
        let result = verify_evidence_manifest(&manifest, None, Some("a long test password"), Some(&output)).unwrap();
        assert_eq!((result.manifest_status.as_str(), result.selected_file_status.as_str()), ("ok", "matches_output"));
        assert_eq!(verify_evidence_manifest(&manifest, None, Some("incorrect password"), None).unwrap().manifest_status, "mismatch");
        assert_eq!(verify_evidence_manifest(&manifest, None, Some("incorrect password"), Some(&output)).unwrap().selected_file_status, "unverified");
        fs::write(&output, b"replaced").unwrap();
        let result = verify_evidence_manifest(&manifest, None, Some("a long test password"), Some(&output)).unwrap();
        assert_eq!((result.manifest_status.as_str(), result.selected_file_status.as_str()), ("ok", "mismatch"));

        let independent = WatermarkKey::random(KeyMode::Independent);
        write_evidence_manifest(&manifest, vec![entry.clone()], &independent, crate::release::current_release_metadata()).unwrap();
        let raw = fs::read_to_string(&manifest).unwrap();
        assert!(!raw.contains("\"kdfAlgorithm\"") && !raw.contains("\"iterations\""));

        // 旧版清单没有盐和 KDF 字段，其原始签名仍必须可用密钥文件核验。
        // Legacy manifests omit salt and KDF fields; their original signature must still verify with a key file.
        let unsigned = UnsignedEvidenceManifest { generated_at: "legacy".into(), hash_algorithm: "sha256".into(), signature_algorithm: "key-bound-sha256".into(), salt: None, kdf_algorithm: None, iterations: None, release: crate::release::current_release_metadata(), entries: vec![entry] };
        let mut material = Zeroizing::new(serde_json::to_vec(&unsigned).unwrap());
        material.extend_from_slice(&key.derived_key);
        let legacy = EvidenceManifest { unsigned, manifest_signature: hex_bytes(&Sha256::digest(&*material)) };
        let legacy_path = dir.join("legacy.json");
        fs::write(&legacy_path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let key_path = dir.join("legacy.key");
        key.to_key_file().write(&key_path).unwrap();
        let loaded = KeyFile::read(&key_path).unwrap().to_watermark_key().unwrap();
        assert_eq!(verify_evidence_manifest(&legacy_path, Some(&loaded), None, Some(&original)).unwrap().selected_file_status, "matches_original");
        assert_eq!(verify_evidence_manifest(&legacy_path, Some(&loaded), None, None).unwrap().manifest_status, "ok");
        assert!(verify_evidence_manifest(&legacy_path, None, Some("a long test password"), None).is_err());
        let _ = fs::remove_dir_all(dir);
    }
}
