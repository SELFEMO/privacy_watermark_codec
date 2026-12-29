use serde::{Deserialize, Serialize};
use watermark_core::{
    IntegrityStatus, KeyMode, PrivacyScanDetection, PrivacyScanStatus, SyncRegistration,
    TamperRegion,
};

/// 批量编码的 camelCase 入参。调试输出隐藏水印正文与自定义口令。
/// Batch encoding uses camelCase fields. Debug output redacts the watermark text and custom password.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodeRequest {
    pub input_paths: Vec<String>,
    pub output_dir: String,
    pub text: String,
    pub key_mode: KeyMode,
    pub custom_password: Option<String>,
    pub write_key_file: bool,
    pub strength: f32,
    pub frame_parallelism: Option<usize>,
    pub task_id: Option<String>,
}

impl std::fmt::Debug for EncodeRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncodeRequest")
            .field("input_paths", &self.input_paths)
            .field("output_dir", &self.output_dir)
            .field("text", &"[REDACTED]")
            .field("key_mode", &self.key_mode)
            .field("custom_password", &"[REDACTED]")
            .field("write_key_file", &self.write_key_file)
            .field("strength", &self.strength)
            .field("frame_parallelism", &self.frame_parallelism)
            .field("task_id", &self.task_id)
            .finish()
    }
}

/// 单项输出路径与质量指标。先检查成功标记，再使用结果路径。
/// Per-item output paths and quality metrics. Check success before using the output path.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodeItemResult {
    pub input_path: String,
    pub output_path: String,
    pub key_path: Option<String>,
    pub manifest_path: Option<String>,
    pub media_type: MediaType,
    pub psnr: Option<f64>,
    pub frame_count: Option<usize>,
    pub worst_frame_index: Option<usize>,
    pub worst_frame_psnr_db: Option<f64>,
    pub succeeded: bool,
    pub error: Option<String>,
}

/// 批次共享密钥和清单独立于单项结果，清单写入失败单独报告。
/// Batch keys and manifests are separate from item results, with manifest errors reported independently.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodeResponse {
    pub output_root: String,
    pub items: Vec<EncodeItemResult>,
    pub shared_key_path: Option<String>,
    pub manifest_path: Option<String>,
    pub manifest_error: Option<String>,
    pub cancelled: bool,
}

/// 合并 keyFile 与 keyFiles 后去重，有文件时优先使用文件密钥。
/// Merge and deduplicate keyFile and keyFiles. File keys take precedence when supplied.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecodeRequest {
    pub input_paths: Vec<String>,
    pub key_file: Option<String>,
    pub key_files: Option<Vec<String>>,
    pub custom_password: Option<String>,
    pub frame_parallelism: Option<usize>,
    pub recovery_mode: Option<watermark_core::RecoveryMode>,
    pub task_id: Option<String>,
}

impl std::fmt::Debug for DecodeRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecodeRequest")
            .field("input_paths", &self.input_paths)
            .field("key_file", &self.key_file)
            .field("key_files", &self.key_files)
            .field("custom_password", &"[REDACTED]")
            .field("frame_parallelism", &self.frame_parallelism)
            .field("recovery_mode", &self.recovery_mode)
            .field("task_id", &self.task_id)
            .finish()
    }
}

/// 时间轴异常在 IPC 中用 snake_case 区分插入、删除、替换、重复和乱序。
/// The IPC uses snake_case for insertions, deletions, replacements, duplicates and reordered frames.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TimelineAnomalyKind {
    Insertion,
    Deletion,
    Replacement,
    Duplicate,
    OutOfOrder,
}

/// 物理帧和预期帧均用从 1 开始的闭区间，缺少对应帧的一侧留空。
/// Physical and expected frames use one-based inclusive ranges. The unmatched side is absent.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimelineAnomalyRange {
    pub kind: TimelineAnomalyKind,
    pub physical_start_frame: Option<usize>,
    pub physical_end_frame: Option<usize>,
    pub expected_start_frame: Option<usize>,
    pub expected_end_frame: Option<usize>,
    pub count: usize,
}

// 像素数单独传递，前端可用当前语言显示实际值和限制，而不依赖解析错误文本。
// Passing pixel counts separately lets the frontend show the actual value and limit in the current language without parsing error text.
#[derive(Debug, Clone, Serialize)]
pub struct ImagePixels {
    pub actual: u64,
    pub limit: u64,
}

/// 视频字段平铺至单项结果。全帧水印认证与内容指纹完整性独立判断。
/// Video fields serialize inline. Authentication of all frame watermarks is independent of content fingerprint integrity.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoDecodeMetrics {
    pub frame_count: Option<usize>,
    pub expected_frame_count: Option<usize>,
    pub valid_frames: Option<usize>,
    pub modified_frames: Option<usize>,
    pub missing_frames: Option<usize>,
    pub inserted_frames: Option<usize>,
    pub deleted_frames: Option<usize>,
    pub duplicate_frames: Option<usize>,
    pub out_of_order_frames: Option<usize>,
    pub replaced_frames: Option<usize>,
    pub unreadable_frames: Option<usize>,
    pub transformed_frames: Option<usize>,
    pub all_frames_authenticated: Option<bool>,
    pub uncertain_frames: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_timed_out: Option<bool>,
}

