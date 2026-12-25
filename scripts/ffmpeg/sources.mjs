import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createReadStream, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { binaryMatchesPlatform } from "../binary-platform.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const vendor = "src-tauri/vendor/ffmpeg";
const temp = "temp/ffmpeg";
const targets = ["macos_arm64", "macos_x64", "windows_x64", "windows_arm64", "linux_x64", "linux_arm64"];
const lockPath = "scripts/ffmpeg/sources.lock.json";
const bundlePath = vendor + "/source";
const read = path => readFileSync(join(root, path));
const json = path => JSON.parse(read(path));
const hash = data => createHash("sha256").update(data).digest("hex");
const lock = json(lockPath);
const sourceName = `ffmpeg-corresponding-source-${lock.ffmpeg.version}.tar.xz`;
const repo = "https://github.com/SELFEMO/privacy_watermark_codec";
const recipes = ["scripts/ffmpeg/build.sh", "scripts/ffmpeg/cross.sh"];

function save(path, data) {
  const target = join(root, path);
  mkdirSync(dirname(target), { recursive: true });
  writeFileSync(target, JSON.stringify(data, null, 2) + "\n");
}

async function digest(path) {
  const h = createHash("sha256");
  for await (const part of createReadStream(join(root, path))) h.update(part);
  return h.digest("hex");
}

function fingerprint(paths) {
  return hash(JSON.stringify(paths.map(path => [path, hash(read(path))])));
}

async function inputs(download, mediaOnly = false) {
  for (const { file, url, sha256 } of Object.values(lock)) {
    if (mediaOnly && !file.startsWith("sources/")) continue;
    const output = join(root, temp, file);
    if (download && !existsSync(output)) {
      mkdirSync(dirname(output), { recursive: true });
      execFileSync("curl", ["-fsSL", "--retry", "2", "--proto", "=https", "--proto-redir", "=https",
        "-o", output + ".partial", url], { stdio: "inherit" });
      if (await digest(temp + "/" + file + ".partial") !== sha256) {
        rmSync(output + ".partial");
        throw new Error(`Unexpected source digest: ${file}`);
      }
      renameSync(output + ".partial", output);
    } else if (await digest(temp + "/" + file) !== sha256) {
      throw new Error(`Source SHA-256 mismatch: ${file}`);
    }
  }
}

function install(platform) {
  if (!targets.includes(platform)) throw new Error("Unknown FFmpeg target: " + platform);
  const input = temp + "/out/" + platform;
  const output = vendor + "/self-built/" + platform;
  const info = read(input + "/build-info.txt").toString().replace(/^(?:InstalledDir|Configuration file):.*\r?\n/gm, "");
  if (!info.startsWith("Target: " + platform + " ")) throw new Error("Wrong build record: " + platform);
  const configure = JSON.parse(info.match(/^#define FFMPEG_CONFIGURATION (".*")$/m)[1]);
  const files = {};
  const tools = {};
  for (const name of ["ffmpeg", "ffprobe"]) {
    const file = name + (platform.startsWith("windows") ? ".exe" : "");
    const bytes = read(input + "/" + file);
    if (!binaryMatchesPlatform(bytes, platform) || !bytes.includes(configure) || !bytes.includes(lock.ffmpeg.version)) {
      throw new Error(`Unexpected tool or build flags: ${platform}/${file}`);
    }
    files[file] = bytes;
    tools[name] = { file, sha256: hash(bytes) };
  }
  tools.ffmpeg.configure = configure;
  mkdirSync(join(root, output), { recursive: true });
  for (const [file, bytes] of Object.entries(files)) {
    writeFileSync(join(root, output, file), bytes, { mode: 0o755 });
  }
  writeFileSync(join(root, output, "build-info.txt"), info);
  const os = platform.split("_")[0];
  const dependencies = Object.values(json(vendor + "/distribution/dependencies.json").libraries);
  const licenseFiles = dependencies.filter(dep => !dep.os || dep.os === os).flatMap(dep => dep.notices);
  save(vendor + "/distribution/" + platform + ".json", {
    platform, version: lock.ffmpeg.version, provider: "Privacy Watermark Codec", providerUrl: repo,
    binarySourceVerified: true, license: "GPL-3.0-or-later",
    upstreamSourceUrl: "https://github.com/FFmpeg/FFmpeg/tree/" + lock.ffmpeg.revision,
    buildRecipeUrl: repo + "/tree/main/scripts/ffmpeg", correspondingSourceUrl: null,
    sourceLockSha256: hash(read(lockPath)), recipeSha256: fingerprint(recipes),
    buildInfoSha256: hash(info), dependencyInventory: "dependencies.json",
    licenseFiles: [...new Set(licenseFiles)], pending: [], tools,
  });
  console.log("Registered", platform, ...Object.keys(files));
}

function materialPaths() {
  const notices = new Set();
  const files = [lockPath, ...recipes, "scripts/ffmpeg/README.md", "scripts/ffmpeg/sources.mjs",
    "scripts/binary-platform.mjs", ...["LICENSE.txt", "VERSION.txt", "README.md", "distribution/dependencies.json"]
      .map(file => vendor + "/" + file)];
  for (const target of targets) {
    const recordPath = vendor + "/distribution/" + target + ".json";
    const record = json(recordPath);
    const info = vendor + "/self-built/" + target + "/build-info.txt";
    if (record.platform !== target || record.sourceLockSha256 !== hash(read(lockPath)) ||
        record.recipeSha256 !== fingerprint(recipes) || record.buildInfoSha256 !== hash(read(info))) {
      throw new Error("Rebuild or register the matching FFmpeg inputs for " + target);
    }
    files.push(recordPath, info);
    record.licenseFiles.forEach(file => notices.add(vendor + "/licenses/" + file));
  }
  return files.concat([...notices].sort());
}

async function archive() {
  await inputs(false);
  const files = materialPaths();
  const dir = join(root, bundlePath);
  mkdirSync(dir, { recursive: true });
  const dest = join(dir, sourceName);
  const upstream = Object.values(lock).map(source => temp + "/" + source.file);
  execFileSync("tar", ["-cJf", dest + ".partial", ...files, ...upstream], {
    cwd: root, env: { ...process.env, COPYFILE_DISABLE: "1", XZ_OPT: "-0" }, stdio: "inherit",
  });
  renameSync(dest + ".partial", dest);
  const bundle = { file: sourceName, sha256: await digest(bundlePath + "/" + sourceName),
    materialsSha256: fingerprint(files) };
  save(bundlePath + "/bundle.json", bundle);
  console.log("Corresponding source", sourceName, bundle.sha256);
}

export async function verifySourceBundle() {
  const { file, sha256, materialsSha256 } = json(bundlePath + "/bundle.json");
  if (file !== sourceName || materialsSha256 !== fingerprint(materialPaths()) ||
      await digest(bundlePath + "/" + file) !== sha256) {
    throw new Error("FFmpeg source bundle differs from the recorded build. Run npm run ffmpeg:archive.");
  }
  return { file, sha256 };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [action, platform] = process.argv.slice(2);
  switch (action) {
    case "fetch": await inputs(true); break;
    case "check-inputs": await inputs(false, true); break;
    case "install": install(platform); break;
    case "archive": await archive(); break;
    default: throw new Error("Expected fetch, check-inputs, install <platform>, or archive.");
  }
}
