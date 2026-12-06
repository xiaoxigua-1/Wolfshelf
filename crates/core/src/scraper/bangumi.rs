//! Bangumi (bgm.tv) scraper — ported from vnite `providers/bangumi/common.ts`.
//!
//! Pitfalls handled (from vnite):
//! - Bangumi requires a descriptive `User-Agent` (app/version + contact URL);
//!   requests without one may be rejected.
//! - **Optional API token**: when set, sent as `Authorization: Bearer <token>`
//!   (vnite reads VITE_BANGUMI_API_KEY; here it is a constructor parameter).
//!   Empty/whitespace tokens are treated as absent.
//! - Legacy search returns either `{list:[…]}` or `{code,error}`; code 404
//!   means "no results", not a transport failure.
//! - Infobox values are polymorphic: plain string (split by 、), array of
//!   strings, or array of `{k,v}` objects (take the first value of each).
//! - Bangumi has no screenshots; vnite fetches backgrounds from VNDB by name.

use serde::Deserialize;
use serde_json::Value;

use super::common::{GameMetadata, RelatedSite, Result, ScraperError, SearchResult, http_client};

const BASE: &str = "https://api.bgm.tv";
/// Bangumi asks for a descriptive UA identifying the app (vnite fetchBangumi).
const BANGUMI_UA: &str = "wolfshelf/wolfshelf/0.1.0 (https://github.com/wolfshelf/wolfshelf)";

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum SearchResponse {
    Ok {
        // No `serde(default)`: the Ok variant must require a real `list` key,
        // otherwise an error body `{code,error}` would match Ok with an empty list.
        list: Vec<SearchItem>,
    },
    Err {
        code: i32,
        #[serde(default)]
        error: String,
    },
}

#[derive(Debug, Deserialize)]
struct SearchItem {
    id: u64,
    name: String,
    #[serde(default)]
    name_cn: String,
    #[serde(default)]
    air_date: String,
    #[serde(default)]
    staff: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
struct InfoboxItem {
    key: String,
    value: Value,
}

#[derive(Debug, Deserialize)]
struct Subject {
    name: String,
    #[serde(default)]
    name_cn: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    infobox: Vec<InfoboxItem>,
    #[serde(default)]
    tags: Vec<SubjectTag>,
    #[serde(default)]
    rating: Option<Rating>,
    #[serde(default)]
    images: Option<Images>,
}

#[derive(Debug, Deserialize)]
struct SubjectTag {
    name: String,
}
#[derive(Debug, Deserialize)]
struct Rating {
    #[serde(default)]
    score: Option<f64>,
    #[serde(default)]
    total: u64,
}
#[derive(Debug, Deserialize)]
struct Images {
    #[serde(default)]
    large: Option<String>,
}

pub struct BangumiClient {
    http: reqwest::Client,
    /// Optional personal access token (https://next.bgm.tv/demo/access-token).
    token: Option<String>,
}

impl Default for BangumiClient {
    fn default() -> Self {
        Self::new(None)
    }
}

impl BangumiClient {
    /// `token` is optional: `None`, empty, or whitespace-only all mean
    /// "anonymous" (no Authorization header is sent).
    pub fn new(token: Option<String>) -> Self {
        let token = token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        Self {
            http: http_client(10),
            token,
        }
    }

    /// Builder-style token setter (for a settings UI field).
    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        let token = token.into().trim().to_string();
        self.token = if token.is_empty() { None } else { Some(token) };
        self
    }

    pub fn has_token(&self) -> bool {
        self.token.is_some()
    }

    async fn fetch<T: serde::de::DeserializeOwned>(
        &self,
        endpoint: &str,
        params: &[(&str, &str)],
    ) -> Result<T> {
        let mut req = self
            .http
            .get(format!("{BASE}/{endpoint}"))
            .query(params)
            .header("Accept", "application/json")
            .header("User-Agent", BANGUMI_UA);
        // Optional token: only attach the header when a token is configured.
        if let Some(token) = &self.token {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        let resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(ScraperError::HttpStatus(status.as_u16()));
        }
        Ok(resp.json::<T>().await?)
    }

    /// Search games (type=4) via the legacy endpoint (vnite searchBangumiGames).
    pub async fn search(&self, name: &str) -> Result<Vec<SearchResult>> {
        let encoded = urlencode(name);
        let data: SearchResponse = self
            .fetch(
                &format!("search/subject/{encoded}"),
                &[("type", "4"), ("max_results", "25")],
            )
            .await?;
        let list = match data {
            SearchResponse::Ok { list } => list,
            SearchResponse::Err { code, error } => {
                if code == 404 {
                    return Ok(Vec::new());
                }
                return Err(ScraperError::Decode(format!(
                    "bangumi search error {code}: {error}"
                )));
            }
        };
        Ok(list
            .into_iter()
            .map(|g| {
                let name = if g.name_cn.trim().is_empty() {
                    g.name.clone()
                } else {
                    g.name_cn.clone()
                };
                SearchResult {
                    id: g.id.to_string(),
                    name,
                    release_date: g.air_date,
                    developers: search_developers(g.staff.as_ref()),
                }
            })
            .collect())
    }

