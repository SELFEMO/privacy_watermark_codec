import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";

function cargoFileName() {
  return process.platform === "win32" ? "cargo.exe" : "cargo";
}

function pathEnvKey(env) {
  // Windows 上 Node 可能暴露 Path 而不是 PATH；必须改实际存在的键，否则子进程仍看不到 cargo。
  // On Windows Node may expose Path rather than PATH; the existing key must be updated or child processes still cannot see cargo.
  return Object.keys(env).find((key) => key.toLowerCase() === "path")
    || (process.platform === "win32" ? "Path" : "PATH");
}

function sameDirectory(left, right) {
  const a = resolve(left);
  const b = resolve(right);
  return process.platform === "win32" ? a.toLowerCase() === b.toLowerCase() : a === b;
}

function toolVersion(name, env) {
  return spawnSync(name, ["--version"], {
    env,
    encoding: "utf8",
    windowsHide: true,
    timeout: 20000,
  });
}

// 先查 CARGO_HOME/bin，再查 USERPROFILE 和 HOME 下的 .cargo/bin，两者均缺失时使用 homedir()。
// Check CARGO_HOME/bin first, then .cargo/bin under USERPROFILE and HOME. Use homedir() if neither home variable exists.
export function resolveCargoBinDirectory() {
  const home = process.env.USERPROFILE || process.env.HOME || homedir();
  const candidates = [];
  if (process.env.CARGO_HOME) candidates.push(join(process.env.CARGO_HOME, "bin"));
  if (process.env.USERPROFILE) candidates.push(join(process.env.USERPROFILE, ".cargo", "bin"));
  if (process.env.HOME) candidates.push(join(process.env.HOME, ".cargo", "bin"));
  candidates.push(join(home, ".cargo", "bin"));

  const cargoName = cargoFileName();
  const seen = new Set();
  for (const directory of candidates) {
    const normalized = resolve(directory);
    const key = process.platform === "win32" ? normalized.toLowerCase() : normalized;
    if (seen.has(key)) continue;
    seen.add(key);
    if (existsSync(join(normalized, cargoName))) return normalized;
  }
  return null;
}

function prependPath(env, directory) {
  const key = pathEnvKey(env);
  const parts = (env[key] || "").split(delimiter).filter(Boolean);
  if (process.platform === "win32") {
    for (const [index, part] of parts.entries()) parts[index] = part.replace(/^"(.*)"$/, "$1");
  }
  if (!parts.some((part) => sameDirectory(part, directory))) parts.unshift(directory);
  env[key] = parts.join(delimiter);
}

// 保留两个工具的初次探测结果，任一失败时尝试就地补齐传入环境的 PATH。
// Keep both initial probe results and try to repair PATH in the supplied environment if either probe fails.
export function ensureRustToolchainOnPath(env = process.env) {
  const cargo = toolVersion("cargo", env);
  const rustc = toolVersion("rustc", env);
  const prepended = cargo.status === 0 && rustc.status === 0 ? null : resolveCargoBinDirectory();
  if (prepended) prependPath(env, prepended);
  return { env, prepended, cargo, rustc };
}

// 在启动子进程前更新当前进程环境，让后续命令继承同一工具链路径。
// Update the current environment before spawning children so later commands inherit the same toolchain path.
export function applyRustToolchainToProcessEnv() {
  if (process.env.PWC_RUST_ENV_VERIFIED === "1") return null;
  const { prepended, cargo, rustc } = ensureRustToolchainOnPath(process.env);
  // 发布预检可复用成功的首次探测。补过 PATH 时仍需在新路径下确认版本。
  // Release preflight reuses successful probes. A repaired PATH still needs a version check.
  if (cargo.status === 0 && rustc.status === 0) process.env.PWC_RUST_ENV_VERIFIED = "1";
  if (prepended) {
    console.log(`[dev] Prepended ${prepended} to PATH (cargo was missing from this process).`);
  }
  return prepended;
}

// 找到候选目录后重新检查两个版本命令，任一失败即中止预检。
// Recheck both version commands after finding a candidate directory. Either failure stops preflight.
export function assertCargoRunnable(env) {
  const tools = ensureRustToolchainOnPath(env);
  return ["cargo", "rustc"].map((name) => {
    const result = tools.prepended ? toolVersion(name, tools.env) : tools[name];
    if (result.status === 0) return result.stdout.trim();
    const detail = result.error?.message || result.stderr?.trim() || "Check the Rust toolchain on PATH.";
    throw new Error(name + " --version failed. " + detail);
  }).join(", ");
}

// 仅向子进程传递验证过的 PATH 和标记，独立运行时仍先检查工具链。
// Pass the verified PATH and marker only to children. Standalone invocations still check the toolchain.
export function rustChildEnv() {
  const env = { ...process.env };
  if (env.PWC_RUST_ENV_VERIFIED !== "1") {
    console.log(`[dev] Rust toolchain: ${assertCargoRunnable(env)}`);
    env.PWC_RUST_ENV_VERIFIED = "1";
  }
  return env;
}
