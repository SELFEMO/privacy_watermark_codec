use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// 限制每次返回的唯一文件数，控制 IPC 响应大小。
/// Limit unique files per drop to bound IPC response size.
const MAX_RESOLVED_FILES: usize = 10_000;
/// 顶层路径与目录项共享扫描预算，即使全部被过滤也有上限。
/// Top-level paths and entries share a scan budget even when all are filtered out.
const MAX_SCANNED_ENTRIES: usize = 100_000;
/// 拖入根目录的深度为零，超限目录跳过。
/// Dropped roots start at depth zero. Skip deeper directories beyond the limit.
const MAX_DIRECTORY_DEPTH: usize = 32;

/// 调用方指定允许的扩展名和目录展开方式。
/// The caller supplies allowed extensions and chooses whether to expand directories.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveDropPathsRequest {
    pub paths: Vec<String>,
    pub allowed_extensions: Vec<String>,
    pub expand_directories: bool,
}

/// 分开返回文件与目录，区分忽略项和预算截断。
/// Return files and directories separately, distinguishing ignored entries from truncation.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DropPathResolution {
    pub files: Vec<String>,
    pub directories: Vec<String>,
    pub ignored_count: usize,
    pub truncated: bool,
}

/// 在阻塞线程中执行一次有界拖放解析。
/// Resolve a bounded drop request on a blocking worker.
#[tauri::command]
pub async fn resolve_drop_paths(
    request: ResolveDropPathsRequest,
) -> Result<DropPathResolution, String> {
    // 文件夹递归可能访问慢磁盘，把它移出命令线程才能让拖放期间的窗口交互继续响应。
    // Recursive folder access may hit slow disks, so running it off the command thread keeps the window responsive during drops.
    tauri::async_runtime::spawn_blocking(move || resolve_drop_paths_blocking(request))
        .await
        .map_err(|error| format!("导入文件夹失败：{error}"))
}

// 扩展名去掉前导点并转为 ASCII 小写，全部路径共用去重集合。
// Strip leading dots and lowercase ASCII extensions. Deduplicate across all input paths.
fn resolve_drop_paths_blocking(request: ResolveDropPathsRequest) -> DropPathResolution {
    let allowed_extensions = request
        .allowed_extensions
        .into_iter()
        .map(|extension| extension.trim_start_matches('.').to_ascii_lowercase())
        .filter(|extension| !extension.is_empty())
        .collect::<HashSet<_>>();
    let mut resolution = DropPathResolution {
        files: Vec::new(),
        directories: Vec::new(),
        ignored_count: 0,
        truncated: false,
    };
    let mut seen_files = HashSet::new();
    let mut seen_directories = HashSet::new();
    let mut remaining = MAX_SCANNED_ENTRIES;

    for raw_path in request.paths {
        if remaining == 0 {
            resolution.truncated = true;
            break;
        }
        remaining -= 1;
        let path = PathBuf::from(raw_path);
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            resolution.ignored_count += 1;
            continue;
        };

        if metadata.file_type().is_symlink() {
            // 拖入目录递归时不跟随符号链接，避免循环链接把扫描带回父目录或遍历到用户未主动选择的位置。
            // Symlinks are not followed during recursive drops so link cycles cannot return to a parent directory or traverse locations the user did not explicitly choose.
            resolution.ignored_count += 1;
            continue;
        }

        if metadata.is_dir() {
            if request.expand_directories {
                collect_supported_files(
                    &path,
                    &allowed_extensions,
                    &mut resolution,
                    &mut seen_files,
                    &mut remaining,
                );
            } else {
                push_unique_path(&path, &mut resolution.directories, &mut seen_directories);
            }
        } else if metadata.is_file() {
            if extension_is_allowed(&path, &allowed_extensions) {
                push_file(&path, &mut resolution, &mut seen_files);
            } else {
                resolution.ignored_count += 1;
            }
        } else {
            resolution.ignored_count += 1;
        }

        if resolution.truncated {
            break;
        }
    }

    resolution
}

