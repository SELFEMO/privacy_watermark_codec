//! 内置 FFmpeg 与 FFprobe 保留可变帧率时序，支持无损封装、逐帧认证和时间轴对齐。
//! Bundled FFmpeg and FFprobe preserve variable frame timing for lossless muxing, frame authentication and timeline alignment.
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;
use tracing::info;
use watermark_core::{
    calculate_rgb_psnr_between_image_files, crypto::random_bytes,
    embed_image_file_with_auto_strength, keyfile::DecodeKeys, CoreError, EmbedOptions,
    ExtractOptions, ExtractReport, IntegrityStatus, RecoveryMode, RecoveryOptions, SyncRegistration,
    TamperRegion, TemporalContext, WatermarkKey,
};

use crate::{
    cancellation::CancellationToken,
    ffmpeg,
    models::{
        ProgressUnitKind, TaskOutcome, TaskProgressKind, TimelineAnomalyKind, TimelineAnomalyRange,
    },
    progress::{batch_percent, emit_progress_detailed, ProgressDetail},
    storage,
};
use tauri::AppHandle;

// 按 8,000 帧全高清画面的总像素量设限，约为 165.9 亿像素。
// Budget about 16.59 billion pixels, equivalent to 8,000 Full HD frames.
const MAX_VIDEO_PIXEL_FRAMES: u64 = 1920 * 1080 * 8_000;
const MIN_BUDGET_PIXELS_PER_FRAME: u64 = 640 * 360;
const MAX_VIDEO_FRAMES: usize = 30_000;
// 成品中质量最差的一帧也必须严格超过 40 dB。
// Even the worst output frame must strictly exceed 40 dB.
const MIN_VIDEO_PSNR_DB: f64 = 40.0;
// 抽帧、拼接和封装共用微秒时基，避免按固定帧率推算时长。
// Use microsecond ticks for extraction, concatenation and muxing to preserve variable durations.
const TIMELINE_TICKS_PER_SECOND: i64 = 1_000_000;

/// 将界面强度限制在 3 至 20，作为核心自动降强的起点。
/// Clamp UI strength to 3 through 20 before the core's automatic strength reduction.
pub fn effective_video_strength(ui: f32) -> f32 {
    ui.clamp(3.0, 20.0)
}

/// 在原生路径前加 file:，防止前导短横线或冒号被解释为选项或其他协议。
/// Prefix native paths with file: so leading dashes and colons cannot select options or other protocols.
pub(crate) fn ffmpeg_file_arg(path: &Path) -> OsString {
    let mut arg = OsString::from("file:");
    arg.push(path.as_os_str());
    arg
}

// 每帧至少按 640×360 计费，饱和乘法防止超大帧数使预算回绕。
// Charge at least 640×360 pixels per frame and saturate products to prevent wraparound.
fn video_pixel_frames(width: u32, height: u32, frame_count: usize) -> u64 {
    u64::from(width)
        .saturating_mul(u64::from(height))
        .max(MIN_BUDGET_PIXELS_PER_FRAME)
        .saturating_mul(frame_count as u64)
}

/// 帧数和累计像素量分别设限，任一超限即拒绝。
/// Enforce independent frame and pixel limits and reject clips exceeding either.
pub(crate) fn exceeds_max_video_pixel_frames(width: u32, height: u32, frame_count: usize) -> bool {
    frame_count > MAX_VIDEO_FRAMES || video_pixel_frames(width, height, frame_count) > MAX_VIDEO_PIXEL_FRAMES
}

/// frame_parallelism 指并发处理的帧数上限，受可用 CPU 数约束。
/// frame_parallelism caps concurrent frame processing subject to available CPUs.
#[derive(Debug, Clone, Copy)]
pub struct VideoProcessingOptions {
    pub frame_parallelism: usize,
}

/// 视频各阶段共用同一批次文件位置，文件索引从零开始。
/// All video stages share a zero-based file position in the batch.
#[derive(Debug, Clone)]
pub struct VideoProgressContext {
    pub task_id: Option<String>,
    pub task: TaskProgressKind,
    pub file_index: usize,
    pub file_total: usize,
    pub file_path: String,
}

struct ProgressSlice {
    phase: &'static str,
    message: &'static str,
    start_fraction: f64,
    end_fraction: f64,
}

impl VideoProgressContext {
    /// 以帧数细分当前文件的进度，批次仍按文件折算。
    /// Use frames for within-file progress while weighting the batch by files.
    fn emit(
        &self,
        app: &AppHandle,
        phase: &str,
        message: impl Into<String>,
        file_fraction: f64,
        current: usize,
        total: usize,
    ) {
        self.emit_units(
            app,
            phase,
            message,
            file_fraction,
            ProgressUnitKind::Frame,
            current,
            total,
            None,
        );
    }

    /// 将单元计数及标签附到当前文件的进度事件。
    /// Attach unit counts and labels to the current file's progress event.
    fn emit_units(
        &self,
        app: &AppHandle,
        phase: &str,
        message: impl Into<String>,
        file_fraction: f64,
        unit_kind: ProgressUnitKind,
        unit_current: usize,
        unit_total: usize,
        unit_label: Option<String>,
    ) {
        let total_files = self.file_total.max(1);
        // current/total 只报文件位置；帧或几何候选必须走 unit*，否则 UI 会把 512/1025 当成文件数。
        // current/total stay on the file position; frame or geometry candidates must use unit* so the UI cannot treat 512/1025 as a file count.
        emit_progress_detailed(
            app,
            self.task_id.clone(),
            self.task,
            phase,
            message,
            ProgressDetail {
                current: (self.file_index + 1).min(total_files),
                total: total_files,
                percent: batch_percent(self.file_index, self.file_total, file_fraction),
                current_path: Some(self.file_path.clone()),
                outcome: TaskOutcome::Running,
                file_fraction: Some(file_fraction.clamp(0.0, 1.0)),
                files_succeeded: None,
                files_failed: None,
                unit_kind: Some(unit_kind),
                unit_current: Some(unit_current),
                unit_total: Some(unit_total),
                unit_label,
            },
        );
    }
}

/// 报告成品帧总数及最低 RGB PSNR，最差帧序号从 1 开始。
/// Report the output frame count and minimum RGB PSNR with a one-based worst-frame number.
#[derive(Debug, Clone)]
pub struct VideoEncodeReport {
    pub frame_count: usize,
    pub worst_frame_index: usize,
    pub worst_frame_psnr_db: f64,
}

/// 时序视频的缺失帧数等于删除数加替换数，全帧水印认证独立于内容完整性。
/// For temporal clips, missing frames equal deletions plus replacements. Watermark authentication is independent of content integrity.
#[derive(Debug, Clone)]
pub struct VideoDecodeReport {
    pub text: String,
    pub integrity: IntegrityStatus,
    /// 仅累计与主片段身份匹配的帧所纠正的 BCH 码字。
    /// Sum corrected BCH words only for frames matching the winning identity.
    pub corrected_codewords: usize,
    /// 当前文件实际解出的帧数，可能与水印声明的总数不同。
    /// Count frames decoded from the file, which may differ from the embedded total.
    pub frame_count: usize,
    /// 时序载荷声明的原始帧数。旧版帧不含此项。
    /// Original count declared by temporal payloads. Legacy frames omit it.
    pub expected_frame_count: Option<usize>,
    /// 时序帧按原始序号去重，旧格式按匹配正文的现存帧计数。
    /// Count unique source indices for temporal clips and matching present frames for legacy clips.
    pub valid_frames: usize,
    pub all_frames_authenticated: bool,
    /// 第二遍恢复耗尽了整段视频共用的时限。已认证帧的结果仍然有效。
    /// The second pass exhausted the clip budget. Previously authenticated frames remain valid.
    pub recovery_timed_out: bool,
    pub modified_frames: usize,
    pub uncertain_frames: usize,
    /// 缺失的原始位置包括删除和替换。旧格式只能统计未能匹配的现存帧。
    /// Missing source positions include deletions and replacements. Legacy clips can only count unmatched present frames.
    pub missing_frames: usize,
    pub inserted_frames: usize,
    pub deleted_frames: usize,
    pub duplicate_frames: usize,
    pub out_of_order_frames: usize,
    pub replaced_frames: usize,
    pub unreadable_frames: usize,
    pub transformed_frames: usize,
    pub timeline_anomalies: Vec<TimelineAnomalyRange>,
    /// 同一位置只保留指纹距离最大的观测。
    /// Retain the largest observed fingerprint distance at each position.
    pub tamper_regions: Vec<TamperRegion>,
    pub sync_registration: Option<SyncRegistration>,
}

// 工作线程按原子游标领取帧，失败或取消后停止派发，结果按物理帧顺序交付。
// Workers claim frames by atomic cursor. Stop assigning work on failure or cancellation and return results in physical order.
fn run_frame_workers<T: Send, F>(
    frame_count: usize,
    parallelism: usize,
    cancellation: &CancellationToken,
    stop: &AtomicBool,
    make_worker: impl Fn() -> F,
    progress_every: usize,
    mut on_progress: impl FnMut(usize),
) -> Result<Vec<(usize, T)>, String>
where
    F: FnMut(usize) -> Result<T, String> + Send,
{
    cancellation.check()?;
    let next = AtomicUsize::new(0);
    let mut completed = Vec::with_capacity(frame_count);
    let mut failure = None;
    thread::scope(|scope| {
        let (sender, receiver) = mpsc::sync_channel(parallelism);
        for _ in 0..parallelism.min(frame_count) {
            let sender = sender.clone();
            let next = &next;
            let mut process = make_worker();
            scope.spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= frame_count { break; }
                    if cancellation.is_cancelled() {
                        stop.store(true, Ordering::Relaxed);
                        break;
                    }
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| process(index)))
                        .unwrap_or_else(|_| Err(format!("第 {} 帧处理线程异常终止", index + 1)));
                    if result.is_err() {
                        stop.store(true, Ordering::Relaxed);
                    }
                    if sender.send((index, result)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        // 失败后仍接收已启动帧的结果，避免工作线程阻塞在发送上，并按最早帧号报告错误。
        // Drain in-flight results even on failure to release blocked senders and report the earliest failed frame.
        for (index, result) in receiver {
            match result {
                Ok(value) => {
                    completed.push((index, value));
                    let count = completed.len();
                    if !stop.load(Ordering::Relaxed) && (count % progress_every == 0 || count == frame_count) {
                        on_progress(count);
                    }
                }
                Err(error) => {
                    if failure.as_ref().is_none_or(|(first, _)| index < *first) {
                        failure = Some((index, error));
                    }
                }
            }
        }
    });
    cancellation.check()?;
    if let Some((_, error)) = failure {
        return Err(error);
    }
    completed.sort_unstable_by_key(|(index, _)| *index);
    Ok(completed)
}

