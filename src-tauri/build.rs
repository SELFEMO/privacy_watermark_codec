use std::{env, path::PathBuf};

// 先向 Cargo 登记图标、清单、许可及目标工具的变更，再交给 Tauri 构建。
// Register icon, manifest, license and target tool changes with Cargo before running the Tauri build.
fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => panic!("Unsupported FFmpeg target architecture: {other}"),
    };
    let platform = format!("{os}_{arch}");
    let source = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("vendor/ffmpeg");
    for file in ["manifest.json", "LICENSE.txt", "licenses/GPL-3.0.txt"] {
        println!("cargo:rerun-if-changed=vendor/ffmpeg/{file}");
    }
    let distribution = source.join(format!("distribution/{platform}.json"));
    if distribution.is_file() {
        println!("cargo:rerun-if-changed={}", distribution.display());
    }
    // 这里只跟踪源文件。开发构建优先选用自编译目录，发布构建跟踪平台目录。
    // Track source files in place. Development prefers self-built tools and release builds track the platform directory.
    let mut runtime = source.join("self-built").join(&platform);
    if !tauri_build::is_dev() || !runtime.is_dir() {
        runtime = source.join(&platform);
    }
    let suffix = if os == "windows" { ".exe" } else { "" };
    for tool in ["ffmpeg", "ffprobe"] {
        let file = runtime.join(format!("{tool}{suffix}"));
        if file.is_file() {
            println!("cargo:rerun-if-changed={}", file.display());
        }
    }
    tauri_build::build()
}
