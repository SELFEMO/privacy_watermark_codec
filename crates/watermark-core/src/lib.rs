//! 频域水印编解码、密钥管理、几何恢复与隐私扫描。
//! Frequency-domain watermarking, key management, geometric recovery and privacy scanning.
//! 文件操作使用顶层入口，直接调用低阶模块须满足其尺寸和格式约束。
//! Use crate entry points for files. Direct callers of primitives must honor their size and format constraints.
pub mod bch;
pub mod crypto;
pub mod dct;
pub mod dwt_qim;
pub mod error;
pub mod fingerprint;
pub mod keyfile;
pub mod payload;
pub mod recovery;
pub mod scan;
pub mod sync;
pub mod watermark;

mod pilot;
mod spectral;

pub use error::{CoreError, Result};
pub use fingerprint::{PartitionFingerprint, TamperRegion};
pub use keyfile::{KeyFile, KeyMode, KeySource, WatermarkKey};
pub use recovery::{RecoveryMode, RecoveryOptions};
pub use scan::{
    scan_image_file, scan_image_file_with_cancellation, PrivacyScanDetection, PrivacyScanReport,
    PrivacyScanStatus,
};
pub use sync::SyncRegistration;
pub use watermark::{
    calculate_rgb_psnr_between_image_files, embed_image_file, embed_image_file_with_auto_strength,
    embed_image_file_with_sync, extract_image_file, extract_image_file_with_options,
    extract_image_file_with_progress, extract_image_file_with_recovery, EmbedOptions, EmbedReport,
    ExtractOptions, ExtractReport, GeometrySearchProgress, IntegrityStatus, PublicWatermarkHeader,
    TemporalContext,
};