/// 顺序抽帧、并行嵌入、无损封装并复制音轨，最后回读成品核验水印与画质。
/// Extract frames in order, embed in parallel, mux losslessly with copied audio and reread the output to verify watermarks and quality.
pub fn encode_video(
    app: &AppHandle,
    input: &Path,
    output: &Path,
    text: &str,
    key: &WatermarkKey,
    strength: f32,
    options: VideoProcessingOptions,
    cancellation: &CancellationToken,
    progress: VideoProgressContext,
) -> Result<VideoEncodeReport, String> {
    let tools = ffmpeg::bundled_tools(app)?;
    let work_dir = storage::create_work_dir("video_encode").map_err(|error| error.to_string())?;
    let source_frames = work_dir.path().join("source");
    let marked_frames = work_dir.path().join("marked");
    fs::create_dir_all(&marked_frames).map_err(|error| error.to_string())?;

    info!(input = %input.display(), "开始使用 FFmpeg 解码视频帧");
    progress.emit(
        app,
        "extracting-video-frames",
        "正在使用 FFmpeg 抽取视频帧",
        0.04,
        0,
        0,
    );
    let probe = probe_video(&tools.ffprobe, input, cancellation)?;
    let source = extract_video_frames(
        app,
        &progress,
        cancellation,
        &tools.ffmpeg,
        input,
        &source_frames,
        Some(&probe),
        true,
        ProgressSlice {
            phase: "extracting-video-frames",
            message: "FFmpeg 正在抽取视频帧，输出会先写入临时工作区",
            start_fraction: 0.04,
            end_fraction: 0.28,
        },
    )?;
    let frames = &source.files;
    let timeline = write_concat_timeline(&source, &probe, &marked_frames)?;
    progress.emit(
        app,
        "processing-video-frames",
        "视频帧已抽取，开始逐帧嵌入水印",
        0.30,
        0,
        frames.len(),
    );

    let parallelism = normalize_parallelism(options.frame_parallelism);
    let clip_id = random_bytes::<16>();
    let frame_count = u32::try_from(frames.len()).map_err(|_| "视频帧数超出协议范围".to_owned())?;
    let video_strength = effective_video_strength(strength);
    run_frame_workers(
        frames.len(),
        parallelism,
        cancellation,
        &AtomicBool::new(false),
        || {
            let marked_frames = marked_frames.as_path();
            let mut options = EmbedOptions {
                text: text.to_owned(),
                key: key.clone(),
                strength: video_strength,
                media_kind: "video_frame".into(),
                temporal: None,
            };
            move |index: usize| {
                let frame = &frames[index];
                let output_frame = marked_frames.join(frame.file_name().ok_or("视频帧缺少文件名")?);
                options.temporal = Some(TemporalContext {
                    clip_id,
                    frame_index: index as u32,
                    frame_count,
                });
                embed_image_file_with_auto_strength(frame, &output_frame, &options)
                    .map(|_| ())
                    .map_err(|error| format!("第 {} 帧水印嵌入失败：{error}", index + 1))
            }
        },
        parallelism,
        |processed| {
            let frame_fraction = processed as f64 / frames.len() as f64;
            progress.emit(
                app,
                "processing-video-frames",
                format!("正在嵌入视频帧水印：{processed}/{}", frames.len()),
                0.30 + frame_fraction * 0.50,
                processed,
                frames.len(),
            );
            info!(processed, total = frames.len(), parallelism, "视频帧水印处理进度");
        },
    )?;
    info!(frames = frames.len(), "开始按源视频时间戳封装并复制音轨");
    // 无损 RGB H.264 避免颜色空间往返影响水印和逐帧 RGB PSNR。
    // Lossless RGB H.264 avoids a color-space round trip that can alter the watermark and frame RGB PSNR.
    progress.emit(
        app,
        "muxing-video",
        "正在重新封装视频并复制音轨",
        0.80,
        0,
        frames.len(),
    );
    let mut muxed = work_dir.path().join("muxed");
    muxed.set_extension(output.extension().ok_or("视频输出缺少封装格式扩展名")?);
    run_ffmpeg_with_progress(
        app,
        &progress,
        cancellation,
        ProgressSlice {
            phase: "muxing-video",
            message: "FFmpeg 正在重新封装输出视频",
            start_fraction: 0.80,
            end_fraction: 0.85,
        },
        frames.len(),
        false,
        probe.duration_seconds(),
        &tools.ffmpeg,
        [
            OsString::from("-hide_banner"),
            OsString::from("-loglevel"),
            OsString::from("warning"),
            OsString::from("-nostats"),
            OsString::from("-progress"),
            OsString::from("pipe:1"),
            OsString::from("-y"),
            OsString::from("-copyts"),
            OsString::from("-start_at_zero"),
            OsString::from("-itsoffset"),
            OsString::from(ffmpeg_seconds(timeline.start)),
            OsString::from("-f"),
            OsString::from("concat"),
            // concat 需要 -safe 0 才能读取时基选项，列表只含程序生成的 PNG 文件名。
            // Concat needs -safe 0 for its time-base option; the list only contains application-generated PNG names.
            OsString::from("-safe"),
            OsString::from("0"),
            OsString::from("-i"),
            ffmpeg_file_arg(&timeline.path),
            OsString::from("-i"),
            ffmpeg_file_arg(input),
            OsString::from("-map"),
            OsString::from("0:v:0"),
            OsString::from("-map"),
            OsString::from("1:a?"),
            OsString::from("-c:v"),
            OsString::from("libx264rgb"),
            OsString::from("-preset"),
            OsString::from("medium"),
            OsString::from("-crf"),
            OsString::from("0"),
            OsString::from("-pix_fmt"),
            OsString::from("rgb24"),
            OsString::from("-fps_mode"),
            OsString::from("passthrough"),
            OsString::from("-enc_time_base"),
            OsString::from("1/1000000"),
            OsString::from("-bf"),
            OsString::from("0"),
            // 末帧没有后继时间戳可供相减，用 setts 单独恢复其微秒时长。
            // The final frame has no following timestamp. Use setts to restore its duration in microseconds.
            OsString::from("-bsf:v"),
            OsString::from(format!(
                "setts=duration=if(eq(N\\,{})\\,{}\\,DURATION)",
                frames.len() - 1,
                timeline.last_duration
            )),
            OsString::from("-c:a"),
            OsString::from("copy"),
            OsString::from("-avoid_negative_ts"),
            OsString::from("disabled"),
            OsString::from("-video_track_timescale"),
            OsString::from("1000000"),
            OsString::from("-movie_timescale"),
            OsString::from("1000000"),
            ffmpeg_file_arg(&muxed),
        ],
    )?;

    let _ = fs::remove_dir_all(&marked_frames);
    let report = verify_watermarked_video_frames(
        app,
        &tools.ffmpeg,
        &muxed,
        &work_dir.path().join("verified"),
        &source,
        text,
        key,
        clip_id,
        timeline.last_duration,
        &progress,
        cancellation,
    )?;

    if let Err(error) = fs::rename(&muxed, output) {
        if error.kind() != std::io::ErrorKind::CrossesDevices {
            return Err(format!("无法提交成品视频：{error}"));
        }
        let temporary = output.with_file_name(format!(".pwc-{}.tmp", u128::from_le_bytes(clip_id)));
        let mut file = fs::File::create_new(&temporary).map_err(|error| error.to_string())?;
        let copied = fs::File::open(&muxed).and_then(|mut input| std::io::copy(&mut input, &mut file));
        drop(file);
        if let Err(error) = copied.and_then(|_| fs::rename(&temporary, output)) {
            let _ = fs::remove_file(&temporary);
            return Err(format!("无法跨卷提交成品视频：{error}"));
        }
    }
    info!(output = %output.display(), frames = frames.len(), "视频水印编码完成");
    Ok(report)
}

// 无帧成功时保留超时类型，命令层无需从本地化错误文本反推原因。
// Preserve timeout as a distinct error when no frame succeeds so IPC never parses translated text.
pub(crate) enum VideoDecodeError {
    RecoveryTimeout,
    Processing(String),
}

impl From<String> for VideoDecodeError {
    fn from(message: String) -> Self {
        Self::Processing(message)
    }
}

/// 两遍共用帧并行度，只有第二遍在整段视频的共享预算内搜索几何变换。
/// Both passes use the same parallelism. Only the second searches geometry under a shared clip budget.
pub fn decode_video(
    app: &AppHandle,
    input: &Path,
    key_source: &DecodeKeys<'_>,
    options: VideoProcessingOptions,
    recovery_mode: RecoveryMode,
    cancellation: &CancellationToken,
    progress: VideoProgressContext,
) -> Result<VideoDecodeReport, VideoDecodeError> {
    let tools = ffmpeg::bundled_tools(app)?;
    let work_dir = storage::create_work_dir("video_decode").map_err(|error| error.to_string())?;
    let frames_dir = work_dir.path().join("frames");
    progress.emit(
        app,
        "extracting-video-frames",
        "正在使用 FFmpeg 抽取待检测视频帧",
        0.04,
        0,
        0,
    );
    let probe = probe_video(&tools.ffprobe, input, cancellation)?;
    let frames = extract_video_frames(
        app,
        &progress,
        cancellation,
        &tools.ffmpeg,
        input,
        &frames_dir,
        Some(&probe),
        false,
        ProgressSlice {
            phase: "extracting-video-frames",
            message: "FFmpeg 正在抽取待检测视频帧，输出会先写入临时工作区",
            start_fraction: 0.04,
            end_fraction: 0.28,
        },
    )?
    .files;
    progress.emit(
        app,
        "checking-video-frames",
        "视频帧已抽取，开始逐帧解码检测",
        0.30,
        0,
        frames.len(),
    );

    let parallelism = normalize_parallelism(options.frame_parallelism);
    let cancel = cancellation.callback();
    // 首遍保留物理帧序号，第二遍仅调度可以重试的失败帧。
    // Keep physical indices in the first pass so only eligible failures are scheduled again.
    let mut reports = run_frame_workers(
        frames.len(),
        parallelism,
        cancellation,
        &AtomicBool::new(false),
        || |index: usize| {
            Ok(key_source.extract(
                &frames[index],
                ExtractOptions { allow_registration: false },
                RecoveryOptions {
                    mode: recovery_mode,
                    cancellation: Some(cancel.clone()),
                    max_duration: None,
                    outer_parallel: parallelism > 1 && frames.len() > 1,
                },
                |_| Ok(()),
            ))
        },
        parallelism,
        |processed| {
            let frame_fraction = processed as f64 / frames.len() as f64;
            progress.emit(
                app,
                "checking-video-frames",
                format!("正在逐帧解码检测：{processed}/{}", frames.len()),
                0.30 + frame_fraction * 0.56,
                processed,
                frames.len(),
            );
        },
    )?;
    recover_failed_frames(
        app, &frames, &mut reports, key_source, recovery_mode, parallelism, cancellation, &progress,
    )?;
    progress.emit(
        app,
        "summarizing-video",
        "正在执行时间轴序列对齐并汇总检测结果",
        0.94,
        frames.len(),
        frames.len(),
    );
    aggregate_decode_reports(&reports, cancellation)
}

type FrameReport = (usize, Result<ExtractReport, CoreError>);

