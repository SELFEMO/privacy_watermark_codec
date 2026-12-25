#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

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
