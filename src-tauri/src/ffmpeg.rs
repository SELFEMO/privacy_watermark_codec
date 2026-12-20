use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(any(test, all(target_os = "linux", not(dev))))]
use std::io::Write;
#[cfg(all(target_os = "linux", not(dev)))]
use std::io::{BufReader, BufWriter};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};
use tauri::AppHandle;
#[cfg(not(dev))]
use tauri::Manager;

#[cfg(all(target_os = "linux", not(dev)))]
use crate::storage;

#[derive(Debug, Clone)]
pub struct FfmpegTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegRuntimeInfo {
    pub platform: String,
    pub version: String,
    pub source: String,
    pub build_license: String,
    pub build_configure: String,
    pub utc_compile_date: Option<String>,
    pub ffmpeg: Option<FfmpegBinaryInfo>,
    pub ffprobe: Option<FfmpegBinaryInfo>,
    pub extra_binaries: Vec<FfmpegBinaryInfo>,
    pub license_text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FfmpegBinaryInfo {
    pub name: String,
    pub path: String,
    pub expected_sha256: String,
    pub actual_sha256: String,
    pub hash_ok: bool,
    pub version_line: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FfmpegManifest {
    version: Option<String>,
    source: Option<String>,
    build_license: Option<String>,
    build_configure: Option<String>,
    utc_compile_date: Option<String>,
    platforms: HashMap<String, PlatformManifest>,
}

#[derive(Debug, Clone, Deserialize)]
struct PlatformManifest {
    ffmpeg: BinaryManifest,
    ffprobe: BinaryManifest,
    ffplay: Option<BinaryManifest>,
}

#[derive(Debug, Clone, Deserialize)]
struct BinaryManifest {
    file: String,
    sha256: String,
}

#[cfg(any(test, all(target_os = "linux", not(dev))))]
const ENCODED_FFMPEG_MAGIC: &[u8] = b"PWC_FFMPEG_XOR_V1\n";
#[cfg(any(test, all(target_os = "linux", not(dev))))]
const ENCODED_FFMPEG_XOR_KEY: u8 = 0xA5;
#[cfg(all(target_os = "linux", not(dev)))]
const FFMPEG_CACHE_DIR_NAME: &str = "ffmpeg-cache";

#[cfg(dev)]
fn ffmpeg_root(_app: &AppHandle) -> Result<PathBuf, String> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/ffmpeg"))
}

#[cfg(not(dev))]
fn ffmpeg_root(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .resource_dir()
        .map(|dir| dir.join("vendor/ffmpeg"))
        .map_err(|error| format!("无法确定 FFmpeg 应用资源目录：{error}"))
}

pub fn bundled_tools(app: &AppHandle) -> Result<FfmpegTools, String> {
    let root = ffmpeg_root(app)?;
    let manifest = load_manifest(&root)?;
    let (platform, platform_entry) = resolve_platform_entry(&manifest)?;

    let ffmpeg = verified_binary_path(&root, platform, "ffmpeg", &platform_entry.ffmpeg)?;
    let ffprobe = verified_binary_path(&root, platform, "ffprobe", &platform_entry.ffprobe)?;
    Ok(FfmpegTools { ffmpeg, ffprobe })
}

#[tauri::command]
pub async fn get_ffmpeg_info(app: AppHandle) -> Result<FfmpegRuntimeInfo, String> {
    tauri::async_runtime::spawn_blocking(move || get_ffmpeg_info_blocking(app))
        .await
        .map_err(|error| format!("后台任务异常终止：{error}"))?
}

fn get_ffmpeg_info_blocking(app: AppHandle) -> Result<FfmpegRuntimeInfo, String> {
    let root = ffmpeg_root(&app)?;
    let manifest = load_manifest(&root)?;
    let (platform, platform_entry) = resolve_platform_entry(&manifest)?;

    let ffmpeg = binary_info(&root, platform, "ffmpeg", &platform_entry.ffmpeg)?;
    let ffprobe = binary_info(&root, platform, "ffprobe", &platform_entry.ffprobe)?;
    let mut extra_binaries = Vec::new();
    if let Some(ffplay) = &platform_entry.ffplay {
        extra_binaries.push(binary_info(&root, platform, "ffplay", ffplay)?);
    }

    let license_text = if ffmpeg.error.is_none() && ffmpeg.hash_ok {
        command_text(Path::new(&ffmpeg.path), "-L").ok()
    } else {
        None
    };
    let license_text = license_text
        .filter(|text| !text.is_empty())
        .or_else(|| read_resource_text(&root.join("LICENSE.txt")).ok())
        .unwrap_or_else(|| {
            "未找到 FFmpeg 许可证文本。请保留发行包附带的 LICENSE/COPYING 文件。".into()
        });

    Ok(FfmpegRuntimeInfo {
        platform: platform.to_owned(),
        version: manifest.version.unwrap_or_else(|| "unknown".into()),
        source: manifest.source.unwrap_or_else(|| "unknown".into()),
        build_license: manifest.build_license.unwrap_or_else(|| "unknown".into()),
        build_configure: manifest.build_configure.unwrap_or_else(|| "unknown".into()),
        utc_compile_date: manifest.utc_compile_date,
        ffmpeg: Some(ffmpeg),
        ffprobe: Some(ffprobe),
        extra_binaries,
        license_text,
    })
}

fn load_manifest(root: &Path) -> Result<FfmpegManifest, String> {
    let text = read_resource_text(&root.join("manifest.json"))?;
    serde_json::from_str(&text).map_err(|error| format!("FFmpeg manifest.json 格式错误：{error}"))
}

fn read_resource_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path)
        .map_err(|error| format!("无法读取资源文件 {}：{error}", path.display()))
}