// 整段视频共用恢复时限，标准模式 10 秒，深度模式 60 秒。
// Share one recovery deadline across the clip, 10 seconds in standard mode or 60 seconds in deep mode.
fn recover_failed_frames(
    app: &AppHandle,
    frames: &[PathBuf],
    reports: &mut [FrameReport],
    key_source: &DecodeKeys<'_>,
    recovery_mode: RecoveryMode,
    parallelism: usize,
    cancellation: &CancellationToken,
    progress: &VideoProgressContext,
) -> Result<(), String> {
    fn is_recoverable_frame_error(error: &CoreError) -> bool {
        matches!(
            error,
            CoreError::HeaderNotFound | CoreError::PayloadCorrupted | CoreError::RecoveryTimeout
        )
    }
    let retry_indices: Vec<_> = reports.iter()
        .filter(|(_, result)| result.as_ref().is_err_and(is_recoverable_frame_error))
        .map(|(index, _)| *index)
        .collect();
    let failed_total = retry_indices.len();
    if failed_total == 0 {
        return Ok(());
    }
    let recovery_deadline = Instant::now()
        + Duration::from_secs(match recovery_mode {
            RecoveryMode::Standard => 10,
            RecoveryMode::Deep => 60,
        });
    // 时限耗尽时停止派发并通知正在恢复的线程。用户取消由任务令牌单独判定，优先于超时。
    // Stop dispatch and in-flight recovery on timeout. The task token keeps user cancellation distinct and gives it priority.
    let timed_out = Arc::new(AtomicBool::new(false));
    let should_stop = {
        let expired = timed_out.clone();
        let cancelled = cancellation.callback();
        Arc::new(move || cancelled() || expired.load(Ordering::Relaxed))
    };
    let outer_parallel = parallelism > 1 && failed_total > 1;
    let completed = AtomicUsize::new(0);
    // 并发时只由收集结果的线程报告累计完成数，避免各帧的候选进度相互覆盖。
    // During parallel recovery only the collector reports totals so per-frame searches cannot overwrite each other.
    let emit_completed = |done: usize| {
        progress.emit(
            app,
            "registering-video-frames",
            format!("正在恢复视频帧：{done}/{failed_total}"),
            0.86 + 0.07 * done as f64 / failed_total as f64,
            done,
            failed_total,
        );
    };
    if outer_parallel {
        emit_completed(0);
    }
    let mut reported = 0;
    let retries = run_frame_workers(
        failed_total,
        parallelism,
        cancellation,
        &timed_out,
        || |slot: usize| {
            let physical_index = retry_indices[slot];
            let Some(remaining) = recovery_deadline.checked_duration_since(Instant::now()) else {
                timed_out.store(true, Ordering::Relaxed);
                return Ok(Err(CoreError::RecoveryTimeout));
            };
            let frame_number = physical_index + 1;
            let mut frame_progress = 0.0_f64;
            let result = key_source.extract(
                &frames[physical_index],
                ExtractOptions { allow_registration: true },
                RecoveryOptions {
                    mode: recovery_mode,
                    cancellation: Some(should_stop.clone()),
                    max_duration: Some(remaining),
                    outer_parallel,
                },
                |search| {
                    if outer_parallel || !search.should_emit {
                        return Ok(());
                    }
                    let candidate_fraction = if search.stage == "verify" {
                        let total = search.total.max(1) as f64;
                        (search.current.saturating_sub(1) as f64
                            + f64::from(search.sub_progress.clamp(0.0, 1.0)))
                            / total
                    } else {
                        search.current as f64 / search.total.max(1) as f64
                    };
                    // 验证失败后会再评分，保留本帧已发出的最大进度。
                    // A failed verification may restart scoring. Keep the highest fraction already reported for this frame.
                    frame_progress = frame_progress.max(if search.stage == "verify" {
                        0.80 + candidate_fraction * 0.20
                    } else {
                        candidate_fraction * 0.80
                    });
                    let fallback_fraction = (slot as f64 + frame_progress) / failed_total as f64;
                    let message = if search.stage == "verify" {
                        format!(
                            "评分已结束，正在完整验证第 {} 帧第 {}/{} 张校正图，旋转 {:+.2}°，缩放 ×{:.3}",
                            frame_number,
                            search.current,
                            search.total,
                            search.rotation_degrees,
                            search.scale
                        )
                    } else {
                        format!(
                            "正在恢复第 {frame_number} 帧的几何同步：候选 {}/{}，旋转 {:+.2}°，缩放 ×{:.3}",
                            search.current,
                            search.total,
                            search.rotation_degrees,
                            search.scale
                        )
                    };
                    progress.emit_units(
                        app,
                        "registering-video-frames",
                        message,
                        0.86 + fallback_fraction * 0.07,
                        ProgressUnitKind::Geometry,
                        search.current,
                        search.total,
                        Some(format!(
                            "{:+.2}° ×{:.3}",
                            search.rotation_degrees, search.scale
                        )),
                    );
                    Ok(())
                },
            );
            if matches!(result, Err(CoreError::RecoveryTimeout)) {
                timed_out.store(true, Ordering::Relaxed);
            } else if !matches!(result, Err(CoreError::Cancelled)) {
                completed.fetch_add(1, Ordering::Relaxed);
            }
            Ok(result)
        },
        1,
        |count| {
            if outer_parallel {
                reported = count;
                emit_completed(count);
            }
        },
    )?;
    // 超时停止派发前完成的帧可能仍在结果队列中。
    // Completions queued before timeout still count after dispatch stops.
    let done = completed.load(Ordering::Relaxed);
    if outer_parallel && done > reported {
        emit_completed(done);
    }
    // 工作池已优先返回用户取消。共享时限中断的在途帧和未派发帧均记作超时。
    // User cancellation has already returned. Mark both interrupted and undispatched retries as timed out.
    let expired = timed_out.load(Ordering::Relaxed);
    if expired {
        for &index in &retry_indices[retries.len()..] {
            reports[index].1 = Err(CoreError::RecoveryTimeout);
        }
    }
    for (slot, result) in retries {
        reports[retry_indices[slot]].1 = match result {
            Err(CoreError::Cancelled) if expired => Err(CoreError::RecoveryTimeout),
            result => result,
        };
    }
    Ok(())
}

// 时序和旧格式共同比票，平票优先时序身份，同类按身份字典序取最小值。
// Pool temporal and legacy votes. Ties prefer temporal identities, then the smallest identity in field order.
fn aggregate_decode_reports(
    reports: &[FrameReport],
    cancellation: &CancellationToken,
) -> Result<VideoDecodeReport, VideoDecodeError> {
    #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
    enum VoteIdentity<'a> {
        Temporal(&'a str, &'a str, u32),
        Legacy(&'a str),
    }
    let mut votes: HashMap<VoteIdentity<'_>, usize> = HashMap::new();
    let mut timeout_frames = Vec::new();
    for (physical_index, result) in reports {
        if let Err(CoreError::RecoveryTimeout) = result {
            timeout_frames.push(*physical_index);
        } else if let Ok(report) = result {
            let identity = if let Some(temporal) = &report.temporal {
                if temporal.frame_count == 0 || temporal.frame_index >= temporal.frame_count {
                    continue;
                }
                VoteIdentity::Temporal(&report.text, &temporal.clip_id_hex, temporal.frame_count)
            } else {
                VoteIdentity::Legacy(&report.text)
            };
            *votes.entry(identity).or_default() += 1;
        }
    }
    // 不同正文或片段身份均已通过认证，即使其他帧超时也不能把冲突当作空缺。
    // Distinct authenticated texts or clip identities remain evidence even when other frames time out.
    let conflicting_identity = votes.len() > 1;
    let recovery_timed_out = !timeout_frames.is_empty();
    let Some((winner, _)) = votes
        .into_iter()
        .max_by_key(|&(identity, count)| (count, std::cmp::Reverse(identity)))
    else {
        cancellation.check()?;
        if recovery_timed_out {
            return Err(VideoDecodeError::RecoveryTimeout);
        }
        return Err(VideoDecodeError::Processing(format!(
            "视频逐帧校验失败：共 {} 帧，没有任何帧成功提取水印",
            reports.len()
        )));
    };

    let (text, expected_frame_count) = match winner {
        VoteIdentity::Temporal(text, _, count) => (text, Some(count as usize)),
        VoteIdentity::Legacy(text) => (text, None),
    };
    let mut temporal_observations = vec![None; reports.len()];
    let mut legacy_valid_frames = 0_usize;
    let mut frame_integrity = VideoFrameIntegrity::default();
    let mut transformed_frames = 0_usize;
    let mut corrected_codewords = 0_usize;
    let mut tamper_regions = BTreeMap::new();
    let mut sync_registration = None;

    for (physical_index, result) in reports {
        cancellation.check()?;
        let Ok(report) = result else {
            continue;
        };
        if report.text != text {
            continue;
        }
        match (winner, &report.temporal) {
            (VoteIdentity::Temporal(_, clip_id, count), Some(temporal))
                if temporal.clip_id_hex == clip_id
                    && temporal.frame_count == count
                    && temporal.frame_index < count =>
            {
                temporal_observations[*physical_index] = Some(temporal.frame_index as usize);
            }
            (VoteIdentity::Legacy(_), None) => legacy_valid_frames += 1,
            _ => continue,
        }

        corrected_codewords += report.corrected_codewords;
        frame_integrity.observe(report.integrity);
        if !report.sync_registration.is_identity() {
            transformed_frames += 1;
        }
        if sync_registration.as_ref().is_none_or(|value: &SyncRegistration| value.is_identity()) {
            sync_registration = Some(report.sync_registration);
        }
        for region in &report.tamper_regions {
            let position = (region.y, region.x, region.width, region.height);
            let strongest = tamper_regions.entry(position).or_insert(region);
            if region.distance > strongest.distance {
                *strongest = region;
            }
        }
    }

    let (
        valid_frames,
        missing_frames,
        inserted_frames,
        deleted_frames,
        duplicate_frames,
        out_of_order_frames,
        replaced_frames,
        unreadable_frames,
        timeline_anomalies,
    ) = if let Some(expected_count) = expected_frame_count {
        // 时序帧按唯一原始序号计数，旧格式只能统计匹配正文的现存帧。
        // Count distinct original indices for temporal frames. Legacy clips can only count present frames with matching text.
        let alignment = align_timeline(&temporal_observations, expected_count, &timeout_frames);
        (
            alignment.unique_valid_frames,
            alignment.deleted_frames + alignment.replaced_frames,
            alignment.inserted_frames,
            alignment.deleted_frames,
            alignment.duplicate_frames,
            alignment.out_of_order_frames,
            alignment.replaced_frames,
            alignment.unreadable_frames,
            alignment.anomalies,
        )
    } else {
        let unreadable = reports.len().saturating_sub(legacy_valid_frames);
        let unmatched = unreadable - timeout_frames.len();
        (
            legacy_valid_frames,
            unmatched,
            0,
            0,
            0,
            0,
            unmatched,
            unreadable,
            Vec::new(),
        )
    };

    let confirmed_timeline_change = conflicting_identity || inserted_frames > 0 || deleted_frames > 0
        || duplicate_frames > 0 || out_of_order_frames > 0 || replaced_frames > 0
        || expected_frame_count.is_some_and(|expected| reports.len() > expected);
    let (all_frames_authenticated, integrity) = frame_integrity.summarize(
        expected_frame_count,
        valid_frames,
        reports.len(),
        confirmed_timeline_change,
        transformed_frames,
        recovery_timed_out,
    );

    Ok(VideoDecodeReport {
        text: text.to_owned(),
        integrity,
        corrected_codewords,
        frame_count: reports.len(),
        expected_frame_count,
        valid_frames,
        all_frames_authenticated,
        recovery_timed_out,
        modified_frames: frame_integrity.modified,
        uncertain_frames: frame_integrity.uncertain,
        missing_frames,
        inserted_frames,
        deleted_frames,
        duplicate_frames,
        out_of_order_frames,
        replaced_frames,
        unreadable_frames,
        transformed_frames,
        timeline_anomalies,
        tamper_regions: tamper_regions.into_values().cloned().collect(),
        sync_registration,
    })
}

