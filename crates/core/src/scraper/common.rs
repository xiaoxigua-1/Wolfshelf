//! Shared scraper types and helpers used by every provider
//! (vnite `@appTypes/utils` GameList/GameMetadata + scraper/request.ts).

use std::time::Duration;

/// Normalized scraper error (vnite `ScraperError`).
#[derive(Debug, thiserror::Error)]
pub enum ScraperError {
    #[error("request failed: {0}")]
    Request(#[from] reqwest::Error),
    #[error("http status {0}")]
    HttpStatus(u16),
    #[error("decode failed: {0}")]
    Decode(String),
}

impl ScraperError {
    pub fn is_404(&self) -> bool {
        matches!(self, Self::HttpStatus(404))
            || matches!(self, Self::Request(e) if e.status() == Some(reqwest::StatusCode::NOT_FOUND))
    }
}

pub type Result<T> = std::result::Result<T, ScraperError>;

/// One entry of a search result list (vnite `GameList` item).
#[derive(Debug, Clone, Default)]
pub struct SearchResult {
    pub id: String,
    pub name: String,
    pub release_date: String,
    pub developers: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RelatedSite {
    pub label: String,
    pub url: String,
}

/// Full work metadata (vnite `GameMetadata`).
#[derive(Debug, Clone, Default)]
pub struct GameMetadata {
    pub name: String,
    pub original_name: String,
    /// ISO `YYYY-MM-DD`, empty when unknown.
    pub release_date: String,
    /// Cleaned HTML (or plain text) description.
    pub description: String,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub related_sites: Vec<RelatedSite>,
}

/// Browser User-Agent shared by the HTML-scraping providers (vnite request.ts).
pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                      (KHTML, like Gecko) Chrome/96.0.4664.110 Safari/537.36";

/// Build a reqwest client with vnite's shared timeout (default 10s).
pub fn http_client(timeout_secs: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(UA)
        .build()
        .expect("reqwest client")
}

/// Normalize protocol-relative URLs (`//host/…` → `https://…`).
pub fn fix_url(url: &str) -> String {
    match url.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    }
}

/// Strip HTML tags to plain text (for descriptions rendered as text).
pub fn strip_html(html: &str) -> String {
    use std::sync::OnceLock;
    static TAG: OnceLock<regex::Regex> = OnceLock::new();
    static WS: OnceLock<regex::Regex> = OnceLock::new();
    let tag = TAG.get_or_init(|| regex::Regex::new(r"<[^>]+>").unwrap());
    let ws = WS.get_or_init(|| regex::Regex::new(r"\s{2,}").unwrap());
    let text = tag.replace_all(html, " ");
    ws.replace_all(text.trim(), " ").into_owned()
}

/// The scraper providers Wolfshelf supports (vnite providers/index.ts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
pub enum Provider {
    #[strum(serialize = "DLsite")]
    Dlsite,
    Steam,
    #[strum(serialize = "VNDB")]
    Vndb,
    #[strum(serialize = "FANZA")]
    Fanza,
    Getchu,
    Bangumi,
    Google,
}

impl Provider {
    /// Whether the provider can search by keyword (Google is images-only).
    pub fn searches_games(self) -> bool {
        !matches!(self, Self::Google)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixes_protocol_relative_urls() {
        assert_eq!(
            fix_url("//img.dlsite.jp/a.png"),
            "https://img.dlsite.jp/a.png"
        );
        assert_eq!(fix_url("https://x.com/a"), "https://x.com/a");
        assert_eq!(fix_url("/local/path"), "/local/path");
    }

    #[test]
    fn strips_html_to_text() {
        assert_eq!(strip_html("<p>Hello <b>world</b></p>"), "Hello world");
        assert_eq!(strip_html("  a   b  "), "a b");
        assert_eq!(strip_html(""), "");
    }

    #[test]
    fn provider_labels_and_capabilities() {
        assert_eq!(Provider::Bangumi.to_string(), "Bangumi");
        assert!(Provider::Steam.searches_games());
        assert!(!Provider::Google.searches_games()); // images-only
    }

    #[test]
    fn scraper_error_404_detection() {
        assert!(ScraperError::HttpStatus(404).is_404());
        assert!(!ScraperError::HttpStatus(500).is_404());
    }
}
