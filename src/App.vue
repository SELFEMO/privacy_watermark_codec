<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, shallowRef, watch } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import BrandMark from "./components/BrandMark.vue";
import EncodePanel from "./components/EncodePanel.vue";
import DecodePanel from "./components/DecodePanel.vue";
import ScanPanel from "./components/ScanPanel.vue";
import FfmpegPanel from "./components/FfmpegPanel.vue";
import TaskProgressPanel from "./components/TaskProgressPanel.vue";
import * as ipc from "./ipc";
import { translator, type Language, type MessageKey } from "./messages";
import { localizeRuntimeMessage } from "./progressDisplay";
import { basename } from "./taskState";
import type { DropTarget, FfmpegRuntimeInfo, LaunchContext, MediaForms, ReleaseMetadata } from "./types";
import { useMediaTasks } from "./useMediaTasks";

type TabId = "encode" | "decode" | "scan" | "ffmpeg";

// 对话框和拖放共用各入口的扩展名筛选。Rust 在处理文件时判定实际支持的类型。
// Pickers and drops share extension filters for each action. Rust decides which files it can process.
const ENCODE_MEDIA_EXTENSIONS = ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "mp4", "mov", "mkv", "avi", "webm"];
const DECODE_MEDIA_EXTENSIONS = ["png", "jpg", "jpeg", "webp", "mp4", "mov", "mkv", "avi", "webm"];
const SCAN_IMAGE_EXTENSIONS = ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"];
const KEY_FILE_EXTENSIONS = ["key", "json"];
const UI_ZOOM_STORAGE_KEY = "pwc-ui-zoom";
const LEGACY_DEFAULT_UI_ZOOM = 1.12;
// 默认界面缩放保持 100%，避免清晰度增强和应用内缩放叠加后把三栏内容挤出卡片。
// The default UI zoom stays at 100% so readability improvements do not multiply with app zoom and push three-column content outside cards.
const DEFAULT_UI_ZOOM = 1;
const MIN_UI_ZOOM = 1;
const MAX_UI_ZOOM = 1.35;
const UI_ZOOM_STEP = 0.05;

const activeTab = ref<TabId>("encode");
const language = ref<Language>(detectLanguage());
const uiZoom = ref(readStoredUiZoom());
const t = computed(() => translator(language.value));
const forms = reactive<MediaForms>({
  encode: {
    inputPaths: [], outputDir: "", text: "", keyMode: "independent", customPassword: "",
    customWriteKeyFile: true, strength: 8, frameParallelism: 1,
  },
  decode: { inputPaths: [], keyFiles: [], customPassword: "", frameParallelism: 1 },
  scan: { inputPaths: [] },
});
const mediaPickers = {
  "encode-inputs": { form: forms.encode, extensions: ENCODE_MEDIA_EXTENSIONS, zh: "图片与视频", en: "Images and videos" },
  "decode-inputs": { form: forms.decode, extensions: DECODE_MEDIA_EXTENSIONS, zh: "已加水印的图片与视频", en: "Watermarked images and videos" },
  "scan-inputs": { form: forms.scan, extensions: SCAN_IMAGE_EXTENSIONS, zh: "未知来源图片", en: "Unknown images" },
};

const {
  busy, cancelling, importing, inputLocked, errorMessage, quitAfterTask,
  display, isTaskRunning, cancelCurrentTask,
  encodeResult, encodePage, canEncode, writeKeyFile, runEncode,
  decodeResult, decodePage, canDecode, hasDecodeCredentials, runDecode, retryDeepRecovery,
  scanResult, scanPage, canScan, runScan,
} = useMediaTasks(forms, t);

