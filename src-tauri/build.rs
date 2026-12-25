use std::{env, fs, io, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=vendor/ffmpeg");
    println!("cargo:rerun-if-changed=icons/128x128.rgba");
    println!("cargo:rerun-if-changed=icons/icon.ico");

    mirror_ffmpeg_vendor_to_target().expect("Failed to mirror bundled FFmpeg resources");
    tauri_build::build()
}

fn mirror_ffmpeg_vendor_to_target() -> io::Result<()> {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let profile_dir = out_dir.ancestors().nth(3).unwrap();
    let destination = profile_dir.join("vendor/ffmpeg");
    if destination.exists() {
        fs::remove_dir_all(&destination)?;
    }

    // 正式包由 Tauri 按目标清单复制资源，避免原始 ELF 和 AppImage 编码文件同时出现。
    // Release builds use Tauri's resource map so raw ELF and encoded AppImage files never mix.
    if !tauri_build::is_dev() {
        return Ok(());
    }

    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => panic!("Unsupported FFmpeg target architecture: {other}"),
    };
    let platform = format!("{os}_{arch}");
    let source = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("vendor/ffmpeg");
    fs::create_dir_all(destination.join("distribution"))?;
    fs::create_dir_all(destination.join("licenses"))?;
    fs::create_dir_all(destination.join(&platform))?;
    for file in [
        "manifest.json", "LICENSE.txt", "README.md", "VERSION.txt",
        "distribution/dependencies.json", &format!("distribution/{platform}.json"),
        "licenses/GPL-3.0.txt",
    ] {
        fs::copy(source.join(file), destination.join(file))?;
    }
    let mut runtime = source.join("self-built").join(&platform);
    if runtime.is_dir() {
        fs::copy(runtime.join("build-info.txt"), destination.join("distribution/build-info.txt"))?;
    } else {
        runtime = source.join(&platform);
    }
    let suffix = if os == "windows" { ".exe" } else { "" };
    for tool in ["ffmpeg", "ffprobe"] {
        let file = format!("{tool}{suffix}");
        fs::copy(runtime.join(&file), destination.join(&platform).join(file))?;
    }
    Ok(())
}
