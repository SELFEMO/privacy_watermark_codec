import { translator, type Language, type MessageKey, type Translator } from "./messages";
import type { TaskDisplayProgress } from "./types";

// 失败或取消时保留上次进度，最高显示 99%，避免把终止误读成全量完成。
// Keep the last progress value on failure or cancellation and cap it at 99% to distinguish a stop from completion.
export function clampFailurePercent(
  prev: number | undefined,
  incoming: number | undefined,
  outcome: string,
): number {
  if (outcome === "failed" || outcome === "cancelled") {
    return Math.round(Math.max(0, Math.min(Math.max(prev ?? 0, incoming ?? 0), 99)));
  }
  return Math.round(Math.max(0, Math.min(incoming ?? 0, 100)));
}

function containsChinese(text: string): boolean {
  return /[\u4e00-\u9fff]/.test(text);
}

const english = translator("en");
// 按顺序先匹配带参数的完整消息，再处理短前缀，保留路径和数字等运行时信息。
// Match full messages with parameters before shorter prefixes to preserve paths and numeric details.
const replacements: Array<[RegExp, string]> = [
  [/正在准备批量编码任务/g, "Preparing batch encoding task"],
  [/正在写入批次密钥文件/g, "Writing batch key file"],
  [/正在准备编码第\s*(\d+)\/(\d+)\s*个文件/g, "Preparing file $1/$2 for encoding"],
  [/正在嵌入图片水印[:：]\s*/g, "Embedding image watermark: "],
  [/第\s*(\d+)\/(\d+)\s*个文件编码完成/g, "File $1/$2 encoded"],
  [/正在写入证据清单[:：]\s*/g, "Writing evidence manifest: "],
  [/批量编码任务完成/g, "Batch encoding completed"],
  [/正在准备批量解码检测任务/g, "Preparing batch decode task"],
  [/正在准备检测第\s*(\d+)\/(\d+)\s*个文件/g, "Preparing file $1/$2 for inspection"],
  [/正在解码并检测图片[:：]\s*/g, "Decoding and inspecting image: "],
  [/正在搜索图片几何配准[:：]候选\s*(\d+)\/(\d+)，旋转\s*([+\-0-9.]+)°，缩放\s*×([0-9.]+)/g, "Searching image registration: candidate $1/$2, rotation $3°, scale ×$4"],
  [/评分已结束，正在完整验证第\s*(\d+)\/(\d+)\s*张校正图，旋转\s*([+\-0-9.]+)°，缩放\s*×([0-9.]+)/g, "Scoring finished, fully verifying corrected image $1/$2, rotation $3°, scale ×$4"],
  [/评分已结束，正在完整验证第\s*(\d+)\s*帧第\s*(\d+)\/(\d+)\s*张校正图，旋转\s*([+\-0-9.]+)°，缩放\s*×([0-9.]+)/g, "Scoring finished, fully verifying frame $1 corrected image $2/$3, rotation $4°, scale ×$5"],
  [/正在恢复第\s*(\d+)\s*帧的几何同步[:：]候选\s*(\d+)\/(\d+)，旋转\s*([+\-0-9.]+)°，缩放\s*×([0-9.]+)/g, "Recovering geometry for frame $1: candidate $2/$3, rotation $4°, scale ×$5"],
  [/未检测到有效水印头；图片可能没有使用本软件编码，或旋转后铺满裁切\/严重压缩破坏了块周期。无白边的小角度旋转铺满裁切可能对不齐网格；旧一级高频在旋转插值后也可能无法恢复/g, "No valid watermark header was found. The image may not have been encoded with this app, or a rotate-then-fill-crop / heavy compression broke the block period. A small-angle fill-crop without white borders can miss the grid; a legacy first-level high-frequency encoding may also fail after rotation interpolation"],
  [/批量解码检测任务完成/g, "Batch decode task completed"],
  [/批量解码检测任务结束，部分文件失败/g, "Batch decode finished with some files failing"],
  [/正在准备未知来源图片扫描/g, "Preparing unknown-image scan"],
  [/正在扫描第\s*(\d+)\/(\d+)\s*张图片/g, "Scanning image $1/$2"],
  [/未知来源图片扫描完成/g, "Unknown-image scan completed"],
  [/正在使用 FFmpeg 抽取待检测视频帧/g, "Extracting frames from the video to inspect"],
  [/正在使用 FFmpeg 抽取视频帧/g, "Extracting video frames"],
  [/FFmpeg 正在抽取待检测视频帧，输出会先写入临时工作区/g, "FFmpeg is extracting frames to a temporary workspace"],
  [/FFmpeg 正在抽取视频帧，输出会先写入临时工作区/g, "FFmpeg is extracting frames to a temporary workspace"],
  [/视频帧已抽取，开始逐帧嵌入水印/g, "Frames extracted; embedding the watermark frame by frame"],
  [/视频帧已抽取，开始逐帧解码检测/g, "Frames extracted; decoding and inspecting frame by frame"],
  [/正在嵌入视频帧水印[:：]\s*/g, "Embedding video-frame watermark: "],
  [/正在逐帧解码检测[:：]\s*/g, "Decoding frames: "],
  [/正在重新封装视频并复制音轨/g, "Muxing the output video and copying audio"],
  [/FFmpeg 正在重新封装输出视频/g, "FFmpeg is muxing the output video"],
  [/正在汇总视频逐帧检测结果/g, "Summarizing per-frame video results"],
  [/当前视频编码完成/g, "Current video encoded"],
  [/当前视频解码检测完成/g, "Current video inspected"],
  [/阶段进度\s*(\d+)%/g, "stage progress $1%"],
  [/已运行\s*(\d+)\s*秒/g, "elapsed $1s"],
  [/已生成\s*(\d+)\s*帧/g, "$1 frame(s) generated"],
  [/任务已取消/g, "Task cancelled"],
  [/输出文件夹必须使用绝对路径/g, "The output folder must use an absolute path."],
  [/仅支持本地编码输出目录/g, "Choose a local folder for encoded files."],
  [/编码输出路径必须是目录，不能是符号链接/g, "Choose an output directory without a symbolic link."],
  [/打开编码输出目录失败：(.+)/g, "Could not open the output folder ($1)."],
  [/后台任务异常终止[:：]\s*/g, "Background task terminated unexpectedly: "],
  [/请至少选择一个待解码媒体文件/g, "Select at least one media file to decode"],
  [/请至少选择一个待编码媒体文件/g, "Select at least one media file to encode"],
  [/请至少选择一张待检测图片/g, "Select at least one image to scan"],
  [/输入文件不存在[:：]\s*/g, "Input file does not exist: "],
  [/不支持的文件类型[:：]\s*/g, "Unsupported file type: "],
  [/未知来源隐私水印扫描当前仅支持图片[:：]\s*/g, "Unknown-source watermark scanning currently supports images only: "],
  [/水印文本不能为空/g, "Watermark text cannot be empty"],
  [/第\s*(\d+)\s*帧水印嵌入失败[:：]\s*/g, "Could not embed the watermark in frame $1: "],
  [/(?:参数无效[:：]\s*)?(?:水印强度必须在|嵌入强度必须位于)\s*3\s*到\s*20\s*之间/g, "Embedding strength must be between 3 and 20."],
  [/(?:参数无效[:：]\s*)?当前参数得到的 PSNR 为\s*([0-9.]+)\s*dB，必须高于\s*([0-9.]+)\s*dB。请降低嵌入强度或缩短文本/g, "The current settings produced a PSNR of $1 dB. It must exceed $2 dB. Lower the embedding strength or shorten the text."],
  [/成品第\s*(\d+)\s*帧的 RGB PSNR 为\s*([0-9.]+)\s*dB，必须严格大于\s*([0-9.]+)\s*dB/g, "Output frame $1 has an RGB PSNR of $2 dB. It must exceed $3 dB."],
  [/FFmpeg 命令执行失败（退出码\s*([^）]+)）[:：]\s*/g, "FFmpeg command failed (exit code $1): "],
  [/无法启动\s*([\s\S]*?)[:：]\s*Permission denied \(os error 13\)/g, "Unable to start $1: permission denied. Run npm run ffmpeg:manifest or chmod +x the bundled FFmpeg files."],
  [/无法执行\s*([\s\S]*?)[:：]\s*Permission denied \(os error 13\)/g, "Unable to execute $1: permission denied. Run npm run ffmpeg:manifest or chmod +x the bundled FFmpeg files."],
  [/无法启动\s*([\s\S]*?)[:：]/g, "Unable to start $1: "],
  [/无法执行\s*([\s\S]*?)[:：]/g, "Unable to execute $1: "],
  [/无法设置 FFmpeg 可执行权限\s*([^：:]+)[:：]\s*/g, "Unable to set executable permission on FFmpeg $1: "],
  [/无法读取 FFmpeg 文件权限\s*([^：:]+)[:：]\s*/g, "Unable to read FFmpeg file permissions $1: "],
  [/无法启动/g, "Unable to start"],
  [/无法执行/g, "Unable to execute"],
  [/等待/g, "Waiting for"],
  [/执行结果失败[:：]\s*/g, "result failed: "],
];