const isWindowsWindow = navigator.platform.startsWith("Win");
const isLinuxWindow = navigator.platform.startsWith("Linux");
const isMacWindow = navigator.platform.startsWith("Mac");
const isWindowMaximized = ref(false);
const quitDialog = ref<HTMLDialogElement | null>(null);
const ffmpegLoading = ref(false);
const contextMessage = ref("");
const ffmpegInfo = shallowRef<FfmpegRuntimeInfo | null>(null);
const releaseInfo = ref<ReleaseMetadata | null>(null);
const ffmpegError = ref("");
const displayErrorMessage = computed(() => localizeRuntimeMessage(language.value, errorMessage.value));
let launchBatch: LaunchContext = { action: null, files: [] };
const activeDropTarget = ref<DropTarget | null>(null);
let launchTimer: number | undefined;
let contextMessageTimer: number | undefined;
let disposed = false;
let unlistenLaunchContext: (() => void) | undefined;
let unlistenQuitRequested: (() => void) | undefined;
let unlistenScaleChanged: (() => void) | undefined;
let unlistenDragDrop: (() => void) | undefined;

watch(language, (lang) => {
  document.documentElement.lang = lang === "zh" ? "zh-CN" : "en";
}, { immediate: true });

watch(contextMessage, (message) => {
  if (contextMessageTimer !== undefined) {
    window.clearTimeout(contextMessageTimer);
    contextMessageTimer = undefined;
  }
  if (!message) return;
  // 操作提示使用短暂浮层而不是占据主布局，是为了让文件导入反馈可见但不挤压三栏工作区。
  // Operation feedback uses a short-lived overlay instead of layout space so imports remain visible without pushing down the three-column workspace.
  contextMessageTimer = window.setTimeout(() => {
    contextMessage.value = "";
    contextMessageTimer = undefined;
  }, 3600);
});

if (isMacWindow) {
  // macOS 原生标题栏读取 document.title，切换功能页或语言时都要更新。
  // The native macOS title follows document.title on both tab and language changes.
  const tabTitles: Record<TabId, MessageKey> = {
    encode: "tabEncode",
    decode: "tabDecode",
    scan: "tabScan",
    ffmpeg: "tabFfmpeg",
  };
  watch([activeTab, language], ([tab]) => {
    document.title = t.value(tabTitles[tab]);
  }, { immediate: true });
}

function detectLanguage(): Language {
  const saved = window.localStorage.getItem("pwc-language");
  if (saved === "zh" || saved === "en") return saved;
  return navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en";
}

function setLanguage(nextLanguage: Language) {
  language.value = nextLanguage;
  window.localStorage.setItem("pwc-language", nextLanguage);
}

function normalizeUiZoom(value: number): number {
  return Math.round(Math.max(MIN_UI_ZOOM, Math.min(value, MAX_UI_ZOOM)) * 100) / 100;
}

function readStoredUiZoom(): number {
  const rawValue = window.localStorage.getItem(UI_ZOOM_STORAGE_KEY);
  const saved = Number(rawValue);
  if (Number.isFinite(saved) && Math.abs(saved - LEGACY_DEFAULT_UI_ZOOM) < 0.001) {
    // 早期清晰度增强包曾把 112% 当作默认值；升级时把这个历史默认迁移回 100%，避免旧默认继续造成内容裁切。
    // An earlier readability build used 112% as the default; migrating that historical default back to 100% prevents old settings from continuing to clip content.
    window.localStorage.setItem(UI_ZOOM_STORAGE_KEY, String(DEFAULT_UI_ZOOM));
    return DEFAULT_UI_ZOOM;
  }
  return Number.isFinite(saved) && saved > 0 ? normalizeUiZoom(saved) : DEFAULT_UI_ZOOM;
}