    async fn subject(&self, id: &str) -> Result<Option<Subject>> {
        match self
            .fetch::<Subject>(&format!("v0/subjects/{id}"), &[])
            .await
        {
            Ok(subject) => Ok(Some(subject)),
            Err(e) if e.is_404() => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Rating already on a 0–10 scale; None when nobody rated (vnite getBangumiScore).
    pub async fn score(&self, id: &str) -> Result<Option<f64>> {
        Ok(self
            .subject(id)
            .await?
            .and_then(|s| s.rating)
            .filter(|r| r.total > 0)
            .and_then(|r| r.score))
    }

    pub async fn metadata(&self, id: &str) -> Result<Option<GameMetadata>> {
        let Some(game) = self.subject(id).await? else {
            return Ok(None);
        };
        Ok(Some(build_metadata(&game, id)))
    }

    pub async fn cover(&self, id: &str) -> Result<String> {
        Ok(self
            .subject(id)
            .await?
            .and_then(|s| s.images)
            .and_then(|i| i.large)
            .unwrap_or_default())
    }

    /// Bangumi has no screenshots — vnite delegates to VNDB by the original name.
    pub async fn backgrounds(&self, id: &str) -> Result<Vec<String>> {
        let Some(game) = self.subject(id).await? else {
            return Ok(Vec::new());
        };
        let vndb = super::vndb::VndbClient::default();
        let Ok(results) = vndb.search(&game.name).await else {
            return Ok(Vec::new());
        };
        let Some(first) = results.first() else {
            return Ok(Vec::new());
        };
        vndb.backgrounds(&first.id).await
    }

    pub async fn exists(&self, id: &str) -> Result<bool> {
        Ok(self.subject(id).await?.is_some())
    }
}

/// vnite field-name candidates.
const DEVELOPER_FIELDS: [&str; 5] = ["开发", "游戏开发商", "开发商", "Developer", "Developers"];
const PUBLISHER_FIELDS: [&str; 4] = ["发行", "发行商", "Publisher", "Publishers"];
const GENRE_FIELDS: [&str; 2] = ["类型", "游戏类型"];

/// Pure metadata assembly (testable offline): name_cn preference, infobox
/// developers/publishers/genres, tags, websites + Bangumi link.
fn build_metadata(game: &Subject, id: &str) -> GameMetadata {
    let name = if game.name_cn.trim().is_empty() {
        game.name.clone()
    } else {
        game.name_cn.clone()
    };
    let mut related_sites = infobox_sites(&game.infobox);
    related_sites.push(RelatedSite {
        label: "Bangumi".into(),
        url: format!("https://bgm.tv/subject/{id}"),
    });
    GameMetadata {
        name,
        original_name: game.name.clone(),
        release_date: game.date.clone(),
        description: game.summary.clone(),
        developers: infobox_field(&game.infobox, &DEVELOPER_FIELDS, "、"),
        publishers: infobox_field(&game.infobox, &PUBLISHER_FIELDS, "、"),
        genres: infobox_field(&game.infobox, &GENRE_FIELDS, " / "),
        tags: game.tags.iter().map(|t| t.name.clone()).collect(),
        related_sites,
    }
}

/// Polymorphic infobox extraction (vnite getInfoboxField): first matching key;
/// string → split by separator, array of strings → as-is, array of objects →
/// first value of each object.
fn infobox_field(infobox: &[InfoboxItem], fields: &[&str], separator: &str) -> Vec<String> {
    for field in fields {
        let Some(entry) = infobox.iter().find(|i| i.key == *field) else {
            continue;
        };
        match &entry.value {
            Value::String(s) if !s.is_empty() => {
                return s
                    .split(separator)
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect();
            }
            Value::Array(arr) => {
                let mut out = Vec::new();
                for item in arr {
                    match item {
                        Value::String(s) if !s.is_empty() => out.push(s.clone()),
                        Value::Object(map) => {
                            if let Some(Value::String(s)) = map.values().next()
                                && !s.is_empty()
                            {
                                out.push(s.clone());
                            }
                        }
                        _ => {}
                    }
                }
                if !out.is_empty() {
                    return out;
                }
            }
            _ => {}
        }
    }
    Vec::new()
}

/// website field: array of `{k,v}` → label/url pairs, or a plain URL string.
fn infobox_sites(infobox: &[InfoboxItem]) -> Vec<RelatedSite> {
    let Some(entry) = infobox.iter().find(|i| i.key == "website") else {
        return Vec::new();
    };
    match &entry.value {
        Value::String(url) if !url.is_empty() => {
            vec![RelatedSite {
                label: "官方网站".into(),
                url: url.clone(),
            }]
        }
        Value::Array(arr) => arr
            .iter()
            .filter_map(|item| {
                let label = item.get("k").and_then(Value::as_str).unwrap_or("官方网站");
                let url = item.get("v").and_then(Value::as_str)?;
                Some(RelatedSite {
                    label: label.to_string(),
                    url: url.to_string(),
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Legacy search `staff` is best-effort: array of `{role,name}` with role
/// "developer" (vnite filters s.role === 'developer').
fn search_developers(staff: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(arr)) = staff else {
        return Vec::new();
    };
    arr.iter()
        .filter(|s| s.get("role").and_then(Value::as_str) == Some("developer"))
        .filter_map(|s| s.get("name").and_then(Value::as_str).map(str::to_string))
        .collect()
}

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
    use serde_json::json;

    fn item(key: &str, value: Value) -> InfoboxItem {
        InfoboxItem {
            key: key.to_string(),
            value,
        }
    }

    #[test]
    fn optional_token_normalization() {
        assert!(!BangumiClient::new(None).has_token());
        assert!(!BangumiClient::new(Some("".into())).has_token());
        assert!(!BangumiClient::new(Some("   ".into())).has_token());
        assert!(BangumiClient::new(Some(" abc ".into())).has_token());
        assert!(BangumiClient::default().with_token("tok").has_token());
        assert!(!BangumiClient::default().with_token("  ").has_token());
    }

    #[test]
    fn infobox_string_split() {
        let infobox = vec![item("开发", json!("Key、Visual Arts"))];
        assert_eq!(
            infobox_field(&infobox, &DEVELOPER_FIELDS, "、"),
            vec!["Key", "Visual Arts"]
        );
    }

    #[test]
    fn infobox_object_array_and_aliases() {
        let infobox = vec![item("游戏开发商", json!([{"v": "Key"}, {"v": "ANIPLEX"}]))];
        assert_eq!(
            infobox_field(&infobox, &DEVELOPER_FIELDS, "、"),
            vec!["Key", "ANIPLEX"]
        );
    }

    #[test]
    fn infobox_genre_separator() {
        let infobox = vec![item("游戏类型", json!("AVG / ADV"))];
        assert_eq!(
            infobox_field(&infobox, &GENRE_FIELDS, " / "),
            vec!["AVG", "ADV"]
        );
    }

    #[test]
    fn websites_kv_and_plain() {
        let kv = vec![item("website", json!([{"k": "官网", "v": "https://x.jp"}]))];
        let sites = infobox_sites(&kv);
        assert_eq!(sites[0].label, "官网");
        assert_eq!(sites[0].url, "https://x.jp");
        let plain = vec![item("website", json!("https://y.jp"))];
        assert_eq!(infobox_sites(&plain)[0].url, "https://y.jp");
    }

    #[test]
    fn search_response_variants() {
        let ok: SearchResponse =
            serde_json::from_value(json!({"list": [{"id": 1, "name": "A", "name_cn": "甲"}]}))
                .unwrap();
        assert!(matches!(ok, SearchResponse::Ok { list } if list.len() == 1));
        let err: SearchResponse =
            serde_json::from_value(json!({"code": 404, "error": "not found"})).unwrap();
        assert!(matches!(err, SearchResponse::Err { code: 404, .. }));
    }

    #[test]
    fn search_staff_developers() {
        let staff = json!([{"role": "developer", "name": "Key"}, {"role": "artist", "name": "X"}]);
        assert_eq!(search_developers(Some(&staff)), vec!["Key"]);
        assert!(search_developers(None).is_empty());
    }

    #[test]
    fn builds_metadata_from_subject() {
        let game: Subject = serde_json::from_value(json!({
            "name": "Original Name",
            "name_cn": "中文名称",
            "date": "2020-05-01",
            "summary": "A story.",
            "infobox": [
                {"key": "开发", "value": "Key、Visual Arts"},
                {"key": "发行", "value": [{"v": "ANIPLEX"}]},
                {"key": "游戏类型", "value": "AVG / ADV"},
                {"key": "website", "value": [{"k": "官网", "v": "https://x.jp"}]}
            ],
            "tags": [{"name": "galgame"}, {"name": "ADV"}]
        }))
        .unwrap();
        let meta = build_metadata(&game, "12345");
        assert_eq!(meta.name, "中文名称"); // name_cn preferred
        assert_eq!(meta.original_name, "Original Name");
        assert_eq!(meta.release_date, "2020-05-01");
        assert_eq!(meta.developers, vec!["Key", "Visual Arts"]);
        assert_eq!(meta.publishers, vec!["ANIPLEX"]);
        assert_eq!(meta.genres, vec!["AVG", "ADV"]);
        assert_eq!(meta.tags, vec!["galgame", "ADV"]);
        assert_eq!(meta.related_sites.len(), 2); // website + Bangumi
        assert_eq!(meta.related_sites[1].url, "https://bgm.tv/subject/12345");
    }

    #[test]
    fn name_falls_back_when_cn_empty() {
        let game: Subject =
            serde_json::from_value(json!({"name": "Only JP", "name_cn": "  "})).unwrap();
        let meta = build_metadata(&game, "1");
        assert_eq!(meta.name, "Only JP");
    }
}
