//! Google image-search scraper — ported from vnite `providers/google/common.ts`.
//!
//! Extracts image URLs from Google Images HTML via the embedded JSON array
//! pattern, and ranks results across multiple media-hint queries.
//!
//! Limitation vs vnite: vnite resolves Google's bot challenge with a hidden
//! Electron BrowserWindow. gpui has no embedded webview here, so this port does
//! a best-effort warm-up request and returns whatever the page exposes; if
//! Google serves a challenge page, results may be empty.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::common::{Result, ScraperError, http_client};

const BASE: &str = "https://www.google.com/search";
const GIS_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                    (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
pub struct ImageResult {
    pub url: String,
    pub height: u32,
    pub width: u32,
}

pub struct GoogleClient {
    http: reqwest::Client,
}

impl Default for GoogleClient {
    fn default() -> Self {
        Self::new()
    }
}

impl GoogleClient {
    pub fn new() -> Self {
        Self {
            http: http_client(15),
        }
    }

    async fn fetch_page(&self, url: &str) -> Result<String> {
        let resp = self
            .http
            .get(url)
            .header("User-Agent", GIS_UA)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(ScraperError::HttpStatus(status.as_u16()));
        }
        Ok(resp.text().await?)
    }

    /// Raw Google image search for one term (vnite gis).
    pub async fn gis(&self, term: &str) -> Result<Vec<ImageResult>> {
        let url = format!("{BASE}?udm=2&tbm=isch&q={}", urlencode(term));
        let body = self.fetch_page(&url).await?;
        Ok(extract_results(&body))
    }

    /// Search game images across media-hint terms, ranked by hit count then
    /// first-seen order (vnite searchGameImages).
    pub async fn search_game_images(
        &self,
        game_name: &str,
        prompt_terms: &[&str],
        limit: usize,
    ) -> Result<Vec<String>> {
        let name = normalize_term(game_name);
        let mut queries: Vec<String> = Vec::new();
        let mut seen_terms = std::collections::HashSet::new();
        for term in prompt_terms {
            let t = normalize_term(term);
            if t.is_empty() || !seen_terms.insert(t.clone()) {
                continue;
            }
            queries.push(format!("\"{name}\" {t}"));
        }
        if queries.is_empty() {
            if name.is_empty() {
                return Ok(Vec::new());
            }
            queries.push(format!("\"{name}\""));
        }

        // Collect results per query, then rank (pure, testable).
        let mut results_by_query: Vec<Vec<ImageResult>> = Vec::new();
        for query in queries {
            results_by_query.push(self.gis(&query).await.unwrap_or_default());
        }
        Ok(rank_urls(results_by_query, limit))
    }
}

/// Rank image URLs across queries by hit count, then first-seen order
/// (vnite searchGameImages merge). Pure so it can be tested offline.
fn rank_urls(results_by_query: Vec<Vec<ImageResult>>, limit: usize) -> Vec<String> {
    let mut ranked: HashMap<String, (usize, usize)> = HashMap::new();
    for results in results_by_query {
        for (order, result) in results.into_iter().take(limit).enumerate() {
            if result.url.is_empty() {
                continue;
            }
            let entry = ranked.entry(result.url).or_insert((0, order));
            entry.0 += 1;
            entry.1 = entry.1.min(order);
        }
    }
    let mut entries: Vec<(String, usize, usize)> = ranked
        .into_iter()
        .map(|(url, (hits, order))| (url, hits, order))
        .collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
    entries
        .into_iter()
        .take(limit)
        .map(|(url, _, _)| url)
        .collect()
}

/// Strip quotes and collapse whitespace (vnite normalizeGoogleSearchTerm).
fn normalize_term(term: &str) -> String {
    term.replace('"', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Decode `\uXXXX` escapes in extracted URLs (vnite unicodeToString).
fn unicode_to_string(content: &str) -> String {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"\\u([\dA-Fa-f]{4})").unwrap());
    re.replace_all(content, |caps: &regex::Captures| {
        u32::from_str_radix(&caps[1], 16)
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string())
            .unwrap_or_default()
    })
    .into_owned()
}

/// Extract image results from the embedded JSON arrays (vnite REGEX).
fn extract_results(content: &str) -> Vec<ImageResult> {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re =
        RE.get_or_init(|| regex::Regex::new(r#"\["(https?://[^"]+)",(\d+),(\d+)\],null"#).unwrap());
    re.captures_iter(content)
        .map(|c| ImageResult {
            url: unicode_to_string(&c[1]),
            height: c[2].parse().unwrap_or(0),
            width: c[3].parse().unwrap_or(0),
        })
        .collect()
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_image_results() {
        let html = r#"stuff ["https://example.com/a.jpg",600,800],null more ["https://x.com/b.png",100,200],null"#;
        let results = extract_results(html);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].url, "https://example.com/a.jpg");
        assert_eq!(results[0].height, 600);
        assert_eq!(results[0].width, 800);
    }

    #[test]
    fn decodes_unicode_escapes() {
        assert_eq!(
            unicode_to_string(r"https://x.com/\u0041\u0042"),
            "https://x.com/AB"
        );
    }

    #[test]
    fn normalizes_terms() {
        assert_eq!(normalize_term(r#"  "hello   world"  "#), "hello world");
    }

    fn img(url: &str) -> ImageResult {
        ImageResult {
            url: url.into(),
            height: 1,
            width: 1,
        }
    }

    #[test]
    fn ranks_by_hit_count_then_order() {
        // "a" appears in both queries (2 hits) → first.
        // Among 1-hit urls, best seen order decides: d(order 0) < b(1) < c(2).
        let q1 = vec![img("a"), img("b"), img("c")];
        let q2 = vec![img("d"), img("a")];
        let ranked = rank_urls(vec![q1, q2], 30);
        assert_eq!(ranked, vec!["a", "d", "b", "c"]);
    }

    #[test]
    fn rank_respects_limit_and_skips_empty() {
        let q1 = vec![img("a"), img("b"), img("c")];
        assert_eq!(rank_urls(vec![q1], 2), vec!["a", "b"]); // limit 2
        // Empty URLs are skipped; take(limit) runs before filtering (vnite
        // slice-then-filter), so an empty entry consumes a slot.
        let q2 = vec![img(""), img("a")];
        assert_eq!(rank_urls(vec![q2], 30), vec!["a"]);
    }
}