async function applyUiZoom(): Promise<void> {
  const zoom = normalizeUiZoom(uiZoom.value);
  uiZoom.value = zoom;

  // Linux 高 DPI 或分数缩放环境下，单纯把文字写大仍可能被 WebView/XWayland 二次缩放；直接设置 WebView 缩放可以让页面先以更大的逻辑尺寸排版，降低文字被放大后发虚的感知。
  // On Linux HiDPI or fractional-scaling setups, increasing font sizes alone can still be resampled by WebView/XWayland; setting WebView zoom lets the page lay out at a larger logical size first, reducing perceived text blur after scaling.
  try {
    await getCurrentWebview().setZoom(zoom);
  } catch {
    // 如果运行环境暂时拒绝 WebView 缩放，前端字号和对比度增强仍然生效，避免缩放失败反过来阻断应用启动。
    // If the runtime rejects WebView zoom, the stronger font sizes and contrast still apply, preventing a zoom failure from blocking app startup.
    document.documentElement.dataset.webviewZoom = "unavailable";
  }
}

function setUiZoom(nextZoom: number) {
  const zoom = normalizeUiZoom(nextZoom);
  uiZoom.value = zoom;
  window.localStorage.setItem(UI_ZOOM_STORAGE_KEY, String(zoom));
  void applyUiZoom();
}

function resetUiZoom() {
  setUiZoom(DEFAULT_UI_ZOOM);
}

async function syncDisplayScaleInfo(): Promise<void> {
  const scaleFactor = await getCurrentWindow().scaleFactor();

  // 这里只把系统缩放因子记录到 DOM 属性中供 CSS/调试判断使用，不再参与布局计算，避免系统 DPI 与应用内部缩放互相叠加。
  // The system scale factor is only exposed as a DOM attribute for CSS/debugging and is not mixed into layout math, preventing system DPI and app zoom from multiplying each other.
  document.documentElement.dataset.scaleFactor = scaleFactor.toFixed(2);
}

function selectTab(tab: TabId) {
  activeTab.value = tab;
  if (tab === "ffmpeg" && !ffmpegLoading.value && !ffmpegInfo.value && !ffmpegError.value) {
    void loadFfmpegInfo();
  }
}

// 按缩放后的可视区域切换间距。宽度不足 980 或高度不足 760 个 CSS 像素时使用紧凑布局。
// Use compact spacing when zoom leaves less than 980 CSS pixels of width or 760 of height.
function updateViewportScale() {
  const viewport = window.visualViewport;
  const width = Math.round(viewport?.width ?? window.innerWidth);
  const height = Math.round(viewport?.height ?? window.innerHeight);
  const density = height < 760 || width < 980 ? "compact" : "regular";

  document.documentElement.dataset.density = density;
}

function mergeUniquePaths(current: string[], incoming: string[]): string[] {
  const merged = current.slice();
  // 只有 Windows 的文件系统路径按大小写去重，其它平台必须保留同名大小写不同的独立文件。
  // Only Windows filesystem paths are deduplicated without case; other platforms must retain distinct files whose names differ by case.
  const identity = (path: string) => isWindowsWindow ? path.toLowerCase() : path;
  const seen = new Set(current.map(identity));
  for (const path of incoming) {
    const key = identity(path);
    if (!seen.has(key)) {
      seen.add(key);
      merged.push(path);
    }
  }
  return merged;
}

function dropTargetAtPosition(position: { x: number; y: number }): DropTarget | null {
  const scaleFactor = Number(document.documentElement.dataset.scaleFactor || window.devicePixelRatio || 1);
  const candidatePoints = [
    { x: position.x / Math.max(scaleFactor, 0.1), y: position.y / Math.max(scaleFactor, 0.1) },
    { x: position.x, y: position.y },
  ];

  // Tauri 在桌面端报告物理坐标，但不同 WebView/缩放组合可能已经转换为逻辑坐标；依次尝试两种坐标可避免高 DPI 下高亮错位。
  // Tauri normally reports physical coordinates, while some WebView/zoom combinations already expose logical coordinates; trying both prevents misplaced highlights on HiDPI displays.
  for (const point of candidatePoints) {
    const element = document.elementsFromPoint(point.x, point.y)
      .map((item) => item.closest<HTMLElement>("[data-drop-target]"))
      .find((item): item is HTMLElement => Boolean(item));
    const target = element?.dataset.dropTarget as DropTarget | undefined;
    if (target) return target;
  }
  return null;
}

