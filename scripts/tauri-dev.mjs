import { spawn, spawnSync } from "node:child_process";
import { stopChildTree } from "./desktop-workflow.mjs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { rustChildEnv } from "./rust-env.mjs";

const projectRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const nodePath = process.execPath;
const npmCli = process.env.npm_execpath;
const preflightScript = join(projectRoot, "scripts", "preflight-tauri.mjs");
const manifestScript = join(projectRoot, "scripts", "generate-ffmpeg-manifest.mjs");
const desktopEntryScript = join(projectRoot, "scripts", "linux-desktop-entry.mjs");
let childEnv;
let activeChild = null;
let shuttingDown = false;
let cleaningDesktopEntry = false;

async function main() {
  installSignalHandlers();
  // 父进程先补 PATH，是因为 preflight 是子进程，它改环境变量传不回 npm/tauri。
  // The parent restores PATH first because preflight runs as a child and cannot push env changes back to npm/tauri.
  childEnv = rustChildEnv();
  // 保留增量编译缓存才能让日常启动快速完成；需要排除缓存问题时仍可显式运行 clean。
  // Keeping incremental compilation caches makes everyday startup fast; explicit clean remains available for cache troubleshooting.
  await run([preflightScript]);
  await run([manifestScript]);

  if (process.platform === "linux") {
    await run([desktopEntryScript, "ensure-dev"]);
  }

  const args = npmCli
    ? [npmCli, "run", "tauri", "--", "dev"]
    : [join(projectRoot, "scripts", "tauri-cli.mjs"), "dev"];
  await run(args, {
    PWC_LINUX_DESKTOP_ENTRY_ACTIVE: process.platform === "linux" ? "1" : "0",
  });
}

// 逐步等待子进程关闭，关闭流程开始后跳过新步骤并忽略终止产生的非零状态。
// Wait for each child to close. During shutdown skip new steps and ignore nonzero exit status from termination.
function run(args, extraEnv = {}) {
  if (shuttingDown) return;
  return new Promise((resolveRun, rejectRun) => {
    const child = spawn(nodePath, args, {
      cwd: projectRoot,
      detached: process.platform !== "win32",
      shell: false,
      windowsHide: true,
      env: { ...childEnv, ...extraEnv },
      stdio: "inherit",
    });
    activeChild = child;
    child.on("error", rejectRun);
    child.on("close", (code, signal) => {
      if (activeChild === child) {
        activeChild = null;
      }
      if (code === 0 || shuttingDown) {
        resolveRun();
        return;
      }
      rejectRun(new Error(`${nodePath} ${args.join(" ")} failed with ${signal || code}`));
    });
  });
}

// 首次信号终止当前步骤的进程树并保留中断退出码，最终只清理一次 Linux 临时桌面入口。
// The first signal stops the current process tree and preserves its interrupt code. Finalization cleans the temporary Linux launcher once.
function installSignalHandlers() {
  for (const signal of ["SIGINT", "SIGTERM"]) {
    process.once(signal, () => {
      if (shuttingDown) return;
      shuttingDown = true;
      process.exitCode = signal === "SIGINT" ? 130 : 143;
      stopChildTree(activeChild, signal);
    });
  }
}

function cleanupLinuxDesktopEntry() {
  if (process.platform !== "linux" || cleaningDesktopEntry) return;
  cleaningDesktopEntry = true;
  const result = spawnSync(nodePath, [desktopEntryScript, "cleanup-dev"], {
    cwd: projectRoot,
    stdio: "inherit",
  });
  if (result.status !== 0) {
    console.warn("Linux desktop entry cleanup failed:", result.error?.message || result.signal || result.status);
  }
}

main().catch((error) => {
  if (!shuttingDown) {
    console.error(error);
    process.exitCode = 1;
  }
}).finally(cleanupLinuxDesktopEntry);