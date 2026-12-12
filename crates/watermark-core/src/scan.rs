use std::{fs, io::Cursor, path::Path};

use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::{
    error::{CoreError, Result},
    recovery::{self, RequestScope},
    watermark::{probe_embedded_header_image, validate_decode_pixel_count, PublicWatermarkHeader},
};

const MAX_METADATA_SNIPPETS: usize = 8;
const SNIPPET_RADIUS: usize = 220;
pub(crate) const MAX_SCAN_FILE_BYTES: u64 = 80_000_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyScanStatus {
    Detected,
    NotDetected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyScanDetection {
    pub kind: String,
    pub header: Option<PublicWatermarkHeader>,
    pub detector: String,
    pub label: String,
    pub content: String,
    pub confidence: String,
    pub needs_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyScanReport {
    pub status: PrivacyScanStatus,
    pub summary: String,
    pub detections: Vec<PrivacyScanDetection>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
struct Marker {
    keyword: &'static str,
    detector: &'static str,
    label: &'static str,
}

const MARKERS: &[Marker] = &[
    Marker { keyword: "c2pa", detector: "metadata", label: "C2PA / Content Credentials" },
    Marker { keyword: "content credentials", detector: "metadata", label: "C2PA / Content Credentials" },
    Marker { keyword: "com.adobe.cai", detector: "metadata", label: "Adobe Content Authenticity" },
    Marker { keyword: "synthid", detector: "metadata", label: "Google SynthID marker" },
    Marker { keyword: "stable diffusion", detector: "metadata", label: "Stable Diffusion generation metadata" },
    Marker { keyword: "automatic1111", detector: "metadata", label: "Stable Diffusion WebUI metadata" },
    Marker { keyword: "comfyui", detector: "metadata", label: "ComfyUI generation workflow" },
    Marker { keyword: "invokeai", detector: "metadata", label: "InvokeAI generation metadata" },
    Marker { keyword: "midjourney", detector: "metadata", label: "Midjourney metadata" },
    Marker { keyword: "dall-e", detector: "metadata", label: "DALL-E / OpenAI metadata" },
    Marker { keyword: "openai", detector: "metadata", label: "OpenAI metadata" },
    Marker { keyword: "ai-generated", detector: "metadata", label: "AI generation declaration" },
    Marker { keyword: "ai generated", detector: "metadata", label: "AI generation declaration" },
    Marker { keyword: "人工智能生成", detector: "metadata", label: "AI generation declaration" },
    Marker { keyword: "AI生成", detector: "metadata", label: "AI generation declaration" },
];

pub fn scan_image_file(input_path: impl AsRef<Path>) -> Result<PrivacyScanReport> {
    scan_image_file_with_cancellation(input_path, None)
}

pub fn scan_image_file_with_cancellation(input_path: impl AsRef<Path>, cancellation: Option<std::sync::Arc<dyn Fn() -> bool + Send + Sync>>) -> Result<PrivacyScanReport> {
    let _scope = RequestScope::enter_scan(cancellation);
    recovery::checkpoint()?;
    let input_path = input_path.as_ref();
    let metadata = fs::metadata(input_path)?;
    if exceeds_max_scan_file_bytes(metadata.len()) {
        return Err(CoreError::ScanFileTooLarge);
    }
    let bytes = fs::read(input_path)?;
    let reader = image::ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
    let (width, height) = reader.into_dimensions().map_err(|source| CoreError::ImageOpen { path: input_path.to_path_buf(), source })?;
    validate_decode_pixel_count(width, height)?;
    recovery::checkpoint()?;
    let image = image::load_from_memory(&bytes).map_err(|source| CoreError::ImageOpen {
        path: input_path.to_path_buf(),
        source,
    })?;
    let mut detections = Vec::new();

    if let Some(header) = probe_embedded_header_image(&image)? {
        // 这里仅公开水印头中的非敏感字段，因为本项目的正文载荷经过 ChaCha20-Poly1305 加密，不能也不应绕过密钥直接读取。
        // Only non-sensitive header fields are exposed here because this project's body payload is encrypted with ChaCha20-Poly1305 and must not be bypassed without the key.
        detections.push(PrivacyScanDetection {
            kind: "public_header".into(),
            header: Some(header.clone()),
            detector: "pww_frequency_header".into(),
            label: "本软件加密频域隐私水印".into(),
            content: format!(
                "检测到有效频域水印头；algorithm={}，salt={}，payload={} bytes，route_step={}，strength≈{:.1}，original={}×{}。具体水印文本已加密，需要 .key 文件或自定义密码解码。",
                header.algorithm,
                header.salt_hex,
                header.body_len,
                header.route_step,
                header.strength,
                header.original_width.map(|value| value.to_string()).unwrap_or_else(|| "unknown".into()),
                header.original_height.map(|value| value.to_string()).unwrap_or_else(|| "unknown".into())
            ),
            confidence: "high".into(),
            needs_key: true,
        });
    }

    detections.extend(scan_metadata_markers(&bytes)?);

    recovery::checkpoint()?;
    if !detections.iter().any(|item| item.kind == "public_header") {
        return Ok(PrivacyScanReport {
            status: PrivacyScanStatus::NotDetected,
            summary: "未检测出隐私水印，但不确保图片一定不存在隐私水印；部分 AI 水印、专有隐写算法或强加密载荷需要原厂模型、密钥或更高成本的取证流程才能验证。".into(),
            detections,
            width: Some(image.width()),
            height: Some(image.height()),
        });
    }

    Ok(PrivacyScanReport {
        status: PrivacyScanStatus::Detected,
        summary: build_detected_summary(&detections),
        detections,
        width: Some(image.width()),
        height: Some(image.height()),
    })
}

fn scan_metadata_markers(bytes: &[u8]) -> Result<Vec<PrivacyScanDetection>> {
    let mut detections = Vec::new();
    let lower = ascii_lowercase(bytes)?;

    for marker in MARKERS {
        recovery::checkpoint()?;
        let keyword = marker.keyword.as_bytes();
        let search_space = if keyword.iter().all(u8::is_ascii) {
            lower.as_slice()
        } else {
            bytes
        };

        if let Some(index) = find_subslice(search_space, keyword) {
            // 元数据水印通常以 XMP/PNG 文本块/EXIF 字符串出现，截取上下文比只报告命中词更利于用户判断来源。
            // Metadata watermarks are commonly stored as XMP, PNG text chunks, or EXIF strings, so returning context is more useful than returning only the matched keyword.
            detections.push(PrivacyScanDetection {
                kind: "keyword_clue".into(),
                header: None,
                detector: marker.detector.into(),
                label: marker.label.into(),
                content: sanitize_snippet(bytes, index, marker.keyword.len()),
                confidence: "unverified".into(),
                needs_key: false,
            });
        }
        if detections.len() >= MAX_METADATA_SNIPPETS {
            break;
        }
    }

    if detections.len() < MAX_METADATA_SNIPPETS {
        detections.extend(scan_stable_diffusion_parameter_block(bytes, &lower, detections.len()));
    }

    recovery::checkpoint()?;
    Ok(detections)
}

fn scan_stable_diffusion_parameter_block(
    bytes: &[u8],
    lower: &[u8],
    existing_count: usize,
) -> Vec<PrivacyScanDetection> {
    let Some(parameters_index) = find_subslice(lower, b"parameters") else {
        return Vec::new();
    };
    let nearby_start = parameters_index.saturating_sub(SNIPPET_RADIUS);
    let nearby_end = (parameters_index + SNIPPET_RADIUS * 2).min(lower.len());
    let nearby = &lower[nearby_start..nearby_end];
    let looks_like_generation_params = nearby.windows(b"negative prompt".len()).any(|w| w == b"negative prompt")
        || nearby.windows(b"sampler".len()).any(|w| w == b"sampler")
        || nearby.windows(b"cfg scale".len()).any(|w| w == b"cfg scale")
        || nearby.windows(b"steps:".len()).any(|w| w == b"steps:");

    if !looks_like_generation_params || existing_count >= MAX_METADATA_SNIPPETS {
        return Vec::new();
    }

    vec![PrivacyScanDetection {
        kind: "keyword_clue".into(),
        header: None,
        detector: "metadata".into(),
        label: "Stable Diffusion 参数块".into(),
        content: sanitize_snippet(bytes, parameters_index, b"parameters".len()),
        confidence: "unverified".into(),
        needs_key: false,
    }]
}

fn build_detected_summary(_detections: &[PrivacyScanDetection]) -> String {
    // 关键词只是线索，不能作为元数据或签名已经验证的证据。
    // Keyword matches are clues, not proof that metadata or signatures were verified.
    "检测到本软件的公开水印头；关键词线索未经验证。".into()
}

fn ascii_lowercase(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut lower = Vec::with_capacity(bytes.len());
    for chunk in bytes.chunks(64 * 1024) {
        recovery::checkpoint()?;
        lower.extend(chunk.iter().map(|byte| byte.to_ascii_lowercase()));
    }
    Ok(lower)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.chunks(64 * 1024).enumerate().find_map(|(index, _)| {
        if recovery::stopped() { return None; }
        let start = index * 64 * 1024;
        let end = (start + 64 * 1024 + needle.len() - 1).min(haystack.len());
        haystack[start..end].windows(needle.len()).position(|window| window == needle).map(|offset| start + offset)
    })
}

fn sanitize_snippet(bytes: &[u8], index: usize, keyword_len: usize) -> String {
    let start = index.saturating_sub(SNIPPET_RADIUS);
    let end = (index + keyword_len + SNIPPET_RADIUS).min(bytes.len());
    let raw = String::from_utf8_lossy(&bytes[start..end]);
    let mut snippet = String::with_capacity(raw.len());

    for ch in raw.chars() {
        if ch.is_control() {
            if !snippet.ends_with(' ') {
                snippet.push(' ');
            }
        } else {
            snippet.push(ch);
        }
    }

    let compact = snippet.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = compact.trim_matches(|ch: char| !ch.is_alphanumeric() && !ch.is_ascii_punctuation() && !ch.is_whitespace());
    debug!(chars = trimmed.chars().count(), "提取到疑似水印元数据上下文");
    trimmed.chars().take(520).collect()
}

pub(crate) fn exceeds_max_scan_file_bytes(len: u64) -> bool {
    len > MAX_SCAN_FILE_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_byte_limit_rejects_over_80mb() {
        assert!(!exceeds_max_scan_file_bytes(80_000_000));
        assert!(exceeds_max_scan_file_bytes(80_000_001));
    }

    #[test]
    fn keyword_is_only_a_clue_and_scanning_can_be_cancelled() {
        use std::io::Write;
        use std::sync::{atomic::{AtomicUsize, Ordering}, Arc};
        let path = std::env::temp_dir().join(format!("pwc-scan-{}.png", std::process::id()));
        image::RgbaImage::from_pixel(32, 32, image::Rgba([0, 0, 0, 255])).save(&path).unwrap();
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(b"c2pa").unwrap();
        file.write_all(&vec![b'x'; 1024 * 1024]).unwrap();
        drop(file);
        let report = scan_image_file(&path).unwrap();
        assert_eq!(report.status, PrivacyScanStatus::NotDetected);
        assert!(report.detections.iter().any(|item| item.kind == "keyword_clue" && item.confidence == "unverified"));
        let checks = Arc::new(AtomicUsize::new(0));
        let counter = checks.clone();
        let result = scan_image_file_with_cancellation(&path, Some(Arc::new(move || counter.fetch_add(1, Ordering::Relaxed) >= 8)));
        assert!(matches!(result, Err(CoreError::Cancelled)));
        fs::remove_file(path).unwrap();
    }
}
