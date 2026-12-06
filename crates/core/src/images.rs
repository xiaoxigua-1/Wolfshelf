//! Cover image caching: download remote cover art to a local cache directory
//! so the library can render it with gpui's `img()` (local files need no HTTP
//! client) and so it persists offline, like vnite's attachments.

use std::path::PathBuf;

/// Directory holding cached cover images (sibling of the confy config file).
pub fn covers_dir() -> PathBuf {
    crate::settings::Settings::config_path()
        .and_then(|p| p.parent().map(|d| d.join("covers")))
        .unwrap_or_else(|| PathBuf::from("covers"))
}

/// Resolve a game's cover file: the stored path when it exists on disk,
/// otherwise probe the cache directory by id (survives a cleared path).
pub fn cover_path_for(game: &crate::data::Game) -> Option<PathBuf> {
    if !game.cover_path.is_empty() && std::path::Path::new(&game.cover_path).exists() {
        return Some(PathBuf::from(&game.cover_path));
    }
    cached_cover_for(&game.id).map(PathBuf::from)
}

/// Resolve a game's wide banner/hero file (stored path, else cache probe).
pub fn banner_path_for(game: &crate::data::Game) -> Option<PathBuf> {
    if !game.banner_path.is_empty() && std::path::Path::new(&game.banner_path).exists() {
        return Some(PathBuf::from(&game.banner_path));
    }
    cached_banner_for(&game.id).map(PathBuf::from)
}

/// Resolve an existing cached cover for a game id by probing the known
/// extensions. Used as a fallback when the stored `cover_path` is empty (e.g.
/// a metadata refresh cleared it) but the file is still on disk.
pub fn cached_cover_for(id: &str) -> Option<String> {
    cached_with_migration(&safe_name(id), &legacy_safe_name(id))
}

/// Same as [`cached_cover_for`] but for the wide banner/hero image.
pub fn cached_banner_for(id: &str) -> Option<String> {
    cached_with_migration(
        &format!("{}_banner", safe_name(id)),
        &format!("{}_banner", legacy_safe_name(id)),
    )
}

/// Return the cached file for `stem`, migrating a legacy-named file (from
/// before non-ASCII ids got a hash suffix) to the new name on first access.
fn cached_with_migration(stem: &str, legacy: &str) -> Option<String> {
    if let Some(path) = probe_cached(stem) {
        return Some(path);
    }
    if stem == legacy {
        return None;
    }
    let dir = covers_dir();
    for ext in ["webp", "jpg", "jpeg", "png", "gif"] {
        let old = dir.join(format!("{legacy}.{ext}"));
        if old.exists() {
            let new = dir.join(format!("{stem}.{ext}"));
            if std::fs::rename(&old, &new).is_ok() {
                log::debug!(
                    "migrated image cache {} -> {}",
                    old.display(),
                    new.display()
                );
                return Some(new.to_string_lossy().into_owned());
            }
            return Some(old.to_string_lossy().into_owned());
        }
    }
    None
}

fn probe_cached(stem: &str) -> Option<String> {
    let dir = covers_dir();
    for ext in ["webp", "jpg", "jpeg", "png", "gif"] {
        let path = dir.join(format!("{stem}.{ext}"));
        if path.exists() {
            return Some(path.to_string_lossy().into_owned());
        }
    }
    None
}

/// Sanitize a game id into a safe filename component. ASCII ids are unchanged
/// (so existing caches keep working); ids containing path or non-ASCII
/// characters get a stable hash suffix to avoid collisions.
fn safe_name(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    let mut changed = false;
    for c in id.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else {
            changed = true;
            out.push('_');
        }
    }
    if changed {
        out.push('-');
        out.push_str(&crate::util::short_hash(id));
    }
    out
}

/// Old (pre-hash) filename sanitizer, kept so cached files can be migrated.
fn legacy_safe_name(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Pick an image extension from the URL (default jpg).
fn extension(url: &str) -> &'static str {
    let lower = url.to_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or(&lower);
    if path.ends_with(".png") {
        "png"
    } else if path.ends_with(".webp") {
        "webp"
    } else if path.ends_with(".gif") {
        "gif"
    } else {
        "jpg"
    }
}

/// Download `url` into the cover cache as `{id}.{ext}`; return the local path
/// on success. Best-effort: returns None on any error (the library then shows
/// the placeholder poster). Runs on the shared tokio runtime via the caller.
pub async fn download_cover(url: &str, id: &str) -> Option<String> {
    download_named(url, &safe_name(id)).await
}

/// Download `url` into the cover cache as `{id}_banner.{ext}`; best-effort.
pub async fn download_banner(url: &str, id: &str) -> Option<String> {
    download_named(url, &format!("{}_banner", safe_name(id))).await
}

async fn download_named(url: &str, stem: &str) -> Option<String> {
    if url.is_empty() {
        return None;
    }
    let dir = covers_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let dest = dir.join(format!("{stem}.{}", extension(url)));
    // Reuse an already-cached file.
    if dest.exists() {
        log::trace!("image cache hit {}", dest.display());
        return Some(dest.to_string_lossy().into_owned());
    }
    let client = crate::scraper::common::http_client(30);
    let resp = client.get(url).send().await;
    let resp = match resp {
        Ok(resp) => resp,
        Err(err) => {
            log::warn!("image download failed ({err}): {url}");
            return None;
        }
    };
    if !resp.status().is_success() {
        log::warn!("image download rejected ({}): {url}", resp.status());
        return None;
    }
    let bytes = match resp.bytes().await {
        Ok(bytes) => bytes,
        Err(err) => {
            log::warn!("image body read failed ({err}): {url}");
            return None;
        }
    };
    if bytes.is_empty() {
        log::warn!("image download was empty: {url}");
        return None;
    }
    std::fs::write(&dest, &bytes).ok()?;
    log::debug!("cached image {} ({} bytes)", dest.display(), bytes.len());
    Some(dest.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_ids() {
        // ASCII provider ids are unchanged (existing caches stay valid).
        assert_eq!(safe_name("RJ01234567"), "RJ01234567");
        assert_eq!(safe_name("1145360"), "1145360");
        // Paths / non-ASCII get a stable hash suffix so they can't collide.
        let local = safe_name("local:/games/a b");
        assert!(local.starts_with("local__games_a_b-"));
        assert_eq!(local.len(), "local__games_a_b-".len() + 12);
        let jp1 = safe_name("local:/games/遊戲");
        let jp2 = safe_name("local:/games/映画");
        assert_ne!(jp1, jp2);
        assert_eq!(jp1, safe_name("local:/games/遊戲"));
    }

    #[test]
    fn picks_extension() {
        assert_eq!(extension("https://x/a.png"), "png");
        assert_eq!(extension("https://x/a.webp?v=2"), "webp");
        assert_eq!(extension("https://x/a.jpg"), "jpg");
        assert_eq!(extension("https://x/a"), "jpg");
    }
}
