import type { DecodeItemEvent, DecodeItemResult, EncodeResponse } from "./types";

export const RESULT_PAGE_SIZE = 50;

export function isVideoPath(path: string): boolean {
  return /\.(mp4|mov|mkv|avi|webm)$/i.test(path);
}

// 与 Rust chars().count() 对齐，非 BMP 字符占两个 UTF-16 码元也只计一个码点。
// Match Rust chars().count() by counting each non-BMP character once across its two UTF-16 code units.
export function unicodeScalarCount(value: string): number {
  return Array.from(value).length;
}

// 展示时识别两种路径分隔符，任务仍以原路径定位文件。
// Recognize both path separators for display while tasks retain the original path.
export function basename(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

// 结果卡分别统计失败、已提交的媒体和独立或共享密钥，批次部分成功时仍能访问成品。
// Track failures, committed outputs and per-file or shared keys separately so partial batches still expose their outputs.
export function summarizeEncode(response: EncodeResponse) {
  let failedCount = 0;
  let hasOutput = false;
  let hasKey = Boolean(response.sharedKeyPath);
  for (const item of response.items) {
    if (item.succeeded === false) failedCount++;
    else if (item.outputPath) hasOutput = true;
    if (item.keyPath) hasKey = true;
  }
  return { ...response, failedCount, hasOutput, hasKey };
}

export type EncodeResult = ReturnType<typeof summarizeEncode>;

export function decodeEventSlot(event: DecodeItemEvent, activeId: string, paths: string[], slots: number[]): number | undefined {
  // 任务编号、序号和路径共同校验，防止旧事件或单项重试把批次其他位置覆盖。
  // Validate task id, index, and path together so stale events and single-item retries cannot overwrite another batch slot.
  if (event.taskId !== activeId || !Number.isInteger(event.current) || event.current < 1) return undefined;
  const index = event.current - 1;
  if (paths[index] !== event.item.inputPath) return undefined;
  return slots[index];
}

// 有正文但未认证所有视频帧属于部分恢复，不能计入完整成功。
// A recovered payload without authentication of every video frame is partial, not a full success.
export function decodePartiallyRecovered(item: DecodeItemResult | undefined): boolean {
  return item?.succeeded === true && item.mediaType === "video" && item.allFramesAuthenticated === false;
}

export function decodeFullySucceeded(item: DecodeItemResult): boolean {
  return item.succeeded && !decodePartiallyRecovered(item);
}

export function decodeCountDelta(previous: DecodeItemResult | undefined, next: DecodeItemResult) {
  // 重复事件只改变状态差值，避免重发或最终快照让成功和完成计数持续增加。
  // Repeated events change only the status delta, keeping retransmissions and final snapshots from inflating counts.
  return { completed: previous ? 0 : 1, succeeded: Number(decodeFullySucceeded(next)) - Number(previous ? decodeFullySucceeded(previous) : false) };
}

export function summarizeDecode(items: DecodeItemResult[]) {
  let succeeded = 0;
  let partial = 0;
  for (const item of items) {
    if (decodePartiallyRecovered(item)) partial++;
    else if (item.succeeded) succeeded++;
  }
  return { items, completed: items.length, succeeded, partial };
}

export type DecodeResult = ReturnType<typeof summarizeDecode>;