fn push_file(path: &Path, resolution: &mut DropPathResolution, seen: &mut HashSet<String>) {
    push_unique_path(path, &mut resolution.files, seen);
    if resolution.files.len() > MAX_RESOLVED_FILES {
        resolution.files.pop();
        resolution.truncated = true;
    }
}

// 广度优先遍历，按路径排序已读取的目录项，跳过符号链接并在预算耗尽时截断。
// Traverse breadth first, sort collected entries by path, skip symlinks and truncate at the budget.
fn collect_supported_files(
    root: &Path,
    allowed_extensions: &HashSet<String>,
    resolution: &mut DropPathResolution,
    seen_files: &mut HashSet<String>,
    remaining: &mut usize,
) {
    let mut pending = VecDeque::from([(root.to_path_buf(), 0usize)]);

    while let Some((directory, depth)) = pending.pop_front() {
        if depth > MAX_DIRECTORY_DEPTH {
            resolution.ignored_count += 1;
            continue;
        }

        let Ok(read_dir) = fs::read_dir(&directory) else {
            resolution.ignored_count += 1;
            continue;
        };
        let mut entries = Vec::new();
        for entry in read_dir {
            if *remaining == 0 {
                resolution.truncated = true;
                break;
            }
            *remaining -= 1;
            if let Ok(entry) = entry {
                entries.push(entry);
            }
        }
        entries.sort_by_key(|entry| entry.path());

        for entry in entries {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                resolution.ignored_count += 1;
                continue;
            };
            if file_type.is_symlink() {
                resolution.ignored_count += 1;
            } else if file_type.is_dir() {
                pending.push_back((path, depth + 1));
            } else if file_type.is_file() && extension_is_allowed(&path, allowed_extensions) {
                push_file(&path, resolution, seen_files);
                if resolution.files.len() == MAX_RESOLVED_FILES && resolution.truncated {
                    return;
                }
            } else {
                resolution.ignored_count += 1;
            }
        }
        if resolution.truncated {
            return;
        }
    }
}

// 空白名单拒绝所有文件，缺失扩展名也无法匹配。
// An empty allowlist rejects all files. Missing extensions cannot match.
fn extension_is_allowed(path: &Path, allowed_extensions: &HashSet<String>) -> bool {
    if allowed_extensions.is_empty() {
        return false;
    }
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| allowed_extensions.contains(&extension.to_ascii_lowercase()))
        .unwrap_or(false)
}

// 按平台规则比较路径，保留首次出现的拼写和顺序。
// Compare paths by platform rules and retain the first spelling and position.
fn push_unique_path(path: &Path, destination: &mut Vec<String>, seen: &mut HashSet<String>) {
    let display_path = path.to_string_lossy().into_owned();
    // Windows 路径大小写不敏感，拖入同一文件的不同大小写形式时按同一项处理；其它平台保留原生大小写语义。
    // Windows paths are case-insensitive, so differently cased forms of the same dropped file are deduplicated; other platforms retain native case semantics.
    let identity = if cfg!(target_os = "windows") {
        display_path.to_lowercase()
    } else {
        display_path.clone()
    };
    if seen.insert(identity) {
        destination.push(display_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn resolves_supported_files_from_a_dropped_directory() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("pwc-drop-test-{unique}"));
        let nested = root.join("nested");
        fs::create_dir_all(&nested).expect("create test directory");
        fs::write(root.join("first.png"), b"png").expect("write image");
        fs::write(nested.join("second.JPG"), b"jpg").expect("write image");
        fs::write(nested.join("ignored.txt"), b"text").expect("write text");

        let result = resolve_drop_paths_blocking(ResolveDropPathsRequest {
            paths: vec![root.to_string_lossy().into_owned()],
            allowed_extensions: vec!["png".into(), "jpg".into()],
            expand_directories: true,
        });

        assert_eq!(result.files.len(), 2);
        assert_eq!(result.ignored_count, 1);
        assert!(!result.truncated);
        fs::remove_dir_all(root).expect("remove test directory");
    }
}