// 仅累计符合获选身份的帧指纹结论。
// Accumulate fingerprint verdicts only for frames matching the winning identity.
#[derive(Default)]
struct VideoFrameIntegrity {
    modified: usize,
    uncertain: usize,
}

impl VideoFrameIntegrity {
    // 分别统计修改与不确定帧，完整帧无需额外计数。
    // Count modified and uncertain frames separately. Intact frames need no extra counter.
    fn observe(&mut self, integrity: IntegrityStatus) {
        match integrity {
            IntegrityStatus::Modified => self.modified += 1,
            IntegrityStatus::Uncertain => self.uncertain += 1,
            IntegrityStatus::Intact => {}
        }
    }

    // 超时留下的缺帧或替换空缺只能判为不确定，已确认的时序、内容或几何修改仍然有效。
    // Gaps left by a timeout are inconclusive. Confirmed timeline, content or geometry changes still count.
    fn summarize(
        &self,
        expected_frame_count: Option<usize>,
        valid_frames: usize,
        physical_frames: usize,
        confirmed_timeline_change: bool,
        transformed_frames: usize,
        recovery_timed_out: bool,
    ) -> (bool, IntegrityStatus) {
        // 水印认证与内容指纹分别判定。旧视频可认证所有现存帧正文，原始时序仍为不确定。
        // Authentication and fingerprint integrity are independent. Legacy text may authenticate in every present frame while original chronology remains uncertain.
        let all_frames_authenticated = match expected_frame_count {
            Some(expected) => {
                !confirmed_timeline_change && valid_frames == expected && expected == physical_frames
            }
            None => valid_frames == physical_frames,
        };
        let integrity = if confirmed_timeline_change || self.modified > 0 || transformed_frames > 0
            || (!all_frames_authenticated && !recovery_timed_out)
        {
            IntegrityStatus::Modified
        } else if recovery_timed_out || expected_frame_count.is_none() || self.uncertain > 0 {
            IntegrityStatus::Uncertain
        } else {
            IntegrityStatus::Intact
        };
        (all_frames_authenticated, integrity)
    }
}

// 唯一有效帧按原始序号去重，不可读帧按物理位置统计。
// Deduplicate valid frames by original index and count unreadable frames by physical position.
#[derive(Debug, Default)]
struct TimelineAlignment {
    unique_valid_frames: usize,
    inserted_frames: usize,
    deleted_frames: usize,
    duplicate_frames: usize,
    out_of_order_frames: usize,
    replaced_frames: usize,
    unreadable_frames: usize,
    anomalies: Vec<TimelineAnomalyRange>,
}

// 以严格递增子序列为锚点，分离重复帧，通过前后缀极值识别逆序，再稀疏对齐间隙，总耗时 O(n log n)。
// Anchor on a strict LIS, separate duplicates, detect inversions with prefix and suffix extrema, then align sparse gaps in O(n log n) overall.
fn align_timeline(
    observations: &[Option<usize>],
    expected_count: usize,
    timeout_frames: &[usize],
) -> TimelineAlignment {
    let mut alignment = TimelineAlignment::default();
    let observations: Vec<_> = observations
        .iter()
        .map(|value| value.filter(|index| *index < expected_count))
        .collect();
    let observations = observations.as_slice();
    let mut present_indices: Vec<usize> = observations.iter().flatten().copied().collect();
    present_indices.sort_unstable();
    present_indices.dedup();
    alignment.unique_valid_frames = present_indices.len();
    alignment.unreadable_frames = observations.iter().filter(|value| value.is_none()).count();

    let aligned_physical = longest_increasing_observation_positions(observations);
    let mut canonical_positions = HashMap::<usize, usize>::with_capacity(present_indices.len());
    for &physical_index in &aligned_physical {
        if let Some(expected_index) = observations[physical_index] {
            canonical_positions.insert(expected_index, physical_index);
        }
    }
    for (physical_index, observation) in observations.iter().enumerate() {
        if let Some(expected_index) = *observation {
            canonical_positions
                .entry(expected_index)
                .or_insert(physical_index);
        }
    }

    let mut ordered_unique = Vec::with_capacity(alignment.unique_valid_frames);
    for (physical_index, observation) in observations.iter().enumerate() {
        let Some(expected_index) = *observation else {
            continue;
        };
        if canonical_positions.get(&expected_index) == Some(&physical_index) {
            ordered_unique.push((physical_index, expected_index));
        } else {
            alignment.duplicate_frames += 1;
            push_anomaly(
                &mut alignment.anomalies,
                single_frame_anomaly(
                    TimelineAnomalyKind::Duplicate,
                    Some(physical_index),
                    Some(expected_index),
                ),
            );
        }
    }

    if ordered_unique.len() > 1 {
        // 前缀最大值与后缀最小值可以在线性时间内标出所有参与逆序的帧，因此交换两帧会报告整个受影响区间，而不是只报告 LCS 排除的一个帧。
        // Prefix maxima and suffix minima mark every frame participating in an inversion in linear time, so swapping two frames reports the whole affected range rather than only one frame excluded by the LCS.
        let mut prefix_max = vec![0_usize; ordered_unique.len()];
        let mut suffix_min = vec![usize::MAX; ordered_unique.len()];
        for index in 0..ordered_unique.len() {
            prefix_max[index] = if index == 0 {
                ordered_unique[index].1
            } else {
                prefix_max[index - 1].max(ordered_unique[index].1)
            };
        }
        for index in (0..ordered_unique.len()).rev() {
            suffix_min[index] = if index + 1 == ordered_unique.len() {
                ordered_unique[index].1
            } else {
                suffix_min[index + 1].min(ordered_unique[index].1)
            };
        }
        for (index, (physical_index, expected_index)) in ordered_unique.iter().copied().enumerate()
        {
            let conflicts_with_previous = index > 0 && prefix_max[index - 1] > expected_index;
            let conflicts_with_following =
                index + 1 < ordered_unique.len() && suffix_min[index + 1] < expected_index;
            if conflicts_with_previous || conflicts_with_following {
                alignment.out_of_order_frames += 1;
                push_anomaly(
                    &mut alignment.anomalies,
                    single_frame_anomaly(
                        TimelineAnomalyKind::OutOfOrder,
                        Some(physical_index),
                        Some(expected_index),
                    ),
                );
            }
        }
    }

    let anchors: Vec<(usize, usize)> = aligned_physical
        .iter()
        .filter_map(|physical_index| {
            observations[*physical_index].map(|expected_index| (*physical_index, expected_index))
        })
        .collect();
    let mut previous_physical = None;
    let mut previous_expected = None;
    for anchor_index in 0..=anchors.len() {
        let next_anchor = anchors.get(anchor_index).copied();
        let mut physical_start = previous_physical.map_or(0, |value| value + 1);
        let physical_end = next_anchor.map_or(observations.len(), |(value, _)| value);
        let mut expected_start = previous_expected.map_or(0, |value| value + 1);
        let expected_end = next_anchor.map_or(expected_count, |(_, value)| value);

        // 物理帧已排序。在超时处切开间隙，并按未匹配帧的次序跳过对应原始槽位，避免误报替换或删除。
        // Split the ordered gap at timeouts and skip the corresponding absent source slots, avoiding false replacements or deletions.
        let timeouts = &timeout_frames[lower_bound(timeout_frames, physical_start)..lower_bound(timeout_frames, physical_end)];
        let mut slots = (expected_start..expected_end).filter(|index| present_indices.binary_search(index).is_err());
        for stop in timeouts.iter().copied().chain([physical_end]) {
            let unknown_runs = collect_unknown_runs(observations, physical_start, stop);
            let limit = if stop == physical_end {
                expected_end
            } else {
                slots.nth(unknown_runs.iter().map(|run| run.len).sum()).unwrap_or(expected_end)
            };
            let missing_runs = collect_missing_runs(&present_indices, expected_start, limit);
            align_gap_runs(unknown_runs, missing_runs, &mut alignment);
            physical_start = stop + 1;
            expected_start = limit.saturating_add(1);
        }

        if let Some((physical_index, expected_index)) = next_anchor {
            previous_physical = Some(physical_index);
            previous_expected = Some(expected_index);
        }
    }

    // 唯一帧序号的 LCS 等价于严格递增子序列；稀疏集合与区间对齐使内存由实际观测帧数决定，而不是由可伪造的声明总帧数决定。
    // With unique frame indices, LCS is equivalent to a strictly increasing subsequence; sparse sets and range alignment make memory depend on observed frames rather than a potentially forged declared total.
    alignment.anomalies.sort_by_key(|range| {
        (
            range.physical_start_frame.unwrap_or(usize::MAX),
            range.expected_start_frame.unwrap_or(usize::MAX),
        )
    });
    alignment
}

// 用起点与长度表示半开区间，游标移动时无需展开逐帧列表。
// Represent a half-open run by start and length so cursors advance without expanding frame lists.
#[derive(Debug, Clone, Copy)]
struct IndexRun {
    start: usize,
    len: usize,
}

// 按物理位置收集连续无法识别的帧，保持锚点间的相对次序。
// Collect consecutive unknown physical frames in order between anchors.
fn collect_unknown_runs(observations: &[Option<usize>], start: usize, end: usize) -> Vec<IndexRun> {
    let mut runs = Vec::new();
    let mut cursor = start;
    while cursor < end {
        if observations[cursor].is_some() {
            cursor += 1;
            continue;
        }
        let run_start = cursor;
        while cursor < end && observations[cursor].is_none() {
            cursor += 1;
        }
        runs.push(IndexRun {
            start: run_start,
            len: cursor - run_start,
        });
    }
    runs
}

// 从已排序的原始序号中推导缺失区间，避免按声明帧数分配。
// Derive missing ranges from sorted original indices without allocating by declared frame count.
fn collect_missing_runs(present_indices: &[usize], start: usize, end: usize) -> Vec<IndexRun> {
    if start >= end {
        return Vec::new();
    }
    let first = lower_bound(present_indices, start);
    let last = lower_bound(present_indices, end);
    let mut runs = Vec::new();
    let mut cursor = start;
    for &present in &present_indices[first..last] {
        if cursor < present {
            runs.push(IndexRun {
                start: cursor,
                len: present - cursor,
            });
        }
        cursor = present.saturating_add(1);
    }
    if cursor < end {
        runs.push(IndexRun {
            start: cursor,
            len: end - cursor,
        });
    }
    runs
}

