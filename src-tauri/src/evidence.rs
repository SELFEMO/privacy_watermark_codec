use std::{
    fs,
    io::{self, Read},
    path::Path,
};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use watermark_core::WatermarkKey;

use crate::{models::MediaType, release::ReleaseMetadata};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EvidenceManifest {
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
    manifest_signature: String,
}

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

pub fn write_evidence_manifest(
    path: &Path,
    entries: Vec<EvidenceEntry>,
    signing_key: &WatermarkKey,
    release: ReleaseMetadata,
) -> io::Result<()> {
    let unsigned = UnsignedEvidenceManifest {
        generated_at: Utc::now().to_rfc3339(),
        hash_algorithm: "sha256".into(),
        signature_algorithm: "key-bound-sha256".into(),
        salt: Some(hex_bytes(&signing_key.salt)),
        kdf_algorithm: Some("PBKDF2-HMAC-SHA256".into()),
        iterations: Some(signing_key.iterations),
        release,
        entries,
    };
    let unsigned_json = serde_json::to_vec(&unsigned).map_err(json_error)?;
    let mut material = unsigned_json;
    material.extend_from_slice(&signing_key.derived_key);
    let manifest = EvidenceManifest {
        generated_at: unsigned.generated_at,
        hash_algorithm: unsigned.hash_algorithm,
        signature_algorithm: unsigned.signature_algorithm,
        salt: unsigned.salt,
        kdf_algorithm: unsigned.kdf_algorithm,
        iterations: unsigned.iterations,
        release: unsigned.release,
        entries: unsigned.entries,
        manifest_signature: hex_sha256(&material),
    };
    let content = serde_json::to_string_pretty(&manifest).map_err(json_error)?;

    // 清单签名绑定派生密钥而不写出密钥本身，使原文件哈希、输出哈希与持钥者形成可验证的证据链。
    // The manifest signature is bound to the derived key without writing the key, linking original hashes, output hashes, and key possession into an evidence chain.
    fs::write(path, content)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceVerifyResult {
    pub status: String,
    pub manifest_status: String,
    pub selected_file_status: String,
    pub selected_file_sha256: Option<String>,
}

pub fn verify_evidence_manifest(
    path: &Path,
    key: Option<&WatermarkKey>,
    password: Option<&str>,
    selected_file: Option<&Path>,
) -> io::Result<EvidenceVerifyResult> {
    let content = fs::read_to_string(path)?;
    let manifest: EvidenceManifest = serde_json::from_str(&content).map_err(json_error)?;
    let observed_signature = manifest.manifest_signature.clone();
    let unsigned = UnsignedEvidenceManifest {
        generated_at: manifest.generated_at,
        hash_algorithm: manifest.hash_algorithm,
        signature_algorithm: manifest.signature_algorithm,
        salt: manifest.salt,
        kdf_algorithm: manifest.kdf_algorithm,
        iterations: manifest.iterations,
        release: manifest.release,
        entries: manifest.entries,
    };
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
        derived = watermark_core::crypto::derive_key(password.as_bytes(), &salt, iterations);
        &derived
    };
    let valid = match unsigned.signature_algorithm.as_str() {
        "key-bound-sha256" => {
            let mut material = unsigned_json;
            material.extend_from_slice(key);
            hex_sha256(&material) == observed_signature
        },
        _ => return Err(io::Error::new(io::ErrorKind::InvalidData, "不支持的清单认证算法")),
    };
    let status = if valid {
        "ok"
    } else {
        "mismatch"
    };
    // 核验只返回 ok/mismatch，不回传密钥或清单签名材料，避免把持钥校验码变成密钥泄漏通道。
    // Verification returns only ok/mismatch and never echoes the key or signature material, so the check cannot become a key leak.
    let selected_file_sha256 = selected_file.map(file_sha256).transpose()?;
    let selected_file_status = match &selected_file_sha256 {
        None => "not_checked",
        Some(hash) if unsigned.entries.iter().any(|entry| &entry.original_sha256 == hash) => "matches_original",
        Some(hash) if unsigned.entries.iter().any(|entry| &entry.output_sha256 == hash) => "matches_output",
        Some(_) => "mismatch",
    };
    Ok(EvidenceVerifyResult { status: status.into(), manifest_status: status.into(), selected_file_status: selected_file_status.into(), selected_file_sha256 })
}

fn decode_hex(value: &str) -> io::Result<Vec<u8>> {
    if value.len() % 2 != 0 || !value.is_ascii() { return Err(io::Error::new(io::ErrorKind::InvalidData, "无效十六进制")); }
    value.as_bytes().chunks_exact(2).map(|pair| {
        let digit = |b: u8| (b as char).to_digit(16).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "无效十六进制"));
        Ok((digit(pair[0])? * 16 + digit(pair[1])?) as u8)
    }).collect()
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        output.push_str(&format!("{byte:02x}"));
    }
    output
}

fn json_error(error: serde_json::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use watermark_core::KeyFile;

    #[test]
    fn password_and_legacy_key_verify_manifest_and_selected_files() {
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
        fs::write(&output, b"replaced").unwrap();
        let result = verify_evidence_manifest(&manifest, None, Some("a long test password"), Some(&output)).unwrap();
        assert_eq!((result.manifest_status.as_str(), result.selected_file_status.as_str()), ("ok", "mismatch"));

        // 旧版清单没有盐和 KDF 字段，其原始签名仍必须可用密钥文件核验。
        // Legacy manifests omit salt and KDF fields; their original signature must still verify with a key file.
        let unsigned = UnsignedEvidenceManifest { generated_at: "legacy".into(), hash_algorithm: "sha256".into(), signature_algorithm: "key-bound-sha256".into(), salt: None, kdf_algorithm: None, iterations: None, release: crate::release::current_release_metadata(), entries: vec![entry] };
        let mut material = serde_json::to_vec(&unsigned).unwrap();
        material.extend_from_slice(&key.derived_key);
        let legacy = EvidenceManifest { generated_at: unsigned.generated_at, hash_algorithm: unsigned.hash_algorithm, signature_algorithm: unsigned.signature_algorithm, salt: None, kdf_algorithm: None, iterations: None, release: unsigned.release, entries: unsigned.entries, manifest_signature: hex_sha256(&material) };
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