/// 流式事件与最终响应共用此结构，图片和视频按媒体类型解释可选字段。
/// Streamed events and the final response share this schema. Media type determines which optional fields apply.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecodeItemResult {
    pub input_path: String,
    pub succeeded: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_pixels: Option<ImagePixels>,
    pub media_type: MediaType,
    pub text: String,
    pub integrity: IntegrityStatus,
    pub fingerprint_distance: Option<u32>,
    pub corrected_codewords: usize,
    #[serde(flatten)]
    pub video: VideoDecodeMetrics,
    pub timeline_anomalies: Vec<TimelineAnomalyRange>,
    pub tamper_regions: Vec<TamperRegion>,
    pub sync_registration: Option<SyncRegistration>,
}

/// 保留已处理项的有序快照，供界面核对逐项事件。
/// Keep an ordered snapshot of processed items for reconciliation with streamed events.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecodeResponse {
    pub items: Vec<DecodeItemResult>,
    /// 取消时仅返回已完成项，正在处理的文件不计为失败。
    /// Cancellation returns completed items only. The interrupted file does not count as a failure.
    pub cancelled: bool,
}

/// 用任务标识和文件序号关联单项结果与当前批次。
/// Associate one result with its batch by task ID and file position.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecodeItemEvent {
    pub task_id: Option<String>,
    pub current: usize,
    pub total: usize,
    pub item: DecodeItemResult,
}

/// 输入路径按批次扫描，任务标识关联取消和进度。
/// Scan input paths as one batch, using the task ID for cancellation and progress.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanRequest {
    pub input_paths: Vec<String>,
    pub task_id: Option<String>,
}

/// 单图检测结果区分扫描状态、命中详情与读取错误。
/// Separate scan status, detections and read errors for each image.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanItemResult {
    pub input_path: String,
    pub status: PrivacyScanStatus,
    pub summary: String,
    pub detections: Vec<PrivacyScanDetection>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_pixels: Option<ImagePixels>,
}

/// 取消时保留已完成的扫描项，并单独标明批次中止。
/// Retain completed scans and indicate batch cancellation separately.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResponse {
    pub items: Vec<ScanItemResult>,
    pub cancelled: bool,
}

/// 密钥文件或口令用于核验清单，可另选文件比对原件和输出摘要。
/// Verify a manifest with a key file or password and optionally compare a selected file with original and output digests.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifyEvidenceRequest {
    pub manifest_path: String,
    pub key_file: Option<String>,
    pub custom_password: Option<String>,
    pub selected_file_path: Option<String>,
}

impl std::fmt::Debug for VerifyEvidenceRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifyEvidenceRequest")
            .field("manifest_path", &self.manifest_path)
            .field("key_file", &self.key_file)
            .field("custom_password", &"[REDACTED]")
            .field("selected_file_path", &self.selected_file_path)
            .finish()
    }
}

/// 后端以 snake_case 上报运行、完成、部分失败或取消，命令异常由界面处理。
/// The backend reports running, completion, item errors or cancellation in snake_case. The UI handles command errors.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskOutcome {
    Running,
    Completed,
    CompletedWithErrors,
    Cancelled,
}

/// 文件内进度可按帧或几何候选细分，批次计数始终以文件为单位。
/// Frames or geometry candidates refine progress within a file while batch counts remain in files.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProgressUnitKind {
    File,
    Frame,
    Geometry,
}

/// current 和 total 对应文件，unitCurrent 和 unitTotal 对应当前阶段的工作单元。
/// current and total count files. unitCurrent and unitTotal count work units in the current phase.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgressEvent {
    pub task_id: Option<String>,
    pub task: TaskProgressKind,
    pub phase: String,
    pub message: String,
    pub current: usize,
    pub total: usize,
    pub percent: f64,
    pub current_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<TaskOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_fraction: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files_succeeded: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files_failed: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_kind: Option<ProgressUnitKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_current: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_total: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit_label: Option<String>,
}

/// 按 taskId 定位当前注册的取消标记。
/// Address the active cancellation flag by taskId.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelTaskRequest {
    pub task_id: String,
}

/// 共用进度通道按任务种类区分编码、解码与扫描。
/// Distinguish encoding, decoding and scanning on the shared progress channel.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskProgressKind {
    Encode,
    Decode,
    Scan,
}

/// 媒体类别决定处理流程与结果字段，使用 snake_case 传输。
/// Media type selects the processing path and result fields and uses snake_case on the wire.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaType {
    Image,
    Video,
}