// 先按两侧剩余长度配对替换，多余的物理帧记为插入，多余的原始槽位记为删除。
// Pair remaining run lengths as replacements first, then classify surplus physical frames as insertions and surplus original slots as deletions.
fn align_gap_runs(
    unknown_runs: Vec<IndexRun>,
    missing_runs: Vec<IndexRun>,
    alignment: &mut TimelineAlignment,
) {
    let mut unknown_index = 0_usize;
    let mut missing_index = 0_usize;
    let mut unknown_offset = 0_usize;
    let mut missing_offset = 0_usize;

    while unknown_index < unknown_runs.len() && missing_index < missing_runs.len() {
        let unknown = unknown_runs[unknown_index];
        let missing = missing_runs[missing_index];
        let unknown_remaining = unknown.len - unknown_offset;
        let missing_remaining = missing.len - missing_offset;
        let paired = unknown_remaining.min(missing_remaining);
        alignment.replaced_frames += paired;
        push_anomaly(
            &mut alignment.anomalies,
            range_anomaly(
                TimelineAnomalyKind::Replacement,
                Some(unknown.start + unknown_offset),
                Some(missing.start + missing_offset),
                paired,
            ),
        );
        unknown_offset += paired;
        missing_offset += paired;
        if unknown_offset == unknown.len {
            unknown_index += 1;
            unknown_offset = 0;
        }
        if missing_offset == missing.len {
            missing_index += 1;
            missing_offset = 0;
        }
    }

    if unknown_index < unknown_runs.len() && unknown_offset > 0 {
        let run = unknown_runs[unknown_index];
        let remaining = run.len - unknown_offset;
        alignment.inserted_frames += remaining;
        push_anomaly(
            &mut alignment.anomalies,
            range_anomaly(
                TimelineAnomalyKind::Insertion,
                Some(run.start + unknown_offset),
                None,
                remaining,
            ),
        );
        unknown_index += 1;
    }
    for run in &unknown_runs[unknown_index..] {
        alignment.inserted_frames += run.len;
        push_anomaly(
            &mut alignment.anomalies,
            range_anomaly(
                TimelineAnomalyKind::Insertion,
                Some(run.start),
                None,
                run.len,
            ),
        );
    }

    if missing_index < missing_runs.len() && missing_offset > 0 {
        let run = missing_runs[missing_index];
        let remaining = run.len - missing_offset;
        alignment.deleted_frames += remaining;
        push_anomaly(
            &mut alignment.anomalies,
            range_anomaly(
                TimelineAnomalyKind::Deletion,
                None,
                Some(run.start + missing_offset),
                remaining,
            ),
        );
        missing_index += 1;
    }
    for run in &missing_runs[missing_index..] {
        alignment.deleted_frames += run.len;
        push_anomaly(
            &mut alignment.anomalies,
            range_anomaly(
                TimelineAnomalyKind::Deletion,
                None,
                Some(run.start),
                run.len,
            ),
        );
    }
}

// 耐心排序维护最小尾值，再沿前驱链回溯严格递增序列的物理位置，耗时 O(n log n)。
// Patience sorting maintains minimal tails. Backtrack predecessors to recover physical positions of a strict LIS in O(n log n).
fn longest_increasing_observation_positions(observations: &[Option<usize>]) -> Vec<usize> {
    let sequence: Vec<(usize, usize)> = observations
        .iter()
        .enumerate()
        .filter_map(|(physical_index, expected_index)| {
            (*expected_index).map(|value| (physical_index, value))
        })
        .collect();
    if sequence.is_empty() {
        return Vec::new();
    }

    let mut tail_values = Vec::new();
    let mut tail_sequence_positions = Vec::new();
    let mut predecessors = vec![None; sequence.len()];
    for (sequence_position, (_, expected_index)) in sequence.iter().enumerate() {
        let insertion = lower_bound(&tail_values, *expected_index);
        if insertion > 0 {
            predecessors[sequence_position] = Some(tail_sequence_positions[insertion - 1]);
        }
        if insertion == tail_values.len() {
            tail_values.push(*expected_index);
            tail_sequence_positions.push(sequence_position);
        } else if tail_values[insertion] != *expected_index {
            // 相同帧号出现多次时保留最早的对齐位置，是为了把后插入的副本准确标为重复帧，而不是反过来指认原始帧。
            // When the same frame index appears repeatedly, keeping the earliest aligned position ensures a later inserted copy is reported as the duplicate rather than blaming the original frame.
            tail_values[insertion] = *expected_index;
            tail_sequence_positions[insertion] = sequence_position;
        }
    }

    let mut aligned = Vec::with_capacity(tail_values.len());
    let mut cursor = tail_sequence_positions.last().copied();
    while let Some(sequence_position) = cursor {
        aligned.push(sequence[sequence_position].0);
        cursor = predecessors[sequence_position];
    }
    aligned.reverse();
    aligned
}

// 寻找首个大于等于目标的值，使重复序号不会延长子序列。
// Find the first value at least as large as the target so duplicates cannot extend the subsequence.
fn lower_bound(values: &[usize], target: usize) -> usize {
    let mut left = 0_usize;
    let mut right = values.len();
    while left < right {
        let middle = left + (right - left) / 2;
        if values[middle] < target {
            left = middle + 1;
        } else {
            right = middle;
        }
    }
    left
}

// 单帧异常沿用长度为一的区间，保留未配对的一侧为空。
// Represent a single anomaly as a run of one with any unmatched side absent.
fn single_frame_anomaly(
    kind: TimelineAnomalyKind,
    physical_index: Option<usize>,
    expected_index: Option<usize>,
) -> TimelineAnomalyRange {
    range_anomaly(kind, physical_index, expected_index, 1)
}

// 内部零基起点加长度即为对外闭区间终点。
// A zero-based start plus length gives the public inclusive end.
fn range_anomaly(
    kind: TimelineAnomalyKind,
    physical_start: Option<usize>,
    expected_start: Option<usize>,
    count: usize,
) -> TimelineAnomalyRange {
    debug_assert!(count > 0);
    // 对外使用从 1 开始的闭区间帧号，是为了与播放器和剪辑软件的用户界面保持一致。
    // Public frame numbers use one-based inclusive ranges to match the convention used by video players and editors.
    TimelineAnomalyRange {
        kind,
        physical_start_frame: physical_start.map(|value| value.saturating_add(1)),
        physical_end_frame: physical_start.map(|value| value.saturating_add(count)),
        expected_start_frame: expected_start.map(|value| value.saturating_add(1)),
        expected_end_frame: expected_start.map(|value| value.saturating_add(count)),
        count,
    }
}

// 同类异常按相邻性合并，插入看物理轴，删除看原始轴，替换要求两轴连续，重复和乱序按物理轴。
// Merge adjacent anomalies of one kind. Insertions, duplicates and reordering use physical adjacency, deletions use original adjacency and replacements require both.
fn push_anomaly(ranges: &mut Vec<TimelineAnomalyRange>, next: TimelineAnomalyRange) {
    if let Some(last) = ranges.last_mut() {
        let physical_contiguous =
            ranges_are_contiguous(last.physical_end_frame, next.physical_start_frame);
        let expected_contiguous =
            ranges_are_contiguous(last.expected_end_frame, next.expected_start_frame);
        let can_merge = match next.kind {
            TimelineAnomalyKind::Insertion => {
                physical_contiguous
                    && last.expected_start_frame.is_none()
                    && next.expected_start_frame.is_none()
            }
            TimelineAnomalyKind::Deletion => {
                expected_contiguous
                    && last.physical_start_frame.is_none()
                    && next.physical_start_frame.is_none()
            }
            TimelineAnomalyKind::Replacement => physical_contiguous && expected_contiguous,
            TimelineAnomalyKind::Duplicate | TimelineAnomalyKind::OutOfOrder => {
                // 连续的重复/错序物理帧合并为一个区间，是为了避免恶意长片段产生逐帧 JSON；原始帧范围使用最小值到最大值表达覆盖面。
                // Consecutive duplicate/out-of-order physical frames are merged to prevent per-frame JSON growth on long attacks; the expected range stores their minimum-to-maximum coverage.
                physical_contiguous
            }
        };
        if last.kind == next.kind && can_merge {
            last.physical_start_frame =
                optional_min(last.physical_start_frame, next.physical_start_frame);
            last.physical_end_frame =
                optional_max(last.physical_end_frame, next.physical_end_frame);
            last.expected_start_frame =
                optional_min(last.expected_start_frame, next.expected_start_frame);
            last.expected_end_frame =
                optional_max(last.expected_end_frame, next.expected_end_frame);
            last.count += next.count;
            return;
        }
    }
    ranges.push(next);
}

fn optional_min(left: Option<usize>, right: Option<usize>) -> Option<usize> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

fn optional_max(left: Option<usize>, right: Option<usize>) -> Option<usize> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.max(right)),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

fn ranges_are_contiguous(left: Option<usize>, right: Option<usize>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => left.saturating_add(1) == right,
        (None, None) => true,
        _ => false,
    }
}

fn normalize_parallelism(requested: usize) -> usize {
    let available = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    let requested = requested.clamp(1, available.max(1));
    // 限制并行度不超过可用 CPU 数，是为了避免高清视频抽帧后同时打开过多 PNG 导致磁盘与内存抖动。
    // Parallelism is capped at available CPUs to avoid disk and memory thrashing when many extracted PNG frames are processed.
    requested
}

#[cfg(target_os = "windows")]
fn hidden_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    // FFmpeg/FFprobe 是内部后台工具，隐藏控制台窗口可避免桌面端用户看到闪现的命令行。
    // FFmpeg/FFprobe are internal background tools, so hiding the console prevents command windows from flashing in the desktop app.
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(not(target_os = "windows"))]
fn hidden_command(program: &Path) -> Command {
    // 非 Windows 平台没有 creation_flags，直接返回 Command 可以避免 macOS/Linux 构建产生无意义的 mut warning。
    // Non-Windows platforms do not use creation_flags, so returning Command directly avoids a meaningless mut warning on macOS/Linux builds.
    Command::new(program)
}

