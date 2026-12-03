//! Steam scraper — ported from vnite `providers/steam/common.ts`.
//!
//! Pitfalls handled (from vnite):
//! - appdetails responses are matched by `data.steam_appid`, NOT the outer key
//!   (the outer key has occasionally differed from the requested id).
//! - Region fallback: try preferred country then HK/US/JP; a failed request is
//!   not treated as "app unavailable".
//! - Metacritic score is on a 0–100 scale → divide by 10.
//! - Cover/hero/logo URLs are probed with HEAD before being returned.

use std::collections::HashMap;

use serde::Deserialize;

use super::common::{GameMetadata, RelatedSite, Result, ScraperError, SearchResult, http_client};

const STORE: &str = "https://store.steampowered.com";
const CDN: &str = "https://steamcdn-a.akamaihd.net";
const FALLBACK_CC: [&str; 3] = ["HK", "US", "JP"];

#[derive(Debug, Deserialize)]
struct StoreSearchResponse {
    #[serde(default)]
    items: Vec<StoreSearchItem>,
}

#[derive(Debug, Deserialize)]
struct StoreSearchItem {
    id: u64,
    name: String,
}

#[derive(Debug, Deserialize)]
struct AppDetailsEntry {
    #[serde(default)]
    success: bool,
    data: Option<AppDetailsData>,
}

#[derive(Debug, Clone, Deserialize)]
struct AppDetailsData {
    steam_appid: u64,
    name: String,
    #[serde(default)]
    detailed_description: String,
    #[serde(default)]
    about_the_game: String,
    #[serde(default)]
    short_description: String,
    #[serde(default)]
    developers: Vec<String>,
    #[serde(default)]
    publishers: Vec<String>,
    #[serde(default)]
    genres: Vec<Genre>,
    #[serde(default)]
    release_date: ReleaseDate,
    #[serde(default)]
    website: Option<String>,
    #[serde(default)]
    header_image: String,
    #[serde(default)]
    metacritic: Option<Metacritic>,
    #[serde(default)]
    screenshots: Vec<Screenshot>,
}

#[derive(Debug, Clone, Deserialize)]
struct Genre {
    description: String,
}
#[derive(Debug, Clone, Default, Deserialize)]
struct ReleaseDate {
    #[serde(default)]
    date: String,
}
#[derive(Debug, Clone, Deserialize)]
struct Metacritic {
    #[serde(default)]
    score: Option<f64>,
    #[serde(default)]
    url: Option<String>,
}
#[derive(Debug, Clone, Deserialize)]
struct Screenshot {
    path_full: String,
}

pub struct SteamClient {
    http: reqwest::Client,
    /// Steam API language name, e.g. "english", "tchinese", "japanese".
    language: String,
    country_code: String,
}

impl Default for SteamClient {
    fn default() -> Self {
        Self::new("english", "US")
    }
}

impl SteamClient {
    pub fn new(language: impl Into<String>, country_code: impl Into<String>) -> Self {
        Self {
            http: http_client(10),
            language: language.into(),
            country_code: country_code.into(),
        }
    }

    fn candidate_cc(&self) -> Vec<String> {
        let mut codes = vec![self.country_code.clone()];
        for cc in FALLBACK_CC {
            if !codes.iter().any(|c| c.eq_ignore_ascii_case(cc)) {
                codes.push(cc.to_string());
            }
        }
        codes
    }

    /// Resolve appdetails, matching by `data.steam_appid` and falling back
    /// across regions (vnite resolveSteamAppDetails).
    async fn resolve_details(
        &self,
        app_id: &str,
        language: &str,
    ) -> Result<Option<AppDetailsData>> {
        let mut last_err = None;
        for cc in self.candidate_cc() {
            let url = format!("{STORE}/api/appdetails?appids={app_id}&l={language}&cc={cc}");
            match self.http.get(&url).send().await {
                Ok(resp) => {
                    if !resp.status().is_success() {
                        last_err = Some(ScraperError::HttpStatus(resp.status().as_u16()));
                        continue;
                    }
                    match resp.json::<HashMap<String, AppDetailsEntry>>().await {
                        Ok(map) => {
                            // Match by the authoritative inner steam_appid.
                            if let Some(entry) = map.into_values().find(|e| {
                                e.success
                                    && e.data
                                        .as_ref()
                                        .is_some_and(|d| d.steam_appid.to_string() == app_id)
                            }) {
                                return Ok(entry.data);
                            }
                        }
                        Err(e) => last_err = Some(e.into()),
                    }
                }
                Err(e) => last_err = Some(e.into()),
            }
        }
        match last_err {
            Some(e) => Err(e),
            None => Ok(None),
        }
    }

