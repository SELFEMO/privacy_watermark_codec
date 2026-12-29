mod cancellation;
mod commands;
mod drop_paths;
mod evidence;
mod ffmpeg;
mod launch;
mod media;
mod models;
mod progress;
mod release;
mod storage;
mod video;

use std::sync::Mutex;
#[cfg(target_os = "macos")]
use tauri::Emitter;
use tauri::Manager;
use tracing_subscriber::EnvFilter;

// 仅在存在 WAYLAND_DISPLAY 且用户未指定 GDK_BACKEND 时选择显示后端。
// Select a backend only when WAYLAND_DISPLAY is present and GDK_BACKEND is unset.
#[cfg(target_os = "linux")]
fn prefer_native_linux_display_backend() {
    let has_wayland_display = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let has_explicit_backend = std::env::var_os("GDK_BACKEND").is_some();

    if has_wayland_display && !has_explicit_backend {
        // GNOME/KDE 分数缩放下，GTK 走 XWayland 时常会被合成器按位图放大；优先使用原生 Wayland 可以减少整窗低分辨率拉伸。
        // Under GNOME/KDE fractional scaling, GTK through XWayland is often bitmap-scaled by the compositor; preferring native Wayland reduces whole-window low-resolution stretching.
        std::env::set_var("GDK_BACKEND", "wayland,x11");
    }
}

#[cfg(not(target_os = "linux"))]
fn prefer_native_linux_display_backend() {}

