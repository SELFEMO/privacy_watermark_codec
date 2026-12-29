use serde::{Deserialize, Serialize};
use crate::evidence::file_sha256;
#[cfg(any(test, all(target_os = "linux", not(dev))))]
use std::io::{Read, Write};
#[cfg(all(target_os = "linux", not(dev)))]
use std::io::{BufReader, BufWriter};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tauri::AppHandle;
#[cfg(not(dev))]
use tauri::Manager;

#[cfg(all(target_os = "linux", not(dev)))]
use crate::storage;

/// 供处理流水线使用的一对已核验工具路径。
/// A pair of verified tool paths for media processing.
#[derive(Debug, Clone)]
pub struct FfmpegTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

/// 将平台清单、工具探测结果与许可文本汇总为 camelCase 响应。
/// Combine platform metadata, tool probes and license text in a camelCase response.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegRuntimeInfo {
    pub platform: String,
    pub version: String,
    pub source: String,
    pub distribution: Option<FfmpegDistribution>,
    pub build_license: String,
    pub build_configure: String,
    pub utc_compile_date: Option<String>,
    pub ffmpeg: Option<FfmpegBinaryInfo>,
    pub ffprobe: Option<FfmpegBinaryInfo>,
    pub source_bundle: Option<SourceBundle>,
    pub license_text: String,
}

/// 区分原始、预期和实测摘要，保留版本探测错误。
/// Separate original, expected and observed digests and retain version probe errors.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegBinaryInfo {
    pub name: String,
    pub path: String,
    pub original_sha256: Option<String>,
    pub expected_sha256: String,
    pub actual_sha256: String,
    pub hash_ok: bool,
    pub version_line: String,
    pub error: Option<String>,
}

/// 分发记录中的版本和工具表供内部比对，界面接收公开来源与许可字段。
/// Keep version and tool records internal to this object and expose provenance and licensing fields to the UI.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegDistribution {
    provider: String,
    provider_url: String,
    binary_source_verified: bool,
    license: String,
    upstream_source_url: String,
    corresponding_source_url: Option<String>,
    pending: Vec<String>,
    #[serde(skip_serializing)]
    version: String,
    #[serde(skip_serializing)]
    tools: HashMap<String, DistributionTool>,
}

/// 源码归档由文件名与 SHA-256 共同标识。
/// Identify the source archive by file name and SHA-256.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SourceBundle {
    file: String,
    sha256: String,
}

/// 按工具保存原始摘要和可选编译配置。
/// Record each tool's original digest and optional build configuration.
#[derive(Debug, Clone, Deserialize)]
struct DistributionTool {
    sha256: String,
    configure: Option<String>,
}

/// 通用构建信息与按平台索引的工具条目分开读取。
/// Read shared build metadata separately from platform-indexed tool entries.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FfmpegManifest {
    version: Option<String>,
    source: Option<String>,
    build_license: Option<String>,
    build_configure: Option<String>,
    utc_compile_date: Option<String>,
    source_bundle: Option<SourceBundle>,
    platforms: HashMap<String, PlatformManifest>,
}

/// 同一目标必须同时列出转码与探测工具。
/// Each target must declare both the transcoder and the probe.
#[derive(Debug, Clone, Deserialize)]
struct PlatformManifest {
    ffmpeg: BinaryManifest,
    ffprobe: BinaryManifest,
}

/// 运行时核对分发文件摘要，另存的原始摘要用于追溯签名前的文件。
/// Check distributed bytes at runtime and retain any original digest for pre-signing provenance.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BinaryManifest {
    file: String,
    sha256: String,
    original_sha256: Option<String>,
}

#[cfg(any(test, all(target_os = "linux", not(dev))))]
const ENCODED_FFMPEG_MAGIC: &[u8] = b"PWC_FFMPEG_XOR_V1\n";
#[cfg(any(test, all(target_os = "linux", not(dev))))]
const ENCODED_FFMPEG_XOR_KEY: u8 = 0xA5;
#[cfg(all(target_os = "linux", not(dev)))]
const FFMPEG_CACHE_DIR_NAME: &str = "ffmpeg-cache";

// 开发态直接从 Rust 项目目录读取内置资源。
// Read bundled resources from the Rust project directory during development.
#[cfg(dev)]
fn ffmpeg_root(_app: &AppHandle) -> Result<PathBuf, String> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/ffmpeg"))
}