fn verified_binary_path(
    root: &Path,
    platform: &str,
    name: &str,
    manifest: &BinaryManifest,
) -> Result<PathBuf, String> {
    let path = resolve_binary_path(root, platform, name, manifest)?;
    ensure_binary_executable(&path)?;
    let actual = sha256_file(&path)?;

    match validate_expected_hash(name, &manifest.sha256) {
        Ok(()) => {
            let expected = manifest.sha256.to_lowercase();
            // 运行视频处理前强制校验哈希，是为了避免安装目录中的 FFmpeg 被替换后继续接触用户隐私媒体。
            // Hash verification is mandatory before video processing so a replaced FFmpeg cannot silently access private media.
            if actual != expected {
                return Err(format!(
                    "{name} 哈希校验失败：期望 {expected}，实际 {actual}。请重新运行 npm run ffmpeg:manifest 后再打包。"
                ));
            }
        }
        Err(error) => {
            if cfg!(dev) {
                tracing::warn!(binary = name, %actual, %error, "FFmpeg manifest 未写入期望哈希，开发态临时使用实际哈希");
            } else {
                return Err(error);
            }
        }
    }

    Ok(path)
}

fn binary_info(
    root: &Path,
    platform: &str,
    name: &str,
    manifest: &BinaryManifest,
) -> Result<FfmpegBinaryInfo, String> {
    let path = resolve_binary_path(root, platform, name, manifest)?;
    let executable_result = ensure_binary_executable(&path);
    let actual_result = sha256_file(&path);
    let actual = actual_result.clone().unwrap_or_default();
    let expected_result = validate_expected_hash(name, &manifest.sha256);
    let expected = if cfg!(dev) && expected_result.is_err() {
        actual.clone()
    } else {
        manifest.sha256.to_lowercase()
    };
    let hash_ok = actual_result.is_ok() && !actual.is_empty() && actual == expected;
    let version_line = if executable_result.is_ok() && hash_ok {
        command_text(&path, "-version")
            .unwrap_or_default()
            .lines()
            .next()
            .unwrap_or("")
            .to_owned()
    } else {
        String::new()
    };
    let error = if executable_result.is_err() {
        executable_result.err()
    } else if actual_result.is_err() {
        actual_result.err()
    } else if cfg!(dev) {
        None
    } else {
        expected_result.err()
    };

    Ok(FfmpegBinaryInfo {
        name: name.to_owned(),
        path: path.display().to_string(),
        expected_sha256: expected,
        actual_sha256: actual,
        hash_ok,
        version_line,
        error,
    })
}

fn validate_expected_hash(name: &str, value: &str) -> Result<(), String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains("填写") || trimmed.contains("REPLACE") {
        return Err(format!(
            "{name} 的 SHA-256 未生成。请把 FFmpeg 二进制放入 src-tauri/vendor/ffmpeg 后执行 npm run ffmpeg:manifest。"
        ));
    }
    if trimmed.len() != 64 || !trimmed.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(format!("{name} 的 SHA-256 格式不正确：{trimmed}"));
    }
    Ok(())
}

