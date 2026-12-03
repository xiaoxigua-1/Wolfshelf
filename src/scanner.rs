//! Game folder scanner — ported from vnite `src/main/utils/scan.ts` and
//! `src/main/features/adder/services/scanner.ts`.
//!
//! Auto mode: a folder containing an executable is a game folder (stop
//! descending); folders without executables are recursed into. Symlinks are
//! stat'd (broken links ignored); per-directory errors are tolerated.
//!
//! Improvements over vnite (pitfall guards):
//! - canonical-path visited set → symlink cycles cannot loop forever
//! - max depth cap → runaway trees cannot hang the scan
//! - hidden directories skipped by default (`.git`, `.cache`, …)

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Executable extensions that mark a folder as a game folder (vnite scan.ts).
const EXECUTABLE_EXTENSIONS: [&str; 7] = [".exe", ".app", ".bat", ".cmd", ".sh", ".lnk", ".url"];

#[derive(Debug, Clone)]
pub struct ScannedFolder {
    pub name: String,
    pub dir_path: String,
}

#[derive(Debug, Clone)]
pub struct ScanOptions {
    /// Ignore patterns: regex (case-insensitive) on name/path, literal name
    /// match, or path prefix (the directory and all descendants). vnite
    /// applyIgnoreList.
    pub ignore_list: Vec<String>,
    /// Safety cap vnite lacks: stop descending past this depth.
    pub max_depth: usize,
    /// Skip dot-directories (improvement over vnite).
    pub skip_hidden: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            ignore_list: Vec::new(),
            max_depth: 10,
            skip_hidden: true,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("scan directory does not exist: {0}")]
    NotFound(String),
    #[error("not a directory: {0}")]
    NotADirectory(String),
}

/// Scan `root` for game folders (vnite getGameFolders / scanForGameFolders).
/// Synchronous — run on a background thread, never on the UI thread.
pub fn scan_game_folders(
    root: &Path,
    options: &ScanOptions,
) -> Result<Vec<ScannedFolder>, ScanError> {
    if !root.exists() {
        return Err(ScanError::NotFound(root.display().to_string()));
    }
    if !root.is_dir() {
        return Err(ScanError::NotADirectory(root.display().to_string()));
    }
    let ignores = Ignores::compile(&options.ignore_list);
    let mut found = Vec::new();
    let mut visited = HashSet::new();
    if let Ok(canonical) = root.canonicalize() {
        visited.insert(canonical);
    }
    descend(root, 0, options, &ignores, &mut visited, &mut found);
    found.sort_by(|a, b| a.dir_path.cmp(&b.dir_path));
    Ok(found)
}

fn descend(
    dir: &Path,
    depth: usize,
    options: &ScanOptions,
    ignores: &Ignores,
    visited: &mut HashSet<PathBuf>,
    found: &mut Vec<ScannedFolder>,
) {
    if depth >= options.max_depth {
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            // vnite tolerates per-directory errors (permissions etc.).
            eprintln!("[scanner] cannot read {}: {err}", dir.display());
            return;
        }
    };
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if options.skip_hidden && name.starts_with('.') {
            continue;
        }
        // file_type() does not follow symlinks; metadata() does (vnite stat).
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        let is_dir = if file_type.is_symlink() {
            std::fs::metadata(&path)
                .map(|m| m.is_dir())
                .unwrap_or(false)
        } else {
            file_type.is_dir()
        };
        if !is_dir {
            continue;
        }
        let dir_path = path.to_string_lossy().to_string();
        if ignores.matches(&name, &dir_path) {
            continue;
        }
        // Cycle guard: canonical path already seen (symlink loops).
        if let Ok(canonical) = path.canonicalize()
            && !visited.insert(canonical)
        {
            continue;
        }
        if contains_executable(&path) {
            found.push(ScannedFolder { name, dir_path });
        } else {
            subdirs.push(path);
        }
    }
    for sub in subdirs {
        descend(&sub, depth + 1, options, ignores, visited, found);
    }
}