function showDropImportFeedback(accepted: number, ignored: number, truncated: boolean) {
  if (accepted === 0) {
    errorMessage.value = t.value("dropNothingAccepted");
    return;
  }
  contextMessage.value = ignored > 0
    ? t.value("dropImportedIgnored", { accepted, ignored })
    : t.value("dropImported", { accepted });
  if (truncated) {
    contextMessage.value = `${contextMessage.value} ${t.value("dropTruncated", { count: accepted })}`;
  }
}

// 展开目录期间锁定输入，防止重复拖放或用尚未收齐的路径启动任务。
// Lock inputs during directory expansion so a second drop or task cannot use a partial file list.
async function applyDroppedPaths(target: DropTarget, paths: string[]) {
  if (inputLocked.value || paths.length === 0) return;
  importing.value = true;
  try {
    await importDroppedPaths(target, paths);
  } finally {
    importing.value = false;
  }
}

async function importDroppedPaths(target: DropTarget, paths: string[]) {
  errorMessage.value = "";

  if (target === "output-directory") {
    const resolved = await ipc.resolveDroppedPaths(paths, [], false);
    const directory = resolved.directories[0];
    if (!directory) {
      errorMessage.value = t.value("dropNothingAccepted");
      return;
    }
    forms.encode.outputDir = directory;
    contextMessage.value = t.value("dropOutputSet", { name: basename(directory) });
    return;
  }

  if (target === "key-file") {
    const resolved = await ipc.resolveDroppedPaths(paths, KEY_FILE_EXTENSIONS, false);
    if (resolved.files.length === 0) {
      errorMessage.value = t.value("dropNothingAccepted");
      return;
    }
    const previousCount = forms.decode.keyFiles.length;
    forms.decode.keyFiles = mergeUniquePaths(forms.decode.keyFiles, resolved.files);
    const addedCount = forms.decode.keyFiles.length - previousCount;
    forms.decode.customPassword = "";
    // 密钥拖放采用追加而非覆盖，是为了让独立密钥模式的多张图片可在一次任务中自动按 salt 匹配。
    // Key-file drops append instead of replacing so independently keyed images can be matched by salt in one batch task.
    if (!addedCount) {
      contextMessage.value = t.value("dropAlreadyImported");
      return;
    }
    contextMessage.value = addedCount === 1
      ? t.value("dropKeySet", { name: basename(forms.decode.keyFiles[previousCount]) })
      : t.value("dropKeysSet", { count: addedCount });
    return;
  }

  const { form, extensions } = mediaPickers[target];
  const resolved = await ipc.resolveDroppedPaths(paths, extensions, true);
  const previousCount = form.inputPaths.length;
  form.inputPaths = mergeUniquePaths(form.inputPaths, resolved.files);
  const addedCount = form.inputPaths.length - previousCount;
  if (addedCount === 0 && resolved.files.length > 0) {
    contextMessage.value = t.value("dropAlreadyImported");
    return;
  }
  showDropImportFeedback(addedCount, resolved.ignoredCount, resolved.truncated);
}

async function registerNativeDragDrop() {
  // 使用 Tauri 原生拖放事件才能取得真实文件系统路径；浏览器 File 对象不会可靠暴露桌面绝对路径，无法交给 Rust 后端处理。
  // Tauri's native drag-drop event is required to obtain real filesystem paths; browser File objects do not reliably expose desktop absolute paths for the Rust backend.
  const unlisten = await getCurrentWebview().onDragDropEvent((event) => {
    const payload = event.payload;
    if (inputLocked.value) {
      activeDropTarget.value = null;
      return;
    }
    if (payload.type === "over") {
      activeDropTarget.value = dropTargetAtPosition(payload.position);
      return;
    }
    if (payload.type === "drop") {
      const target = dropTargetAtPosition(payload.position) || activeDropTarget.value;
      activeDropTarget.value = null;
      if (target) {
        void applyDroppedPaths(target, payload.paths).catch((error) => {
          errorMessage.value = String(error);
        });
      }
      return;
    }
    activeDropTarget.value = null;
  });
  if (disposed) unlisten();
  else unlistenDragDrop = unlisten;
}