fn resolve_binary_path(
    root: &Path,
    platform: &str,
    name: &str,
    manifest: &BinaryManifest,
) -> Result<PathBuf, String> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if manifest.file != file {
        return Err(format!(
            "FFmpeg 清单中 {platform}/{name} 的文件名应为 {file}"
        ));
    }
    let path = root.join(platform).join(file);
    if path.is_file() {
        return Ok(path);
    }

    #[cfg(all(target_os = "linux", not(dev)))]
    {
        let encoded_path = path.with_extension("pwcbin");
        if encoded_path.is_file() {
            return materialize_encoded_binary(platform, manifest, &encoded_path);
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

#[cfg(all(target_os = "linux", not(dev)))]
fn materialize_encoded_binary(
    platform: &str,
    manifest: &BinaryManifest,
    encoded_path: &Path,
) -> Result<PathBuf, String> {
    let output_dir = storage::storage_root()
        .map_err(|error| format!("无法确定 FFmpeg 缓存目录：{error}"))?
        .join(FFMPEG_CACHE_DIR_NAME)
        .join(platform);
    fs::create_dir_all(&output_dir)
        .map_err(|error| format!("无法创建 FFmpeg 缓存目录 {}：{error}", output_dir.display()))?;
    let output_path = output_dir.join(&manifest.file);

    if output_path.is_file() {
        if let (Ok(()), Ok(actual)) = (
            validate_expected_hash(&manifest.file, &manifest.sha256),
            sha256_file(&output_path),
        ) {
            if actual == manifest.sha256.to_lowercase() {
                ensure_binary_executable(&output_path)?;
                return Ok(output_path);
            }
        }
    }

    let encoded = fs::File::open(encoded_path).map_err(|error| {
        format!(
            "无法读取 AppImage FFmpeg 编码资源 {}：{error}",
            encoded_path.display()
        )
    })?;
    let temporary_path = output_dir.join(format!("{}.tmp-{}", manifest.file, std::process::id()));
    let output = fs::File::create(&temporary_path).map_err(|error| {
        format!(
            "无法创建 FFmpeg 临时文件 {}：{error}",
            temporary_path.display()
        )
    })?;
    let decoded = restore_encoded_bytes(BufReader::new(encoded), BufWriter::new(output));
    if let Err(error) = decoded {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!(
            "无法还原 FFmpeg 资源 {}：{error}",
            encoded_path.display()
        ));
    }
    ensure_binary_executable(&temporary_path)?;

    // AppImage 打包时把 FFmpeg 资源编码为非 ELF 文件，是为了阻止 linuxdeploy 对大型预编译 FFmpeg 反复 patchelf 导致失败；运行时再还原到用户可写缓存。
    // FFmpeg resources are encoded as non-ELF files for AppImage packaging to stop linuxdeploy from repeatedly patching large prebuilt FFmpeg binaries; they are restored into a writable user cache at runtime.
    if output_path.exists() {
        let _ = fs::remove_file(&output_path);
    }
    if let Err(rename_error) = fs::rename(&temporary_path, &output_path) {
        fs::copy(&temporary_path, &output_path).map_err(|copy_error| {
            format!(
                "无法写入 FFmpeg 缓存文件 {}：rename 失败：{}；copy 失败：{}",
                output_path.display(),
                rename_error,
                copy_error
            )
        })?;
        let _ = fs::remove_file(&temporary_path);
    }
    ensure_binary_executable(&output_path)?;
    Ok(output_path)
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

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path)
        .map_err(|error| format!("无法打开文件 {}：{error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];

    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("读取文件失败 {}：{error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }

    Ok(format!("{:x}", hasher.finalize()))
}

fn command_text(path: &Path, arg: &str) -> Result<String, String> {
    ensure_binary_executable(path)?;
    let output = hidden_command(path)
        .arg(arg)
        .output()
        .map_err(|error| format!("无法执行 {}：{error}", path.display()))?;

    let mut text = String::new();
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(text.trim().to_owned())
}

#[cfg(unix)]
fn ensure_binary_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    let metadata = fs::metadata(path)
        .map_err(|error| format!("无法读取 FFmpeg 文件权限 {}：{error}", path.display()))?;
    let mode = metadata.permissions().mode();
    if mode & 0o755 == 0o755 {
        return Ok(());
    }

    let mut permissions = metadata.permissions();
    permissions.set_mode(mode | 0o755);
    // macOS/Linux 运行前再次修复可执行位，是为了防止 Git LFS、压缩包或资源复制过程把 FFmpeg 变成普通文件。
    // The executable bit is fixed again at runtime on macOS/Linux because Git LFS, archives, or resource copying may turn FFmpeg into a regular non-executable file.
    fs::set_permissions(path, permissions)
        .map_err(|error| format!("无法设置 FFmpeg 可执行权限 {}：{error}", path.display()))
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

fn platform_key_candidates() -> Result<Vec<&'static str>, String> {
    let primary = primary_platform_key()?;
    let candidates = match primary {
        // x64 是项目标准目录名，amd64 仅作为兼容别名保留，避免旧仓库或 Linux 发行版命名习惯导致找不到 FFmpeg。
        // x64 is the project-standard directory name; amd64 remains a compatibility alias so older repositories or Linux distribution naming do not break FFmpeg lookup.
        "macos_x64" => vec!["macos_x64", "macos_amd64"],
        "macos_amd64" => vec!["macos_x64", "macos_amd64"],
        "linux_x64" => vec!["linux_x64", "linux_amd64"],
        "linux_amd64" => vec!["linux_x64", "linux_amd64"],
        other => vec![other],
    };
    Ok(candidates)
}

fn resolve_platform_entry<'a>(
    manifest: &'a FfmpegManifest,
) -> Result<(&'static str, &'a PlatformManifest), String> {
    let candidates = platform_key_candidates()?;

    for platform in &candidates {
        if let Some(entry) = manifest.platforms.get(*platform) {
            if !entry.ffmpeg.sha256.trim().is_empty() && !entry.ffprobe.sha256.trim().is_empty() {
                return Ok((*platform, entry));
            }
        }
    }

    for platform in &candidates {
        if let Some(entry) = manifest.platforms.get(*platform) {
            return Ok((*platform, entry));
        }
    }

    Err(format!(
        "当前平台未在 FFmpeg 清单中配置：{}",
        candidates.join(" / ")
    ))
}