/// 注册取消标记、输出根目录和启动队列，供同一应用内的命令共享。
/// Register cancellation flags, output roots and the launch queue for commands in this application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "macos")]
    const QUIT_MENU_ID: &str = "pwc-quit";

    prefer_native_linux_display_backend();

    // 日志仅写入启动应用的终端，不向前端发送，从而保持界面简洁且便于开发者排查处理细节。
    // Logs are written only to the launching terminal, not emitted to the frontend, keeping the UI clean while preserving diagnostics.
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("privacy_watermark_codec=info,watermark_core=info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .with_ansi(true)
        .try_init();

    tauri::Builder::default()
        .manage(cancellation::CancellationRegistry::default())
        .manage(commands::OutputRoots::default())
        .manage(Mutex::new(launch::PendingLaunchContexts::default()))
        .plugin(tauri_plugin_dialog::init())
        // 就绪判断和入队与首次取队列共用同一把锁，避免冷启动时丢失后续实例的文件。
        // Share the lock with the initial drain so readiness checks and enqueueing cannot race during startup.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            let context = launch::parse_launch_context_from_strings(args, &cwd);
            let state = app.state::<Mutex<launch::PendingLaunchContexts>>();
            let mut queue = state.lock().unwrap_or_else(|error| error.into_inner());
            let window = app.get_webview_window("main");
            if context.action.is_some() && !context.files.is_empty() {
                queue.pending.push(context);
            }
            if let Some(window) = &window {
                queue.flush_ready(window);
            }
            drop(queue);
            if let Some(window) = window {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            #[cfg(target_os = "macos")]
            {
                use tauri::menu::{MenuItem, MenuItemKind};

                let menu = app.menu().ok_or("缺少 macOS 默认菜单")?;
                let Some(MenuItemKind::Submenu(application)) = menu.items()?.into_iter().next() else {
                    return Err("缺少 macOS 应用菜单".into());
                };
                let Some(MenuItemKind::Predefined(quit)) = application.items()?.pop() else {
                    return Err("缺少 macOS 默认退出菜单项".into());
                };
                // 替换默认退出项，让 Cmd+Q 经 pwc-quit-requested 交给界面检查在途任务。
                // Route Cmd+Q through pwc-quit-requested so the UI can check for active tasks before quitting.
                let quit_item = MenuItem::with_id(app, QUIT_MENU_ID, quit.text()?, true, Some("Cmd+Q"))?;
                application.remove(&quit)?;
                application.append(&quit_item)?;
            }

            let webview_data_dir = storage::webview_data_directory()?;
            tracing::info!(path = %webview_data_dir.display(), "使用运行数据目录内的 WebView 数据目录");

            let main_window_config = app.config().app.windows.first().ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "缺少 main 窗口配置，请检查 src-tauri/tauri.conf.json",
                )
            })?;
            let window_icon = tauri::image::Image::new(
                include_bytes!("../icons/256x256.rgba"),
                256,
                256,
            );

            // 主窗口仍然由 Rust 手动创建，是为了保留绝对 WebView data_directory；其它窗口身份配置放回 tauri.conf.json，避免 Linux Dock 匹配信息分散。
            // The main window is still created from Rust to keep the absolute WebView data_directory; the rest of the window identity stays in tauri.conf.json to avoid scattered Linux Dock matching data.
            let builder = tauri::WebviewWindowBuilder::from_config(app, main_window_config)?
                // 运行时窗口图标使用更高像素密度的 RGBA 数据，避免 HiDPI 标题栏或任务切换器把小图标放大成模糊位图。
                // The runtime window icon uses higher-density RGBA data so HiDPI title bars or task switchers do not upscale a small icon into a blurry bitmap.
                .icon(window_icon)?
                .data_directory(webview_data_dir);
            #[cfg(target_os = "linux")]
            let builder = builder.transparent(true);
            #[cfg(target_os = "macos")]
            let builder = builder
                .decorations(true)
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true)
                .traffic_light_position(tauri::LogicalPosition::new(22.0, 36.0))
                .on_document_title_changed(|window, title| {
                    use objc2_app_kit::NSWindow;
                    use objc2_foundation::NSString;

                    let main_window = window.clone();
                    let _ = window.run_on_main_thread(move || {
                        let Ok(handle) = main_window.ns_window() else { return };
                        if handle.is_null() { return; }
                        // 安全前提是 Tauri 持有窗口，且在主线程上获取并使用非空句柄。
                        // SAFETY: Tauri owns the window. The main thread obtains and uses the non-null handle here.
                        let native = unsafe { &*handle.cast::<NSWindow>() };
                        native.setTitle(&NSString::from_str(&title));
                        if let Some(view) = native.contentView() {
                            view.setNeedsDisplay(true);
                        }
                    });
                });

            builder.build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::encode_media,
            commands::open_encode_output,
            commands::decode_media,
            commands::scan_privacy_watermark,
            commands::cancel_task,
            commands::verify_evidence_manifest_cmd,
            drop_paths::resolve_drop_paths,
            ffmpeg::get_ffmpeg_info,
            launch::get_launch_context,
            release::get_release_metadata
        ])
        .build(tauri::generate_context!())
        .expect("启动图隐私水印编解码器失败")
        .run(|_app, _event| {
            // 主窗口重新获得焦点时重投递积压项，不要求前端定时轮询。
            // Retry queued launches on main-window focus without polling from the frontend.
            if matches!(&_event, tauri::RunEvent::WindowEvent {
                label, event: tauri::WindowEvent::Focused(true), ..
            } if label == "main") {
                if let Some(window) = _app.get_webview_window("main") {
                    let state = _app.state::<Mutex<launch::PendingLaunchContexts>>();
                    state.lock().unwrap_or_else(|error| error.into_inner()).flush_ready(&window);
                }
            }
            #[cfg(target_os = "macos")]
            // macOS 关闭主窗口时仅隐藏，Dock 重新打开时复用窗口和任务状态。
            // On macOS, hide on close and reuse the window and task state when reopened from the Dock.
            match _event {
                tauri::RunEvent::MenuEvent(event) if event.id() == QUIT_MENU_ID => {
                    let _ = _app.emit_to("main", "pwc-quit-requested", ());
                }
                tauri::RunEvent::WindowEvent {
                    label,
                    event: tauri::WindowEvent::CloseRequested { api, .. },
                    ..
                } if label == "main" => {
                    api.prevent_close();
                    if let Some(window) = _app.get_webview_window("main") {
                        let _ = window.hide();
                    }
                }
                tauri::RunEvent::Reopen {
                    has_visible_windows: false,
                    ..
                } => {
                    if let Some(window) = _app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
                _ => {}
            }
        });
}