// 发布态以 Tauri 解析的应用资源目录为根。
// Resolve packaged resources from Tauri's application resource directory.
#[cfg(not(dev))]
fn ffmpeg_root(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .resource_dir()
        .map(|dir| dir.join("vendor/ffmpeg"))
        .map_err(|error| format!("无法确定 FFmpeg 应用资源目录：{error}"))
}

/// 两个工具均通过摘要校验后才交给视频任务。
/// Hand tools to video jobs only after both binaries pass digest checks.
pub fn bundled_tools(app: &AppHandle) -> Result<FfmpegTools, String> {
    let root = ffmpeg_root(app)?;
    let manifest = load_manifest(&root)?;
    let (platform, platform_entry) = resolve_platform_entry(&manifest)?;

    let ffmpeg = verified_binary_path(&root, platform, "ffmpeg", &platform_entry.ffmpeg)?;
    let ffprobe = verified_binary_path(&root, platform, "ffprobe", &platform_entry.ffprobe)?;
    Ok(FfmpegTools { ffmpeg, ffprobe })
}

/// 将文件摘要和版本探测移出 IPC 分发线程。
/// Run file hashing and version probes off the IPC dispatch thread.
#[tauri::command]
pub async fn get_ffmpeg_info(app: AppHandle) -> Result<FfmpegRuntimeInfo, String> {
    tauri::async_runtime::spawn_blocking(move || get_ffmpeg_info_blocking(app))
        .await
        .map_err(|error| format!("后台任务异常终止：{error}"))?
}

// 两个工具均匹配分发记录才附带源码归档信息，否则可向已核验的 FFmpeg 查询许可。
// Attach source archive details only when both tools match distribution records. Otherwise a verified FFmpeg can supply license text.
fn get_ffmpeg_info_blocking(app: AppHandle) -> Result<FfmpegRuntimeInfo, String> {
    let root = ffmpeg_root(&app)?;
    let manifest = load_manifest(&root)?;
    let (platform, platform_entry) = resolve_platform_entry(&manifest)?;

    let ffmpeg = binary_info(&root, platform, "ffmpeg", &platform_entry.ffmpeg)?;
    let ffprobe = binary_info(&root, platform, "ffprobe", &platform_entry.ffprobe)?;

    let record_path = root.join("distribution").join(format!("{platform}.json"));
    let distribution = match fs::read_to_string(&record_path) {
        Ok(text) => {
            let record: FfmpegDistribution = serde_json::from_str(&text)
                .map_err(|error| format!("FFmpeg distribution metadata: {error}"))?;
            let matches = [&ffmpeg, &ffprobe].into_iter().all(|binary| {
                let original = binary.original_sha256.as_ref().unwrap_or(&binary.actual_sha256);
                binary.hash_ok && record.tools.get(&binary.name)
                    .is_some_and(|tool| tool.sha256.trim().eq_ignore_ascii_case(original.trim()))
            });
            matches.then_some(record)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("无法读取资源文件 {}：{error}", record_path.display())),
    };
    let license_text = if distribution.is_some() {
        format!(
            "{}\n{}",
            read_resource_text(&root.join("LICENSE.txt"))?,
            read_resource_text(&root.join("licenses/GPL-3.0.txt"))?
        )
    } else if ffmpeg.error.is_none() && ffmpeg.hash_ok {
        command_text(Path::new(&ffmpeg.path), "-L")?
    } else {
        String::new()
    };

    Ok(FfmpegRuntimeInfo {
        platform: platform.to_owned(),
        version: distribution.as_ref().map(|d| d.version.clone())
            .or(manifest.version).unwrap_or_else(|| "unknown".into()),
        source: manifest.source.unwrap_or_else(|| "unknown".into()),
        build_license: distribution.as_ref().map(|d| d.license.clone())
            .or(manifest.build_license).unwrap_or_else(|| "unknown".into()),
        build_configure: distribution.as_ref().and_then(|d| d.tools.get("ffmpeg").and_then(|tool| tool.configure.clone()))
            .or(manifest.build_configure).unwrap_or_else(|| "unknown".into()),
        source_bundle: manifest.source_bundle.filter(|_| distribution.is_some()),
        distribution,
        utc_compile_date: manifest.utc_compile_date,
        ffmpeg: Some(ffmpeg),
        ffprobe: Some(ffprobe),
        license_text,
    })
}