async function chooseMedia(target: keyof typeof mediaPickers) {
  const picker = mediaPickers[target];
  const selected = await open({
    multiple: true,
    directory: false,
    filters: [{ name: picker[language.value], extensions: picker.extensions }],
  });
  if (selected) picker.form.inputPaths = mergeUniquePaths(picker.form.inputPaths, Array.isArray(selected) ? selected : [selected]);
}

async function chooseOutputDir() {
  const selected = await open({ multiple: false, directory: true });
  if (typeof selected === "string") forms.encode.outputDir = selected;
}

async function chooseKeyFile() {
  const selected = await open({
    multiple: true,
    directory: false,
    filters: [{ name: language.value === "zh" ? "水印密钥" : "Watermark keys", extensions: KEY_FILE_EXTENSIONS }],
  });
  if (selected) {
    const paths = Array.isArray(selected) ? selected : [selected];
    forms.decode.keyFiles = mergeUniquePaths(forms.decode.keyFiles, paths);
    forms.decode.customPassword = "";
  }
}

watch(() => forms.decode.customPassword, (value) => {
  if (value.length > 0 && forms.decode.keyFiles.length > 0) {
    // 密码输入和 Key 文件互斥，避免界面同时显示两种凭据而用户无法判断实际使用哪一种。
    // Password input and key files are mutually exclusive so users do not see two credentials without knowing which one is used.
    forms.decode.keyFiles = [];
  }
});

async function minimizeWindow() {
  await getCurrentWindow().minimize();
}

async function toggleWindowMaximize() {
  await getCurrentWindow().toggleMaximize();
  await syncWindowState();
}

async function closeWindow() {
  await getCurrentWindow().close();
}

// macOS 空闲时直接退出。任务运行时先聚焦窗口，用户确认后请求取消，等原命令收尾再销毁窗口。
// Quit immediately when idle on macOS. During a task, focus the window, confirm cancellation and wait for the command to finish before closing.
async function requestQuit() {
  const appWindow = getCurrentWindow();
  if (!busy.value) return appWindow.destroy();
  await appWindow.show();
  await appWindow.unminimize();
  await appWindow.setFocus();
  if (!quitAfterTask.value && !quitDialog.value?.open) quitDialog.value?.showModal();
}

function confirmQuit() {
  quitDialog.value?.close();
  if (!busy.value) return getCurrentWindow().destroy();
  quitAfterTask.value = () => void getCurrentWindow().destroy();
  return cancelCurrentTask();
}

async function syncWindowState() {
  const appWindow = getCurrentWindow();
  isWindowMaximized.value = await appWindow.isMaximized();
  if (isLinuxWindow) {
    const rounded = !isWindowMaximized.value && !(await appWindow.isFullscreen());
    document.documentElement.toggleAttribute("data-rounded-window", rounded);
  }
}

async function openEncodeOutput(outputRoot: string) {
  try {
    await ipc.openEncodeOutput(outputRoot);
  } catch (error) {
    errorMessage.value = String(error);
  }
}

async function loadFfmpegInfo() {
  ffmpegLoading.value = true;
  ffmpegError.value = "";
  try {
    // 许可证与哈希信息统一由后端返回，这样前端看到的路径和真正执行的视频二进制完全一致。
    // License and hash data come from the backend so the UI reflects the exact same binaries that will be executed for video tasks.
    ffmpegInfo.value = await ipc.getFfmpegInfo();
  } catch (error) {
    ffmpegInfo.value = null;
    ffmpegError.value = String(error);
  } finally {
    ffmpegLoading.value = false;
  }
}

