import { computed, onBeforeUnmount, onMounted, reactive, ref, shallowRef, type ComputedRef } from "vue";
import * as ipc from "./ipc";
import type { Translator } from "./messages";
import { clampFailurePercent, outcomeLabel } from "./progressDisplay";
import {
  decodeCountDelta, decodeEventSlot, decodePartiallyRecovered,
  summarizeDecode, summarizeEncode, unicodeScalarCount, type DecodeResult, type EncodeResult,
} from "./taskState";
import type { DecodeItemEvent, DecodeRequest, DecodeResponse, MediaForms, ScanResponse, TaskDisplayProgress, TaskProgressEvent, TaskProgressKind } from "./types";

export function useMediaTasks(forms: MediaForms, t: ComputedRef<Translator>) {
  const { encode, decode, scan } = forms;
  const busy = ref(false);
  const cancelling = ref(false);
  const importing = ref(false);
  const errorMessage = ref("");
  const quitAfterTask = shallowRef<(() => void) | null>(null);
  const inputLocked = computed(() => busy.value || importing.value);
  // 随机密钥必须随成品导出。自定义口令模式 C 至少需要 12 个码点，可选择是否另存 .key。
  // Random keys must be exported with the output. Mode C requires at least 12 code points and makes the .key file optional.
  const writeKeyFile = computed({
    get: () => encode.keyMode !== "custom" || encode.customWriteKeyFile,
    set: (value: boolean) => { encode.customWriteKeyFile = value; },
  });
  const canEncode = computed(() => encode.inputPaths.length > 0 && encode.outputDir.length > 0 &&
    encode.text.trim().length > 0 && (encode.keyMode !== "custom" || unicodeScalarCount(encode.customPassword) >= 12));
  const hasDecodeCredentials = computed(() => decode.keyFiles.length > 0 || unicodeScalarCount(decode.customPassword) >= 12);
  const canDecode = computed(() => decode.inputPaths.length > 0 && hasDecodeCredentials.value);
  const canScan = computed(() => scan.inputPaths.length > 0);

  const encodeResult = shallowRef<EncodeResult | null>(null);
  const decodeResult = ref<DecodeResult | null>(null);
  const scanResult = shallowRef<ScanResponse | null>(null);
  const encodePage = ref(1);
  const decodePage = ref(1);
  const scanPage = ref(1);
  let decodeTaskSlots: number[] = [];
  let decodeTaskPaths: string[] = [];

  let activeTaskId = "";
  const activeTaskKind = ref<TaskProgressKind | null>(null);
  const deepRecoveryRunning = ref(false);
  const taskProgress = shallowRef<TaskDisplayProgress | null>(null);
  const taskElapsedSeconds = ref(0);
  let taskClock: number | undefined;
  let pendingProgress: TaskProgressEvent | undefined;
  let progressAnimationFrame: number | undefined;
  let eventListenersReady: Promise<void> = Promise.resolve();
  let disposed = false;
  let unlistenTaskProgress: (() => void) | undefined;
  let unlistenDecodeItem: (() => void) | undefined;

  const display = reactive({
    progress: taskProgress,
    elapsedSeconds: taskElapsedSeconds,
    label: computed(() => {
      if (deepRecoveryRunning.value) return t.value("deepRecoveryRunning");
      if (activeTaskKind.value === "encode") return t.value("tabEncode");
      if (activeTaskKind.value === "scan") return t.value("tabScan");
      return t.value("tabDecode");
    }),
    percent: computed(() => {
      const progress = taskProgress.value;
      return clampFailurePercent(progress?.percent, progress?.percent, progress?.outcome ?? progress?.phase ?? "running");
    }),
    status: computed(() => cancelling.value
      ? t.value("cancellingTask")
      : outcomeLabel(t.value, taskProgress.value?.outcome, taskProgress.value?.phase)),
  });

  function isTaskRunning(task: TaskProgressKind): boolean {
    return busy.value && activeTaskKind.value === task;
  }

  function clearTaskTimers() {
    // 命令结束后丢弃尚未刷新的运行事件，避免最后一帧把完成或取消状态重新覆盖成运行中。
    // Queued running events are discarded after the command settles so a final animation frame cannot overwrite completion or cancellation with a running state.
    pendingProgress = undefined;
    if (progressAnimationFrame !== undefined) window.cancelAnimationFrame(progressAnimationFrame);
    progressAnimationFrame = undefined;
    if (taskClock !== undefined) window.clearInterval(taskClock);
    taskClock = undefined;
  }

  function finishTask() {
    clearTaskTimers();
    activeTaskId = "";
    decodeTaskPaths = [];
    decodeTaskSlots = [];
    busy.value = false;
    cancelling.value = false;
    deepRecoveryRunning.value = false;
    quitAfterTask.value?.();
  }

  // 同一 taskId 关联命令、进度、逐项结果和取消请求，让前一任务迟到的事件失效。
  // One taskId ties the command to progress, item events and cancellation, excluding late events from previous tasks.
  function beginTaskProgress(task: TaskProgressKind, total: number): string {
    clearTaskTimers();
    const taskId = `${task}-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    activeTaskKind.value = task;
    activeTaskId = taskId;
    taskElapsedSeconds.value = 0;
    const startedAt = performance.now();
    taskClock = window.setInterval(() => {
      taskElapsedSeconds.value = Math.floor((performance.now() - startedAt) / 1000);
    }, 1000);
    taskProgress.value = {
      taskId,
      task,
      phase: "queued",
      message: t.value("progressQueued"),
      current: 0,
      total,
      percent: 0,
      outcome: "running",
    };
    return taskId;
  }

  function completeTaskProgress(total: number, failed: number, hasOtherError = false) {
    // 已确认的取消终态不能被随后到达的命令响应覆盖。
    // A command response must not overwrite an already confirmed cancellation.
    if (!taskProgress.value || taskProgress.value.outcome === "cancelled") return;
    const outcome = failed || hasOtherError ? "completed_with_errors" : "completed";
    taskProgress.value = {
      ...taskProgress.value,
      outcome,
      phase: outcome,
      message: t.value(failed || hasOtherError ? "progressCompletedWithErrors" : "progressCompleted"),
      current: total,
      total,
      percent: 100,
      filesSucceeded: total - failed,
      filesFailed: failed,
      unitCurrent: undefined,
      unitTotal: undefined,
      unitLabel: undefined,
    };
  }

  // 排队到下一绘制帧时，原任务可能已结束。写入界面前再次核对事件归属。
  // A task can finish before the next animation frame. Check ownership again before updating the view.
  function flushProgress() {
    progressAnimationFrame = undefined;
    const incoming = pendingProgress;
    pendingProgress = undefined;
    if (!incoming || incoming.taskId !== activeTaskId) return;
    taskProgress.value = {
      ...incoming,
      percent: clampFailurePercent(taskProgress.value?.percent, incoming.percent, incoming.outcome ?? incoming.phase),
    };
  }

  function acceptTaskProgress(progress: TaskProgressEvent) {
    if (!busy.value || progress.taskId !== activeTaskId || progress.task !== activeTaskKind.value) return;
    // 取消终态可能先于命令响应到达，期间迟到的进度不能覆盖它。
    // The cancellation event may precede the command response. Ignore updates in that interval.
    if (taskProgress.value?.outcome === "cancelled") return;
    // 每个动画帧只呈现最新的运行进度。终态取消待绘制回调并立即刷新。
    // Coalesce running updates per animation frame. A terminal event cancels the pending callback and renders immediately.
    pendingProgress = progress;
    if (progress.outcome && progress.outcome !== "running") {
      if (progressAnimationFrame !== undefined) window.cancelAnimationFrame(progressAnimationFrame);
      flushProgress();
    } else if (progressAnimationFrame === undefined) {
      progressAnimationFrame = window.requestAnimationFrame(flushProgress);
    }
  }

  async function cancelCurrentTask() {
    if (!activeTaskId || !busy.value || cancelling.value) return;
    cancelling.value = true;
    // 取消请求不等于后台已经退出；独立显示等待状态才能保留真实进度并阻止重复启动。
    // A cancellation request does not mean the worker has exited; a separate waiting state preserves real progress and prevents a duplicate start.
    try {
      // 取消只提交任务编号，不携带密码、水印正文或媒体路径，避免取消请求暴露敏感上下文。
      // Cancellation submits only the task id, not passwords, watermark text, or media paths, so the request does not expose sensitive context.
      await ipc.cancelTask({ taskId: activeTaskId });
    } catch (error) {
      quitAfterTask.value = null;
      errorMessage.value = String(error);
      cancelling.value = false;
    }
  }

  function handleTaskError(error: unknown) {
    const message = String(error);
    const cancelled = ipc.isCancellationMessage(message);
    if (!cancelled) errorMessage.value = message;
    const progress = taskProgress.value;
    if (!progress) return;
    const outcome = cancelled ? "cancelled" : "failed";
    taskProgress.value = {
      ...progress,
      phase: outcome,
      message: cancelled ? t.value("progressCancelled") : message,
      outcome,
      percent: clampFailurePercent(progress.percent, progress.percent, outcome),
    };
  }

  async function runEncode() {
    if (!canEncode.value || inputLocked.value) return;
    busy.value = true;
    errorMessage.value = "";
    encodeResult.value = null;
    await eventListenersReady;
    const taskId = beginTaskProgress("encode", encode.inputPaths.length);
    try {
      const result = summarizeEncode(await ipc.encodeMedia({
        inputPaths: encode.inputPaths,
        outputDir: encode.outputDir,
        text: encode.text,
        keyMode: encode.keyMode,
        customPassword: encode.keyMode === "custom" ? encode.customPassword : undefined,
        writeKeyFile: writeKeyFile.value,
        strength: encode.strength,
        frameParallelism: encode.frameParallelism,
        taskId,
      }));
      encodeResult.value = result;
      encodePage.value = 1;
      // 响应的取消标志覆盖事件顺序，清单失败也必须显示为非全成功。
      // The response cancellation flag handles event ordering; a manifest failure also prevents a full-success status.
      if (result.cancelled && taskProgress.value) {
        const progress = taskProgress.value;
        taskProgress.value = {
          ...progress,
          phase: "cancelled",
          outcome: "cancelled",
          message: t.value("progressCancelled"),
          percent: clampFailurePercent(progress.percent, progress.percent, "cancelled"),
          unitCurrent: undefined,
          unitTotal: undefined,
          unitLabel: undefined,
        };
      } else {
        completeTaskProgress(result.items.length, result.failedCount, Boolean(result.manifestError));
      }
    } catch (error) {
      handleTaskError(error);
    } finally {
      finishTask();
    }
  }

  function mergeStreamingDecodeItem(event: DecodeItemEvent) {
    const result = decodeResult.value;
    if (!busy.value || !result) return;
    const index = decodeEventSlot(event, activeTaskId, decodeTaskPaths, decodeTaskSlots);
    if (index === undefined) return;
    const previous = result.items[index];
    // 原位更新稳定槽位，单项重试仍映射原批次位置，避免列表复制和错误覆盖首项。
    // Update stable slots in place; single-item retries retain their batch position without copying the list or overwriting the first item.
    const delta = decodeCountDelta(previous, event.item);
    result.completed += delta.completed;
    result.succeeded += delta.succeeded;
    result.partial += Number(decodePartiallyRecovered(event.item)) - Number(decodePartiallyRecovered(previous));
    result.items[index] = event.item;
  }

  function decodeRequest(inputPaths: string[], taskId: string): DecodeRequest {
    return {
      inputPaths,
      keyFiles: decode.keyFiles.length ? decode.keyFiles : undefined,
      customPassword: decode.customPassword || undefined,
      frameParallelism: decode.frameParallelism,
      taskId,
    };
  }

  function finishDecode(taskId: string, { items, cancelled }: DecodeResponse) {
    if (activeTaskId !== taskId) return;
    const result = summarizeDecode(items);
    // 批量响应补齐漏收的事件。单项重试取消且未返回结果时，保留原槽位。
    // Reconcile the batch snapshot with streamed events. A cancelled retry with no item leaves its original slot intact.
    if (deepRecoveryRunning.value) {
      if (items[0]) mergeStreamingDecodeItem({ taskId, current: 1, total: 1, item: items[0] });
    } else {
      decodeResult.value = result;
    }
    const failed = result.completed - result.succeeded;
    if (!cancelled) {
      completeTaskProgress(result.completed, failed);
      return;
    }
    const total = decodeTaskPaths.length;
    taskProgress.value = {
      taskId,
      task: "decode",
      phase: "cancelled",
      outcome: "cancelled",
      message: t.value("progressCancelled"),
      current: result.completed,
      total,
      percent: clampFailurePercent(taskProgress.value?.percent, result.completed / total * 100, "cancelled"),
      filesSucceeded: result.succeeded,
      filesFailed: failed,
    };
  }

  async function retryDeepRecovery(index: number) {
    const item = decodeResult.value?.items[index];
    if (!item || inputLocked.value || !hasDecodeCredentials.value) return;
    busy.value = true;
    errorMessage.value = "";
    deepRecoveryRunning.value = true;
    // 深入重试只有一项，事件序号 1 映射回原批次的 index，其他结果保持原位。
    // Deep recovery sends one item. Map event number 1 back to the original batch index and leave other results in place.
    decodeTaskSlots = [index];
    decodeTaskPaths = [item.inputPath];
    await eventListenersReady;
    const taskId = beginTaskProgress("decode", 1);
    try {
      const response = await ipc.decodeMedia({ ...decodeRequest(decodeTaskPaths, taskId), recoveryMode: "deep" });
      finishDecode(taskId, response);
    } catch (error) {
      handleTaskError(error);
    } finally {
      finishTask();
    }
  }

  async function runDecode() {
    if (!canDecode.value || inputLocked.value) return;
    busy.value = true;
    errorMessage.value = "";
    decodeResult.value = summarizeDecode([]);
    decodePage.value = 1;
    decodeTaskPaths = decode.inputPaths.slice();
    decodeTaskSlots = decodeTaskPaths.map((_, index) => index);
    await eventListenersReady;
    const taskId = beginTaskProgress("decode", decodeTaskPaths.length);
    try {
      const response = await ipc.decodeMedia(decodeRequest(decodeTaskPaths, taskId));
      finishDecode(taskId, response);
    } catch (error) {
      handleTaskError(error);
    } finally {
      finishTask();
    }
  }

  async function runScan() {
    if (!canScan.value || inputLocked.value) return;
    busy.value = true;
    errorMessage.value = "";
    scanResult.value = null;
    await eventListenersReady;
    const inputPaths = scan.inputPaths;
    const taskId = beginTaskProgress("scan", inputPaths.length);
    try {
      scanResult.value = await ipc.scanPrivacyWatermark({ inputPaths, taskId });
      scanPage.value = 1;
      const { items, cancelled } = scanResult.value;
      const failed = items.reduce((count, item) => item.error ? count + 1 : count, 0);
      if (cancelled) {
        const total = inputPaths.length;
        taskProgress.value = {
          taskId,
          task: "scan",
          phase: "cancelled",
          outcome: "cancelled",
          message: t.value("progressCancelled"),
          current: items.length,
          total,
          percent: clampFailurePercent(taskProgress.value?.percent, items.length / total * 100, "cancelled"),
          filesSucceeded: items.length - failed,
          filesFailed: failed,
        };
      } else {
        completeTaskProgress(items.length, failed);
      }
    } catch (error) {
      handleTaskError(error);
    } finally {
      finishTask();
    }
  }

  onMounted(() => {
    eventListenersReady = Promise.all([
      ipc.onDecodeItem(mergeStreamingDecodeItem).then((unlisten) => {
        if (disposed) unlisten();
        else unlistenDecodeItem = unlisten;
      }),
      ipc.onTaskProgress(acceptTaskProgress).then((unlisten) => {
        if (disposed) unlisten();
        else unlistenTaskProgress = unlisten;
      }),
    ]).then(() => undefined).catch(() => {
      // 实时事件不可用时仍允许命令返回最终结果，避免监听注册失败把任务永久锁在准备状态。
      // Final command results remain available if live events fail, preventing listener registration from locking tasks in preparation forever.
    });
  });

  onBeforeUnmount(() => {
    disposed = true;
    clearTaskTimers();
    unlistenTaskProgress?.();
    unlistenDecodeItem?.();
  });

  return {
    busy, cancelling, importing, inputLocked, errorMessage, quitAfterTask,
    display, isTaskRunning, cancelCurrentTask,
    encodeResult, encodePage, canEncode, writeKeyFile, runEncode,
    decodeResult, decodePage, canDecode, hasDecodeCredentials, runDecode, retryDeepRecovery,
    scanResult, scanPage, canScan, runScan,
  };
}

export type TaskDisplay = ReturnType<typeof useMediaTasks>["display"];