// 未正常回收时负责终止并等待子进程，覆盖取消与管道失败路径。
// Kill and reap an outstanding child on drop, including cancellation and pipe failures.
struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn poll(
        &mut self,
        cancellation: &CancellationToken,
        failure: &mpsc::Receiver<String>,
        program: &Path,
    ) -> Result<Option<ExitStatus>, String> {
        cancellation.check()?;
        if let Ok(error) = failure.try_recv() {
            return Err(error);
        }
        let status = self.0.as_mut().unwrap().try_wait()
            .map_err(|error| format!("等待 {} 执行结果失败：{error}", program.display()))?;
        if status.is_some() {
            self.0 = None;
        }
        Ok(status)
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

// 并发读取进度与诊断管道以免互相阻塞，取消或超预算时由守卫终止进程。
// Drain progress and diagnostic pipes concurrently to avoid blocking. The guard stops the child on cancellation or budget exhaustion.
fn run_ffmpeg_with_progress<I>(
    app: &AppHandle,
    progress: &VideoProgressContext,
    cancellation: &CancellationToken,
    slice: ProgressSlice,
    total: usize,
    capture_frames: bool,
    media_duration_seconds: Option<f64>,
    program: &Path,
    args: I,
) -> Result<(Vec<FrameTiming>, u64), String>
where
    I: IntoIterator<Item = OsString>,
{
    cancellation.check()?;
    let mut child = hidden_command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("无法启动 {}：{error}", program.display()))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let mut child = ChildGuard(Some(child));
    let (progress_tx, progress_rx) = mpsc::sync_channel::<String>(256);
    let (failure_tx, failure_rx) = mpsc::channel();
    let progress_failure = failure_tx.clone();
    let stdout_reader = thread::spawn(move || {
        let reader = BufReader::new(stdout.expect("FFmpeg stdout is piped"));
        for line in reader.lines() {
            let line = match line {
                Ok(line) => line,
                Err(error) => {
                    let _ = progress_failure.send(format!("无法读取 FFmpeg 进度：{error}"));
                    break;
                }
            };
            let _ = progress_tx.try_send(line);
        }
    });
    let stderr_reader = thread::spawn(move || {
        let mut diagnostics = VecDeque::new();
        let mut frames = Vec::new();
        let mut pixel_frames = 0u64;
        let mut reader = BufReader::new(stderr.expect("FFmpeg stderr is piped"));
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let read = reader.by_ref().take(16 * 1024).read_until(b'\n', &mut bytes);
            if let Err(error) = read.and_then(|size| {
                if size == 16 * 1024 && !bytes.ends_with(b"\n") {
                    reader.skip_until(b'\n')?;
                }
                Ok(())
            }) {
                let _ = failure_tx.send(format!("无法读取 FFmpeg 诊断：{error}"));
                break;
            }
            if bytes.is_empty() {
                break;
            }
            let decoded = String::from_utf8_lossy(&bytes);
            let line = decoded.trim_end();
            if let Some(frame) = capture_frames.then(|| parse_frame_timing(line)).flatten() {
                if frame.index != frames.len() {
                    let _ = failure_tx.send(format!(
                        "FFmpeg 帧序号不连续，预期 {}，实际 {}",
                        frames.len(), frame.index
                    ));
                    break;
                }
                pixel_frames =
                    pixel_frames.saturating_add(video_pixel_frames(frame.width, frame.height, 1));
                if frames.len() >= MAX_VIDEO_FRAMES || pixel_frames > MAX_VIDEO_PIXEL_FRAMES {
                    let _ = failure_tx.send(video_budget_error(pixel_frames, frames.len() + 1));
                    break;
                }
                frames.push(frame);
            } else if !line.contains("Parsed_showinfo_") {
                // 逐帧跟踪会生成大量诊断行，保留最近的工具上下文用于解释失败。
                // Frame tracking is verbose; retain recent tool diagnostics to explain failures.
                if diagnostics.len() == 24 {
                    diagnostics.pop_front();
                }
                diagnostics.push_back(line.to_owned());
            }
        }
        (
            frames,
            pixel_frames,
            diagnostics.into_iter().collect::<Vec<_>>().join("\n"),
        )
    });

    let started_at = Instant::now();
    let mut next_heartbeat = Instant::now();
    let duration_micros = media_duration_seconds
        .filter(|value| *value > 0.0)
        .map(|value| value * 1_000_000.0);
    let mut latest_ratio = 0.0_f64;
    let mut observed_count = 0;
    let ProgressSlice { phase, message: heartbeat_message, start_fraction, end_fraction } = slice;

    let status = loop {
        // FFmpeg 已提供帧计数；只合并最新状态并按心跳发送，避免每一行进度都遍历不断增长的帧目录。
        // FFmpeg already reports frame counts; coalescing state into heartbeat events avoids rescanning a growing directory for every progress line.
        while let Ok(line) = progress_rx.try_recv() {
            if let Some(frame) = parse_ffmpeg_frame_count(&line) {
                observed_count = frame;
            }
            if let Some(ratio) = parse_ffmpeg_progress_ratio(&line, duration_micros) {
                latest_ratio = latest_ratio.max(ratio);
            }
        }

        match child.poll(cancellation, &failure_rx, program) {
            Ok(Some(status)) => break Ok(status),
            Err(error) => break Err(error),
            Ok(None) => {}
        }

        if Instant::now() >= next_heartbeat {
            let elapsed = started_at.elapsed().as_secs();
            // 抽帧和封装有时不能稳定输出逐行进度，因此仍保留心跳事件，避免界面看起来像完全卡死。
            // Extraction and muxing do not always emit stable line-by-line progress, so heartbeat updates remain as a fallback to avoid a frozen-looking UI.
            let file_fraction = start_fraction + (end_fraction - start_fraction) * latest_ratio;
            let generated_suffix = if capture_frames {
                format!("，已生成 {observed_count} 帧")
            } else {
                String::new()
            };
            progress.emit(
                app,
                phase,
                format!("{heartbeat_message}，已运行 {elapsed} 秒{generated_suffix}"),
                file_fraction,
                observed_count,
                total,
            );
            next_heartbeat = Instant::now() + Duration::from_millis(500);
        }

        thread::sleep(Duration::from_millis(50));
    };
    drop(child);
    let stdout = stdout_reader.join();
    while let Ok(line) = progress_rx.try_recv() {
        if let Some(frame) = parse_ffmpeg_frame_count(&line) { observed_count = observed_count.max(frame); }
    }
    let stderr = stderr_reader.join();
    stdout.map_err(|_| "FFmpeg 进度读取线程异常终止".to_owned())?;
    let (frames, pixel_frames, stderr) = stderr.map_err(|_| "FFmpeg 诊断读取线程异常终止".to_owned())?;
    let status = status?;
    cancellation.check()?;
    if let Ok(error) = failure_rx.try_recv() {
        return Err(error);
    }
    if !status.success() {
        return Err(format!(
            "FFmpeg 命令执行失败（已处理 {observed_count} 帧，退出码 {:?}）：{}",
            status.code(),
            stderr
        ));
    }
    let finished_frames = if capture_frames { frames.len().max(observed_count) } else { total };
    progress.emit(
        app,
        phase,
        heartbeat_message,
        end_fraction,
        finished_frames,
        if total == 0 { finished_frames } else { total },
    );
    Ok((frames, pixel_frames))
}

// 仅从进度协议行首的 frame= 读取帧数。
// Read frame counts only from a leading frame= progress field.
fn parse_ffmpeg_frame_count(line: &str) -> Option<usize> {
    line.strip_prefix("frame=")?.trim().parse().ok()
}

// 历史字段 out_time_ms 与 out_time_us 均以微秒计，可直接除以微秒总时长。
// Both legacy out_time_ms and out_time_us use microseconds, matching the duration denominator.
fn parse_ffmpeg_progress_ratio(line: &str, duration_micros: Option<f64>) -> Option<f64> {
    let duration_micros = duration_micros?;
    let value = if let Some(raw) = line.strip_prefix("out_time_ms=") {
        raw.trim().parse::<f64>().ok()
    } else if let Some(raw) = line.strip_prefix("out_time_us=") {
        raw.trim().parse::<f64>().ok()
    } else {
        None
    }?;
    Some((value / duration_micros).clamp(0.0, 1.0))
}

// 视频结束位置以流起点减去容器起点后再加流时长计算。
// Compute the video end as the stream start relative to container start plus stream duration.
#[derive(Deserialize)]
struct VideoProbe {
    streams: Vec<VideoStream>,
    format: VideoFormat,
}

#[derive(Deserialize)]
struct VideoStream {
    width: u32,
    height: u32,
    nb_frames: Option<String>,
    start_time: Option<String>,
    duration: Option<String>,
}

#[derive(Deserialize)]
struct VideoFormat {
    start_time: Option<String>,
    duration: Option<String>,
}

impl VideoProbe {
    fn frame_count(&self) -> Option<usize> {
        self.streams[0].nb_frames.as_deref()?.parse().ok()
    }

    fn duration_seconds(&self) -> Option<f64> {
        self.format.duration.as_deref()?.parse().ok()
    }

    fn video_end(&self) -> Result<Option<i64>, String> {
        let stream = &self.streams[0];
        let (Some(start), Some(duration)) = (
            stream.start_time.as_deref().and_then(seconds_to_ticks),
            stream.duration.as_deref().and_then(seconds_to_ticks),
        ) else {
            return Ok(None);
        };
        let format_start = self
            .format
            .start_time
            .as_deref()
            .and_then(seconds_to_ticks)
            .unwrap_or(0);
        start
            .checked_sub(format_start)
            .and_then(|offset| offset.checked_add(duration))
            .map(Some)
            .ok_or_else(|| "视频结束时间溢出".to_owned())
    }
}

// 只将有限且在正负 10¹⁵ 微秒内的秒值四舍五入到整数时基。
// Round finite seconds to integer ticks only within ±10¹⁵ microseconds.
fn seconds_to_ticks(raw: &str) -> Option<i64> {
    let scaled = raw.parse::<f64>().ok()? * TIMELINE_TICKS_PER_SECOND as f64;
    (scaled.is_finite() && (-1e15..=1e15).contains(&scaled)).then(|| scaled.round() as i64)
}

fn read_probe_pipe(pipe: impl Read, name: &str, limit: u64, failure: mpsc::Sender<String>) -> Vec<u8> {
    let mut data = Vec::new();
    match pipe.take(limit + 1).read_to_end(&mut data) {
        Ok(n) if n as u64 <= limit => return data,
        Ok(_) => {
            let _ = failure.send(format!("FFprobe {name} 超过 {limit} 字节"));
        }
        Err(error) => {
            let _ = failure.send(format!("无法读取 FFprobe {name}：{error}"));
        }
    }
    data
}

// 并行限量读取 FFprobe 输出与诊断，按已知尺寸和帧数预检视频预算。
// Bound FFprobe output and diagnostics concurrently and preflight known dimensions and frame counts against the video budget.
fn probe_video(
    ffprobe: &Path,
    input: &Path,
    cancellation: &CancellationToken,
) -> Result<VideoProbe, String> {
    cancellation.check()?;
    let mut child = hidden_command(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "V:0",
            "-show_entries",
            "stream=width,height,nb_frames,start_time,duration:format=start_time,duration",
            "-of",
            "json",
        ])
        .arg(ffmpeg_file_arg(input))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("无法启动 FFprobe：{error}"))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let mut child = ChildGuard(Some(child));
    let stdout = stdout.expect("FFprobe stdout is piped");
    let stderr = stderr.expect("FFprobe stderr is piped");
    let (failure_tx, failure_rx) = mpsc::channel();
    let stdout_tx = failure_tx.clone();
    let stdout_reader = thread::spawn(move || read_probe_pipe(stdout, "stdout", 4 * 1024 * 1024, stdout_tx));
    let stderr_reader = thread::spawn(move || read_probe_pipe(stderr, "stderr", 256 * 1024, failure_tx));
    // 探测阶段和抽帧一样可以等待或取消，管道并行读取以免工具阻塞。
    // The probe is cancellable like frame extraction, with concurrent pipe reads to avoid blocking the tool.
    let status = loop {
        match child.poll(cancellation, &failure_rx, ffprobe) {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(error) => break Err(error),
        }
    };
    drop(child);
    let stdout = stdout_reader.join();
    let stderr = stderr_reader.join();
    let bytes = stdout.map_err(|_| "FFprobe 输出读取线程异常终止".to_owned())?;
    let stderr = stderr.map_err(|_| "FFprobe 诊断读取线程异常终止".to_owned())?;
    let status = status?;
    if let Ok(error) = failure_rx.try_recv() {
        return Err(error);
    }
    if !status.success() {
        return Err(format!(
            "FFprobe 无法读取视频信息：{}",
            String::from_utf8_lossy(&stderr).trim()
        ));
    }
    cancellation.check()?;
    let probe: VideoProbe = serde_json::from_slice(&bytes)
        .map_err(|error| format!("无法读取 FFprobe 视频信息：{error}"))?;
    let stream = probe.streams.first().ok_or("找不到可解码的视频流")?;
    if stream.width == 0 || stream.height == 0 {
        return Err("FFprobe 无法读取视频尺寸".into());
    }
    // 先检查已知帧数，缺少帧数的容器在实际抽帧时按像素累计限额。
    // Preflight known frame counts; containers without a count are limited by actual decoded pixels.
    let frame_count = probe.frame_count().unwrap_or(1).max(1);
    if exceeds_max_video_pixel_frames(stream.width, stream.height, frame_count) {
        return Err(video_budget_error(
            video_pixel_frames(stream.width, stream.height, frame_count),
            frame_count,
        ));
    }
    Ok(probe)
}

