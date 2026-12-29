import { createHash } from "node:crypto";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  readFileSync,
  statSync,
  writeFileSync,
  cpSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { execFileSync, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { verifySourceBundle } from "./ffmpeg/sources.mjs";
import { binaryMatchesPlatform } from "./binary-platform.mjs";
import { currentPlatformKey, optionValue, targetPlatformFromTriple } from "./desktop-workflow.mjs";

const args = process.argv.slice(2);
const explicitTargetPlatform = optionValue(args, "--target-platform");
const explicitTargetTriple = optionValue(args, "--target");
const scriptDir = dirname(fileURLToPath(import.meta.url));
const projectRoot = resolve(scriptDir, "..");
const ffmpegRoot = resolve(projectRoot, "src-tauri", "vendor", "ffmpeg");
const macBundleDir = optionValue(args, "--macos-bundle-dir");
const manifestDir = optionValue(args, "--bundle-manifest-dir");
const bundleManifestDir = manifestDir ? resolve(projectRoot, manifestDir) : macBundleDir;
const strict = args.includes("--strict") || Boolean(bundleManifestDir);
const manifestPath = join(bundleManifestDir || ffmpegRoot, "manifest.json");

function sha256File(path) {
  const hash = createHash("sha256");
  hash.update(readFileSync(path));
  return hash.digest("hex");
}

function safeRun(binary, args) {
  const result = spawnSync(binary, args, { encoding: "utf8" });
  if (result.error || result.status !== 0) return "";
  return `${result.stdout || ""}${result.stderr || ""}`.trim();
}

function ensureExecutable(path) {
  if (process.platform === "win32" || !existsSync(path)) return;
  const currentMode = statSync(path).mode;
  const desiredMode = currentMode | 0o755;
  if ((currentMode & 0o755) === 0o755) return;
  // 保证打包副本可执行，并允许签名工具改写副本。
  // Keep the staged tool executable and writable by the owner for signing.
  chmodSync(path, desiredMode);
}

function requiredPlatformKey() {
  if (explicitTargetPlatform) return explicitTargetPlatform;
  if (!explicitTargetTriple) return currentPlatformKey();
  const platform = targetPlatformFromTriple(explicitTargetTriple);
  if (!platform) throw new Error("Unsupported FFmpeg target: " + explicitTargetTriple);
  return platform;
}

// 仅在非严格开发模式下为未登记的工具从 -version 和 -L 文本推断版本、配置和许可证。
// Only non-strict development builds use -version and -L text to infer version, flags and license for unregistered tools.
function parseVersionInfo(text) {
  const firstLine = text.split(/\r?\n/).find(Boolean) || "not-detected";
  const configLine = text
    .split(/\r?\n/)
    .find((line) => line.trim().startsWith("configuration:"));
  return {
    version: firstLine,
    configure: configLine ? configLine.replace(/^\s*configuration:\s*/, "") : "not-detected",
  };
}

function inferLicense(versionText, licenseText) {
  const combined = `${versionText}\n${licenseText}`.toLowerCase();
  if (combined.includes("--enable-nonfree")) return "nonfree-build-check-required";
  if (combined.includes("--enable-gpl") || /gnu general public license|\bgpl version [23]\b/.test(combined)) {
    const version3 = combined.includes("--enable-version3") || /\b(?:either|gpl|general public license) version 3\b/.test(combined);
    return version3 ? "GPL-3.0-or-later-build-check-required" : "GPL-2.0-or-later-build-check-required";
  }
  if (combined.includes("lesser general public license") || combined.includes("lgpl")) {
    return "LGPL-2.1-or-later-build-check-required";
  }
  return "unknown-check-ffmpeg-license-output";
}

// 自建工具须通过 GPL-3.0-or-later 发行检查，拒绝 LFS 指针，核对架构、摘要、必需编译开关、依赖来源及许可证文件。
// Require GPL-3.0-or-later distribution checks for self-built tools. Reject LFS pointers and verify architecture, digests, required flags, dependency sources and license files.
function validateDistribution(record, buildPlatform, distributionFile, runtimeDir, files) {
  const metadataFiles = ["LICENSE.txt", "README.md", "VERSION.txt"];
  if (record.platform !== buildPlatform || !record.version || record.provider !== "Privacy Watermark Codec" ||
      record.providerUrl !== "https://github.com/SELFEMO/privacy_watermark_codec" ||
      !record.upstreamSourceUrl || !record.buildRecipeUrl || record.license !== "GPL-3.0-or-later" ||
      Object.keys(record.tools).length !== 2 ||
      record.dependencyInventory !== "dependencies.json" || !Array.isArray(record.licenseFiles) ||
      !record.licenseFiles.includes("GPL-3.0.txt")) {
    throw new Error(`Invalid FFmpeg platform, version or license metadata in ${distributionFile}`);
  }

  const inventoryPath = `distribution/${record.dependencyInventory}`;
  const { libraries } = JSON.parse(readFileSync(join(ffmpegRoot, inventoryPath), "utf8"));
  if (sha256File(join(runtimeDir, "build-info.txt")) !== record.buildInfoSha256) {
    throw new Error(`FFmpeg build-info.txt SHA-256 mismatch for ${buildPlatform}`);
  }
  const entry = {};
  for (const file of files) {
    const path = join(runtimeDir, file);
    const bytes = readFileSync(path);
    if (bytes.subarray(0, 42).toString("utf8").startsWith("version https://git-lfs.github.com/spec/v1")) {
      throw new Error(`Git LFS pointer instead of ${path}; run git lfs pull to fetch the binary.`);
    }
    if (!binaryMatchesPlatform(bytes, buildPlatform)) throw new Error(`Invalid executable format or architecture for ${buildPlatform}: ${path}`);
    const name = file.replace(/\.exe$/i, "");
    const tool = record.tools[name];
    const sha256 = createHash("sha256").update(bytes).digest("hex");
    if (tool?.file !== file || tool.sha256 !== sha256) {
      throw new Error(`FFmpeg original file or SHA-256 mismatch: ${path} vs ${distributionFile}`);
    }
    const configure = tool.configure ?? record.tools.ffmpeg.configure;
    const flags = new Set(configure.split(/\s+/));
    const required = ["--enable-gpl", "--enable-version3", "--enable-libx264", "--enable-libdav1d",
      "--enable-zlib", "--disable-autodetect", "--disable-network", "--disable-ffplay",
      "--enable-static", "--disable-shared"];
    if (!bytes.includes(record.version) || !bytes.includes(configure) || flags.has("--enable-nonfree") ||
        !required.every(flag => flags.has(flag))) {
      throw new Error(`FFmpeg version, configure or license mismatch: ${path} vs ${distributionFile}`);
    }
    for (const [, library] of configure.matchAll(/--enable-(lib[\w-]+|zlib)\b/g)) {
      if (!libraries[library]?.sourceUrl) throw new Error(`Missing ${library} in ${inventoryPath}`);
    }
    entry[name] = { file, sha256 };
  }

  for (const file of record.licenseFiles) {
    if (!/^[\w.-]+\.txt$/.test(file)) throw new Error(`Invalid license filename in ${distributionFile}: ${file}`);
    metadataFiles.push(`licenses/${file}`);
  }
  for (const file of metadataFiles) {
    const contents = readFileSync(join(ffmpegRoot, file), "utf8").trim();
    if (!contents || contents.startsWith("FFmpeg runtime license notice. Keep the upstream") ||
        (file === "licenses/GPL-3.0.txt" && !/GNU GENERAL PUBLIC LICENSE\s+Version 3/.test(contents))) {
      throw new Error(`Missing or placeholder FFmpeg distribution material: ${file}`);
    }
  }
  metadataFiles.push(distributionFile, inventoryPath, "distribution/build-info.txt");

  if (!Array.isArray(record.pending) || record.pending.length || record.binarySourceVerified !== true) {
    throw new Error(`Incomplete FFmpeg distribution for ${buildPlatform}: binarySourceVerified=${record.binarySourceVerified}, pending=${JSON.stringify(record.pending)} (${distributionFile})`);
  }
  return { entry, metadataFiles };
}

const buildPlatform = requiredPlatformKey().replace(/_amd64$/, "_x64");
if (!/^(windows|macos|linux)_(x64|arm64)$/.test(buildPlatform)) {
  throw new Error(`Unsupported FFmpeg platform: ${buildPlatform}`);
}
const files = buildPlatform.startsWith("windows_") ? ["ffmpeg.exe", "ffprobe.exe"] : ["ffmpeg", "ffprobe"];
const distributionFile = `distribution/${buildPlatform}.json`;
const selfBuiltDir = join(ffmpegRoot, "self-built", buildPlatform);
const selfBuilt = strict || existsSync(selfBuiltDir);
const runtimeDir = selfBuilt ? selfBuiltDir : join(ffmpegRoot, buildPlatform);
const distribution = selfBuilt ? JSON.parse(readFileSync(join(ffmpegRoot, distributionFile), "utf8")) : null;
const { entry, metadataFiles } = selfBuilt
  ? validateDistribution(distribution, buildPlatform, distributionFile, runtimeDir, files)
  : { entry: {} };
const sourceBundle = strict ? await verifySourceBundle() : null;
if (!selfBuilt) {
  for (const file of files) {
    const path = join(runtimeDir, file);
    entry[file.replace(/\.exe$/i, "")] = { file, sha256: sha256File(path) };
  }
}

if (bundleManifestDir) mkdirSync(bundleManifestDir, { recursive: true });
if (macBundleDir) {
  for (const file of metadataFiles) {
    const source = file === "distribution/build-info.txt" ? join(runtimeDir, "build-info.txt") : join(ffmpegRoot, file);
    cpSync(source, join(macBundleDir, file));
  }
  const directory = join(macBundleDir, buildPlatform);
  mkdirSync(directory, { recursive: true });
  for (const tool of Object.values(entry)) {
    const source = join(runtimeDir, tool.file);
    const copy = join(directory, tool.file);
    cpSync(source, copy);
    ensureExecutable(copy);
    // 保留已有签名，仅为未签名副本做临时签名，再计算发行字节的摘要。
    // Keep upstream signatures. Only sign unsigned copies, before hashing the distributed bytes.
    if (spawnSync("codesign", ["-d", copy]).status !== 0) {
      execFileSync("codesign", ["--sign", "-", copy], { stdio: "inherit" });
    }
    execFileSync("codesign", ["--verify", "--strict", copy], { stdio: "inherit" });
    const signedSha256 = sha256File(copy);
    // 仅在摘要变化时用 originalSha256 保留原值，sha256 始终对应打包副本。
    // Keep originalSha256 only when the digest changes. The sha256 field always describes the packaged copy.
    if (signedSha256 !== tool.sha256) {
      tool.originalSha256 = tool.sha256;
      tool.sha256 = signedSha256;
    }
  }
}

const crossBuild = buildPlatform !== currentPlatformKey();
let versionText = "";
let licenseText = "";
if (!selfBuilt) {
  const sample = join(runtimeDir, entry.ffmpeg.file);
  // 跨平台开发时无法假定宿主能执行目标程序，直接提取 NUL 分隔的版本、配置和许可证文本。
  // A development host may be unable to run the target executable. Extract NUL-delimited version, configuration and license strings directly.
  if (crossBuild) {
    const bytes = readFileSync(sample);
    const readField = (prefix) => {
      const offset = bytes.indexOf(`\0${prefix}`);
      const start = offset + 1 + prefix.length;
      const end = bytes.indexOf(0, start);
      if (offset < 0 || end <= start) throw new Error(`Missing ${buildPlatform} FFmpeg metadata: ${prefix}`);
      return bytes.toString("utf8", start, end).trim();
    };
    versionText = `ffmpeg version ${readField("%s version ")}\nconfiguration: ${readField("%sconfiguration: ")}`;
    licenseText = readField("libavutil license: ");
  } else {
    versionText = safeRun(sample, ["-version"]);
    licenseText = safeRun(sample, ["-L"]);
  }
}
const parsed = parseVersionInfo(versionText);

const manifest = {
  version: distribution?.version ?? parsed.version,
  source: distribution?.providerUrl ?? "Local development runtime",
  buildLicense: distribution?.license ?? inferLicense(versionText, licenseText),
  buildConfigure: distribution?.tools.ffmpeg.configure ?? parsed.configure,
  platforms: { [buildPlatform]: entry },
};
if (strict) {
  manifest.distributionFiles = metadataFiles;
  manifest.sourceBundle = sourceBundle;
} else if (selfBuilt) {
  // 开发时只展示登记的归档信息，不要求下载大型源码包。
  // Development displays the recorded digest without requiring the archive itself.
  const indexPath = join(ffmpegRoot, "source/bundle.json");
  if (existsSync(indexPath)) {
    const { file, sha256 } = JSON.parse(readFileSync(indexPath, "utf8"));
    manifest.sourceBundle = { file, sha256 };
  }
}

writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
console.log(`Wrote ${manifestPath}`);
console.log(`  ${buildPlatform}: ${Object.keys(entry).join(", ")}`);