// 外置清单可检测传输损坏和单个工具被替换。同目录写入者同时替换清单与工具超出此校验的保护范围。
// The external manifest detects transfer damage and single-tool replacement. A writer who replaces both files in this directory is outside this check's scope.
fn load_manifest(root: &Path) -> Result<FfmpegManifest, String> {
    let text = read_resource_text(&root.join("manifest.json"))?;
    serde_json::from_str(&text).map_err(|error| format!("FFmpeg manifest.json 格式错误：{error}"))
}

fn read_resource_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path)
        .map_err(|error| format!("无法读取资源文件 {}：{error}", path.display()))
}

// 先校验 SHA-256，再处理可执行权限并返回路径。
// Verify SHA-256 before adjusting execute permissions and returning the path.
fn verified_binary_path(
    root: &Path,
    platform: &str,
    name: &str,
    manifest: &BinaryManifest,
) -> Result<PathBuf, String> {
    let ResolvedBinary { path, hash_error, .. } = resolve_binary_path(root, platform, name, manifest)?;
    if let Some(error) = hash_error {
        return Err(error);
    }
    ensure_binary_executable(&path)?;
    Ok(path)
}

// 摘要不匹配时记录错误并跳过赋权和版本探测。
// Record digest mismatches and skip permission changes and version probes.
fn binary_info(
    root: &Path,
    platform: &str,
    name: &str,
    manifest: &BinaryManifest,
) -> Result<FfmpegBinaryInfo, String> {
    let ResolvedBinary { path, expected, actual, hash_error } = resolve_binary_path(root, platform, name, manifest)?;
    let hash_ok = hash_error.is_none();
    let mut error = hash_error;
    let mut version_line = String::new();
    if error.is_none() {
        match ensure_binary_executable(&path).and_then(|()| command_text(&path, "-version")) {
            Ok(text) => version_line = text.lines().next().unwrap_or_default().to_owned(),
            Err(message) => error = Some(message),
        }
    }

    Ok(FfmpegBinaryInfo {
        name: name.to_owned(),
        path: path.display().to_string(),
        original_sha256: manifest.original_sha256.clone(),
        expected_sha256: expected,
        actual_sha256: actual,
        hash_ok,
        version_line,
        error,
    })
}

// 拒绝占位符及非 64 位十六进制摘要。
// Reject placeholders and digests other than 64 hex digits.
fn validate_expected_hash(name: &str, trimmed: &str) -> Result<(), String> {
    if trimmed.is_empty() || trimmed.contains("填写") || trimmed.contains("REPLACE") {
        return Err(format!(
            "{name} 的 SHA-256 未生成。请重新安装应用。"
        ));
    }
    if trimmed.len() != 64 || !trimmed.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(format!("{name} 的 SHA-256 格式不正确：{trimmed}"));
    }
    Ok(())
}

// 缓存校验的实测摘要可直接复用。普通文件的读取错误仍交给诊断界面显示。
// Reuse the measured cache digest and retain read errors for diagnostics on ordinary binaries.
struct ResolvedBinary {
    path: PathBuf,
    expected: String,
    actual: String,
    hash_error: Option<String>,
}

// 固定平台文件名，开发态优先自编译目录，仅 Linux 发布态缺文件时尝试 .pwcbin。
// Require platform file names, prefer self-built tools in development and try .pwcbin only for missing Linux release binaries.
fn resolve_binary_path(
    root: &Path,
    platform: &str,
    name: &str,
    manifest: &BinaryManifest,
) -> Result<ResolvedBinary, String> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if manifest.file != file {
        return Err(format!(
            "FFmpeg 清单中 {platform}/{name} 的文件名应为 {file}"
        ));
    }
    #[cfg(dev)]
    let root = if root.join("self-built").join(platform).is_dir() {
        root.join("self-built")
    } else {
        root.to_owned()
    };
    let path = root.join(platform).join(file);
    let expected = manifest.sha256.trim();
    let validation = validate_expected_hash(name, expected);
    let expected = expected.to_ascii_lowercase();
    if path.is_file() {
        let (actual, mut hash_error) = match file_sha256(&path) {
            Ok(actual) => (actual, validation.err()),
            Err(error) => (String::new(), Some(format!("无法读取 {}：{error}", path.display()))),
        };
        if hash_error.is_none() && actual != expected {
            hash_error = Some(format!("{name} 哈希校验失败：期望 {expected}，实际 {actual}。请重新安装应用。"));
        }
        return Ok(ResolvedBinary { path, expected, actual, hash_error });
    }

    #[cfg(all(target_os = "linux", not(dev)))]
    {
        let encoded_path = path.with_extension("pwcbin");
        if encoded_path.is_file() {
            validation?;
            return materialize_encoded_binary(platform, &manifest.file, &encoded_path, expected);
        }
        Err(format!(
            "未找到 FFmpeg 二进制 {} 或 AppImage 编码资源 {}",
            path.display(),
            encoded_path.display()
        ))
    }
    #[cfg(any(not(target_os = "linux"), dev))]
    {
        Err(format!("未找到 FFmpeg 二进制 {}", path.display()))
    }
}