async function loadReleaseInfo() {
  try {
    releaseInfo.value = await ipc.getReleaseMetadata();
  } catch {
    releaseInfo.value = null;
  }
}

function mergeLaunchContext(context: LaunchContext) {
  if (!context.action || !context.files?.length) return;

  const current = launchBatch;
  const actionChanged = current.action !== context.action;
  const files = mergeUniquePaths(actionChanged ? [] : current.files, context.files);

  launchBatch = { action: context.action, files };
  if (launchTimer !== undefined) window.clearTimeout(launchTimer);

  // Windows 静态右键菜单在多选文件时可能按文件逐次启动程序，所以这里短暂等待并合并为一个批次。
  // Windows Explorer may start the static context-menu command once per selected file, so the app waits briefly and merges those launches into one batch.
  launchTimer = window.setTimeout(() => {
    void applyLaunchContext(launchBatch);
    launchBatch = { action: null, files: [] };
    launchTimer = undefined;
  }, 1200);
}

// 右键菜单只有免密钥扫描可直接执行。编码和解码先填入文件，留给用户选择凭据与输出。
// Only keyless scans start from the context menu. Encoding and decoding prefill files so the user can choose credentials and output.
async function applyLaunchContext(context: LaunchContext) {
  if (!context.files?.length || !context.action) return;
  if (inputLocked.value) {
    contextMessage.value = t.value("contextBusy");
    return;
  }
  const files = context.files;
  contextMessage.value = t.value("importedFromContext", { count: files.length });

  if (context.action === "encode") {
    activeTab.value = "encode";
    forms.encode.inputPaths = files;
    contextMessage.value = `${contextMessage.value} ${t.value("contextEncode")}`;
  } else if (context.action === "decode") {
    activeTab.value = "decode";
    forms.decode.inputPaths = files;
    contextMessage.value = `${contextMessage.value} ${t.value("contextDecode")}`;
  } else if (context.action === "scan") {
    activeTab.value = "scan";
    forms.scan.inputPaths = files;
    contextMessage.value = `${contextMessage.value} ${t.value("contextScan")}`;
    await runScan();
  }
}

async function applyInitialLaunchContext() {
  try {
    const context = await ipc.getLaunchContext();
    if (!disposed) mergeLaunchContext(context);
  } catch (error) {
    errorMessage.value = String(error);
  }
}

onMounted(async () => {
  if (isMacWindow) {
    void ipc.onQuitRequested(requestQuit).then((unlisten) => {
      if (disposed) unlisten();
      else unlistenQuitRequested = unlisten;
    });
  }
  updateViewportScale();
  void applyUiZoom();
  void syncDisplayScaleInfo();
  if (!isMacWindow) void syncWindowState();
  void getCurrentWindow().onScaleChanged(({ payload }) => {
    document.documentElement.dataset.scaleFactor = payload.scaleFactor.toFixed(2);
    void applyUiZoom();
  }).then((unlisten) => {
    if (disposed) unlisten();
    else unlistenScaleChanged = unlisten;
  });
  void loadReleaseInfo();
  void registerNativeDragDrop().catch((error) => {
    errorMessage.value = String(error);
  });
  window.addEventListener("resize", updateViewportScale);
  if (isWindowsWindow || isLinuxWindow) window.addEventListener("resize", syncWindowState);
  window.visualViewport?.addEventListener("resize", updateViewportScale);

  // 读取积压的启动请求会通知后端开始推送事件，须先完成监听注册。
  // Reading queued launches enables backend events, so register the listener first.
  const unlisten = await ipc.onLaunchContext(mergeLaunchContext);
  if (disposed) return unlisten();
  unlistenLaunchContext = unlisten;
  await applyInitialLaunchContext();
});

