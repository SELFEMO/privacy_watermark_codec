import { createServer } from "node:http";
import { request as httpsRequest } from "node:https";
import { createWriteStream, existsSync, mkdirSync, renameSync, rmSync, statSync, chmodSync, createReadStream, readFileSync, copyFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { pipeline } from "node:stream/promises";
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";

const DEFAULT_DOWNLOAD_TIMEOUT_MS = 300000;
const DEFAULT_PROBE_TIMEOUT_MS = 45000;
const PROBE_BYTES = 256 * 1024;

function normalizedTimeout(value, fallback) {
  const parsed = Number.parseInt(String(value || ""), 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : fallback;
}

export function appImageToolArch(targetPlatform) {
  if (targetPlatform === "linux_arm64") return "aarch64";
  if (targetPlatform === "linux_x64") return "x86_64";
  throw new Error("Unsupported AppImage target: " + targetPlatform);
}

// 按 Tauri 和 linuxdeploy 的发布标签选择目标二进制，含可变的 continuous 标签。这里只检查最小大小，未锁定 SHA-256。
// Select target binaries by Tauri and linuxdeploy release tags, including the moving continuous tag. Only minimum sizes are checked, with no SHA-256 pins.
export function appImageReleaseToolSpecs(targetPlatform) {
  const arch = appImageToolArch(targetPlatform);
  return [
    {
      owner: "tauri-apps",
      repo: "binary-releases",
      version: "apprun-old",
      asset: `AppRun-${arch}`,
      minimumBytes: 1024,
    },
    {
      owner: "tauri-apps",
      repo: "binary-releases",
      version: "linuxdeploy",
      asset: `linuxdeploy-${arch}.AppImage`,
      minimumBytes: 1024 * 1024,
    },
    {
      owner: "linuxdeploy",
      repo: "linuxdeploy-plugin-appimage",
      version: "continuous",
      asset: `linuxdeploy-plugin-appimage-${arch}.AppImage`,
      minimumBytes: 1024 * 1024,
    },
  ];
}

// GTK 和 GStreamer 脚本固定到提交及 SHA-256，升级原件时须同步核对 scripts/linuxdeploy.patch 的上下文。
// Pin GTK and GStreamer scripts by commit and SHA-256. Recheck the context of scripts/linuxdeploy.patch when updating either original.
export function appImageRawHelperSpecs() {
  return [
    {
      url: "https://raw.githubusercontent.com/tauri-apps/linuxdeploy-plugin-gtk/dda522bce37387f1b853d9095713bfaa924c8423/linuxdeploy-plugin-gtk.sh",
      fileName: "linuxdeploy-plugin-gtk.sh",
      sha256: "7804c9eef13e59bf2783aad9882ef9db8f3f3f9e8d631874b1d348d550a3693f",
    },
    {
      url: "https://raw.githubusercontent.com/tauri-apps/linuxdeploy-plugin-gstreamer/2a2e67491c32995a3f279ad0ecbe77abd512b42a/linuxdeploy-plugin-gstreamer.sh",
      fileName: "linuxdeploy-plugin-gstreamer.sh",
      sha256: "c107b49d84edbffc6ab226ed1007e0626a4f7aa2c3a36b7782bef62351d49e94",
    },
  ];
}

export function githubReleaseUrl(spec) {
  return `https://github.com/${spec.owner}/${spec.repo}/releases/download/${spec.version}/${spec.asset}`;
}

function renderMirrorTemplate(template, spec) {
  return template
    .replaceAll("<owner>", spec.owner)
    .replaceAll("<repo>", spec.repo)
    .replaceAll("<version>", spec.version)
    .replaceAll("<asset>", spec.asset);
}

function normalizeMirrorBase(base) {
  return base.replace(/\/+$/, "");
}

export function candidateDownloadUrls(spec, env = process.env) {
  const urls = [];
  const explicitTemplate = env.PWC_APPIMAGE_TOOLS_MIRROR_TEMPLATE || env.TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE;
  if (explicitTemplate) urls.push(renderMirrorTemplate(explicitTemplate, spec));

  const mirrorBase = env.PWC_APPIMAGE_TOOLS_GITHUB_MIRROR || env.TAURI_BUNDLER_TOOLS_GITHUB_MIRROR;
  if (mirrorBase) {
    urls.push(`${normalizeMirrorBase(mirrorBase)}/${spec.owner}/${spec.repo}/releases/download/${spec.version}/${spec.asset}`);
  }

  urls.push(githubReleaseUrl(spec));
  return [...new Set(urls)];
}

function requestForUrl(url, options, onResponse) {
  const target = new URL(url);
  if (target.protocol !== "https:") throw new Error("AppImage helper URLs must use HTTPS");
  return httpsRequest(target, options, onResponse);
}

// 首次请求和每跳都限定 HTTPS，调用方最多允许 8 次带 Location 的 3xx 重定向。
// Require HTTPS on every request, including up to eight 3xx redirects with a Location header.
function pipeRequestToFile(url, destination, timeoutMs, redirectsLeft) {
  return new Promise((resolveDownload, rejectDownload) => {
    const request = requestForUrl(url, {
      headers: {
        "User-Agent": "privacy-watermark-codec-appimage-helper",
      },
      timeout: timeoutMs,
    }, async (response) => {
      const status = response.statusCode || 0;
      if (status >= 300 && status < 400 && response.headers.location && redirectsLeft > 0) {
        response.resume();
        try {
          const nextUrl = new URL(response.headers.location, url);
          await pipeRequestToFile(nextUrl, destination, timeoutMs, redirectsLeft - 1);
          resolveDownload();
        } catch (error) {
          rejectDownload(error);
        }
        return;
      }

      if (status < 200 || status >= 300) {
        response.resume();
        rejectDownload(new Error(`${url} returned HTTP ${status}`));
        return;
      }

      try {
        await pipeline(response, createWriteStream(destination));
        resolveDownload();
      } catch (error) {
        rejectDownload(error);
      }
    });

    request.on("timeout", () => {
      request.destroy(new Error(`${url} timed out after ${timeoutMs}ms`));
    });
    request.on("error", rejectDownload);
    request.end();
  });
}

// 依次尝试模板镜像、基础地址镜像和 GitHub，.download 达到最小大小后才原子改名。
// Try the template mirror, base mirror and GitHub in order. Atomically rename .download only after it meets the size threshold.
async function downloadOne(spec, destination, timeoutMs, log = console.log) {
  mkdirSync(dirname(destination), { recursive: true });
  const temp = `${destination}.download`;
  let lastError = null;
  for (const url of candidateDownloadUrls(spec)) {
    rmSync(temp, { force: true });
    try {
      log(`Downloading AppImage helper ${spec.asset} from ${url}`);
      await pipeRequestToFile(url, temp, timeoutMs, 8);
      const size = statSync(temp).size;
      if (size < spec.minimumBytes) {
        throw new Error(`${url} downloaded only ${size} bytes`);
      }
      renameSync(temp, destination);
      chmodSync(destination, 0o755);
      log(`Cached AppImage helper ${spec.asset} (${size} bytes)`);
      return;
    } catch (error) {
      lastError = error;
      rmSync(temp, { force: true });
      log(`AppImage helper download failed for ${spec.asset}: ${error.message}`);
    }
  }
  throw lastError || new Error(`failed to download ${spec.asset}`);
}


async function downloadRawHelperScript(spec, destination, timeoutMs, log = console.log) {
  mkdirSync(dirname(destination), { recursive: true });
  const temp = `${destination}.download`;
  rmSync(temp, { force: true });
  try {
    log(`Downloading AppImage raw helper ${spec.fileName} from ${spec.url}`);
    await pipeRequestToFile(spec.url, temp, timeoutMs, 8);
    renameSync(temp, destination);
  } catch (error) {
    rmSync(temp, { force: true });
    throw error;
  }
}

// 每次核对原件 SHA-256 后重新复制到 target/.tauri，确保 scripts/linuxdeploy.patch 始终应用于未修改的副本。
// Verify each original SHA-256 and recopy to target/.tauri on every run so scripts/linuxdeploy.patch always starts from clean copies.
export async function ensureAppImageRawHelperScripts({ projectRoot, log = console.log } = {}) {
  if (!projectRoot) throw new Error("projectRoot is required");
  const timeoutMs = normalizedTimeout(process.env.PWC_APPIMAGE_DOWNLOAD_TIMEOUT_MS, DEFAULT_DOWNLOAD_TIMEOUT_MS);
  const cacheDir = join(projectRoot, "target", ".tauri");
  mkdirSync(cacheDir, { recursive: true });

  const results = [];
  for (const spec of appImageRawHelperSpecs()) {
    const filePath = join(cacheDir, spec.fileName);
    const original = join(cacheDir, "pwc-appimage-tools", "plugins", spec.sha256, spec.fileName);
    if (!existsSync(original)) {
      // Tauri 也会下载 raw.githubusercontent.com 上的插件脚本；提前写入 target/.tauri 可减少 raw GitHub 网络抖动导致的 AppImage 失败。
      // Tauri also downloads plugin scripts from raw.githubusercontent.com; pre-caching them under target/.tauri reduces AppImage failures caused by raw GitHub network jitter.
      await downloadRawHelperScript(spec, original, timeoutMs, log);
    }
    if (createHash("sha256").update(readFileSync(original)).digest("hex") !== spec.sha256) {
      rmSync(original);
      throw new Error(`AppImage helper SHA-256 mismatch: ${spec.fileName}`);
    }
    copyFileSync(original, filePath);
    chmodSync(filePath, 0o755);
    results.push({ spec, filePath });
  }
  execFileSync("patch", ["--batch", "--fuzz=0", "-p1", "-i", join(projectRoot, "scripts/linuxdeploy.patch")],
    { cwd: cacheDir, stdio: "inherit" });
  return results;
}

export async function ensureAppImageReleaseTools({ projectRoot, targetPlatform, log = console.log } = {}) {
  if (!projectRoot) throw new Error("projectRoot is required");
  const timeoutMs = normalizedTimeout(process.env.PWC_APPIMAGE_DOWNLOAD_TIMEOUT_MS, DEFAULT_DOWNLOAD_TIMEOUT_MS);
  const arch = appImageToolArch(targetPlatform);
  const cacheDir = join(projectRoot, "target", ".tauri", "pwc-appimage-tools", arch);
  mkdirSync(cacheDir, { recursive: true });

  const results = [];
  for (const spec of appImageReleaseToolSpecs(targetPlatform)) {
    const filePath = join(cacheDir, spec.owner, spec.repo, spec.version, spec.asset);
    if (existsSync(filePath) && statSync(filePath).size >= spec.minimumBytes) {
      chmodSync(filePath, 0o755);
      log(`Reusing cached AppImage helper ${spec.asset}`);
    } else {
      // Tauri 自带下载器在部分网络下会被 release-assets CDN 的全局超时打断；这里先用更长超时缓存 helper，再让 Tauri 从本地读取。
      // Tauri's built-in downloader can hit a global timeout on the release-assets CDN; caching helpers with a longer timeout lets Tauri read them locally.
      await downloadOne(spec, filePath, timeoutMs, log);
    }
    results.push({ spec, filePath });
  }
  return results;
}

function serverPathForSpec(spec) {
  return `/${spec.owner}/${spec.repo}/releases/download/${spec.version}/${spec.asset}`;
}

// 临时镜像仅在 127.0.0.1 随机端口提供已缓存路径，用 TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE 将 Tauri 请求指向该端口。
// Serve only mapped cache paths on an ephemeral 127.0.0.1 port. Direct Tauri there through TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE.
export async function startAppImageToolsMirror({ projectRoot, targetPlatform, log = console.log } = {}) {
  await ensureAppImageRawHelperScripts({ projectRoot, log });
  if (process.env.PWC_APPIMAGE_USE_TAURI_DOWNLOADER === "1") return null;
  const tools = await ensureAppImageReleaseTools({ projectRoot, targetPlatform, log });
  const byPath = new Map(tools.map((tool) => [serverPathForSpec(tool.spec), tool.filePath]));

  const server = createServer((request, response) => {
    let filePath;
    try {
      filePath = byPath.get(decodeURIComponent(request.url.split("?", 1)[0]));
    } catch (error) {
      if (!(error instanceof URIError)) throw error;
      response.writeHead(400).end("invalid path");
      return;
    }
    if (!filePath) {
      response.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
      response.end("not found");
      return;
    }
    const size = statSync(filePath, { throwIfNoEntry: false })?.size;
    if (size === undefined) {
      response.writeHead(404).end("not found");
      return;
    }
    response.writeHead(200, {
      "Content-Type": "application/octet-stream",
      "Content-Length": String(size),
    });
    createReadStream(filePath).on("error", (error) => response.destroy(error)).pipe(response);
  });

  await new Promise((resolveListen, rejectListen) => {
    server.on("error", rejectListen);
    server.listen(0, "127.0.0.1", resolveListen);
  });

  const address = server.address();
  const port = typeof address === "object" && address ? address.port : null;
  if (!port) {
    await new Promise((resolveClose) => server.close(resolveClose));
    throw new Error("failed to allocate local AppImage helper mirror port");
  }

  const mirrorTemplate = `http://127.0.0.1:${port}/<owner>/<repo>/releases/download/<version>/<asset>`;
  log(`Serving cached AppImage helpers through local Tauri mirror: ${mirrorTemplate}`);
  return {
    env: {
      TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE: mirrorTemplate,
    },
    close: () => new Promise((resolveClose) => server.close(resolveClose)),
  };
}

export function probeDownloadUrl(url, { timeoutMs = DEFAULT_PROBE_TIMEOUT_MS, bytes = PROBE_BYTES, redirectsLeft = 8 } = {}) {
  return new Promise((resolveProbe) => {
    let settled = false;
    const finish = (result) => {
      if (settled) return;
      settled = true;
      resolveProbe(result);
    };
    const request = requestForUrl(url, {
      headers: {
        "Range": `bytes=0-${Math.max(0, bytes - 1)}`,
        "User-Agent": "privacy-watermark-codec-appimage-probe",
      },
      timeout: timeoutMs,
    }, (response) => {
      const status = response.statusCode || 0;
      if (status >= 300 && status < 400 && response.headers.location && redirectsLeft > 0) {
        response.resume();
        try {
          const nextUrl = new URL(response.headers.location, url);
          finish(probeDownloadUrl(nextUrl, { timeoutMs, bytes, redirectsLeft: redirectsLeft - 1 }));
        } catch (error) {
          finish({ ok: false, status: error.message, bytes: 0 });
        }
        return;
      }
      if (status < 200 || status >= 300) {
        response.resume();
        finish({ ok: false, status: `HTTP ${status}`, bytes: 0 });
        return;
      }

      let received = 0;
      response.on("data", (chunk) => {
        received += chunk.length;
        if (received >= bytes) {
          finish({ ok: true, status: status === 206 ? "206 partial" : "partial", bytes: received });
          response.destroy();
        }
      });
      response.on("end", () => finish({ ok: received > 0, status: status === 206 ? "206 partial" : String(status), bytes: received }));
      response.on("error", (error) => {
        if (received > 0) finish({ ok: true, status: "partial", bytes: received });
        else finish({ ok: false, status: error.message, bytes: received });
      });
    });

    request.on("timeout", () => {
      request.destroy(new Error(`timeout after ${timeoutMs}ms`));
    });
    request.on("error", (error) => finish({ ok: false, status: error.message, bytes: 0 }));
    request.end();
  }).catch((error) => ({ ok: false, status: error.message, bytes: 0 }));
}
