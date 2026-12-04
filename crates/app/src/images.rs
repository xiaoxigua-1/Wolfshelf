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

/// Resolve an existing cached cover for a game id by probing the known
/// extensions. Used as a fallback when the stored `cover_path` is empty (e.g.
/// a metadata refresh cleared it) but the file is still on disk.
pub fn cached_cover_for(id: &str) -> Option<String> {
    probe_cached(&safe_name(id))
}

/// Same as [`cached_cover_for`] but for the wide banner/hero image.
pub fn cached_banner_for(id: &str) -> Option<String> {
    probe_cached(&format!("{}_banner", safe_name(id)))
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

/// Sanitize a game id into a safe filename component.
fn safe_name(id: &str) -> String {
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
        assert_eq!(safe_name("RJ01234567"), "RJ01234567");
        assert_eq!(safe_name("local:/games/a b"), "local__games_a_b");
    }

    #[test]
    fn picks_extension() {
        assert_eq!(extension("https://x/a.png"), "png");
        assert_eq!(extension("https://x/a.webp?v=2"), "webp");
        assert_eq!(extension("https://x/a.jpg"), "jpg");
        assert_eq!(extension("https://x/a"), "jpg");
    }
}