onBeforeUnmount(() => {
  disposed = true;
  unlistenQuitRequested?.();
  if (launchTimer !== undefined) window.clearTimeout(launchTimer);
  if (contextMessageTimer !== undefined) window.clearTimeout(contextMessageTimer);
  unlistenLaunchContext?.();
  unlistenScaleChanged?.();
  unlistenDragDrop?.();
  window.removeEventListener("resize", updateViewportScale);
  if (isWindowsWindow || isLinuxWindow) window.removeEventListener("resize", syncWindowState);
  window.visualViewport?.removeEventListener("resize", updateViewportScale);
});
</script>

<template>
  <main :class="['shell', `lang-${language}`, { windows: isWindowsWindow, linux: isLinuxWindow, macos: isMacWindow }]" :style="isMacWindow ? { '--mac-zoom': uiZoom } : undefined">
    <div class="app-header">
      <header class="hero" data-tauri-drag-region>
        <div class="hero-copy hero-branding" data-tauri-drag-region>
          <BrandMark />
          <div>
            <h1>{{ t("appTitle") }}</h1>
          </div>
        </div>
        <div class="hero-side">
          <div v-if="!isMacWindow" class="window-controls" aria-label="Window controls">
            <button class="minimize-window" type="button" :aria-label="t('windowMinimize')" :title="t('windowMinimize')" @click="minimizeWindow"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8h9" /></svg></button>
            <button type="button" :aria-label="isWindowMaximized ? t('windowRestore') : t('windowMaximize')" :title="isWindowMaximized ? t('windowRestore') : t('windowMaximize')" @click="toggleWindowMaximize"><svg v-if="isWindowMaximized" viewBox="0 0 16 16" aria-hidden="true"><rect x="3.5" y="5.5" width="7" height="7" :rx="isLinuxWindow ? 0.7 : 0" /><path d="M5.5 5.5v-2h7v7h-2" /></svg><svg v-else viewBox="0 0 16 16" aria-hidden="true"><rect x="3.5" y="3.5" width="9" height="9" :rx="isLinuxWindow ? 1 : 0" /></svg></button>
            <button class="close-window" type="button" :aria-label="t('windowClose')" :title="t('windowClose')" @click="closeWindow"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="m3.5 3.5 9 9m0-9-9 9" /></svg></button>
          </div>
          <div class="hero-preferences">
            <button type="button" class="diagnostics-button" :class="{ active: activeTab === 'ffmpeg' }" @click="selectTab('ffmpeg')">{{ t("tabFfmpeg") }}</button>
            <div class="language-switch" aria-label="Language switch">
              <button :class="{ active: language === 'zh' }" @click="setLanguage('zh')">中</button>
              <button :class="{ active: language === 'en' }" @click="setLanguage('en')">EN</button>
            </div>
            <div class="zoom-control" :aria-label="t('uiZoomLabel')">
              <span>{{ t("uiZoomLabel") }} {{ Math.round(uiZoom * 100) }}%</span>
              <button type="button" :aria-label="t('uiZoomOut')" :disabled="uiZoom <= MIN_UI_ZOOM" @click="setUiZoom(uiZoom - UI_ZOOM_STEP)">−</button>
              <button type="button" @click="resetUiZoom">{{ t("uiZoomReset") }}</button>
              <button type="button" :aria-label="t('uiZoomIn')" :disabled="uiZoom >= MAX_UI_ZOOM" @click="setUiZoom(uiZoom + UI_ZOOM_STEP)">+</button>
            </div>
          </div>
        </div>
      </header>

      <nav class="tabs" aria-label="Function tabs">
        <button :class="{ active: activeTab === 'encode' }" @click="selectTab('encode')">{{ t("tabEncode") }}</button>
        <button :class="{ active: activeTab === 'decode' }" @click="selectTab('decode')">{{ t("tabDecode") }}</button>
        <button :class="{ active: activeTab === 'scan' }" @click="selectTab('scan')">{{ t("tabScan") }}</button>
      </nav>
    </div>

    <TaskProgressPanel :display="display" :language="language" :busy="busy" :cancelling="cancelling" @cancel="cancelCurrentTask" />
    <p v-if="activeTab === 'decode'" class="recovery-hint">{{ t("recoveryHint") }}</p>
    <p v-if="importing" role="status">{{ t("importingFiles") }}</p>
    <Teleport to="body">
      <Transition name="context-toast">
        <div v-if="contextMessage" class="context-banner" role="status" aria-live="polite">
          <span>{{ contextMessage }}</span>
          <button type="button" :aria-label="t('windowClose')" @click="contextMessage = ''">×</button>
        </div>
      </Transition>
    </Teleport>

    <EncodePanel
      v-if="activeTab === 'encode'"
      v-model:page="encodePage"
      v-model:write-key-file="writeKeyFile"
      :language="language"
      :form="forms.encode"
      :active-drop-target="activeDropTarget"
      :input-locked="inputLocked"
      :running="isTaskRunning('encode')"
      :can-encode="canEncode"
      :result="encodeResult"
      @choose-inputs="chooseMedia('encode-inputs')"
      @choose-output="chooseOutputDir"
      @run="runEncode"
      @open-output="openEncodeOutput"
    />
    <DecodePanel
      v-else-if="activeTab === 'decode'"
      v-model:page="decodePage"
      :language="language"
      :form="forms.decode"
      :active-drop-target="activeDropTarget"
      :input-locked="inputLocked"
      :running="isTaskRunning('decode')"
      :can-decode="canDecode"
      :has-decode-credentials="hasDecodeCredentials"
      :result="decodeResult"
      @choose-inputs="chooseMedia('decode-inputs')"
      @choose-key="chooseKeyFile"
      @run="runDecode"
      @retry="retryDeepRecovery"
    />
    <ScanPanel
      v-else-if="activeTab === 'scan'"
      v-model:page="scanPage"
      :language="language"
      :form="forms.scan"
      :active-drop-target="activeDropTarget"
      :input-locked="inputLocked"
      :running="isTaskRunning('scan')"
      :can-scan="canScan"
      :result="scanResult"
      @choose-inputs="chooseMedia('scan-inputs')"
      @run="runScan"
    />
    <FfmpegPanel
      v-else
      :language="language"
      :ffmpeg-info="ffmpegInfo"
      :ffmpeg-loading="ffmpegLoading"
      :ffmpeg-error="ffmpegError"
      :release-info="releaseInfo"
      @refresh="loadFfmpegInfo"
    />

    <dialog v-if="isMacWindow" ref="quitDialog" class="quit-dialog" aria-labelledby="quit-title">
      <h2 id="quit-title">{{ t("quitTitle") }}</h2>
      <p>{{ display.label }} · {{ display.percent }}% · {{ display.status }}</p>
      <p>{{ t("quitNotice") }}</p>
      <div class="quit-dialog-actions">
        <button type="button" class="quit-stop" @click="confirmQuit">{{ t(busy && !cancelling ? "quitStop" : "quitApp") }}</button>
        <button type="button" class="quit-continue" autofocus @click="quitDialog?.close()">{{ t(busy && !cancelling ? "quitContinue" : "stayInApp") }}</button>
      </div>
    </dialog>

    <div v-if="errorMessage" class="error-box" role="alert">
      <div class="error-box-head">
        <strong>{{ t("failure") }}</strong>
        <button type="button" :aria-label="t('closeFailure')" @click="errorMessage = ''">×</button>
      </div>
      <p v-if="displayErrorMessage">{{ displayErrorMessage }}</p>
      <details v-else class="error-details disclosure"><summary><span class="disclosure-label">{{ t("diagnosticDetails") }}</span></summary><p>{{ errorMessage }}</p></details>
    </div>

    <footer>
      <span>{{ t("footer") }}</span>
    </footer>
  </main>
</template>