    /// Search the store, merging results across regions (vnite searchSteamGames).
    pub async fn search(&self, name: &str) -> Result<Vec<SearchResult>> {
        let term = urlencode(name);
        let mut merged: Vec<(u64, String)> = Vec::new();
        let mut last_err = None;
        for cc in self.candidate_cc() {
            let url = format!(
                "{STORE}/api/storesearch/?term={term}&l={}&cc={cc}",
                self.language
            );
            match self.http.get(&url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(data) = resp.json::<StoreSearchResponse>().await {
                        for item in data.items {
                            if !merged.iter().any(|(id, _)| *id == item.id) {
                                merged.push((item.id, item.name));
                            }
                        }
                    }
                }
                Ok(resp) => last_err = Some(ScraperError::HttpStatus(resp.status().as_u16())),
                Err(e) => last_err = Some(e.into()),
            }
        }
        if merged.is_empty() {
            if let Some(e) = last_err {
                return Err(e);
            }
            return Ok(Vec::new());
        }
        // Enrich with release date / developers (best-effort, like vnite).
        let mut results = Vec::new();
        for (id, name) in merged {
            let id_str = id.to_string();
            let details = self
                .resolve_details(&id_str, &self.language)
                .await
                .ok()
                .flatten();
            results.push(SearchResult {
                id: id_str,
                name,
                release_date: details
                    .as_ref()
                    .map(|d| d.release_date.date.clone())
                    .unwrap_or_default(),
                developers: details.map(|d| d.developers).unwrap_or_default(),
            });
        }
        Ok(results)
    }

    /// Metacritic score on a 0–10 scale (vnite getSteamScore).
    pub async fn score(&self, app_id: &str) -> Result<Option<f64>> {
        Ok(self
            .resolve_details(app_id, &self.language)
            .await?
            .and_then(|d| d.metacritic)
            .and_then(|m| m.score)
            .map(|s| s / 10.0))
    }

    pub async fn metadata(&self, app_id: &str) -> Result<Option<GameMetadata>> {
        let Some(data) = self.resolve_details(app_id, &self.language).await? else {
            return Ok(None);
        };
        // Original name = English name when the UI language differs.
        let original_name = if self.language != "english" {
            self.resolve_details(app_id, "english")
                .await?
                .map(|d| d.name)
                .unwrap_or_else(|| data.name.clone())
        } else {
            data.name.clone()
        };
        let tags = self.fetch_store_tags(app_id).await;
        Ok(Some(build_metadata(&data, original_name, tags, app_id)))
    }

    /// User tags scraped from the store page (vnite fetchStoreTags).
    async fn fetch_store_tags(&self, app_id: &str) -> Vec<String> {
        let url = format!("{STORE}/app/{app_id}");
        let Ok(resp) = self.http.get(&url).send().await else {
            return Vec::new();
        };
        let Ok(html) = resp.text().await else {
            return Vec::new();
        };
        parse_store_tags(&html)
    }

    async fn image_available(&self, url: &str) -> bool {
        self.http
            .head(url)
            .send()
            .await
            .map(|r| r.status() == reqwest::StatusCode::OK)
            .unwrap_or(false)
    }

    /// Vertical cover (library_600x900), probing localized then generic URLs.
    pub async fn cover(&self, app_id: &str) -> String {
        let candidates = [
            format!(
                "{CDN}/steam/apps/{app_id}/library_600x900_{}_2x.jpg",
                self.language
            ),
            format!(
                "{CDN}/steam/apps/{app_id}/library_600x900_{}.jpg",
                self.language
            ),
            format!("{CDN}/steam/apps/{app_id}/library_600x900_2x.jpg"),
            format!("{CDN}/steam/apps/{app_id}/library_600x900.jpg"),
        ];
        for url in candidates {
            if self.image_available(&url).await {
                return url;
            }
        }
        String::new()
    }

    /// Hero background + screenshots (vnite getGameBackgrounds).
    pub async fn backgrounds(&self, app_id: &str) -> Result<Vec<String>> {
        let mut urls = Vec::new();
        for hero in [
            format!("{CDN}/steam/apps/{app_id}/library_hero_2x.jpg"),
            format!("{CDN}/steam/apps/{app_id}/library_hero.jpg"),
        ] {
            if self.image_available(&hero).await {
                urls.push(hero);
                break;
            }
        }
        if let Some(data) = self.resolve_details(app_id, &self.language).await? {
            urls.extend(data.screenshots.into_iter().map(|s| s.path_full));
        }
        Ok(urls)
    }

    pub async fn header(&self, app_id: &str) -> Result<String> {
        Ok(self
            .resolve_details(app_id, &self.language)
            .await?
            .map(|d| d.header_image)
            .unwrap_or_default())
    }

    pub async fn exists(&self, app_id: &str) -> Result<bool> {
        Ok(self.resolve_details(app_id, "english").await?.is_some())
    }
}