// 缓存摘要匹配时直接复用，否则独占创建同目录临时文件，校验后原子重命名。
// Reuse a matching cache entry or exclusively stage a sibling file, verify it and rename it atomically.
#[cfg(all(target_os = "linux", not(dev)))]
fn materialize_encoded_binary(
    platform: &str,
    file: &str,
    encoded_path: &Path,
    expected: String,
) -> Result<ResolvedBinary, String> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);

    let output_dir = storage::storage_root()
        .map_err(|error| format!("无法确定 FFmpeg 缓存目录：{error}"))?
        .join(FFMPEG_CACHE_DIR_NAME)
        .join(platform);
    fs::create_dir_all(&output_dir)
        .map_err(|error| format!("无法创建 FFmpeg 缓存目录 {}：{error}", output_dir.display()))?;
    let output_path = output_dir.join(file);

    if output_path.is_file() {
        if let Some(actual) = file_sha256(&output_path).ok().filter(|hash| hash == &expected) {
            return Ok(ResolvedBinary { path: output_path, expected, actual, hash_error: None });
        }
    }

    let encoded = fs::File::open(encoded_path).map_err(|error| {
        format!(
            "无法读取 AppImage FFmpeg 编码资源 {}：{error}",
            encoded_path.display()
        )
    })?;
    let temporary_path = output_dir.join(format!(
        "{}.tmp-{}-{}",
        file,
        std::process::id(),
        NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed)
    ));
    let output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(&temporary_path)
        .map_err(|error| format!("无法创建 FFmpeg 临时文件 {}：{error}", temporary_path.display()))?;

    // AppImage 打包时把 FFmpeg 资源编码为非 ELF 文件，是为了阻止 linuxdeploy 对大型预编译 FFmpeg 反复 patchelf 导致失败；运行时再还原到用户可写缓存。
    // FFmpeg resources are encoded as non-ELF files for AppImage packaging to stop linuxdeploy from repeatedly patching large prebuilt FFmpeg binaries; they are restored into a writable user cache at runtime.
    let result = restore_encoded_bytes(BufReader::new(encoded), BufWriter::new(output))
        .map_err(|error| format!("无法还原 FFmpeg 资源 {}：{error}", encoded_path.display()))
        .and_then(|()| {
            let actual = file_sha256(&temporary_path).map_err(|error| error.to_string())?;
            if actual != expected {
                return Err(format!(
                    "{file} 哈希校验失败：期望 {expected}，实际 {actual}。请重新安装应用。"
                ));
            }
            fs::rename(&temporary_path, &output_path)
                .map_err(|error| format!("无法写入 FFmpeg 缓存文件 {}：{error}", output_path.display()))?;
            Ok(actual)
        });
    if result.is_err() {
        let _ = fs::remove_file(&temporary_path);
    }
    result.map(|actual| ResolvedBinary { path: output_path, expected, actual, hash_error: None })
}

#[cfg(any(test, all(target_os = "linux", not(dev))))]
fn restore_encoded_bytes(mut input: impl Read, mut output: impl Write) -> std::io::Result<()> {
    let mut magic = vec![0_u8; ENCODED_FFMPEG_MAGIC.len()];
    input.read_exact(&mut magic)?;
    if magic != ENCODED_FFMPEG_MAGIC {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "FFmpeg 编码资源格式不正确",
        ));
    }
    let mut buffer = [0_u8; 64 * 1024];
    // 分块异或保持现有资源格式，同时避免整文件驻留内存和逐字节系统调用拖慢首次启动。
    // Chunked XOR preserves the existing resource format while avoiding whole-file memory use and per-byte system calls during first launch.
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        for byte in &mut buffer[..count] {
            *byte ^= ENCODED_FFMPEG_XOR_KEY;
        }
        output.write_all(&buffer[..count])?;
    }
    output.flush()
}