// 按显示顺序记录零基帧号、尺寸以及可选的微秒时间戳和时长。
// Record zero-based display order, dimensions and optional timestamps and durations in microseconds.
#[derive(Clone, Copy, Debug)]
struct FrameTiming {
    index: usize,
    pts: Option<i64>,
    duration: Option<i64>,
    width: u32,
    height: u32,
}

// 仅接受以 Parsed_showinfo 过滤器前缀开头且正文首字段为 n: 的行。
// Require the Parsed_showinfo filter prefix at line start and n: as the first payload field.
fn parse_frame_timing(line: &str) -> Option<FrameTiming> {
    let fields = line.strip_prefix("[Parsed_showinfo_")?;
    let (_, fields) = fields.split_once("] ")?;
    let fields = fields.trim_start().strip_prefix("n:")?;
    let read_field = |name| fields.split_once(name)?.1.split_whitespace().next();
    let (width, height) = read_field(" s:")?.split_once('x')?;
    Some(FrameTiming {
        index: fields.split_whitespace().next()?.parse().ok()?,
        pts: read_field(" pts:").and_then(|value| value.parse().ok()),
        duration: read_field(" duration:").and_then(|value| value.parse().ok()),
        width: width.parse().ok()?,
        height: height.parse().ok()?,
    })
}

fn video_budget_error(pixel_frames: u64, frame_number: usize) -> String {
    if frame_number > MAX_VIDEO_FRAMES {
        return format!("视频帧数 {frame_number} 超过允许的 {MAX_VIDEO_FRAMES}，请缩短视频");
    }
    format!("第 {frame_number} 帧超出视频像素帧预算：{pixel_frames} 超过允许的 {MAX_VIDEO_PIXEL_FRAMES}，请缩短视频或降低分辨率")
}

struct ExtractedFrames {
    files: Vec<PathBuf>,
    timings: Vec<FrameTiming>,
}

// 用 -copyts 保留时间，存在探测信息时用 -start_at_zero 归零，再以 settb 统一为微秒。
// Preserve timestamps with -copyts, shift to zero with -start_at_zero when probed and normalize to microseconds with settb.
fn extract_video_frames(
    app: &AppHandle,
    progress: &VideoProgressContext,
    cancellation: &CancellationToken,
    ffmpeg: &Path,
    input: &Path,
    directory: &Path,
    probe: Option<&VideoProbe>,
    strict: bool,
    slice: ProgressSlice,
) -> Result<ExtractedFrames, String> {
    fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    // 时间戳与 PNG 来自同一次顺序解码，在同一微秒时基中按显示顺序一一对应。
    // Timing and PNGs come from the same sequential decode, paired in display order on a common microsecond time base.
    let mut args: Vec<OsString> = [
        "-hide_banner",
        "-loglevel",
        "info",
        "-nostats",
        "-progress",
        "pipe:1",
        "-y",
        "-copyts",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    if probe.is_some() {
        args.push("-start_at_zero".into());
    }
    if strict {
        args.push("-xerror".into());
    }
    args.extend([OsString::from("-i"), ffmpeg_file_arg(input)]);
    args.extend(
        [
            "-map",
            "0:V:0",
            "-vf",
            "settb=1/1000000,showinfo=checksum=0",
            "-fps_mode",
            "passthrough",
            "-enc_time_base",
            "1/1000000",
            "-pix_fmt",
            "rgb24",
            "-noautoscale",
        ]
        .into_iter()
        .map(OsString::from),
    );
    args.push(ffmpeg_file_arg(&directory.join("frame_%09d.png")));
    let (timings, mut pixel_frames) = run_ffmpeg_with_progress(
        app,
        progress,
        cancellation,
        slice,
        probe.and_then(VideoProbe::frame_count).unwrap_or(0),
        true,
        probe.and_then(VideoProbe::duration_seconds),
        ffmpeg,
        args,
    )?;
    cancellation.check()?;
    let files = sorted_png_files(directory)?;
    if files.is_empty() {
        return Err("FFmpeg 未能从视频中解码出任何画面帧".into());
    }
    // 缺少 showinfo 的尾帧可能改变分辨率。只读 PNG 签名和 IHDR 尺寸，头无效时沿用探测值。
    // Tail frames missing showinfo may change size. Read only the PNG signature and IHDR dimensions, using the probe for invalid headers.
    if timings.len() < files.len() {
        if files.len() > MAX_VIDEO_FRAMES {
            return Err(video_budget_error(pixel_frames, files.len()));
        }
        for (offset, path) in files[timings.len()..].iter().enumerate() {
            cancellation.check()?;
            let frame_number = timings.len() + offset + 1;
            let mut header = [0u8; 24];
            let dimensions = match fs::File::open(path).and_then(|mut file| file.read_exact(&mut header)) {
                Ok(()) if header.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") => {
                    let width = u32::from_be_bytes(header[16..20].try_into().unwrap());
                    let height = u32::from_be_bytes(header[20..24].try_into().unwrap());
                    (width > 0 && height > 0).then_some((width, height))
                }
                Err(error) if error.kind() != std::io::ErrorKind::UnexpectedEof => {
                    return Err(format!("无法读取第 {frame_number} 帧的 PNG 头：{error}"));
                }
                _ => None,
            };
            let (width, height) = dimensions.or_else(|| probe.map(|p| (p.streams[0].width, p.streams[0].height)))
                .ok_or_else(|| format!("无法确定第 {frame_number} 帧的尺寸"))?;
            pixel_frames = pixel_frames.saturating_add(video_pixel_frames(width, height, 1));
            if pixel_frames > MAX_VIDEO_PIXEL_FRAMES {
                return Err(video_budget_error(pixel_frames, frame_number));
            }
        }
    }
    if strict && timings.len() != files.len() {
        return Err(format!(
            "第 {} 帧起无法配对视频时间戳与画面（{} 个时间戳，{} 个画面）",
            timings.len().min(files.len()) + 1,
            timings.len(),
            files.len()
        ));
    }
    Ok(ExtractedFrames { files, timings })
}

struct ConcatTimeline {
    path: PathBuf,
    start: i64,
    last_duration: i64,
}

// 直接将有符号整数微秒拆成秒和六位小数，避免浮点舍入。
// Split signed integer microseconds into seconds and six decimal places without floating-point rounding.
fn ffmpeg_seconds(ticks: i64) -> String {
    let absolute = ticks.unsigned_abs();
    let ticks_per_second = TIMELINE_TICKS_PER_SECOND as u64;
    let sign = if ticks < 0 { "-" } else { "" };
    format!(
        "{sign}{}.{:06}",
        absolute / ticks_per_second,
        absolute % ticks_per_second
    )
}

// 固定分辨率，用递增时间戳之差填写 ffconcat 时长，末帧优先采用流结束位置推算。
// Require constant dimensions and derive ffconcat durations from increasing timestamps. Prefer the stream end to time the last frame.
fn write_concat_timeline(
    source: &ExtractedFrames,
    probe: &VideoProbe,
    directory: &Path,
) -> Result<ConcatTimeline, String> {
    let first = source.timings[0];
    let start = first.pts.ok_or("第 1 帧缺少显示时间戳")?;
    let last_index = source.timings.len() - 1;
    let last = source.timings[last_index];
    let last_pts = last
        .pts
        .ok_or_else(|| format!("第 {} 帧缺少显示时间戳", last_index + 1))?;
    let last_duration = probe
        .video_end()?
        .map(|end| end.checked_sub(last_pts).ok_or("视频末帧时长溢出"))
        .transpose()?
        .filter(|duration| *duration > 0)
        .or(last.duration.filter(|duration| *duration > 0))
        .ok_or_else(|| format!("第 {} 帧缺少有效的末帧时长", last_index + 1))?;

    let path = directory.join("timings.ffconcat");
    let file = fs::File::create(&path).map_err(|error| error.to_string())?;
    let mut writer = std::io::BufWriter::new(file);
    writeln!(writer, "ffconcat version 1.0").map_err(|error| error.to_string())?;
    for (index, frame) in source.timings.iter().enumerate() {
        if (frame.width, frame.height) != (first.width, first.height) {
            return Err(format!(
                "第 {} 帧分辨率发生变化，无法保持原始 RGB 尺寸",
                index + 1
            ));
        }
        let pts = frame
            .pts
            .ok_or_else(|| format!("第 {} 帧缺少显示时间戳", index + 1))?;
        let duration = if let Some(next) = source.timings.get(index + 1) {
            let next_pts = next
                .pts
                .ok_or_else(|| format!("第 {} 帧缺少显示时间戳", index + 2))?;
            if next_pts <= pts {
                return Err(format!("第 {} 帧的显示时间戳未递增", index + 2));
            }
            next_pts.checked_sub(pts).ok_or("视频帧时长溢出")?
        } else {
            last_duration
        };
        // 列表只引用自动生成的相对文件名，逐帧时长保留可变帧率。
        // The list references only generated relative names, with durations that retain the variable frame rate.
        writeln!(
            writer,
            "file frame_{:09}.png\noption framerate {TIMELINE_TICKS_PER_SECOND}\nduration {}",
            index + 1,
            ffmpeg_seconds(duration)
        )
        .map_err(|error| error.to_string())?;
    }
    writer.flush().map_err(|error| error.to_string())?;
    Ok(ConcatTimeline {
        path,
        start,
        last_duration,
    })
}

// 仅拒绝明确判为已修改的帧，低纹理帧完整性不确定时继续验收。
// Reject only modified frames and continue checking low-texture frames with uncertain integrity.
fn verify_frame_integrity(integrity: IntegrityStatus, frame_number: usize) -> Result<(), String> {
    if integrity == IntegrityStatus::Modified {
        return Err(format!("成品第 {frame_number} 帧完整性校验失败：内容已修改"));
    }
    Ok(())
}

