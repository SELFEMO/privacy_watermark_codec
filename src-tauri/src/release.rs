use serde::{Deserialize, Serialize};

/// 发布方声明的签名与摘要随证据清单保存，便于追溯构建来源。
/// Keep declared signatures and digests in evidence manifests for build provenance.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleasePackageSigningMetadata {
    pub signature_algorithm: String,
    pub signer: String,
    pub signature: String,
    pub artifact_sha256: String,
    pub manifest_sha256: String,
}

/// 更新检查与证据记录共用同一份发布信息。
/// Update checks and evidence records use the same release metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseMetadata {
    pub automatic_update: bool,
    pub manifest_url: String,
    pub package_signing: ReleasePackageSigningMetadata,
}

/// 向界面返回本次构建的更新入口和签名声明。
/// Return the build's update settings and signing declarations to the UI.
#[tauri::command]
pub fn get_release_metadata() -> ReleaseMetadata {
    current_release_metadata()
}

/// 编译时读取 PWC_*，仅 HTTPS 前缀、非空签名和两个 64 位十六进制摘要齐备时启用更新。
/// Read build-time PWC_* values. Updates require an HTTPS prefix, a nonempty signature and two 64-digit hex digests.
pub fn current_release_metadata() -> ReleaseMetadata {
    let manifest_url = option_env!("PWC_UPDATE_MANIFEST_URL")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let signature = option_env!("PWC_RELEASE_SIGNATURE")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let artifact_sha256 = option_env!("PWC_RELEASE_ARTIFACT_SHA256")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let manifest_sha256 = option_env!("PWC_RELEASE_MANIFEST_SHA256")
        .unwrap_or_default()
        .trim()
        .to_owned();
    let signer = option_env!("PWC_RELEASE_SIGNER")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("local-build")
        .to_owned();
    let valid_hash = |hash: &str| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());

    // 只有同时声明更新清单地址和发布包签名时才允许前端展示自动更新入口，避免未签名包被误当作可信更新源。
    // Automatic update is exposed only when both a manifest URL and package signature are declared, preventing unsigned packages from being treated as trusted updates.
    ReleaseMetadata {
        automatic_update: manifest_url.starts_with("https://")
            && !signature.is_empty()
            && valid_hash(&artifact_sha256)
            && valid_hash(&manifest_sha256),
        manifest_url,
        package_signing: ReleasePackageSigningMetadata {
            signature_algorithm: if signature.is_empty() { "none" } else { "detached-signature-sha256" }.into(),
            signer,
            signature,
            artifact_sha256,
            manifest_sha256,
        },
    }
}
