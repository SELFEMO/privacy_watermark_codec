// IPC 字段与 src-tauri/src/models.rs 的 camelCase 序列化保持一致，区分省略字段与显式 null。
// Mirror camelCase IPC fields from src-tauri/src/models.rs and distinguish omitted fields from explicit nulls.
export type KeyMode = "independent" | "shared" | "custom";

export type DropTarget = "encode-inputs" | "output-directory" | "decode-inputs" | "key-file" | "scan-inputs";

export interface MediaForms {
  encode: {
    inputPaths: string[];
    outputDir: string;
    text: string;
    keyMode: KeyMode;
    customPassword: string;
    customWriteKeyFile: boolean;
    strength: number;
    frameParallelism: number;
  };
  decode: {
    inputPaths: string[];
    keyFiles: string[];
    customPassword: string;
    frameParallelism: number;
  };
  scan: { inputPaths: string[] };
}

export interface EncodeRequest {
  inputPaths: string[];
  outputDir: string;
  text: string;
  keyMode: KeyMode;
  customPassword?: string;
  writeKeyFile: boolean;
  strength: number;
  frameParallelism?: number;
  taskId?: string;
}

export interface EncodeItemResult {
  inputPath: string;
  outputPath: string;
  keyPath: string | null;
  manifestPath: string | null;
  mediaType: "image" | "video";
  psnr: number | null;
  frameCount: number | null;
  worstFrameIndex: number | null;
  worstFramePsnrDb: number | null;
  succeeded: boolean;
  error: string | null;
}

export interface EncodeResponse {
  outputRoot: string;
  items: EncodeItemResult[];
  manifestError: string | null;
  cancelled: boolean;
  sharedKeyPath: string | null;
  manifestPath: string | null;
}

export interface DecodeRequest {
  inputPaths: string[];
  keyFile?: string;
  keyFiles?: string[];
  customPassword?: string;
  frameParallelism?: number;
  taskId?: string;
  recoveryMode?: "standard" | "deep";
}

export interface TamperRegion {
  index: number;
  x: number;
  y: number;
  width: number;
  height: number;
  distance: number;
  status: "intact" | "uncertain" | "modified" | string;
}

export interface SyncRegistration {
  rotationDegrees: number;
  scale: number;
  translationX: number;
  translationY: number;
  score: number;
  shearX: number;
  mirrored: boolean;
}


export type TimelineAnomalyKind =
  | "insertion"
  | "deletion"
  | "replacement"
  | "duplicate"
  | "out_of_order";

export interface TimelineAnomalyRange {
  kind: TimelineAnomalyKind;
  physicalStartFrame: number | null;
  physicalEndFrame: number | null;
  expectedStartFrame: number | null;
  expectedEndFrame: number | null;
  count: number;
}

export interface DecodeItemResult {
  inputPath: string;
  succeeded: boolean;
  error: string | null;
  errorCode?: "header_not_found" | "recovery_timeout" | "authentication_failed" | "payload_corrupted" | "cancelled" | "invalid_input" | "image_too_large" | "other";
  imagePixels?: { actual: number; limit: number };
  mediaType: "image" | "video";
  text: string;
  integrity: "intact" | "uncertain" | "modified";
  fingerprintDistance: number | null;
  correctedCodewords: number;
  frameCount: number | null;
  expectedFrameCount: number | null;
  validFrames: number | null;
  allFramesAuthenticated: boolean | null;
  uncertainFrames: number | null;
  recoveryTimedOut?: boolean;
  modifiedFrames: number | null;
  missingFrames: number | null;
  insertedFrames: number | null;
  deletedFrames: number | null;
  duplicateFrames: number | null;
  outOfOrderFrames: number | null;
  replacedFrames: number | null;
  unreadableFrames: number | null;
  transformedFrames: number | null;
  timelineAnomalies: TimelineAnomalyRange[];
  tamperRegions: TamperRegion[];
  syncRegistration: SyncRegistration | null;
}

export interface DecodeResponse {
  items: DecodeItemResult[];
  cancelled: boolean;
}

export interface DecodeItemEvent {
  taskId: string | null;
  current: number;
  total: number;
  item: DecodeItemResult;
}

export interface ScanRequest {
  inputPaths: string[];
  taskId?: string;
}

export interface ScanDetection {
  kind: "public_header" | "keyword_clue";
  header: { algorithm: string; saltHex: string; bodyLen: number; routeStep: number; strength: number; originalWidth: number | null; originalHeight: number | null } | null;
  detector: string;
  label: string;
  content: string;
  confidence: "high" | "medium" | "low" | string;
  needsKey: boolean;
}

export interface ScanItemResult {
  inputPath: string;
  status: "detected" | "not_detected";
  summary: string;
  detections: ScanDetection[];
  width: number | null;
  height: number | null;
  error: string | null;
  errorCode?: "image_too_large";
  imagePixels?: { actual: number; limit: number };
}

export interface ScanResponse {
  items: ScanItemResult[];
  cancelled: boolean;
}

export interface CancelTaskRequest {
  taskId: string;
}

export type TaskProgressKind = "encode" | "decode" | "scan";
export type TaskProgressOutcome = "running" | "completed" | "completed_with_errors" | "cancelled";
export type TaskDisplayStatus = TaskProgressOutcome | "failed";
export type ProgressUnitKind = "file" | "frame" | "geometry";

export type TaskProgressEvent = TaskProgress<TaskProgressOutcome>;
export type TaskDisplayProgress = TaskProgress<TaskDisplayStatus>;

interface TaskProgress<Status extends TaskDisplayStatus> {
  taskId?: string | null;
  task: TaskProgressKind;
  phase: string;
  message: string;
  /** 批次：已处理完的文件序号（1-based 显示用 fileIndex+1） */
  current: number;
  total: number;
  percent: number;
  currentPath?: string | null;
  // 部分失败是后端批次终态，命令失败 failed 仅由界面生成。
  // Partial completion is a batch event. Only the UI generates failed for a command error.
  outcome?: Status;
  fileFraction?: number;
  filesSucceeded?: number;
  filesFailed?: number;
  unitKind?: ProgressUnitKind;
  unitCurrent?: number;
  unitTotal?: number;
  unitLabel?: string; // 例如 "+2.00° ×0.956 · 近角度"
}

export interface FfmpegBinaryInfo {
  name: string;
  path: string;
  originalSha256?: string | null;
  expectedSha256: string;
  actualSha256: string;
  hashOk: boolean;
  versionLine: string;
  error: string | null;
}

export interface FfmpegRuntimeInfo {
  platform: string;
  version: string;
  source: string;
  distribution?: {
    provider: string;
    providerUrl: string;
    binarySourceVerified: boolean;
    license: string;
    upstreamSourceUrl: string;
    correspondingSourceUrl: string | null;
    pending: string[];
  } | null;
  buildLicense: string;
  buildConfigure: string;
  utcCompileDate: string | null;
  ffmpeg: FfmpegBinaryInfo | null;
  ffprobe: FfmpegBinaryInfo | null;
  sourceBundle: { file: string; sha256: string } | null;
  licenseText: string;
}

export interface ReleasePackageSigningMetadata {
  signatureAlgorithm: string;
  signer: string;
  signature: string;
  artifactSha256: string;
  manifestSha256: string;
}

export interface ReleaseMetadata {
  automaticUpdate: boolean;
  manifestUrl: string;
  packageSigning: ReleasePackageSigningMetadata;
}

export interface LaunchContext {
  action: string | null;
  files: string[];
}

export interface DropPathResolution {
  files: string[];
  directories: string[];
  ignoredCount: number;
  truncated: boolean;
}
