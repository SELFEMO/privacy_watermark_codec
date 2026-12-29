// Windows 使用图形子系统，启动桌面程序时隐藏控制台。
// Use the Windows GUI subsystem to suppress the console at launch.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

// Linux 启动器或 AppImage 可能精简 PATH，缺少 /usr/bin 时补入系统路径供 xdg-open 使用。
// Linux launchers and AppImages may omit /usr/bin from PATH. Restore system paths for xdg-open when needed.
fn main() {
    #[cfg(target_os = "linux")]
    {
        let mut path = std::env::var_os("PATH").unwrap_or_default();
        if !std::env::split_paths(&path).any(|dir| dir == std::path::Path::new("/usr/bin")) {
            if !path.is_empty() {
                path.push(":");
            }
            path.push("/usr/bin:/bin");
            std::env::set_var("PATH", path);
        }
    }
    privacy_watermark_codec_lib::run();
}
