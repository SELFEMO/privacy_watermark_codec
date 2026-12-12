use std::{
    collections::{HashMap, VecDeque},
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;
use tracing::info;
use walkdir::WalkDir;
use watermark_core::{
    calculate_rgb_psnr_between_image_files, crypto::random_bytes,
    embed_image_file_with_auto_strength, extract_image_file_with_recovery, CoreError, EmbedOptions,
    ExtractOptions, IntegrityStatus, KeySource, RecoveryMode, RecoveryOptions, SyncRegistration,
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

const MAX_VIDEO_PIXEL_FRAMES: u64 = 1920 * 1080 * 8_000;
const MIN_VIDEO_PSNR_DB: f64 = 40.0;
const TIMELINE_TICKS_PER_SECOND: i64 = 1_000_000;

pub fn effective_video_strength(ui: f32) -> f32 {
    ui.clamp(3.0, 20.0)
}

pub(crate) fn ffmpeg_input_arg(path: &Path) -> OsString {
    let file_name = path.file_name().unwrap_or_default();
    if !file_name.to_string_lossy().starts_with('-') {
        return path.as_os_str().to_owned();
    }
    if let Ok(canonical) = dunce_canonicalize(path) {
        #[cfg(windows)]
        {
            let text = canonical.to_string_lossy();
            if text.starts_with(r"\\?\") {
                return canonical.into_os_string();
            }
            let mut prefixed = OsString::from(r"\\?\");
            prefixed.push(canonical.as_os_str());
            return prefixed;
        }
        #[cfg(not(windows))]
        {
            return canonical.into_os_string();
        }
    }
    let mut prefixed = OsString::from(".");
    prefixed.push(std::path::MAIN_SEPARATOR.to_string());
    prefixed.push(file_name);
    prefixed
}

fn dunce_canonicalize(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize()
}

fn video_pixel_frames(width: u32, height: u32, frame_count: usize) -> u64 {
    u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(frame_count as u64)
}

pub(crate) fn exceeds_max_video_pixel_frames(width: u32, height: u32, frame_count: usize) -> bool {
    video_pixel_frames(width, height, frame_count) > MAX_VIDEO_PIXEL_FRAMES
}

#[derive(Debug, Clone, Copy)]
pub struct VideoProcessingOptions {
    pub frame_parallelism: usize,
}

#[derive(Debug, Clone)]
pub struct VideoProgressContext {
    pub task_id: Option<String>,
    pub task: TaskProgressKind,
    pub file_index: usize,
    pub file_total: usize,
    pub file_path: String,
}

impl VideoProgressContext {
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

#[derive(Debug, Clone)]
pub struct VideoEncodeReport {
    pub frame_count: usize,
    pub worst_frame_index: usize,
    pub worst_frame_psnr_db: f64,
}

#[derive(Debug, Clone)]
pub struct VideoDecodeReport {
    pub text: String,
    pub integrity: IntegrityStatus,
    pub corrected_codewords: usize,
    pub frame_count: usize,
    pub expected_frame_count: Option<usize>,
    pub valid_frames: usize,
    pub all_frames_authenticated: bool,
    pub modified_frames: usize,
    pub uncertain_frames: usize,
    pub missing_frames: usize,
    pub inserted_frames: usize,
    pub deleted_frames: usize,
    pub duplicate_frames: usize,
    pub out_of_order_frames: usize,
    pub replaced_frames: usize,
    pub unreadable_frames: usize,
    pub transformed_frames: usize,
    pub timeline_anomalies: Vec<TimelineAnomalyRange>,
    pub tamper_regions: Vec<TamperRegion>,
    pub sync_registration: Option<SyncRegistration>,
}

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
        "extracting-video-frames",
        "FFmpeg 正在抽取视频帧，输出会先写入临时工作区",
        0.04,
        0.28,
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
    for (chunk_index, chunk) in frames.chunks(parallelism).enumerate() {
        cancellation.check()?;
        let start_index = chunk_index * parallelism;
        thread::scope(|scope| {
            let mut handles = Vec::with_capacity(chunk.len());
            for (offset, frame) in chunk.iter().enumerate() {
                let frame = frame.clone();
                let frame_index = u32::try_from(start_index + offset)
                    .map_err(|_| "视频帧序号超出协议范围".to_owned())?;
                let output_frame = marked_frames.join(frame.file_name().unwrap());
                let key = key.clone();
                let text = text.to_owned();
                handles.push(scope.spawn(move || {
                    let options = EmbedOptions {
                        text,
                        key,
                        // 视频强度只按用户滑条钳到 3–20，不再偷偷抬到 16；PSNR 不足时由核心逐级降到 4。
                        // Video strength follows the UI slider clamped to 3–20 and is no longer silently raised to 16; the core backs off to 4 when PSNR is too low.
                        strength: video_strength,
                        media_kind: "video_frame".into(),
                        temporal: Some(TemporalContext {
                            clip_id,
                            frame_index,
                            frame_count,
                        }),
                    };
                    embed_image_file_with_auto_strength(&frame, &output_frame, &options)
                }));
            }

            let mut failure = None;
            for (offset, handle) in handles.into_iter().enumerate() {
                let frame_number = start_index + offset + 1;
                let result = handle
                    .join()
                    .map_err(|_| format!("第 {frame_number} 帧编码线程异常终止"))
                    .and_then(|result| {
                        result.map_err(|error| format!("第 {frame_number} 帧水印嵌入失败：{error}"))
                    });
                // 等待已经启动的线程并保留最早失败的帧号，只有每帧嵌入成功才封装。
                // Join the workers already started and retain the earliest failure; mux only after every frame embeds.
                if let Err(error) = result {
                    failure.get_or_insert(error);
                }
            }
            failure.map_or(Ok(()), Err)
        })?;
        cancellation.check()?;

        let processed = ((chunk_index + 1) * parallelism).min(frames.len());
        let frame_fraction = processed as f64 / frames.len() as f64;
        progress.emit(
            app,
            "processing-video-frames",
            format!("正在嵌入视频帧水印：{processed}/{}", frames.len()),
            0.30 + frame_fraction * 0.54,
            processed,
            frames.len(),
        );
        info!(
            processed,
            total = frames.len(),
            parallelism,
            "视频帧水印处理进度"
        );
    }

    cancellation.check()?;
    info!(frames = frames.len(), "开始按源视频时间戳封装并复制音轨");
    // 无损 RGB H.264 避免颜色空间往返影响水印和逐帧 RGB PSNR。
    // Lossless RGB H.264 avoids a color-space round trip that can alter the watermark and frame RGB PSNR.
    progress.emit(
        app,
        "muxing-video",
        "正在重新封装视频并复制音轨",
        0.86,
        0,
        frames.len(),
    );
    run_ffmpeg_with_progress(
        app,
        &progress,
        cancellation,
        "muxing-video",
        "FFmpeg 正在重新封装输出视频",
        0.86,
        0.91,
        0,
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
            timeline.path.into_os_string(),
            OsString::from("-i"),
            ffmpeg_input_arg(input),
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
            output.as_os_str().to_owned(),
        ],
    )?;

    let report = verify_watermarked_video_frames(
        app,
        &tools.ffmpeg,
        output,
        &work_dir.path().join("verified"),
        &source,
        text,
        key,
        clip_id,
        timeline.last_duration,
        &progress,
        cancellation,
    )?;

    info!(output = %output.display(), frames = frames.len(), "视频水印编码完成");
    Ok(report)
}

pub fn decode_video(
    app: &AppHandle,
    input: &Path,
    key_source: &KeySource,
    options: VideoProcessingOptions,
    recovery_mode: RecoveryMode,
    cancellation: &CancellationToken,
    progress: VideoProgressContext,
) -> Result<VideoDecodeReport, String> {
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
        "extracting-video-frames",
        "FFmpeg 正在抽取待检测视频帧，输出会先写入临时工作区",
        0.04,
        0.28,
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
    let mut reports = Vec::with_capacity(frames.len());
    for (chunk_index, chunk) in frames.chunks(parallelism).enumerate() {
        cancellation.check()?;
        let start_index = chunk_index * parallelism;
        let mut chunk_reports = thread::scope(|scope| {
            let mut handles = Vec::with_capacity(chunk.len());
            for (offset, frame) in chunk.iter().enumerate() {
                let frame = frame.clone();
                let key_source = key_source.clone();
                let cancellation = cancellation.callback();
                handles.push(scope.spawn(move || {
                    let physical_index = start_index + offset;
                    let options = ExtractOptions {
                        // 首轮并行解码关闭几何搜索，是为了快速覆盖正常帧；只有失败帧才进入串行重配准，避免攻击者用单帧拖垮整段视频。
                        // The first parallel pass disables geometry search to cover normal frames quickly; only failures enter serial re-registration so one attacked frame cannot stall the whole video.
                        allow_registration: false,
                    };
                    (
                        physical_index,
                        extract_image_file_with_recovery(
                            &frame,
                            &key_source,
                            options,
                            RecoveryOptions {
                                mode: recovery_mode,
                                cancellation: Some(cancellation),
                                max_duration: None,
                            },
                            |_| Ok(()),
                        ),
                    )
                }));
            }
            let mut completed = Vec::with_capacity(chunk.len());
            for handle in handles {
                completed.push(
                    handle
                        .join()
                        .map_err(|_| "视频帧解码线程异常终止".to_owned())?,
                );
            }
            Ok::<Vec<_>, String>(completed)
        })?;
        reports.append(&mut chunk_reports);
        let processed = ((chunk_index + 1) * parallelism).min(frames.len());
        let frame_fraction = processed as f64 / frames.len() as f64;
        progress.emit(
            app,
            "checking-video-frames",
            format!("正在逐帧解码检测：{processed}/{}", frames.len()),
            0.30 + frame_fraction * 0.56,
            processed,
            frames.len(),
        );
    }
    reports.sort_by_key(|(index, _)| *index);

    let failed_total = reports.iter().filter(|(_, result)| result.is_err()).count();
    let mut failed_processed = 0_usize;
    let recovery_deadline = Instant::now()
        + Duration::from_secs(match recovery_mode {
            RecoveryMode::Standard => 10,
            RecoveryMode::Deep => 60,
        });
    let mut recovery_timed_out = false;
    for (physical_index, result) in &mut reports {
        if matches!(
            result,
            Err(CoreError::HeaderNotFound
                | CoreError::PayloadCorrupted
                | CoreError::RecoveryTimeout)
        ) {
            cancellation.check()?;
            // 失败帧共享整段恢复预算，避免一段无水印视频把单帧上限累乘成数小时等待。
            // Failed frames share one clip recovery budget so an unmarked video cannot multiply a per-frame limit into hours of waiting.
            if Instant::now() >= recovery_deadline {
                recovery_timed_out = true;
                break;
            }
            let failed_before = failed_processed;
            let frame_number = *physical_index + 1;
            *result = extract_image_file_with_recovery(
                &frames[*physical_index],
                key_source,
                ExtractOptions {
                    allow_registration: true,
                },
                RecoveryOptions {
                    mode: recovery_mode,
                    cancellation: Some(cancellation.callback()),
                    max_duration: Some(recovery_deadline.saturating_duration_since(Instant::now())),
                },
                |search| {
                    cancellation.check().map_err(|_| CoreError::Cancelled)?;
                    if !search.should_emit {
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
                    // 评分只占该失败帧回退区间的前 80%，完整验证占后 20%，避免 1025/1025 之后验证阶段把进度条往回拨。
                    // Scoring uses the first 80% of this failed frame's fallback slice and full verification uses the last 20%, so the bar cannot rewind after 1025/1025.
                    let within_frame = if search.stage == "verify" {
                        0.80 + candidate_fraction * 0.20
                    } else {
                        candidate_fraction * 0.80
                    };
                    let fallback_fraction =
                        (failed_before as f64 + within_frame) / failed_total.max(1) as f64;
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
            cancellation.check()?;
            recovery_timed_out |= matches!(result, Err(CoreError::RecoveryTimeout))
                || Instant::now() >= recovery_deadline;
            failed_processed += 1;
        }
    }
    progress.emit(
        app,
        "summarizing-video",
        "正在执行时间轴序列对齐并汇总检测结果",
        0.94,
        frames.len(),
        frames.len(),
    );

    let mut temporal_votes: HashMap<(String, String, u32), usize> = HashMap::new();
    let mut legacy_votes: HashMap<String, usize> = HashMap::new();
    for (_, result) in &reports {
        if let Ok(report) = result {
            if let Some(temporal) = &report.temporal {
                *temporal_votes
                    .entry((
                        report.text.clone(),
                        temporal.clip_id_hex.clone(),
                        temporal.frame_count,
                    ))
                    .or_default() += 1;
            } else {
                *legacy_votes.entry(report.text.clone()).or_default() += 1;
            }
        }
    }
    let expected_temporal = temporal_votes
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(identity, _)| identity);
    let expected_legacy_text = legacy_votes
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(text, _)| text);
    if expected_temporal.is_none() && expected_legacy_text.is_none() {
        if recovery_timed_out {
            return Err(CoreError::RecoveryTimeout.to_string());
        }
        return Err(format!(
            "视频逐帧校验失败：共 {} 帧，没有任何帧成功提取水印",
            frames.len()
        ));
    }

    let expected_frame_count = expected_temporal
        .as_ref()
        .map(|(_, _, count)| *count as usize);
    let mut temporal_observations = vec![None; reports.len()];
    let mut legacy_valid_frames = 0_usize;
    let mut frame_integrity = VideoFrameIntegrity::default();
    let mut transformed_frames = 0_usize;
    let mut corrected_codewords = 0_usize;
    let mut tamper_regions = Vec::new();
    let mut sync_registration = None;

    for (physical_index, result) in &reports {
        cancellation.check()?;
        let Ok(report) = result else {
            continue;
        };
        let identity_matches = if let Some((text, clip_id, frame_count)) = &expected_temporal {
            report.text.as_str() == text.as_str()
                && report.temporal.as_ref().is_some_and(|temporal| {
                    temporal.clip_id_hex.as_str() == clip_id.as_str()
                        && temporal.frame_count == *frame_count
                })
        } else {
            expected_legacy_text
                .as_ref()
                .is_some_and(|text| report.text.as_str() == text.as_str())
                && report.temporal.is_none()
        };
        if !identity_matches {
            continue;
        }

        if let Some(expected_count) = expected_frame_count {
            let Some(temporal) = &report.temporal else {
                continue;
            };
            let expected_index = temporal.frame_index as usize;
            if expected_index >= expected_count {
                continue;
            }
            temporal_observations[*physical_index] = Some(expected_index);
        } else {
            legacy_valid_frames += 1;
        }

        corrected_codewords += report.corrected_codewords;
        frame_integrity.observe(report.integrity);
        if !report.sync_registration.is_identity() {
            transformed_frames += 1;
            sync_registration.get_or_insert(report.sync_registration);
        } else if sync_registration.is_none() {
            sync_registration = Some(report.sync_registration);
        }
        tamper_regions.extend(report.tamper_regions.iter().cloned());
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
        let alignment = align_timeline(&temporal_observations, expected_count);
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
        let unreadable = frames.len().saturating_sub(legacy_valid_frames);
        (
            legacy_valid_frames,
            unreadable,
            0,
            0,
            0,
            0,
            unreadable,
            unreadable,
            Vec::new(),
        )
    };

    let has_timeline_attack = missing_frames > 0
        || inserted_frames > 0
        || duplicate_frames > 0
        || out_of_order_frames > 0
        || replaced_frames > 0;
    let (all_frames_authenticated, integrity) = frame_integrity.summarize(
        expected_frame_count,
        valid_frames,
        frames.len(),
        has_timeline_attack,
        transformed_frames,
    );

    let text = expected_temporal
        .as_ref()
        .map(|(text, _, _)| text.clone())
        .or(expected_legacy_text)
        .unwrap_or_default();
    Ok(VideoDecodeReport {
        text,
        integrity,
        corrected_codewords,
        frame_count: frames.len(),
        expected_frame_count,
        valid_frames,
        all_frames_authenticated,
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
        tamper_regions,
        sync_registration,
    })
}

#[derive(Default)]
struct VideoFrameIntegrity {
    modified: usize,
    uncertain: usize,
}

impl VideoFrameIntegrity {
    fn observe(&mut self, integrity: IntegrityStatus) {
        match integrity {
            IntegrityStatus::Modified => self.modified += 1,
            IntegrityStatus::Uncertain => self.uncertain += 1,
            IntegrityStatus::Intact => {}
        }
    }

    fn summarize(
        &self,
        expected_frame_count: Option<usize>,
        valid_frames: usize,
        physical_frames: usize,
        has_timeline_attack: bool,
        transformed_frames: usize,
    ) -> (bool, IntegrityStatus) {
        // 水印认证与内容指纹分别判定。旧视频可认证所有现存帧正文，原始时序仍为不确定。
        // Authentication and fingerprint integrity are independent. Legacy text may authenticate in every present frame while original chronology remains uncertain.
        let all_frames_authenticated = match expected_frame_count {
            Some(expected) => {
                !has_timeline_attack && valid_frames == expected && expected == physical_frames
            }
            None => valid_frames == physical_frames,
        };
        let integrity = if has_timeline_attack || self.modified > 0 || transformed_frames > 0 {
            IntegrityStatus::Modified
        } else if expected_frame_count.is_none() || self.uncertain > 0 {
            IntegrityStatus::Uncertain
        } else {
            IntegrityStatus::Intact
        };
        (all_frames_authenticated, integrity)
    }
}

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

fn align_timeline(observations: &[Option<usize>], expected_count: usize) -> TimelineAlignment {
    let mut alignment = TimelineAlignment::default();
    let mut present_indices: Vec<usize> = observations
        .iter()
        .flatten()
        .copied()
        .filter(|expected_index| *expected_index < expected_count)
        .collect();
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
        let physical_start = previous_physical.map_or(0, |value| value + 1);
        let physical_end = next_anchor.map_or(observations.len(), |(value, _)| value);
        let expected_start = previous_expected.map_or(0, |value| value + 1);
        let expected_end = next_anchor.map_or(expected_count, |(_, value)| value);
        let unknown_runs = collect_unknown_runs(observations, physical_start, physical_end);
        let missing_runs = collect_missing_runs(&present_indices, expected_start, expected_end);

        // 同一对齐锚点区间内，“一个未匹配物理帧 + 一个缺失原始帧”按最小编辑解释为替换；区间游标可直接处理超长连续攻击而无需逐帧分配内存。
        // Within one alignment-anchor gap, one unmatched physical frame plus one absent original frame is the minimum-edit interpretation of a replacement; range cursors handle long attacks without per-frame allocation.
        align_gap_runs(unknown_runs, missing_runs, &mut alignment);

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

#[derive(Debug, Clone, Copy)]
struct IndexRun {
    start: usize,
    len: usize,
}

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

fn single_frame_anomaly(
    kind: TimelineAnomalyKind,
    physical_index: Option<usize>,
    expected_index: Option<usize>,
) -> TimelineAnomalyRange {
    range_anomaly(kind, physical_index, expected_index, 1)
}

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

#[cfg(unix)]
fn ensure_program_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let metadata = fs::metadata(path)
        .map_err(|error| format!("无法读取 FFmpeg 文件权限 {}：{error}", path.display()))?;
    let mode = metadata.permissions().mode();
    if mode & 0o755 == 0o755 {
        return Ok(());
    }

    let mut permissions = metadata.permissions();
    permissions.set_mode(mode | 0o755);
    // 视频任务真正启动 FFmpeg 前再修复一次执行权限，避免 manifest 阶段与运行阶段资源目录不同导致 macOS 报 Permission denied。
    // The executable bit is fixed right before video tasks start so macOS does not fail with Permission denied when manifest and runtime resource paths differ.
    fs::set_permissions(path, permissions)
        .map_err(|error| format!("无法设置 FFmpeg 可执行权限 {}：{error}", path.display()))
}

#[cfg(not(unix))]
fn ensure_program_executable(_path: &Path) -> Result<(), String> {
    Ok(())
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

fn run_ffmpeg_with_progress<I>(
    app: &AppHandle,
    progress: &VideoProgressContext,
    cancellation: &CancellationToken,
    phase: &str,
    heartbeat_message: &str,
    start_fraction: f64,
    end_fraction: f64,
    current: usize,
    total: usize,
    capture_frames: bool,
    media_duration_seconds: Option<f64>,
    program: &Path,
    args: I,
) -> Result<Vec<FrameTiming>, String>
where
    I: IntoIterator<Item = OsString>,
{
    cancellation.check()?;
    ensure_program_executable(program)?;
    let mut child = hidden_command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("无法启动 {}：{error}", program.display()))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (progress_tx, progress_rx) = mpsc::channel::<String>();
    let stdout_reader = thread::spawn(move || {
        if let Some(stdout) = stdout {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                let _ = progress_tx.send(line);
            }
        }
    });
    let (failure_tx, failure_rx) = mpsc::channel();
    let stderr_reader = thread::spawn(move || {
        let mut diagnostics = VecDeque::new();
        let mut frames = Vec::new();
        let mut pixel_frames = 0u64;
        for bytes in BufReader::new(stderr.expect("FFmpeg stderr is piped"))
            .split(b'\n')
            .map_while(Result::ok)
        {
            let decoded = String::from_utf8_lossy(&bytes);
            let line = decoded.trim_end();
            if let Some(frame) = capture_frames.then(|| parse_frame_timing(line)).flatten() {
                pixel_frames =
                    pixel_frames.saturating_add(video_pixel_frames(frame.width, frame.height, 1));
                if pixel_frames > MAX_VIDEO_PIXEL_FRAMES {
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
            diagnostics.into_iter().collect::<Vec<_>>().join("\n"),
        )
    });

    let started_at = Instant::now();
    let mut next_heartbeat = Instant::now();
    let duration_micros = media_duration_seconds
        .filter(|value| *value > 0.0)
        .map(|value| value * 1_000_000.0);
    let mut latest_ratio = 0.0_f64;
    let mut observed_count = current;

    loop {
        let failure = cancellation
            .check()
            .err()
            .or_else(|| failure_rx.try_recv().ok());
        if let Some(error) = failure {
            // 取消或超预算时结束并回收子进程，保证临时目录停止写入。
            // Stop and reap the child on cancellation or budget exhaustion so temporary frame writes cease.
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err(error);
        }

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

        let status = match child.try_wait() {
            Ok(status) => status,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!("等待 {} 执行结果失败：{error}", program.display()));
            }
        };
        if let Some(status) = status {
            let _ = stdout_reader.join();
            let (frames, stderr) = stderr_reader
                .join()
                .map_err(|_| "FFmpeg 诊断读取线程异常终止".to_owned())?;
            cancellation.check()?;
            if let Ok(error) = failure_rx.try_recv() {
                return Err(error);
            }
            if status.success() {
                let finished_frames = if capture_frames { frames.len() } else { total };
                progress.emit(
                    app,
                    phase,
                    heartbeat_message,
                    end_fraction,
                    finished_frames,
                    if total == 0 { finished_frames } else { total },
                );
                return Ok(frames);
            }
            return Err(format!(
                "FFmpeg 命令执行失败（已处理 {observed_count} 帧，退出码 {:?}）：{}",
                status.code(),
                stderr
            ));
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
    }
}

fn parse_ffmpeg_frame_count(line: &str) -> Option<usize> {
    line.strip_prefix("frame=")?.trim().parse().ok()
}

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

    fn video_end(&self) -> Option<i64> {
        let stream = &self.streams[0];
        let start = seconds_to_ticks(stream.start_time.as_deref()?)?;
        let format_start = self
            .format
            .start_time
            .as_deref()
            .and_then(seconds_to_ticks)
            .unwrap_or(0);
        Some(start - format_start + seconds_to_ticks(stream.duration.as_deref()?)?)
    }
}

fn seconds_to_ticks(raw: &str) -> Option<i64> {
    let seconds = raw.parse::<f64>().ok()?;
    seconds
        .is_finite()
        .then(|| (seconds * TIMELINE_TICKS_PER_SECOND as f64).round() as i64)
}

fn probe_video(
    ffprobe: &Path,
    input: &Path,
    cancellation: &CancellationToken,
) -> Result<VideoProbe, String> {
    cancellation.check()?;
    ensure_program_executable(ffprobe)?;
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
        .arg(ffmpeg_input_arg(input))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("无法启动 FFprobe：{error}"))?;
    let mut stdout = child.stdout.take().expect("FFprobe stdout is piped");
    let mut stderr = child.stderr.take().expect("FFprobe stderr is piped");
    let stdout_reader = thread::spawn(move || {
        let mut data = Vec::new();
        stdout.read_to_end(&mut data)?;
        Ok::<_, std::io::Error>(data)
    });
    let stderr_reader = thread::spawn(move || {
        let mut data = Vec::new();
        let _ = stderr.read_to_end(&mut data);
        data
    });
    // 探测阶段和抽帧一样可以等待或取消，管道并行读取以免工具阻塞。
    // The probe is cancellable like frame extraction, with concurrent pipe reads to avoid blocking the tool.
    let status = loop {
        match cancellation.check().and_then(|()| {
            child
                .try_wait()
                .map_err(|error| format!("等待 FFprobe 失败：{error}"))
        }) {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(error);
            }
        }
    };
    let stdout = stdout_reader.join();
    let stderr = stderr_reader.join().unwrap_or_default();
    if !status?.success() {
        return Err(format!(
            "FFprobe 无法读取视频信息：{}",
            String::from_utf8_lossy(&stderr).trim()
        ));
    }
    cancellation.check()?;
    let bytes = stdout
        .map_err(|_| "FFprobe 输出读取线程异常终止".to_owned())?
        .map_err(|error| format!("无法读取 FFprobe 输出：{error}"))?;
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
        return Err(format!(
            "视频像素帧预算超限：{}×{}×{} 超过允许的 {}，请缩短视频或降低分辨率",
            stream.width, stream.height, frame_count, MAX_VIDEO_PIXEL_FRAMES
        ));
    }
    Ok(probe)
}

