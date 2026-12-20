import { computed, onBeforeUnmount, onMounted, reactive, ref, shallowRef, type ComputedRef } from "vue";
import * as ipc from "./ipc";
import type { Translator } from "./messages";
import { clampFailurePercent, outcomeLabel } from "./progressDisplay";
import {
  decodeCountDelta, decodeEventSlot, decodeFullySucceeded, decodePartiallyRecovered,
  summarizeDecode, summarizeEncode, unicodeScalarCount, type DecodeResult, type EncodeResult,
} from "./taskState";
import type { DecodeItemEvent, DecodeRequest, MediaForms, ScanResponse, TaskProgressEvent, TaskProgressKind } from "./types";

export function useMediaTasks(forms: MediaForms, t: ComputedRef<Translator>) {
  const { encode, decode, scan } = forms;
  const busy = ref(false);
  const cancelling = ref(false);
  const importing = ref(false);
  const errorMessage = ref("");
  const quitAfterTask = shallowRef<(() => void) | null>(null);
  const inputLocked = computed(() => busy.value || importing.value);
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
  const taskProgress = shallowRef<TaskProgressEvent | null>(null);
  const taskElapsedSeconds = ref(0);
  let taskClock: number | undefined;
  let pendingProgress: TaskProgressEvent | undefined;
  let progressAnimationFrame: number | undefined;
  let eventListenersReady: Promise<void> = Promise.resolve();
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
    // 同一绘制帧只应用最新进度，避免候选评分的密集事件反复触发整页计算；终态则立即显示。
    // Only the latest progress in a paint frame is applied, avoiding repeated page work from dense candidate events; terminal states are displayed immediately.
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
        taskProgress.value = { ...taskProgress.value, phase: "cancelled", outcome: "cancelled", message: t.value("progressCancelled") };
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

  async function retryDeepRecovery(index: number) {
    const item = decodeResult.value?.items[index];
    if (!item || inputLocked.value || !hasDecodeCredentials.value) return;
    busy.value = true;
    errorMessage.value = "";
    deepRecoveryRunning.value = true;
    decodeTaskSlots = [index];
    decodeTaskPaths = [item.inputPath];
    await eventListenersReady;
    const taskId = beginTaskProgress("decode", 1);
    try {
      const { items } = await ipc.decodeMedia({ ...decodeRequest(decodeTaskPaths, taskId), recoveryMode: "deep" });
      if (items[0]) mergeStreamingDecodeItem({ taskId, current: 1, total: 1, item: items[0] });
      completeTaskProgress(1, items.length === 1 && decodeFullySucceeded(items[0]) ? 0 : 1);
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
      const { items } = await ipc.decodeMedia(decodeRequest(decodeTaskPaths, taskId));
      if (activeTaskId !== taskId) return;
      // 最终响应作为权威快照覆盖流式列表，是为了补齐极端情况下漏到前端的事件，同时保持后端输入顺序。
      // The final response replaces the streamed list as an authoritative snapshot, recovering any event missed by the frontend while preserving backend input order.
      const result = summarizeDecode(items);
      decodeResult.value = result;
      completeTaskProgress(result.completed, result.completed - result.succeeded);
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
          percent: clampFailurePercent(undefined, items.length / total * 100, "cancelled"),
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
      ipc.onDecodeItem(mergeStreamingDecodeItem).then((unlisten) => { unlistenDecodeItem = unlisten; }),
      ipc.onTaskProgress(acceptTaskProgress).then((unlisten) => { unlistenTaskProgress = unlisten; }),
    ]).then(() => undefined).catch(() => {
      // 实时事件不可用时仍允许命令返回最终结果，避免监听注册失败把任务永久锁在准备状态。
      // Final command results remain available if live events fail, preventing listener registration from locking tasks in preparation forever.
    });
  });

  onBeforeUnmount(() => {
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
