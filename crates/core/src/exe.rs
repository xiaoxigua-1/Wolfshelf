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

/// Library sub-directory names that never are the game root (vnite
/// `isSubDirectoryPattern` direct matches).
const SUB_DIRECTORY_WORDS: [&str; 8] = [
    "binaries", "contents", "game", "data", "launcher", "linux", "mac", "macos",
];

/// Words a segment may be composed of to still count as a sub-directory
/// (vnite compositional match: `bin`, `x64`, `win64`, `release`, …).
const COMPOSITIONAL_WORDS: [&str; 10] = [
    "windows", "release", "debug", "x86", "x64", "bit", "win", "bin", "32", "64",
];

/// Whether a folder name looks like a library sub-directory (`bin`, `x64`,
/// `Game`, `WindowsNoEditor`, …) rather than the game's own folder.
fn is_sub_directory_pattern(name: &str) -> bool {
    let lower = name.to_lowercase();
    if SUB_DIRECTORY_WORDS.contains(&lower.as_str()) {
        return true;
    }
    let stripped: String = lower
        .chars()
        .filter(|c| !matches!(c, '_' | ' ' | '-' | '.'))
        .collect();
    if stripped.is_empty() || stripped.len() > 15 {
        return false;
    }
    can_decompose(&stripped, &COMPOSITIONAL_WORDS)
}

/// Whether `text` can be fully built from `words` (each used at most once).
fn can_decompose(text: &str, words: &[&str]) -> bool {
    if text.is_empty() {
        return true;
    }
    let mut sorted = words.to_vec();
    sorted.sort_by(|a, b| b.len().cmp(&a.len()));
    for (ix, word) in sorted.iter().enumerate() {
        if let Some(rest) = text.strip_prefix(word) {
            let mut remaining = sorted.clone();
            remaining.remove(ix);
            if can_decompose(rest, &remaining) {
                return true;
            }
        }
    }
    false
}

/// Walk up from a directory that holds the executable while the folder names
/// look like library sub-directories, so the game folder (whose name usually
/// carries the title or the store id) is used for searching.
pub fn infer_root_path(dir: &Path) -> PathBuf {
    let mut current = dir.to_path_buf();
    while let Some(name) = current.file_name().and_then(|name| name.to_str()) {
        if !is_sub_directory_pattern(name) {
            break;
        }
        match current.parent() {
            Some(parent) if parent != current => current = parent.to_path_buf(),
            _ => break,
        }
    }
    current
}

/// Clean a folder name for use as a search term (vnite `normalizeFolderName`):
/// drop bracketed annotations and replace punctuation with spaces.
pub fn normalize_folder_name(name: &str) -> String {
    let mut cleaned = String::with_capacity(name.len());
    let mut depth = 0usize;
    for ch in name.chars() {
        match ch {
            '[' | '(' | '（' | '【' => depth += 1,
            ']' | ')' | '）' | '】' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            _ => cleaned.push(ch),
        }
    }
    let cleaned: String = cleaned
        .chars()
        .map(|ch| {
            if matches!(
                ch,
                '_' | '-'
                    | '!'
                    | '！'
                    | '~'
                    | '～'
                    | '.'
                    | '·'
                    | '•'
                    | '★'
                    | '☆'
                    | '※'
                    | '#'
                    | '@'
                    | '^'
                    | '$'
                    | '%'
                    | '&'
                    | '+'
                    | '='
                    | '|'
                    | '\\'
                    | '/'
                    | ':'
                    | ';'
                    | '"'
                    | '\''
                    | '<'
                    | '>'
                    | ','
                    | '?'
            ) {
                ' '
            } else {
                ch
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        name.trim().to_string()
    } else {
        collapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_root_from_nested_binaries() {
        assert_eq!(
            infer_root_path(Path::new("/games/MyGame/bin/x64")),
            PathBuf::from("/games/MyGame")
        );
        assert_eq!(
            infer_root_path(Path::new("/games/MyGame/Game/Binaries/Win64")),
            PathBuf::from("/games/MyGame")
        );
        assert_eq!(
            infer_root_path(Path::new("/games/MyGame")),
            PathBuf::from("/games/MyGame")
        );
    }

    #[test]
    fn normalizes_folder_names() {
        assert_eq!(
            normalize_folder_name("[RJ123456] サキュバス_カフェ v1.0"),
            "サキュバス カフェ v1 0"
        );
        assert_eq!(normalize_folder_name("Game（完全版）"), "Game");
        assert_eq!(normalize_folder_name("   "), "");
    }
}
