import { spawn } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { rustChildEnv } from "./rust-env.mjs";
import {
  removeDevelopmentTauriConfig,
  selectDevelopmentEndpoint,
  writeDevelopmentTauriConfig,
} from "./dev-server-config.mjs";

const projectRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const originalArgs = process.argv.slice(2);
const valueOptions = new Set(["--config", "-c", "--target", "-t", "--features", "-f", "--runner", "-r"]);
let command;
for (let index = 0; index < originalArgs.length; index += 1) {
  const arg = originalArgs[index];
  if (arg === "--") break;
  if (valueOptions.has(arg)) {
    const value = originalArgs[++index];
    if (!value || value.startsWith("--")) throw new Error(`Missing value for ${arg}`);
  } else if (!command && !arg.startsWith("-")) {
    command = arg;
  }
}
const tauriBin = join(projectRoot, "node_modules", "@tauri-apps", "cli", "tauri.js");

// 显式 --config 或 -c 由调用方控制 devUrl，跳过自动选端口和配置生成。
// An explicit --config or -c leaves devUrl to the caller, disabling automatic port selection and config generation.
function hasConfigArgument(args) {
  return args.some((arg, index) => arg === "--config" || arg === "-c" || arg.startsWith("--config=") || (
    index > 0 && (args[index - 1] === "--config" || args[index - 1] === "-c")
  ));
}

let generatedConfig = false;

function cleanup() {
  if (!generatedConfig) return;
  generatedConfig = false;
  removeDevelopmentTauriConfig(projectRoot);
}

async function main() {
  // 直接 `npm run tauri -- dev` 会绕过 tauri-dev.mjs；这里同样补 PATH，避免 Tauri CLI 找不到 cargo。
  // Direct `npm run tauri -- dev` bypasses tauri-dev.mjs; restoring PATH here keeps the Tauri CLI able to find cargo.
  const childEnv = rustChildEnv();
  // Cargo 和 Vite 自行跟踪输入变化，普通启动保留缓存以避免重复编译全部依赖。
  // Cargo and Vite track changed inputs, so normal launches preserve caches instead of recompiling every dependency.

  const args = [...originalArgs];

  // 通过 PWC_DEV_HOST 和 PWC_DEV_PORT 让前端服务监听 Tauri 配置中的同一端点。
  // Pass PWC_DEV_HOST and PWC_DEV_PORT so the frontend listens on the endpoint configured for Tauri.
  if (command === "dev" && !hasConfigArgument(args)) {
    const endpoint = await selectDevelopmentEndpoint();
    const runtimeConfig = writeDevelopmentTauriConfig(projectRoot, endpoint);
    args.push("--config", runtimeConfig.configArgument);
    childEnv.PWC_DEV_HOST = endpoint.host;
    childEnv.PWC_DEV_PORT = String(endpoint.port);
    childEnv.PWC_TAURI_DEV = "1";
    generatedConfig = true;

    if (endpoint.fallbackUsed) {
      const reason = endpoint.firstFailureReason === "EACCES"
        ? "permission denied or Windows excluded-port reservation"
        : "port already in use";
      console.log(
        `[dev] Preferred port ${endpoint.preferredPort} is unavailable (${reason}); using ${runtimeConfig.devUrl}.`,
      );
    } else {
      console.log(`[dev] Using ${runtimeConfig.devUrl}.`);
    }
  }

  // 直接用 Node 启动 CLI，避免 shell 重解析参数。中断、启动失败和关闭共用一次性配置清理。
  // Launch the CLI directly with Node to avoid shell reparsing. Interrupt, startup failure and close share one-time config cleanup.
  const child = spawn(process.execPath, [tauriBin, ...args], {
    cwd: projectRoot,
    env: childEnv,
    stdio: "inherit",
    windowsHide: true,
    shell: false,
  });

  let interrupted = 0;
  for (const signal of ["SIGINT", "SIGTERM"]) {
    process.once(signal, () => {
      if (interrupted) return;
      interrupted = signal === "SIGINT" ? 130 : 143;
      cleanup();
      child.kill(signal);
    });
  }

  child.on("error", (error) => {
    cleanup();
    console.error(`Failed to start Tauri CLI: ${error.message}`);
    process.exitCode = 1;
  });

  child.on("close", (code, signal) => {
    cleanup();
    if (signal === "SIGINT") interrupted = 130;
    if (signal === "SIGTERM") interrupted = 143;
    process.exitCode = interrupted || (code ?? 1);
  });
}

main().catch((error) => {
  cleanup();
  console.error(`[dev] ${error.message}`);
  process.exitCode = 1;
});
