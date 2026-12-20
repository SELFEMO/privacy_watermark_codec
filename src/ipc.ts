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

export function isCancellationMessage(message: string): boolean {
  return message.includes("任务已取消") || message.toLowerCase().includes("cancel");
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
