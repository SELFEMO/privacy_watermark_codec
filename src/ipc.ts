// 命令名对应 Rust 注册表，事件名对应后端发送端。请求和响应沿用 Serde 的 camelCase 字段。
// Match command names to the Rust registry and event names to their emitters. Request and response fields follow Serde camelCase.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type {
  CancelTaskRequest,
  DecodeItemEvent,
  DecodeRequest,
  DecodeResponse,
  DropPathResolution,
  EncodeRequest,
  EncodeResponse,
  FfmpegRuntimeInfo,
  LaunchContext,
  ReleaseMetadata,
  ScanRequest,
  ScanResponse,
  TaskProgressEvent,
} from "./types";

export function encodeMedia(request: EncodeRequest) {
  return invoke<EncodeResponse>("encode_media", { request });
}

export function decodeMedia(request: DecodeRequest) {
  return invoke<DecodeResponse>("decode_media", { request });
}

export function scanPrivacyWatermark(request: ScanRequest) {
  return invoke<ScanResponse>("scan_privacy_watermark", { request });
}

export function cancelTask(request: CancelTaskRequest) {
  return invoke<void>("cancel_task", { request });
}

// 只识别后端的取消措辞，含 cancel 的文件名仍可能对应真实错误。
// Match the backend cancellation phrases so a file name containing “cancel” cannot hide an error.
export function isCancellationMessage(message: string): boolean {
  return /(?:^|[:：]\s*)(?:任务已取消|task cancelled)$/i.test(message.trim());
}

export function openEncodeOutput(outputRoot: string) {
  return invoke<void>("open_encode_output", { outputRoot });
}

export function resolveDroppedPaths(
  paths: string[],
  allowedExtensions: string[],
  expandDirectories: boolean,
): Promise<DropPathResolution> {
  return invoke<DropPathResolution>("resolve_drop_paths", {
    request: { paths, allowedExtensions, expandDirectories },
  });
}

export function getFfmpegInfo() {
  return invoke<FfmpegRuntimeInfo>("get_ffmpeg_info");
}

export function getReleaseMetadata() {
  return invoke<ReleaseMetadata>("get_release_metadata");
}

export function getLaunchContext() {
  return invoke<LaunchContext>("get_launch_context");
}

export function onTaskProgress(handle: (progress: TaskProgressEvent) => void) {
  return listen<TaskProgressEvent>("pwc-task-progress", ({ payload }) => handle(payload));
}

export function onDecodeItem(handle: (item: DecodeItemEvent) => void) {
  return listen<DecodeItemEvent>("pwc-decode-item", ({ payload }) => handle(payload));
}

export function onLaunchContext(handle: (context: LaunchContext) => void) {
  return listen<LaunchContext>("pwc-launch-context", ({ payload }) => handle(payload));
}

export function onQuitRequested(handle: () => void) {
  return getCurrentWindow().listen("pwc-quit-requested", handle);
}
