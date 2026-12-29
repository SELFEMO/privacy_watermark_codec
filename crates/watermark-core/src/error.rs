//! 区分文件与容量限制、恢复中断、密钥错误和认证失败。
//! Distinguishes file and capacity limits, interrupted recovery, key errors and authentication failures.
use std::path::PathBuf;

/// 错误描述本次操作的结果。
/// Errors describe the outcome of this attempt.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// 保留输入路径和解码错误。
    /// Preserves the input path and decoder error.
    #[error("无法读取图像：{path}；原因：{source}")]
    ImageOpen {
        path: PathBuf,
        #[source]
        source: image::ImageError,
    },

    /// 保留输出路径和写入错误。
    /// Preserves the output path and write error.
    #[error("无法保存图像：{path}；原因：{source}")]
    ImageSave {
        path: PathBuf,
        #[source]
        source: image::ImageError,
    },

    /// 按可用的 8×8 载荷块计量容量。
    /// Capacity counts usable 8×8 payload blocks.
    #[error("图像载荷容量不足：需要至少 {required_blocks} 个可写入载荷的 8×8 块，当前只有 {available_blocks} 个。请缩短水印文本、降低分区指纹开销，或使用更高分辨率的图片/视频")]
    InsufficientCapacity {
        required_blocks: usize,
        available_blocks: usize,
    },

    /// 编码与恢复的最小边长不同。
    /// Embedding and recovery have distinct minimum side lengths.
    #[error("图像尺寸不足；编码至少需要 256×256 像素，受攻击媒体解码至少需保留 128×128 像素")]
    ImageTooSmall,

    /// 像素总量超出预算。
    /// Pixel count exceeds the budget.
    #[error("图像像素数 {pixels} 超过上限 {limit} / Image pixel count {pixels} exceeds limit {limit}")]
    ImageTooLarge { pixels: u64, limit: u64 },

    /// 扫描按文件字节数限额。
    /// The scan limit counts file bytes.
    #[error("扫描文件超过 {} 字节上限", crate::scan::MAX_SCAN_FILE_BYTES)]
    ScanFileTooLarge,

    /// 本次未找到有效头，仍可能存在水印。
    /// No valid header was found. A watermark may still be present.
    #[error(
        "未检测到通过校验的水印头；图片可能没有本软件水印，也可能超出当前恢复范围，可尝试深入恢复"
    )]
    HeaderNotFound,

    /// 已识别结构，未恢复可信正文。
    /// A recognized structure yielded no trustworthy body.
    #[error("已识别到水印结构，但正文无法通过纠错与认证；图片可能被过度遮挡、压缩或修改")]
    PayloadCorrupted,

    /// 公开盐值排除了该密钥文件。
    /// The public salt rules out this key file.
    #[error("密钥文件与媒体中的水印盐值不匹配")]
    SaltMismatch,

    /// 所给密钥无法认证密文。
    /// The supplied key failed to authenticate the ciphertext.
    #[error("密码或密钥错误，无法解密水印内容")]
    DecryptionFailed,

    /// 密钥文件违反格式或参数约束。
    /// The key file violates format or parameter constraints.
    #[error("密钥文件格式无效：{0}")]
    InvalidKeyFile(String),

    /// 调用参数不满足操作要求。
    /// An argument violates operation requirements.
    #[error("参数无效：{0}")]
    InvalidArgument(String),

    /// 保留 JSON 编解码错误。
    /// Preserves JSON encoding and decoding errors.
    #[error("序列化失败：{0}")]
    Serialization(#[from] serde_json::Error),

    /// 预算耗尽，不能据此判断没有水印。
    /// Exhausting the search budget cannot prove absence.
    #[error("已达到几何恢复时间上限；可选择深入恢复，超时不表示图片没有水印")]
    RecoveryTimeout,

    /// 调用方请求停止。
    /// The caller requested a stop.
    #[error("任务已取消")]
    Cancelled,

    /// 保留底层流或文件系统错误。
    /// Preserves stream or filesystem errors.
    #[error("I/O 操作失败：{0}")]
    Io(#[from] std::io::Error),
}

/// 核心库统一使用此结果类型。
/// Core operations share this result type.
pub type Result<T> = std::result::Result<T, CoreError>;

#[cfg(test)]
mod tests {
    use super::CoreError;

    #[test]
    fn header_not_found_does_not_claim_definite_absence() {
        let message = CoreError::HeaderNotFound.to_string();
        assert!(message.contains("可能"));
        assert!(message.contains("深入恢复"));
    }
}
