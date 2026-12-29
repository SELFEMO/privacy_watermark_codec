// 先校验插件脚本原件并给工作副本打补丁，再按目标架构缓存 AppImage 发布工具。
// Verify original plugin scripts and patch their working copies before caching AppImage release tools for the target architecture.
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { appImageTargetPlatform } from "./desktop-workflow.mjs";
import { ensureAppImageRawHelperScripts, ensureAppImageReleaseTools } from "./appimage-tools.mjs";

if (process.platform !== "linux") throw new Error("AppImage helper prefetch requires a Linux host.");

const projectRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");

// 预取脚本按显式 target 优先推导平台，避免在 x64 宿主机上为 arm64 包缓存错架构 helper。
// The prefetch script prioritizes the explicit target when deriving the platform so an x64 host does not cache wrong-architecture helpers for arm64 packages.
const targetPlatform = appImageTargetPlatform(process.argv.slice(2));

// 交叉准备 AppImage 时 helper 必须按目标架构缓存，否则 arm64 构建会复用宿主 x64 的 linuxdeploy 资源。
// When preparing AppImage helpers for cross-target builds, the cache must follow the target architecture or arm64 builds can reuse host x64 linuxdeploy resources.
await ensureAppImageRawHelperScripts({ projectRoot });
await ensureAppImageReleaseTools({ projectRoot, targetPlatform });
console.log(`AppImage helper target platform: ${targetPlatform}`);
console.log("AppImage raw helper scripts are cached under target/.tauri.");
console.log("AppImage release helper tools are cached under target/.tauri/pwc-appimage-tools.");
