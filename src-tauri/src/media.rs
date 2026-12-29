use std::path::Path;

use crate::models::MediaType;

/// 按扩展名白名单分流图片与视频，忽略 ASCII 大小写。
/// Route images and videos by an ASCII case-insensitive extension allowlist.
pub fn detect_media_type(path: &Path) -> Option<MediaType> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" => Some(MediaType::Image),
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" => Some(MediaType::Video),
        _ => None,
    }
}

/// 保留字母数字、连字符和下划线，按字符边界截至 120 个 UTF-8 字节，避开 Windows 设备名。
/// Keep alphanumerics, hyphens and underscores, truncate at a character boundary within 120 UTF-8 bytes and escape Windows device names.
pub fn safe_stem(path: &Path) -> String {
    let raw = path.file_stem().and_then(|value| value.to_str()).unwrap_or("media");
    let mut sanitized: String = raw
        .chars()
        .map(|ch| if ch.is_alphanumeric() || matches!(ch, '-' | '_') { ch } else { '_' })
        .collect();
    while sanitized.len() > 120 { sanitized.pop(); }
    if sanitized.is_empty() { return "media".into(); }
    if matches!(sanitized.to_ascii_uppercase().as_bytes(),
        b"CON" | b"PRN" | b"AUX" | b"NUL" |
        [b'C', b'O', b'M', b'1'..=b'9'] | [b'L', b'P', b'T', b'1'..=b'9'])
    {
        sanitized.insert(0, '_');
    }
    sanitized
}