/// vnite checkForExecutables: top-level files only, symlinks stat'd to files.
fn contains_executable(dir: &Path) -> bool {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return false,
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let is_exec_ext = EXECUTABLE_EXTENSIONS.iter().any(|ext| name.ends_with(ext));
        if !is_exec_ext {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        let is_file = if file_type.is_symlink() {
            std::fs::metadata(entry.path())
                .map(|m| m.is_file())
                .unwrap_or(false)
        } else {
            file_type.is_file()
        };
        if is_file {
            return true;
        }
    }
    false
}

/// vnite normalizeFolderName: strip bracketed groups, special chars → spaces,
/// collapse whitespace; fall back to the original when nothing remains.
pub fn normalize_folder_name(name: &str) -> String {
    use std::sync::OnceLock;
    static BRACKETS: OnceLock<regex::Regex> = OnceLock::new();
    static SPECIAL: OnceLock<regex::Regex> = OnceLock::new();
    static SPACES: OnceLock<regex::Regex> = OnceLock::new();
    let brackets = BRACKETS.get_or_init(|| regex::Regex::new(r"[\[(（【].*?[\])）】]").unwrap());
    let special = SPECIAL
        .get_or_init(|| regex::Regex::new(r#"[_\-!！~～.·•★☆※#@^$%&+=|\\/:;"'<>,?]"#).unwrap());
    let spaces = SPACES.get_or_init(|| regex::Regex::new(r"\s+").unwrap());
    let step1 = brackets.replace_all(name, " ");
    let step2 = special.replace_all(&step1, " ");
    let normalized = spaces.replace_all(&step2, " ").trim().to_string();
    if normalized.is_empty() {
        name.to_string()
    } else {
        normalized
    }
}

/// vnite DIRECT_MATCH_WORDS.
const DIRECT_MATCH_WORDS: [&str; 8] = [
    "binaries", "contents", "game", "data", "launcher", "linux", "mac", "macos",
];
/// vnite COMPOSITIONAL_WORDS (each usable once, longest-first decomposition).
const COMPOSITIONAL_WORDS: [&str; 10] = [
    "windows", "release", "debug", "bin", "x86", "x64", "win", "bit", "32", "64",
];

/// vnite isSubDirectoryPattern: direct match, or fully decomposable into
/// compositional words after stripping `[_\s.-]` (≤15 chars).
fn is_sub_directory_pattern(segment: &str) -> bool {
    let lower = segment.to_lowercase();
    if DIRECT_MATCH_WORDS.contains(&lower.as_str()) {
        return true;
    }
    let stripped: String = lower
        .chars()
        .filter(|c| !matches!(c, '_' | ' ' | '.' | '-'))
        .collect();
    if stripped.is_empty() || stripped.len() > 15 {
        return false;
    }
    can_decompose(&stripped, &COMPOSITIONAL_WORDS)
}

fn can_decompose(s: &str, words: &[&str]) -> bool {
    if s.is_empty() {
        return true;
    }
    for (i, word) in words.iter().enumerate() {
        if let Some(rest) = s.strip_prefix(word) {
            let remaining: Vec<&str> = words[..i]
                .iter()
                .chain(words[i + 1..].iter())
                .copied()
                .collect();
            if can_decompose(rest, &remaining) {
                return true;
            }
        }
    }
    false
}

/// vnite inferRootPath: walk up from the deepest segment while segments look
/// like engine/sub directories (bin, win64, data, …); the first non-pattern
/// segment is the game root. Stops at the scan-root boundary.
pub fn infer_root_path(mark_path: &Path, scan_root: Option<&Path>) -> PathBuf {
    let segments: Vec<String> = mark_path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .filter(|s| !s.is_empty() && s != "/")
        .collect();
    if segments.is_empty() {
        return mark_path.to_path_buf();
    }
    let mut boundary = segments.len() as isize - 1;
    while boundary >= 0 {
        let idx = boundary as usize;
        if let Some(root) = scan_root {
            let at_index: PathBuf = segments[..=idx].iter().collect::<PathBuf>();
            let at_index = if mark_path.is_absolute() {
                Path::new("/").join(at_index)
            } else {
                at_index
            };
            if at_index == root {
                return mark_path.to_path_buf();
            }
        }
        if !is_sub_directory_pattern(&segments[idx]) {
            break;
        }
        boundary -= 1;
    }
    if boundary < 0 {
        return mark_path.to_path_buf();
    }
    let joined: PathBuf = segments[..=boundary as usize].iter().collect();
    if mark_path.is_absolute() {
        Path::new("/").join(joined)
    } else {
        joined
    }
}

/// The name to search a scraper with (vnite processFolder): prefer the
/// inferred game-root folder name over a nested engine directory name.
pub fn search_name_for(folder: &ScannedFolder, scan_root: &Path, normalize: bool) -> String {
    let dir = Path::new(&folder.dir_path);
    let root = infer_root_path(dir, Some(scan_root));
    let mut name = if root != dir {
        root.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(folder.name.clone())
    } else {
        folder.name.clone()
    };
    if normalize {
        name = normalize_folder_name(&name);
    }
    name
}

/// Port of vnite applyIgnoreList: regex on name/path, literal name match,
/// path-prefix match (directory + descendants). Separators normalized to '/'.
struct Ignores {
    regexes: Vec<regex::Regex>,
    name_literals: Vec<String>,
    path_prefixes: Vec<String>,
}

impl Ignores {
    fn compile(patterns: &[String]) -> Self {
        let mut regexes = Vec::new();
        let mut name_literals = Vec::new();
        let mut path_prefixes = Vec::new();
        let mut seen = HashSet::new();
        for pattern in patterns {
            let p = pattern.trim();
            if p.is_empty() || !seen.insert(p.to_string()) {
                continue;
            }
            let normalized = p.replace('\\', "/");
            if let Ok(re) = regex::RegexBuilder::new(&normalized)
                .case_insensitive(true)
                .build()
            {
                regexes.push(re);
            }
            if normalized.contains('/') {
                path_prefixes.push(normalized.trim_end_matches('/').to_lowercase());
            } else {
                name_literals.push(normalized.to_lowercase());
            }
        }
        Self {
            regexes,
            name_literals,
            path_prefixes,
        }
    }

    fn matches(&self, name: &str, dir_path: &str) -> bool {
        let normalized = dir_path.replace('\\', "/");
        let normalized = normalized.trim_end_matches('/');
        let name_lower = name.to_lowercase();
        let path_lower = normalized.to_lowercase();
        for re in &self.regexes {
            if re.is_match(name) || re.is_match(normalized) {
                return true;
            }
        }
        if self.name_literals.contains(&name_lower) {
            return true;
        }
        for prefix in &self.path_prefixes {
            if path_lower == *prefix || path_lower.starts_with(&format!("{prefix}/")) {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }

    #[test]
    fn detects_game_folders_and_stops_descending() {
        let tmp = std::env::temp_dir().join(format!("wolfshelf-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        // Game A: exe at top level; nested exe folder must NOT be reported separately.
        touch(&tmp.join("Game A/game.exe"));
        touch(&tmp.join("Game A/bin/inner.exe"));
        // Game B nested under a category folder without executables.
        touch(&tmp.join("Category/Game B/run.sh"));
        // Plain folder without executables → not a game.
        std::fs::create_dir_all(tmp.join("Empty")).unwrap();
        // Hidden dir skipped.
        touch(&tmp.join(".hidden/secret.exe"));

        let found = scan_game_folders(&tmp, &ScanOptions::default()).unwrap();
        let mut names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
        names.sort();
        assert_eq!(names, vec!["Game A", "Game B"]);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ignore_list_filters() {
        let tmp = std::env::temp_dir().join(format!("wolfshelf-scan-ig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        touch(&tmp.join("Keep/game.exe"));
        touch(&tmp.join("SkipMe/game.exe"));
        touch(&tmp.join("DLC/game.exe"));
        let options = ScanOptions {
            ignore_list: vec!["skipme".to_string(), r".*DLC$".to_string()],
            ..Default::default()
        };
        let found = scan_game_folders(&tmp, &options).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Keep");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn normalizes_names() {
        // Bracketed groups (incl. version tags like "(v1.2)") are removed whole,
        // exactly like vnite's normalizeFolderName.
        assert_eq!(
            normalize_folder_name("[Circle X] Game_Name!! (v1.2)"),
            "Game Name"
        );
        assert_eq!(normalize_folder_name("【社团】タイトル"), "タイトル");
        assert_eq!(normalize_folder_name("[only brackets]"), "[only brackets]");
    }

    #[test]
    fn infers_game_root() {
        let root = Path::new("/games");
        assert_eq!(
            infer_root_path(Path::new("/games/My Game/bin/win64"), Some(root)),
            Path::new("/games/My Game")
        );
        assert_eq!(
            infer_root_path(Path::new("/games/My Game/Contents/MacOS"), Some(root)),
            Path::new("/games/My Game")
        );
        assert_eq!(
            infer_root_path(Path::new("/games/My Game"), Some(root)),
            Path::new("/games/My Game")
        );
        // scan-root boundary: don't walk above the scan root
        assert_eq!(
            infer_root_path(Path::new("/games/data"), Some(root)),
            Path::new("/games/data")
        );
    }

    #[test]
    fn search_name_prefers_root() {
        let folder = ScannedFolder {
            name: "win64".to_string(),
            dir_path: "/games/[Group] Great Game RJ01234567/bin/win64".to_string(),
        };
        assert_eq!(
            search_name_for(&folder, Path::new("/games"), true),
            "Great Game RJ01234567"
        );
    }

    #[test]
    fn sub_directory_patterns() {
        assert!(is_sub_directory_pattern("bin"));
        assert!(is_sub_directory_pattern("Win64"));
        assert!(is_sub_directory_pattern("x86_release"));
        assert!(is_sub_directory_pattern("Contents"));
        assert!(!is_sub_directory_pattern("My Game"));
        assert!(!is_sub_directory_pattern("RJ01234567"));
    }

    #[test]
    #[cfg(unix)]
    fn symlink_cycle_terminates() {
        let tmp = std::env::temp_dir().join(format!("wolfshelf-scan-cycle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        // A game folder, plus a symlink loop: GameA/sub/loop -> GameA.
        touch(&tmp.join("GameA/game.exe"));
        std::fs::create_dir_all(tmp.join("GameA/sub")).unwrap();
        std::os::unix::fs::symlink(tmp.join("GameA"), tmp.join("GameA/sub/loop")).unwrap();
        // Must terminate (visited-set guard) and find GameA exactly once.
        let found = scan_game_folders(&tmp, &ScanOptions::default()).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "GameA");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn max_depth_caps_descent() {
        let tmp = std::env::temp_dir().join(format!("wolfshelf-scan-depth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        // Executable nested 4 levels deep; max_depth=2 must NOT find it.
        touch(&tmp.join("l1/l2/l3/l4/game.exe"));
        let shallow = ScanOptions {
            max_depth: 2,
            ..Default::default()
        };
        assert!(scan_game_folders(&tmp, &shallow).unwrap().is_empty());
        let deep = ScanOptions {
            max_depth: 10,
            ..Default::default()
        };
        assert_eq!(scan_game_folders(&tmp, &deep).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn missing_root_errors() {
        let tmp = std::env::temp_dir().join("wolfshelf-scan-does-not-exist-xyz");
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(matches!(
            scan_game_folders(&tmp, &ScanOptions::default()),
            Err(ScanError::NotFound(_))
        ));
    }
}