#[derive(Clone, Copy, Debug)]
struct FrameTiming {
    pts: Option<i64>,
    duration: Option<i64>,
    width: u32,
    height: u32,
}

fn parse_frame_timing(line: &str) -> Option<FrameTiming> {
    let (_, fields) = line.split_once("Parsed_showinfo_")?;
    let (_, fields) = fields.split_once("] ")?;
    let (_, fields) = fields.split_once("n:")?;
    let read_field = |name| fields.split_once(name)?.1.split_whitespace().next();
    let (width, height) = read_field(" s:")?.split_once('x')?;
    Some(FrameTiming {
        pts: read_field(" pts:").and_then(|value| value.parse().ok()),
        duration: read_field(" duration:").and_then(|value| value.parse().ok()),
        width: width.parse().ok()?,
        height: height.parse().ok()?,
    })
}

fn video_budget_error(pixel_frames: u64, frame_number: usize) -> String {
    format!("第 {frame_number} 帧超出视频像素帧预算：{pixel_frames} 超过允许的 {MAX_VIDEO_PIXEL_FRAMES}，请缩短视频或降低分辨率")
}

struct ExtractedFrames {
    files: Vec<PathBuf>,
    timings: Vec<FrameTiming>,
}

fn extract_video_frames(
    app: &AppHandle,
    progress: &VideoProgressContext,
    cancellation: &CancellationToken,
    ffmpeg: &Path,
    input: &Path,
    directory: &Path,
    probe: Option<&VideoProbe>,
    strict: bool,
    phase: &str,
    message: &str,
    start_fraction: f64,
    end_fraction: f64,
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
    args.extend([OsString::from("-i"), ffmpeg_input_arg(input)]);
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
    args.push(directory.join("frame_%09d.png").into_os_string());
    let timings = run_ffmpeg_with_progress(
        app,
        progress,
        cancellation,
        phase,
        message,
        start_fraction,
        end_fraction,
        0,
        probe.and_then(VideoProbe::frame_count).unwrap_or(0),
        true,
        probe.and_then(VideoProbe::duration_seconds),
        ffmpeg,
        args,
    )?;
    cancellation.check()?;
    let files = sorted_png_files(directory);
    if files.is_empty() {
        return Err("FFmpeg 未能从视频中解码出任何画面帧".into());
    }
    if timings.len() != files.len() {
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
        .video_end()
        .map(|end| end - last_pts)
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
            next_pts - pts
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
        "verifying-video",
        "正在顺序回读成品视频的所有帧",
        0.91,
        0.94,
    )?;
    let frame_count = source.files.len();
    if actual.files.len() != frame_count {
        return Err(format!(
            "成品第 {} 帧起的数量与源视频不一致（预期 {frame_count} 帧，实际 {} 帧）",
            actual.files.len().min(frame_count) + 1,
            actual.files.len()
        ));
    }
    let key_source = KeySource::KeyFile(key.to_key_file());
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
        let result = extract_image_file_with_recovery(
            actual_path,
            &key_source,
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
        // 用实际解码的源帧与成品帧计算 RGB PSNR，覆盖封装前嵌入及封装后的最终颜色。
        // Compare decoded source and final RGB frames so PSNR covers embedding and the final color after muxing.
        let psnr = calculate_rgb_psnr_between_image_files(source_path, actual_path)
            .map_err(|error| format!("无法计算成品第 {frame_number} 帧的 RGB PSNR：{error}"))?;
        if psnr < worst_frame_psnr_db {
            worst_frame_index = frame_number;
            worst_frame_psnr_db = psnr;
        }
        progress.emit(
            app,
            "verifying-video",
            format!("正在逐帧验证水印和 RGB PSNR：{frame_number}/{frame_count}"),
            0.94 + 0.05 * frame_number as f64 / frame_count as f64,
            frame_number,
            frame_count,
        );
    }
    cancellation.check()?;
    if worst_frame_psnr_db <= MIN_VIDEO_PSNR_DB {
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

fn sorted_png_files(directory: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = WalkDir::new(directory)
        .min_depth(1)
        .max_depth(1)
        .into_iter()
        .filter_map(Result::ok)
        .map(|entry| entry.into_path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("png"))
        .collect();
    files.sort();
    files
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
            content.summarize(Some(3), 3, 3, false, 0),
            (true, IntegrityStatus::Uncertain)
        );
        content.observe(IntegrityStatus::Modified);
        assert_eq!((content.modified, content.uncertain), (1, 1));
        assert_eq!(
            content.summarize(Some(4), 4, 4, false, 0),
            (true, IntegrityStatus::Modified)
        );
        assert_eq!(
            content.summarize(Some(4), 3, 4, true, 0),
            (false, IntegrityStatus::Modified)
        );
        assert_eq!(
            VideoFrameIntegrity::default().summarize(None, 3, 3, false, 0),
            (true, IntegrityStatus::Uncertain)
        );
    }

    #[test]
    fn timeline_alignment_distinguishes_insertions() {
        let result = align_timeline(&[Some(0), Some(1), None, None, Some(2), Some(3)], 4);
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
        let replaced = align_timeline(&[Some(0), None, Some(2), Some(3)], 4);
        assert_eq!(replaced.replaced_frames, 1);
        assert_eq!(replaced.deleted_frames, 0);
        assert_eq!(replaced.inserted_frames, 0);

        let deleted = align_timeline(&[Some(0), Some(2), Some(3)], 4);
        assert_eq!(deleted.deleted_frames, 1);
        assert_eq!(deleted.replaced_frames, 0);
    }

    #[test]
    fn timeline_alignment_marks_duplicates_and_reordering() {
        let duplicate = align_timeline(&[Some(0), Some(1), Some(1), Some(2), Some(3)], 4);
        assert_eq!(duplicate.duplicate_frames, 1);
        assert_eq!(duplicate.out_of_order_frames, 0);
        assert_eq!(duplicate.anomalies[0].physical_start_frame, Some(3));

        let reordered = align_timeline(&[Some(0), Some(2), Some(1), Some(3)], 4);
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
        let result = align_timeline(&[Some(0), None, Some(1), Some(3), None, Some(4)], 5);
        assert_eq!(result.inserted_frames, 2);
        assert_eq!(result.deleted_frames, 1);
        assert_eq!(result.replaced_frames, 0);
        assert_eq!(result.unique_valid_frames, 4);
    }

    #[test]
    fn timeline_alignment_keeps_declared_frame_count_sparse() {
        let result = align_timeline(&[Some(0), Some(999_999_999)], 1_000_000_000);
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
        let arg = ffmpeg_input_arg(Path::new("-evil.mp4"));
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
