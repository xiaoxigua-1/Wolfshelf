//! Locate launchable executables inside a game folder.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

/// All plausible game executables under `dir`, as paths relative to `dir`
/// (forward slashes), sorted shallowest-first then alphabetically.
pub fn list_exes(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::from([(dir.to_path_buf(), 0)]);
    while let Some((current, depth)) = queue.pop_front() {
        if depth > 5 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        let mut subdirs = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                subdirs.push(path);
            } else if is_exe(&path)
                && !is_ignored_exe(&path)
                && let Ok(rel) = path.strip_prefix(dir)
            {
                found.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
        for subdir in subdirs {
            queue.push_back((subdir, depth + 1));
        }
    }
    found.sort_by(|a, b| {
        let depth_a = a.matches('/').count();
        let depth_b = b.matches('/').count();
        depth_a.cmp(&depth_b).then_with(|| a.cmp(b))
    });
    found
}

/// The best default executable: the shallowest (then alphabetical) candidate.
pub fn find_best_exe(dir: &Path) -> Option<String> {
    list_exes(dir).into_iter().next()
}

/// Express a chosen executable relative to the game folder (forward slashes).
/// Falls back to the bare file name when it lives outside the folder, because
/// only `dir` is mounted into the runner container.
pub fn relative_to_dir(dir: &Path, chosen: &Path) -> String {
    match chosen.strip_prefix(dir) {
        Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
        Err(_) => chosen
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
    }
}

fn is_exe(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

fn is_ignored_exe(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    [
        "unins",
        "uninstall",
        "setup",
        "install",
        "config",
        "dxsetup",
        "vcredist",
        "crash",
        "updater",
        "update",
    ]
    .iter()
    .any(|needle| name.contains(needle))
}
