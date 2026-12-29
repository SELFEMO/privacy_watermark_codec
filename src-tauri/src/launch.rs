use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

/// 启动动作与关联路径共用一个 IPC 对象。
/// Carry a launch action and its paths in one IPC object.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchContext {
    pub action: Option<String>,
    pub files: Vec<String>,
}

/// 初始参数只消费一次，后续实例转交的待处理上下文按到达顺序保存。
/// Consume startup arguments once and queue forwarded contexts in arrival order.
#[derive(Default)]
pub struct PendingLaunchContexts {
    listener_ready: bool,
    pub pending: Vec<LaunchContext>,
}

impl PendingLaunchContexts {
    // 首次拉取前只入队。后续投递失败时保留同一批次，等待聚焦或下一次启动。
    // Queue until the first pull. Keep a failed batch for the next focus or launch.
    pub fn flush_ready(&mut self, window: &tauri::WebviewWindow) {
        if !self.listener_ready || self.pending.is_empty() {
            return;
        }
        let context = merge_launch_contexts(std::mem::take(&mut self.pending));
        if window.emit("pwc-launch-context", &context).is_err() {
            self.pending.push(context);
        }
    }
}

/// 前端注册监听后首次调用时标记就绪并消费启动参数，每次调用都取走待处理项。
/// The first call after listener registration marks readiness and consumes startup arguments. Every call drains the queue.
#[tauri::command]
pub fn get_launch_context(app: AppHandle) -> LaunchContext {
    let state = app.state::<Mutex<PendingLaunchContexts>>();
    let mut queue = state.lock().unwrap_or_else(|error| error.into_inner());
    let mut contexts = Vec::new();
    if !queue.listener_ready {
        queue.listener_ready = true;
        contexts.push(parse_launch_context(std::env::args_os().skip(1).collect()));
    }
    contexts.append(&mut queue.pending);
    drop(queue);
    merge_launch_contexts(contexts)
}

// 跳过程序名，相对路径以发起实例的工作目录为基准。
// Skip the executable name and resolve relative paths against the sending instance's working directory.
pub fn parse_launch_context_from_strings(args: Vec<String>, cwd: &str) -> LaunchContext {
    let mut context = parse_launch_context(args.into_iter().skip(1).map(OsString::from).collect());
    for file in &mut context.files {
        if Path::new(file).is_relative() {
            *file = Path::new(cwd).join(&*file).to_string_lossy().into_owned();
        }
    }
    context
}

// --pwc-action 选择动作，--files 引入路径，单独的 -- 使余下参数按路径原样读取。
// Use --pwc-action for the action and --files for paths. A standalone -- treats all remaining arguments as paths.
pub fn parse_launch_context(args: Vec<OsString>) -> LaunchContext {
    let mut action = None;
    let mut files = Vec::new();
    let mut consume_files = false;
    let mut iter = args.into_iter().peekable();

    while let Some(arg) = iter.next() {
        let text = arg.to_string_lossy().to_string();
        match text.as_str() {
            "--" => {
                files.extend(iter.map(|file| file.to_string_lossy().into_owned()));
                break;
            }
            "--pwc-action" => {
                if let Some(value) = iter.next_if(|value| !value.to_string_lossy().starts_with("--")) {
                    action = normalize_action(&value.to_string_lossy());
                }
                consume_files = false;
            }
            "--files" => {
                consume_files = true;
            }
            flag if flag.starts_with("--") => {
                consume_files = false;
                if !flag.contains('=') {
                    iter.next_if(|value| !value.to_string_lossy().starts_with("--"));
                }
            }
            _ => {
                if consume_files || action.is_some() {
                    files.push(text);
                }
            }
        }
    }

    LaunchContext {
        action,
        files: unique_files(files),
    }
}

// 忽略首尾空白和 ASCII 大小写，仅接受 encode、decode、scan。
// Trim and fold ASCII case, accepting only encode, decode and scan.
fn normalize_action(value: &str) -> Option<String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "encode" | "decode" | "scan" => Some(value.trim().to_ascii_lowercase()),
        _ => None,
    }
}

// 以最新有效动作为准，仅合并该动作的文件，避免混用不同工作流。
// Use the latest valid action and merge only its files to keep workflows separate.
fn merge_launch_contexts(contexts: Vec<LaunchContext>) -> LaunchContext {
    let action = contexts.iter().rev().find_map(|context| context.action.clone());
    let Some(action) = action else {
        return LaunchContext {
            action: None,
            files: Vec::new(),
        };
    };

    let files = contexts
        .into_iter()
        .filter(|context| context.action.as_deref() == Some(action.as_str()))
        .flat_map(|context| context.files)
        .collect::<Vec<_>>();

    LaunchContext {
        action: Some(action),
        files: unique_files(files),
    }
}

// 保留首次出现的路径，仅 Windows 裁剪外层引号并忽略 ASCII 大小写。
// Keep the first occurrence. Only Windows strips outer quotes and ignores ASCII case.
fn unique_files(files: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut output = Vec::new();

    for file in files {
        let (file, key) = if cfg!(target_os = "windows") {
            let trimmed = file.trim().trim_matches('"');
            (trimmed.to_owned(), trimmed.to_ascii_lowercase())
        } else {
            (file.clone(), file)
        };
        if file.is_empty() {
            continue;
        }
        if seen.insert(key) {
            output.push(file);
        }
    }

    output
}