#[cfg(test)]
mod encoded_resource_tests {
    use super::*;

    #[test]
    fn restores_multiple_chunks_and_rejects_invalid_header() {
        let original: Vec<u8> = (0..150_003).map(|index| (index % 251) as u8).collect();
        let mut encoded = ENCODED_FFMPEG_MAGIC.to_vec();
        encoded.extend(original.iter().map(|byte| byte ^ ENCODED_FFMPEG_XOR_KEY));
        let mut restored = Vec::new();
        restore_encoded_bytes(encoded.as_slice(), &mut restored).unwrap();
        assert_eq!(restored, original);
        assert!(restore_encoded_bytes(&b"invalid"[..], Vec::new()).is_err());
    }
}

// 探测成功后依次合并标准输出和错误输出，兼容工具在任一通道打印说明。
// After a successful probe, concatenate stdout and stderr because tools may print information on either stream.
fn command_text(path: &Path, arg: &str) -> Result<String, String> {
    let output = hidden_command(path)
        .arg(arg)
        .output()
        .map_err(|error| format!("无法执行 {}：{error}", path.display()))?;

    if !output.status.success() {
        return Err(format!("{} {arg} 执行失败：{}", path.display(), output.status));
    }
    let mut text = String::new();
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(text.trim().to_owned())
}

#[cfg(unix)]
fn ensure_binary_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("无法读取 FFmpeg 文件权限 {}：{error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("FFmpeg 工具必须是常规文件：{}", path.display()));
    }
    let mode = metadata.permissions().mode();
    // 补齐所有者执行位。无权修改时仅接受具有其他用户执行位的资源。
    // Restore owner execution. If chmod is denied, require the execute bit for others.
    if mode & 0o100 != 0 {
        return Ok(());
    }

    let mut permissions = metadata.permissions();
    permissions.set_mode(mode | 0o100);
    // 摘要通过后统一修复资源复制时可能丢失的执行位，视频任务直接使用核验过的路径。
    // Restore execute permissions lost during copying after digest verification. Video tasks use the checked path directly.
    match fs::set_permissions(path, permissions) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied && mode & 0o001 != 0 => Ok(()),
        Err(error) => Err(format!("无法设置 FFmpeg 可执行权限 {}：{error}", path.display())),
    }
}

#[cfg(not(unix))]
fn ensure_binary_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "windows")]
fn hidden_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    // 后台探测 FFmpeg 时不创建控制台窗口，避免用户在图形界面操作时看到命令行一闪而过。
    // FFmpeg probing is started without a console window so GUI users do not see a flashing command prompt.
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

#[cfg(not(target_os = "windows"))]
fn hidden_command(program: &Path) -> Command {
    // 非 Windows 平台没有 creation_flags，直接返回 Command 可以避免 macOS/Linux 构建产生无意义的 mut warning。
    // Non-Windows platforms do not use creation_flags, so returning Command directly avoids a meaningless mut warning on macOS/Linux builds.
    Command::new(program)
}

// 将编译目标系统和架构映射到清单中的平台键。
// Map the compile-time OS and architecture to a manifest platform key.
fn primary_platform_key() -> Result<&'static str, String> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Ok("windows_x64")
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        Ok("windows_arm64")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Ok("macos_x64")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Ok("macos_arm64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok("linux_x64")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Ok("linux_arm64")
    } else {
        Err("当前平台暂未配置内置 FFmpeg".into())
    }
}

// 要求当前目标精确匹配，缺项时终止工具解析。
// Require an exact target entry and fail tool resolution if it is missing.
fn resolve_platform_entry(
    manifest: &FfmpegManifest,
) -> Result<(&'static str, &PlatformManifest), String> {
    let platform = primary_platform_key()?;
    let entry = manifest.platforms.get(platform)
        .ok_or_else(|| format!("当前平台未在 FFmpeg 清单中配置：{platform}"))?;
    Ok((platform, entry))
}