/// Pure metadata assembly (testable offline): appdetails + original name + tags.
fn build_metadata(
    data: &AppDetailsData,
    original_name: String,
    tags: Vec<String>,
    app_id: &str,
) -> GameMetadata {
    let genres: Vec<String> = data.genres.iter().map(|g| g.description.clone()).collect();
    let description = if !data.detailed_description.is_empty() {
        data.detailed_description.clone()
    } else if !data.about_the_game.is_empty() {
        data.about_the_game.clone()
    } else {
        data.short_description.clone()
    };
    let mut related_sites = Vec::new();
    if let Some(site) = &data.website {
        related_sites.push(RelatedSite {
            label: "Official website".into(),
            url: site.clone(),
        });
    }
    if let Some(mc) = &data.metacritic
        && let Some(url) = &mc.url
    {
        related_sites.push(RelatedSite {
            label: "Metacritic".into(),
            url: url.clone(),
        });
    }
    related_sites.push(RelatedSite {
        label: "Steam".into(),
        url: format!("{STORE}/app/{app_id}"),
    });
    GameMetadata {
        name: data.name.clone(),
        original_name,
        release_date: data.release_date.date.clone(),
        description,
        developers: data.developers.clone(),
        publishers: data.publishers.clone(),
        genres: genres.clone(),
        tags: if tags.is_empty() { genres } else { tags },
        related_sites,
    }
}

/// Extract user tags from store-page HTML (vnite fetchStoreTags regex).
fn parse_store_tags(html: &str) -> Vec<String> {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r#"class="app_tag"[^>]*>([^<]+)</a>"#).unwrap());
    re.captures_iter(html)
        .map(|c| c[1].trim().to_string())
        .filter(|t| !t.is_empty() && t != "+")
        .collect()
}

/// Minimal percent-encoding for a query term (space → %20).
fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_terms() {
        assert_eq!(urlencode("hello world"), "hello%20world");
        assert_eq!(urlencode("ELDEN RING"), "ELDEN%20RING");
    }

    #[test]
    fn candidate_cc_dedups() {
        let client = SteamClient::new("english", "US");
        let cc = client.candidate_cc();
        assert_eq!(cc, vec!["US", "HK", "JP"]);
    }

    #[test]
    fn parses_appdetails_by_inner_id() {
        // Outer key differs from inner steam_appid — must match by inner id.
        let json = r#"{"999":{"success":true,"data":{"steam_appid":1245620,"name":"ELDEN RING","metacritic":{"score":96}}}}"#;
        let map: HashMap<String, AppDetailsEntry> = serde_json::from_str(json).unwrap();
        let found = map.into_values().find(|e| {
            e.success
                && e.data
                    .as_ref()
                    .is_some_and(|d| d.steam_appid.to_string() == "1245620")
        });
        assert!(found.is_some());
        assert_eq!(
            found.unwrap().data.unwrap().metacritic.unwrap().score,
            Some(96.0)
        );
    }

    #[test]
    fn parses_store_tags() {
        let html = r#"<a class="app_tag" href="x">Action</a> <a class="app_tag">RPG</a> <a class="app_tag">+</a>"#;
        assert_eq!(parse_store_tags(html), vec!["Action", "RPG"]);
    }

    #[test]
    fn builds_metadata_from_appdetails() {
        let json = r#"{
            "steam_appid": 1245620, "name": "ELDEN RING",
            "detailed_description": "Full desc", "about_the_game": "About",
            "developers": ["FromSoftware"], "publishers": ["Bandai"],
            "genres": [{"description": "Action"}, {"description": "RPG"}],
            "release_date": {"date": "2022-02-25"},
            "website": "https://eldenring.com",
            "metacritic": {"score": 96, "url": "https://mc/elden"}
        }"#;
        let data: AppDetailsData = serde_json::from_str(json).unwrap();
        // No store tags → falls back to genres.
        let meta = build_metadata(&data, "ELDEN RING".into(), Vec::new(), "1245620");
        assert_eq!(meta.name, "ELDEN RING");
        assert_eq!(meta.release_date, "2022-02-25");
        assert_eq!(meta.description, "Full desc");
        assert_eq!(meta.developers, vec!["FromSoftware"]);
        assert_eq!(meta.genres, vec!["Action", "RPG"]);
        assert_eq!(meta.tags, vec!["Action", "RPG"]); // genres fallback
        assert_eq!(meta.related_sites.len(), 3); // website + metacritic + steam
        // With store tags → tags win over genres.
        let meta2 = build_metadata(
            &data,
            "ELDEN RING".into(),
            vec!["Souls-like".into()],
            "1245620",
        );
        assert_eq!(meta2.tags, vec!["Souls-like"]);
    }

    #[test]
    fn description_fallback_order() {
        let json =
            r#"{"steam_appid":1,"name":"X","about_the_game":"About","short_description":"Short"}"#;
        let data: AppDetailsData = serde_json::from_str(json).unwrap();
        let meta = build_metadata(&data, "X".into(), Vec::new(), "1");
        assert_eq!(meta.description, "About"); // detailed empty → about_the_game
    }
}
