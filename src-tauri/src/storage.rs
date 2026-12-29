use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

/// 便携与用户目录共用的运行数据目录名。
/// Runtime directory name shared by portable and user storage.
const STORAGE_DIR_NAME: &str = "PrivacyWatermarkCodecData";
/// 持久化 WebView 数据与任务临时文件分开保存。
/// Keep persistent WebView data separate from temporary job files.
const WEBVIEW_DIR_NAME: &str = "webview-data";
/// 任务工作区共用父目录，各自管理生命周期。
/// Workspaces share a parent but have separate lifetimes.
const WORK_DIR_NAME: &str = "work";

/// 进程内序号区分并发工作区和写入探针。
/// A process-local sequence distinguishes concurrent workspaces and write probes.
static NEXT_WORK_ID: AtomicU64 = AtomicU64::new(1);

/// 持有临时目录，析构时尝试递归清理。
/// Own a temporary directory and attempt recursive cleanup on drop.
#[derive(Debug)]
pub struct AppWorkDir {
    path: PathBuf,
}

impl AppWorkDir {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for AppWorkDir {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.path) {
            tracing::warn!(path = %self.path.display(), %error, "清理软件目录内临时工作区失败");
        }
    }
}

/// 缓存首次成功探测的根目录，供全部任务共用。
/// Cache the first successful storage root for all tasks.
pub fn storage_root() -> io::Result<PathBuf> {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    if let Some(root) = ROOT.get() {
        return Ok(root.clone());
    }
    let root = probe_storage_root()?;
    Ok(ROOT.get_or_init(|| root).clone())
}

// 优先使用程序旁的便携目录，macOS 应用包直接使用用户目录以免修改包内容。
// Prefer portable storage beside the executable. On macOS, keep writes outside the app bundle by using user storage.
fn probe_storage_root() -> io::Result<PathBuf> {
    let exe_dir = executable_directory()?;
    #[cfg(target_os = "macos")]
    if exe_dir.ends_with("Contents/MacOS")
        && exe_dir.ancestors().nth(2).and_then(Path::extension).is_some_and(|ext| ext == "app")
    {
        let root = user_data_storage_root()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "无法确定用户数据目录"))?;
        ensure_writable_directory(&root)?;
        return Ok(root);
    }
    let portable_storage = exe_dir.join(STORAGE_DIR_NAME);
    match ensure_writable_directory(&portable_storage) {
        Ok(()) => Ok(portable_storage),
        Err(portable_error) => fallback_storage_root(&portable_storage, portable_error),
    }
}

// 便携和用户目录均不可写时保留两处失败原因。
// Report both failures when neither portable nor user storage is writable.
fn fallback_storage_root(portable_storage: &Path, portable_error: io::Error) -> io::Result<PathBuf> {
    let Some(user_storage) = user_data_storage_root() else {
        return Err(io::Error::new(
            portable_error.kind(),
            format!(
                "无法在软件目录创建运行数据目录：{}。请确认安装目录可写，或使用 deb/rpm 安装后从终端运行以查看权限错误。原始错误：{}",
                portable_storage.display(),
                portable_error
            ),
        ));
    };

    match ensure_writable_directory(&user_storage) {
        Ok(()) => {
            // deb/rpm 安装后的可执行文件通常位于系统目录，普通用户无法在旁边写入；只在旁路目录不可写时回退到用户数据目录，才能避免启动阶段闪退。
            // deb/rpm installs usually place the executable in system directories that normal users cannot write beside; falling back only after that failure prevents startup crashes.
            Ok(user_storage)
        }
        Err(user_error) => Err(io::Error::new(
            user_error.kind(),
            format!(
                "无法创建运行数据目录。已尝试软件目录 {} 和用户目录 {}。软件目录错误：{}；用户目录错误：{}",
                portable_storage.display(),
                user_storage.display(),
                portable_error,
                user_error
            ),
        )),
    }
}

// 用进程号与序号区分并发写入探针。
// Distinguish concurrent write probes by process ID and sequence.
fn ensure_writable_directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    let probe = path.join(format!(
        ".write-test-{}-{}",
        std::process::id(),
        NEXT_WORK_ID.fetch_add(1, Ordering::Relaxed)
    ));
    // create_dir_all 在目录已存在但不可写时可能不会暴露问题；写入探针文件能提前发现 deb/rpm 系统目录权限错误。
    // create_dir_all may hide permission problems when the directory already exists; a probe file detects deb/rpm system-directory write failures early.
    fs::write(&probe, b"ok")?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

// 在平台数据根目录下隔离本应用的数据。
// Isolate application data beneath the platform's user data root.
fn user_data_storage_root() -> Option<PathBuf> {
    let base = user_data_base_directory()?;
    Some(base.join("privacy-watermark-codec").join(STORAGE_DIR_NAME))
}

// Linux 仅接受绝对 XDG_DATA_HOME，否则使用 HOME 下的 .local/share。
// Linux accepts only absolute XDG_DATA_HOME paths and otherwise uses .local/share under HOME.
#[cfg(target_os = "linux")]
fn user_data_base_directory() -> Option<PathBuf> {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".local/share"))
        })
}

#[cfg(target_os = "macos")]
fn user_data_base_directory() -> Option<PathBuf> {
    env::var_os("HOME")
        .filter(|value| !value.is_empty())
        // macOS 使用当前用户的 Application Support 目录。
        // Use the current user's Application Support directory on macOS.
        .map(|home| PathBuf::from(home).join("Library/Application Support"))
}

// Windows 优先使用 LOCALAPPDATA，其次为 USERPROFILE 下的 AppData/Local。
// Windows prefers LOCALAPPDATA, then AppData/Local under USERPROFILE.
#[cfg(target_os = "windows")]
fn user_data_base_directory() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("USERPROFILE")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join("AppData/Local"))
        })
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn user_data_base_directory() -> Option<PathBuf> {
    env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// 在窗口创建前准备独立的 WebView 持久化目录。
/// Prepare dedicated persistent WebView storage before window creation.
pub fn webview_data_directory() -> io::Result<PathBuf> {
    let path = storage_root()?.join(WEBVIEW_DIR_NAME);
    fs::create_dir_all(&path)?;
    Ok(path)
}

/// 通过独占创建预留名称，仅在重名时重试。
/// Reserve a directory by exclusive creation and retry only on name collisions.
pub fn create_work_dir(prefix: &str) -> io::Result<AppWorkDir> {
    let root = storage_root()?.join(WORK_DIR_NAME);
    fs::create_dir_all(&root)?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    // 每个视频任务使用独立工作区，避免并发任务互相覆盖帧文件，同时仍能在 Drop 中自动清理。
    // Each video task uses an isolated workspace to prevent frame-file collisions while still being cleaned on Drop.
    loop {
        let id = NEXT_WORK_ID.fetch_add(1, Ordering::Relaxed);
        let path = root.join(format!("{prefix}_{}_{now}_{id}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(AppWorkDir { path }),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}

/// 便携路径以可执行文件所在目录为基准，避免受启动工作目录影响。
/// Resolve portable paths from the executable directory independently of the launch working directory.
fn executable_directory() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    executable
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "无法确定软件所在目录"))
}