// 回读核对帧数、时间戳、末帧时长、认证正文和时序身份。拒绝已修改帧，每帧 RGB PSNR 必须高于 40 dB。
// Check frame count, timestamps, final duration, authenticated text and temporal identity. Reject modified frames and require RGB PSNR above 40 dB.
fn verify_watermarked_video_frames(
    app: &AppHandle,
    ffmpeg: &Path,
    output: &Path,
    directory: &Path,
    source: &ExtractedFrames,
    text: &str,
    key: &WatermarkKey,
    clip_id: [u8; 16],
    last_duration: i64,
    progress: &VideoProgressContext,
    cancellation: &CancellationToken,
) -> Result<VideoEncodeReport, String> {
    let actual = extract_video_frames(
        app,
        progress,
        cancellation,
        ffmpeg,
        output,
        directory,
        None,
        true,
        ProgressSlice {
            phase: "extracting-video-frames",
            message: "正在顺序回读成品视频的所有帧",
            start_fraction: 0.85,
            end_fraction: 0.90,
        },
    )?;
    let frame_count = source.files.len();
    if actual.files.len() != frame_count {
        return Err(format!(
            "成品第 {} 帧起的数量与源视频不一致（预期 {frame_count} 帧，实际 {} 帧）",
            actual.files.len().min(frame_count) + 1,
            actual.files.len()
        ));
    }
    let key_source = DecodeKeys::from(key.clone());
    let clip_id_hex = clip_id
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let mut worst_frame_index = 1;
    let mut worst_frame_psnr_db = f64::INFINITY;
    for (index, (source_path, actual_path)) in source.files.iter().zip(&actual.files).enumerate() {
        cancellation.check()?;
        let frame_number = index + 1;
        let actual_timing = actual.timings[index];
        if actual_timing.pts != source.timings[index].pts {
            return Err(format!("成品第 {frame_number} 帧显示时间戳与源视频不一致"));
        }
        if frame_number == frame_count && actual_timing.duration != Some(last_duration) {
            return Err(format!("成品第 {frame_number} 帧结束时间与源视频不一致"));
        }
        let result = key_source.extract(
            actual_path,
            ExtractOptions {
                allow_registration: false,
            },
            RecoveryOptions {
                cancellation: Some(cancellation.callback()),
                ..Default::default()
            },
            |_| Ok(()),
        );
        let report = match result {
            Ok(report) => report,
            Err(CoreError::Cancelled) => return Err("任务已取消".into()),
            Err(error) => return Err(format!("成品第 {frame_number} 帧水印认证失败：{error}")),
        };
        // AEAD 成功后核对正文及完整时序身份，杜绝其他帧或片段代替当前帧通过验收。
        // After AEAD authentication, match the text and entire temporal identity so another frame or clip cannot stand in for this frame.
        if report.text != text
            || !report.temporal.is_some_and(|temporal| {
                temporal.clip_id_hex == clip_id_hex
                    && temporal.frame_index as usize == index
                    && temporal.frame_count as usize == frame_count
            })
        {
            return Err(format!(
                "成品第 {frame_number} 帧的水印正文或时序身份不一致"
            ));
        }
        verify_frame_integrity(report.integrity, frame_number)?;
        // 用实际解码的源帧与成品帧计算 RGB PSNR，覆盖封装前嵌入及封装后的最终颜色。
        // Compare decoded source and final RGB frames so PSNR covers embedding and the final color after muxing.
        let psnr = calculate_rgb_psnr_between_image_files(source_path, actual_path)
            .map_err(|error| format!("无法计算成品第 {frame_number} 帧的 RGB PSNR：{error}"))?;
        if psnr.is_nan() {
            return Err(format!("成品第 {frame_number} 帧的 RGB PSNR 无效"));
        }
        if psnr < worst_frame_psnr_db {
            worst_frame_index = frame_number;
            worst_frame_psnr_db = psnr;
        }
        progress.emit(
            app,
            "verifying-video",
            format!("正在逐帧验证水印和 RGB PSNR：{frame_number}/{frame_count}"),
            0.90 + 0.05 * frame_number as f64 / frame_count as f64,
            frame_number,
            frame_count,
        );
    }
    cancellation.check()?;
    if !(worst_frame_psnr_db > MIN_VIDEO_PSNR_DB) {
        return Err(format!(
            "成品第 {worst_frame_index} 帧的 RGB PSNR 为 {worst_frame_psnr_db:.4} dB，必须严格大于 {MIN_VIDEO_PSNR_DB:.0} dB"
        ));
    }
    Ok(VideoEncodeReport {
        frame_count,
        worst_frame_index,
        worst_frame_psnr_db,
    })
}

// 仅枚举当前目录的常规 PNG 文件，定宽编号使路径排序与帧顺序一致。
// Enumerate regular PNG files in this directory only. Fixed-width names sort in frame order.
fn sorted_png_files(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("png")
            && entry.file_type().map_err(|error| error.to_string())?.is_file()
        {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod timeline_tests {
    use super::*;

    #[test]
    fn frame_integrity_keeps_authentication_uncertainty_and_modification_independent() {
        let mut content = VideoFrameIntegrity::default();
        for status in [
            IntegrityStatus::Intact,
            IntegrityStatus::Uncertain,
            IntegrityStatus::Intact,
        ] {
            content.observe(status);
        }
        assert_eq!((content.modified, content.uncertain), (0, 1));
        assert_eq!(
            content.summarize(Some(3), 3, 3, false, 0, false),
            (true, IntegrityStatus::Uncertain)
        );
        assert_eq!(
            VideoFrameIntegrity::default().summarize(Some(4), 3, 4, false, 0, true),
            (false, IntegrityStatus::Uncertain)
        );
        assert!(verify_frame_integrity(IntegrityStatus::Modified, 1).is_err());
        let frame = |frame_index, frame_count| Ok(ExtractReport {
            text: "clip".into(), integrity: IntegrityStatus::Intact,
            fingerprint_distance: 0, corrected_codewords: 0,
            original_width: 640, original_height: 480, current_width: 640, current_height: 480,
            tamper_regions: Vec::new(), sync_registration: SyncRegistration::identity(1.0),
            temporal: Some(watermark_core::payload::TemporalPayload {
                clip_id_hex: "01".repeat(16), frame_index, frame_count,
            }),
        });
        let reports = [(0, frame(0, 3)), (1, Err(CoreError::RecoveryTimeout)), (2, frame(2, 3))];
        let token = CancellationToken::new(None, Default::default());
        let report = aggregate_decode_reports(&reports, &token).ok().expect("三帧聚合失败");
        assert_eq!(report.unreadable_frames, 1);
        assert!(report.replaced_frames == 0
                && !report.timeline_anomalies.iter().any(|range| range.kind == TimelineAnomalyKind::Replacement)
                && report.integrity == IntegrityStatus::Uncertain
                && report.recovery_timed_out);
        for count in [3, 4] {
            let reports = [(0, frame(0, count)), (1, Err(CoreError::HeaderNotFound)),
                (2, Err(CoreError::RecoveryTimeout)), (3, frame(count - 1, count))];
            assert!(aggregate_decode_reports(&reports, &token).is_ok_and(|r| r.integrity == IntegrityStatus::Modified));
        }
        content.observe(IntegrityStatus::Modified);
        assert_eq!((content.modified, content.uncertain), (1, 1));
        assert_eq!(
            content.summarize(Some(4), 4, 4, false, 0, false),
            (true, IntegrityStatus::Modified)
        );
        assert_eq!(
            content.summarize(Some(4), 3, 4, true, 0, false),
            (false, IntegrityStatus::Modified)
        );
        assert_eq!(
            VideoFrameIntegrity::default().summarize(None, 3, 3, false, 0, false),
            (true, IntegrityStatus::Uncertain)
        );
    }

    #[test]
    fn timeline_alignment_distinguishes_insertions() {
        let result = align_timeline(&[Some(0), Some(1), None, None, Some(2), Some(3)], 4, &[]);
        assert_eq!(result.inserted_frames, 2);
        assert_eq!(result.deleted_frames, 0);
        assert_eq!(result.replaced_frames, 0);
        assert_eq!(result.unique_valid_frames, 4);
        assert_eq!(result.anomalies.len(), 1);
        assert_eq!(result.anomalies[0].kind, TimelineAnomalyKind::Insertion);
        assert_eq!(result.anomalies[0].physical_start_frame, Some(3));
        assert_eq!(result.anomalies[0].physical_end_frame, Some(4));
    }

    #[test]
    fn timeline_alignment_distinguishes_replacement_and_deletion() {
        let replaced = align_timeline(&[Some(0), None, Some(2), Some(3)], 4, &[]);
        assert_eq!(replaced.replaced_frames, 1);
        assert_eq!(replaced.deleted_frames, 0);
        assert_eq!(replaced.inserted_frames, 0);

        let deleted = align_timeline(&[Some(0), Some(2), Some(3)], 4, &[]);
        assert_eq!(deleted.deleted_frames, 1);
        assert_eq!(deleted.replaced_frames, 0);
    }

    #[test]
    fn timeline_alignment_marks_duplicates_and_reordering() {
        let duplicate = align_timeline(&[Some(0), Some(1), Some(1), Some(2), Some(3)], 4, &[]);
        assert_eq!(duplicate.duplicate_frames, 1);
        assert_eq!(duplicate.out_of_order_frames, 0);
        assert_eq!(duplicate.anomalies[0].physical_start_frame, Some(3));

        let reordered = align_timeline(&[Some(0), Some(2), Some(1), Some(3)], 4, &[]);
        assert_eq!(reordered.out_of_order_frames, 2);
        assert_eq!(reordered.duplicate_frames, 0);
        let range = reordered
            .anomalies
            .iter()
            .find(|range| range.kind == TimelineAnomalyKind::OutOfOrder)
            .expect("错序区间应存在");
        assert_eq!(range.physical_start_frame, Some(2));
        assert_eq!(range.physical_end_frame, Some(3));
        assert_eq!(range.expected_start_frame, Some(2));
        assert_eq!(range.expected_end_frame, Some(3));
    }

    #[test]
    fn timeline_alignment_keeps_insertions_and_missing_originals_separate() {
        let result = align_timeline(&[Some(0), None, Some(1), Some(3), None, Some(4)], 5, &[]);
        assert_eq!(result.inserted_frames, 2);
        assert_eq!(result.deleted_frames, 1);
        assert_eq!(result.replaced_frames, 0);
        assert_eq!(result.unique_valid_frames, 4);
    }

    #[test]
    fn timeline_alignment_keeps_declared_frame_count_sparse() {
        let result = align_timeline(&[Some(0), Some(999_999_999)], 1_000_000_000, &[]);
        assert_eq!(result.unique_valid_frames, 2);
        assert_eq!(result.deleted_frames, 999_999_998);
        assert_eq!(result.anomalies.len(), 1);
        assert_eq!(result.anomalies[0].expected_start_frame, Some(2));
        assert_eq!(result.anomalies[0].expected_end_frame, Some(999_999_999));
    }
}

#[cfg(test)]
mod encode_guard_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn ffmpeg_input_arg_does_not_pass_dash_filename_as_flag() {
        let arg = ffmpeg_file_arg(Path::new("-evil.mp4"));
        let text = arg.to_string_lossy();
        assert!(
            !text.starts_with("-e"),
            "dash-prefixed input must not become an ffmpeg flag: {text}"
        );
        assert!(text.contains("-evil.mp4"));
    }

    #[test]
    fn effective_video_strength_keeps_user_eight() {
        assert!((effective_video_strength(8.0) - 8.0).abs() < f32::EPSILON);
        assert!((effective_video_strength(1.0) - 3.0).abs() < f32::EPSILON);
        assert!((effective_video_strength(32.0) - 20.0).abs() < f32::EPSILON);
    }

    #[test]
    fn frame_timing_preserves_microsecond_values_and_reads_dimensions() {
        let line = "[Parsed_showinfo_1 @ 000001] n:   1 pts: 149218 pts_time:0.149218 duration:  13379 duration_time:0.013379 fmt:gbrp cl:left sar:1/1 s:640x480 i:P";
        let timing = parse_frame_timing(line).unwrap();
        assert_eq!(timing.pts, Some(149_218));
        assert_eq!(timing.duration, Some(13_379));
        assert_eq!((timing.width, timing.height), (640, 480));
        assert_eq!(ffmpeg_seconds(timing.duration.unwrap()), "0.013379");
        assert_eq!(ffmpeg_seconds(-12), "-0.000012");
    }

    #[test]
    fn video_pixel_budget_rejects_oversize_clips() {
        assert!(!exceeds_max_video_pixel_frames(1920, 1080, 100));
        assert!(exceeds_max_video_pixel_frames(1920, 1080, 20_000));
    }
}
