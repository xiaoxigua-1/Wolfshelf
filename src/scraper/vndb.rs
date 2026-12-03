//! VNDB scraper — ported from vnite `providers/vndb/common.ts`.
//!
//! Uses the official VNDB HTTPS API (POST https://api.vndb.org/kana/vn).
//! Pitfalls handled: rating is a 10–100 Bayesian score → /10; tags filtered by
//! spoiler level; description is BBCode-ish → converted to HTML (parser.ts).

use serde::Deserialize;
use serde_json::{Value, json};

use super::common::{GameMetadata, RelatedSite, Result, ScraperError, SearchResult, http_client};

const ENDPOINT: &str = "https://api.vndb.org/kana/vn";

#[derive(Debug, Deserialize)]
struct VndbResponse<T> {
    #[serde(default = "Vec::new")]
    results: Vec<T>,
}

#[derive(Debug, Clone, Deserialize)]
struct Title {
    #[serde(default)]
    main: bool,
    title: String,
    #[serde(default)]
    lang: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Developer {
    name: String,
    #[serde(default)]
    original: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Tag {
    #[serde(default)]
    rating: f64,
    name: String,
    #[serde(default)]
    spoiler: u8,
}

#[derive(Debug, Clone, Deserialize)]
struct ExtLink {
    label: String,
    url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct BasicInfo {
    id: String,
    titles: Vec<Title>,
    #[serde(default)]
    released: String,
    #[serde(default)]
    developers: Vec<Developer>,
}

#[derive(Debug, Clone, Deserialize)]
struct DetailInfo {
    id: String,
    titles: Vec<Title>,
    #[serde(default)]
    released: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    developers: Vec<Developer>,
    #[serde(default)]
    tags: Vec<Tag>,
    #[serde(default)]
    extlinks: Vec<ExtLink>,
}

#[derive(Debug, Deserialize)]
struct RatingInfo {
    #[serde(default)]
    rating: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct ImageInfo {
    #[serde(default)]
    image: Option<ImageUrl>,
}
#[derive(Debug, Deserialize)]
struct ImageUrl {
    url: String,
}

#[derive(Debug, Deserialize)]
struct ScreenshotsInfo {
    #[serde(default)]
    screenshots: Vec<ImageUrl>,
}

pub struct VndbClient {
    http: reqwest::Client,
    /// Preferred title language code (e.g. "zh-Hans", "ja", "en").
    language: String,
    /// Max spoiler level to include: 0 = none, 1 = minor, 2 = all.
    spoiler_level: u8,
}

impl Default for VndbClient {
    fn default() -> Self {
        Self::new("en", 0)
    }
}

impl VndbClient {
    pub fn new(language: impl Into<String>, spoiler_level: u8) -> Self {
        Self {
            http: http_client(10),
            language: language.into(),
            spoiler_level,
        }
    }

    async fn post<T: serde::de::DeserializeOwned>(&self, body: Value) -> Result<Vec<T>> {
        let resp = self
            .http
            .post(ENDPOINT)
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(ScraperError::HttpStatus(status.as_u16()));
        }
        Ok(resp.json::<VndbResponse<T>>().await?.results)
    }

    fn main_title(titles: &[Title]) -> String {
        titles
            .iter()
            .find(|t| t.main)
            .or_else(|| titles.first())
            .map(|t| t.title.clone())
            .unwrap_or_default()
    }

    pub async fn search(&self, name: &str) -> Result<Vec<SearchResult>> {
        let results: Vec<BasicInfo> = self
            .post(json!({
                "filters": ["search", "=", name],
                "fields": "titles.main,titles.title,released,developers.name,id",
                "sort": "searchrank",
                "results": 30
            }))
            .await?;
        Ok(results
            .into_iter()
            .map(|g| SearchResult {
                id: g.id,
                name: Self::main_title(&g.titles),
                release_date: g.released,
                developers: g.developers.into_iter().map(|d| d.name).collect(),
            })
            .collect())
    }

    /// Bayesian rating on a 0–10 scale (vnite getVNScore).
    pub async fn score(&self, vn_id: &str) -> Result<Option<f64>> {
        let id = format_id(vn_id);
        let results: Vec<RatingInfo> = self
            .post(json!({ "filters": ["id", "=", id], "fields": "rating", "results": 1 }))
            .await?;
        Ok(results.first().and_then(|r| r.rating).map(|r| r / 10.0))
    }

    pub async fn metadata(&self, vn_id: &str) -> Result<Option<GameMetadata>> {
        let id = format_id(vn_id);
        let results: Vec<DetailInfo> = self
            .post(json!({
                "filters": ["id", "=", id],
                "fields": "titles.main,titles.title,titles.lang,released,description,developers.name,developers.original,tags.rating,tags.name,tags.spoiler,extlinks.label,extlinks.url"
            }))
            .await?;
        let Some(vn) = results.into_iter().next() else {
            return Ok(None);
        };
        Ok(Some(build_metadata(
            &vn,
            &self.language,
            self.spoiler_level,
            &id,
        )))
    }

    pub async fn cover(&self, vn_id: &str) -> Result<String> {
        let id = format_id(vn_id);
        let results: Vec<ImageInfo> = self
            .post(json!({ "filters": ["id", "=", id], "fields": "image.url", "results": 1 }))
            .await?;
        Ok(results
            .into_iter()
            .next()
            .and_then(|r| r.image)
            .map(|i| i.url)
            .unwrap_or_default())
    }

    pub async fn backgrounds(&self, vn_id: &str) -> Result<Vec<String>> {
        let id = format_id(vn_id);
        let results: Vec<ScreenshotsInfo> = self
            .post(json!({ "filters": ["id", "=", id], "fields": "screenshots.url", "results": 1 }))
            .await?;
        Ok(results
            .into_iter()
            .next()
            .map(|r| r.screenshots.into_iter().map(|s| s.url).collect())
            .unwrap_or_default())
    }

    pub async fn exists(&self, vn_id: &str) -> Result<bool> {
        let id = format_id(vn_id);
        let results: Vec<BasicInfo> = self
            .post(json!({ "filters": ["id", "=", id], "fields": "id", "results": 1 }))
            .await?;
        Ok(!results.is_empty())
    }
}

fn format_id(vn_id: &str) -> String {
    if vn_id.starts_with('v') {
        vn_id.to_string()
    } else {
        format!("v{vn_id}")
    }
}

/// Pure metadata assembly (testable offline): title selection, spoiler-filtered
/// tags sorted by rating, developer original names, extlinks + VNDB link.
fn build_metadata(vn: &DetailInfo, language: &str, spoiler_level: u8, id: &str) -> GameMetadata {
    let name = vn
        .titles
        .iter()
        .find(|t| t.lang == language)
        .or_else(|| vn.titles.iter().find(|t| t.main))
        .or_else(|| vn.titles.first())
        .map(|t| t.title.clone())
        .unwrap_or_default();
    let original_name = VndbClient::main_title(&vn.titles);
    let mut tags: Vec<&Tag> = vn
        .tags
        .iter()
        .filter(|t| t.spoiler <= spoiler_level)
        .collect();
    tags.sort_by(|a, b| b.rating.total_cmp(&a.rating));
    let mut related_sites: Vec<RelatedSite> = vn
        .extlinks
        .iter()
        .map(|l| RelatedSite {
            label: l.label.clone(),
            url: l.url.clone(),
        })
        .collect();
    related_sites.push(RelatedSite {
        label: "VNDB".into(),
        url: format!("https://vndb.org/{id}"),
    });
    GameMetadata {
        name,
        original_name,
        release_date: vn.released.clone(),
        description: format_description(&vn.description),
        developers: vn
            .developers
            .iter()
            .map(|d| d.original.clone().unwrap_or_else(|| d.name.clone()))
            .collect(),
        publishers: Vec::new(),
        genres: Vec::new(),
        tags: tags.into_iter().map(|t| t.name.clone()).collect(),
        related_sites,
    }
}

/// Convert VNDB's BBCode-ish description to HTML (vnite parser.ts formatDescription).
pub fn format_description(description: &str) -> String {
    use std::sync::OnceLock;
    static URL: OnceLock<regex::Regex> = OnceLock::new();
    static B: OnceLock<regex::Regex> = OnceLock::new();
    static SPOILER: OnceLock<regex::Regex> = OnceLock::new();
    let url = URL.get_or_init(|| regex::Regex::new(r"\[url=(.*?)\](.*?)\[/url\]").unwrap());
    let b = B.get_or_init(|| regex::Regex::new(r"\[b\](.*?)\[/b\]").unwrap());
    let spoiler =
        SPOILER.get_or_init(|| regex::Regex::new(r"\[spoiler\](.*?)\[/spoiler\]").unwrap());
    let formatted = description.replace('\n', "<br>\n");
    let formatted = url.replace_all(&formatted, r#"<a href="$1" target="_blank">$2</a>"#);
    let formatted = b.replace_all(&formatted, "<strong>$1</strong>");
    spoiler
        .replace_all(
            &formatted,
            "<details><summary>Spoiler</summary>$1</details>",
        )
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_id() {
        assert_eq!(format_id("17"), "v17");
        assert_eq!(format_id("v17"), "v17");
    }

    #[test]
    fn formats_description() {
        let input = "[url=https://x.com]link[/url] and [b]bold[/b]\nline2";
        let out = format_description(input);
        assert!(out.contains(r#"<a href="https://x.com" target="_blank">link</a>"#));
        assert!(out.contains("<strong>bold</strong>"));
        assert!(out.contains("<br>"));
    }

    #[test]
    fn picks_main_title() {
        let titles = vec![
            Title {
                main: false,
                title: "Alt".into(),
                lang: "en".into(),
            },
            Title {
                main: true,
                title: "Main".into(),
                lang: "ja".into(),
            },
        ];
        assert_eq!(VndbClient::main_title(&titles), "Main");
    }

    fn sample_vn() -> DetailInfo {
        serde_json::from_value(json!({
            "id": "v17",
            "titles": [
                {"main": true, "title": "Original", "lang": "ja"},
                {"main": false, "title": "English", "lang": "en"}
            ],
            "released": "2004-01-30",
            "description": "[b]desc[/b]",
            "developers": [{"name": "Key", "original": "Visual Arts"}],
            "tags": [
                {"name": "SpoilerTag", "rating": 3.0, "spoiler": 2},
                {"name": "LowTag", "rating": 2.0, "spoiler": 0},
                {"name": "HighTag", "rating": 3.0, "spoiler": 0}
            ],
            "extlinks": [{"label": "Official", "url": "https://x.jp"}]
        }))
        .unwrap()
    }

    #[test]
    fn builds_metadata_titles_and_developers() {
        let vn = sample_vn();
        // English UI → English title; original name = main title.
        let meta = build_metadata(&vn, "en", 0, "v17");
        assert_eq!(meta.name, "English");
        assert_eq!(meta.original_name, "Original");
        assert_eq!(meta.release_date, "2004-01-30");
        assert_eq!(meta.developers, vec!["Visual Arts"]); // original preferred
        assert!(meta.description.contains("<strong>desc</strong>"));
        assert_eq!(meta.related_sites.len(), 2); // extlink + VNDB
        // Unknown language → falls back to main title.
        let meta2 = build_metadata(&vn, "fr", 0, "v17");
        assert_eq!(meta2.name, "Original");
    }

    #[test]
    fn spoiler_filter_and_tag_sort() {
        let vn = sample_vn();
        // level 0 → only spoiler==0 tags, sorted by rating desc.
        let meta0 = build_metadata(&vn, "en", 0, "v17");
        assert_eq!(meta0.tags, vec!["HighTag", "LowTag"]);
        // level 2 → all tags; SpoilerTag(3.0) ties HighTag(3.0), stable order.
        let meta2 = build_metadata(&vn, "en", 2, "v17");
        assert_eq!(meta2.tags.len(), 3);
        assert!(meta2.tags.contains(&"SpoilerTag".to_string()));
    }
}
