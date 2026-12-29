// 启动 tauri dev 前确认 cargo 和 rustc 可执行，且两份 Cargo 清单和 Tauri 配置均存在。
// Before tauri dev, require runnable cargo and rustc plus both Cargo manifests and the Tauri config.
import { existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { assertCargoRunnable } from "./rust-env.mjs";

try {
  // Cursor/部分 Windows 终端拿不到 rustup 的用户 PATH；这里补上后再检查，避免 Tauri 报 cargo metadata program not found。
  // Some Cursor/Windows terminals omit rustup's user PATH; restoring it here turns Tauri's cargo metadata "program not found" into a clear check.
  if (process.env.PWC_RUST_ENV_VERIFIED !== "1") {
    console.log(`[dev] Rust toolchain: ${assertCargoRunnable(process.env)}`);
  }
} catch (error) {
  console.error(error.message);
  process.exit(1);
}

const projectRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const requiredFiles = [
  join(projectRoot, "Cargo.toml"),
  join(projectRoot, "src-tauri", "Cargo.toml"),
  join(projectRoot, "src-tauri", "tauri.conf.json"),
];

const missing = requiredFiles.filter((path) => !existsSync(path));
if (missing.length > 0) {
  // Tauri dev 会监听这些核心文件；提前检查可以把“watch No path was found”转换为明确的目录/文件缺失提示。
  // Tauri dev watches these core files; checking early turns a vague watcher error into a clear missing-file message.
  console.error("Tauri project files are missing:");
  for (const path of missing) console.error(`- ${path}`);
  console.error("Please run this command from the repository root, or restore the missing files before starting Tauri.");
  process.exit(1);
}