export function formatProgressMessage(language: Language, progress: TaskDisplayProgress | null): string {
  if (!progress?.message) return "";
  if (language === "zh") return progress.message;

  return englishProgressMessage(progress) || localizeRuntimeMessage(language, progress.message, progress.phase);
}

function englishProgressMessage(progress: TaskDisplayProgress): string {
  const current = progress.current ?? 0;
  const total = progress.total ?? 0;
  const counter = total ? `${current}/${total}` : "";
  const frameCounter = progress.unitKind === "frame" && progress.unitTotal
    ? `${progress.unitCurrent}/${progress.unitTotal}` : "";
  const message = progress.message;
  switch (progress.phase) {
    case "preparing":
      return progress.task === "encode" ? "Preparing the encoding task" : progress.task === "decode" ? "Preparing the decode task" : "Preparing the scan task";
    case "writing-key":
      return "Writing the key file";
    case "preparing-file":
      return counter ? `Preparing file ${counter}` : "Preparing current file";
    case "processing-image":
      return counter ? `Embedding image watermark: ${counter}` : "Embedding image watermark";
    case "decoding-image":
      return counter ? `Decoding and inspecting image: ${counter}` : "Decoding and inspecting image";
    case "registering-image":
    case "registering-video-frames": {
      const video = progress.phase === "registering-video-frames";
      if (video) {
        if (progress.unitKind === "frame") return `Recovering video frames: ${progress.unitCurrent}/${progress.unitTotal}`;
        const videoVerify = message.match(/完整验证第\s*(\d+)\s*帧第\s*(\d+)\/(\d+)\s*张校正图，旋转\s*([+\-0-9.]+)°，缩放\s*×([0-9.]+)/);
        if (videoVerify) {
          return `Scoring finished, fully verifying frame ${videoVerify[1]}, corrected image ${videoVerify[2]}/${videoVerify[3]}, rotation ${videoVerify[4]}°, scale ×${videoVerify[5]}`;
        }
      }
      // 英文界面直接从结构化数值重建几何进度，是因为后端阶段标签会持续扩展，逐个翻译中文阶段名既容易遗漏，也会让新增算法在英文界面回退成中文。
      // The English UI rebuilds geometry progress from structured numbers because backend stage labels keep evolving; translating every Chinese stage name is easy to miss and would make new algorithms fall back to Chinese.
      const geometry = message.match(/候选\s*(\d+)\/(\d+)，旋转\s*([+\-0-9.]+)°，缩放\s*×([0-9.]+)/);
      if (!geometry) return "";
      const geometryWorkers = message.match(/CPU\s*(\d+)\s*线程/)?.[1];
      const label = video ? "Recovering video-frame geometry" : "Searching image registration";
      const workers = geometryWorkers ? `, CPU ${geometryWorkers} threads` : "";
      return `${label}: candidate ${geometry[1]}/${geometry[2]}, rotation ${geometry[3]}°, scale ×${geometry[4]}${workers}`;
    }
    case "verifying-image": {
      const verify = message.match(/完整验证第\s*(\d+)\/(\d+)\s*张校正图，旋转\s*([+\-0-9.]+)°，缩放\s*×([0-9.]+)/);
      if (!verify) return "";
      return `Scoring finished, fully verifying corrected image ${verify[1]}/${verify[2]}, rotation ${verify[3]}°, scale ×${verify[4]}`;
    }
    case "scanning-image":
      return counter ? `Scanning image: ${counter}` : "Scanning image";
    case "extracting-video-frames":
    case "muxing-video": {
      const elapsed = message.match(/已运行\s*(\d+)\s*秒/)?.[1];
      const stagePercent = message.match(/阶段进度\s*([0-9.]+)%/)?.[1];
      const elapsedPart = elapsed ? `, elapsed ${elapsed}s` : "";
      const stagePart = stagePercent ? `, stage ${stagePercent}%` : "";
      if (progress.phase === "muxing-video") return `Muxing output video${stagePart}${elapsedPart}`;
      const generatedFrames = message.match(/已生成\s*(\d+)\s*帧/)?.[1];
      const generatedPart = generatedFrames ? `, ${generatedFrames} frame(s) generated` : "";
      return `Extracting video frames${stagePart}${generatedPart}${elapsedPart}`;
    }
    case "processing-video-frames":
      return frameCounter ? `Embedding video-frame watermark: ${frameCounter}` : "Embedding video-frame watermark";
    case "checking-video-frames":
      return frameCounter ? `Decoding and inspecting video frames: ${frameCounter}` : "Decoding and inspecting video frames";
    case "verifying-video":
      return frameCounter ? `${english("progressVerifyingVideo")}: ${frameCounter}` : english("progressVerifyingVideo");
    case "summarizing-video":
      return "Summarizing video inspection results";
    case "writing-evidence":
      return "Writing the evidence manifest";
    case "completed-file":
      return "Current file completed";
    case "completed":
      return english("progressCompleted");
    case "completed_with_errors":
      return english("progressCompletedWithErrors");
    case "failed":
      return "Task finished with errors";
    case "cancelled":
      return "Task cancelled";
    default:
      return containsChinese(message) ? progressPhaseLabel(english, progress.phase) : message;
  }
}

// 英文译文中可以保留中文路径。没有模板命中时才显示阶段名，缺少阶段则返回空串。
// Translated text may contain Chinese paths. Only unmatched messages fall back to the phase label or an empty string.
export function localizeRuntimeMessage(language: Language, message: string, phase?: string): string {
  if (!message || language === "zh" || !containsChinese(message)) return message;
  let localized = message;
  for (const [pattern, replacement] of replacements) {
    localized = localized.replace(pattern, replacement);
  }
  if (localized !== message) return localized;
  return phase ? progressPhaseLabel(english, phase) : "";
}

const phaseLabels: Record<string, MessageKey> = {
  queued: "progressQueued",
  preparing: "progressPreparing",
  "preparing-file": "progressPreparingFile",
  "writing-key": "progressWritingKey",
  "processing-image": "progressProcessingImage",
  "decoding-image": "progressDecodingImage",
  "registering-image": "progressRegisteringImage",
  "verifying-image": "progressVerifyingImage",
  "scanning-image": "progressScanningImage",
  "extracting-video-frames": "progressExtractingFrames",
  "processing-video-frames": "progressProcessingFrames",
  "checking-video-frames": "progressCheckingFrames",
  "registering-video-frames": "progressRegisteringVideoFrames",
  "muxing-video": "progressMuxingVideo",
  "verifying-video": "progressVerifyingVideo",
  "summarizing-video": "progressSummarizingVideo",
  "writing-evidence": "progressWritingEvidence",
  "completed-file": "progressCompletedFile",
  completed: "progressCompleted",
  completed_with_errors: "progressCompletedWithErrors",
  cancelled: "progressCancelled",
  failed: "progressFailed",
};

function progressPhaseLabel(t: Translator, phase?: string): string {
  return t(phaseLabels[phase || "queued"] || "progressPreparing");
}

export function outcomeLabel(t: Translator, outcome?: string, phase?: string): string {
  if (outcome === "completed_with_errors") {
    return t("progressCompletedWithErrors");
  }
  if (outcome === "failed") {
    return t("progressFailed");
  }
  if (outcome === "cancelled") {
    return t("progressCancelled");
  }
  if (outcome === "completed") {
    return t("progressCompleted");
  }
  return progressPhaseLabel(t, phase);
}

export function unitKindLabel(t: Translator, kind?: string): string {
  if (kind === "frame") {
    return t("progressFrames");
  }
  if (kind === "geometry") {
    return t("progressGeometry");
  }
  return t("progressFiles");
}
