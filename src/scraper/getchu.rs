//! Getchu scraper — ported from vnite `providers/getchu/common.ts`.
//!
//! Pitfalls handled (from vnite):
//! - Getchu is **EUC-JP**, not UTF-8: the search term must be EUC-JP
//!   percent-encoded and the response decoded from EUC-JP (encoding_rs).
//! - Age gate cookie `getchu_adalt_flag=getchu.com`.
//! - Titles mix half/full-width punctuation → strip punctuation before search.
//! - 30s timeout (Getchu search is slow).

use std::sync::OnceLock;

use scraper::{Html, Selector};

use super::common::{GameMetadata, Result, ScraperError, SearchResult, UA, http_client};

const BASE: &str = "https://www.getchu.com";

/// Strip half/full-width punctuation (vnite removePunctuations).
fn remove_punctuations(input: &str) -> String {
    const FULLWIDTH: &str =
        "！＂＃＄％＆＇（）＊＋，－．／：；＜＝＞？＠［＼］＾＿｀｛｜｝～。、・";
    let replaced: String = input
        .chars()
        .map(|c| {
            if c.is_ascii_punctuation() || FULLWIDTH.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    replaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Percent-encode a term as EUC-JP bytes (vnite Encoding.convert + urlEncode).
fn eucjp_urlencode(s: &str) -> String {
    let (bytes, _, _) = encoding_rs::EUC_JP.encode(s);
    let mut out = String::new();
    for b in bytes.iter() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("valid selector")
}

fn text_of(el: scraper::ElementRef<'_>) -> String {
    el.text().collect::<String>().trim().to_string()
}

pub struct GetchuClient {
    http: reqwest::Client,
}

impl Default for GetchuClient {
    fn default() -> Self {
        Self::new()
    }
}

impl GetchuClient {
    pub fn new() -> Self {
        Self {
            http: http_client(30),
        }
    }

    /// GET a page and decode the body from EUC-JP.
    async fn get_html(&self, url: &str) -> Result<String> {
        let resp = self
            .http
            .get(url)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("Referer", format!("{BASE}/top.html"))
            .header("User-Agent", UA)
            .header("Cookie", "getchu_adalt_flag=getchu.com")
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(ScraperError::HttpStatus(status.as_u16()));
        }
        let bytes = resp.bytes().await?;
        let (text, _, had_errors) = encoding_rs::EUC_JP.decode(&bytes);
        if had_errors {
            // Fall back to lossy UTF-8 rather than failing outright.
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
        Ok(text.into_owned())
    }

    pub async fn search(&self, name: &str) -> Result<Vec<SearchResult>> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(Vec::new());
        }
        let term = eucjp_urlencode(&remove_punctuations(name));
        let url = format!(
            "{BASE}/php/search.phtml?search_title={term}&list_count=30&sort=title&sort2=down&genre=pc_soft&list_type=list&search=search"
        );
        let html = self.get_html(&url).await?;
        Ok(parse_search(&html))
    }

    pub async fn metadata(&self, id: &str) -> Result<Option<GameMetadata>> {
        let url = format!("{BASE}/soft.phtml?id={id}");
        let html = match self.get_html(&url).await {
            Ok(html) => html,
            Err(e) if e.is_404() => return Ok(None),
            Err(e) => return Err(e),
        };
        Ok(Some(parse_metadata(&html)))
    }

    pub async fn exists(&self, id: &str) -> Result<bool> {
        match self.get_html(&format!("{BASE}/soft.phtml?id={id}")).await {
            Ok(_) => Ok(true),
            Err(e) if e.is_404() => Ok(false),
            Err(e) => Err(e),
        }
    }
}

fn parse_search(html: &str) -> Vec<SearchResult> {
    static ID_RE: OnceLock<regex::Regex> = OnceLock::new();
    static DATE_RE: OnceLock<regex::Regex> = OnceLock::new();
    let id_re = ID_RE.get_or_init(|| regex::Regex::new(r"soft\.phtml\?id=(\d+)$").unwrap());
    let date_re =
        DATE_RE.get_or_init(|| regex::Regex::new(r"発売日：(\d{4}/\d{2}/\d{2})").unwrap());
    let doc = Html::parse_document(html);
    let block = sel("div#detail_block table > tbody");
    let first_link = sel("tr:first-child > td > a:first-child");
    let mut results = Vec::new();
    for el in doc.select(&block) {
        let Some(a) = el.select(&first_link).next() else {
            continue;
        };
        let name = text_of(a);
        let id = a
            .value()
            .attr("href")
            .and_then(|h| id_re.captures(h))
            .map(|c| c[1].to_string())
            .unwrap_or_default();
        // Brand + release date live in the second row's <p>.
        let p_sel = sel("tr:nth-child(2) > td > p");
        let p = el.select(&p_sel).next();
        let brand = p
            .and_then(|p| p.select(&sel("a:first-child")).next())
            .map(text_of)
            .unwrap_or_default();
        let release_date = p
            .map(text_of)
            .and_then(|t| date_re.captures(&t).map(|c| c[1].replace('/', "-")))
            .unwrap_or_default();
        if !id.is_empty() && !name.is_empty() {
            results.push(SearchResult {
                id,
                name,
                release_date,
                developers: if brand.is_empty() {
                    Vec::new()
                } else {
                    vec![brand]
                },
            });
        }
    }
    results
}

fn parse_metadata(html: &str) -> GameMetadata {
    let doc = Html::parse_document(html);
    let name = doc
        .select(&sel("h1#soft-title"))
        .next()
        .map(text_of)
        .unwrap_or_default();
    let brand = doc
        .select(&sel("a#brandsite"))
        .next()
        .map(text_of)
        .unwrap_or_default();
    let description = doc
        .select(&sel("div.tabletitle.tabletitle_1 + div > span"))
        .next()
        .map(text_of)
        .unwrap_or_default();
    GameMetadata {
        name: name.clone(),
        original_name: name,
        description,
        developers: if brand.is_empty() {
            Vec::new()
        } else {
            vec![brand]
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_punctuation() {
        assert_eq!(
            remove_punctuations("Game・Title！ ver.2"),
            "Game Title ver 2"
        );
        assert_eq!(remove_punctuations("Hello-World_foo"), "Hello World foo");
    }

    #[test]
    fn eucjp_encodes_japanese() {
        // "あ" in EUC-JP is 0xA4 0xA2.
        assert_eq!(eucjp_urlencode("あ"), "%A4%A2");
        assert_eq!(eucjp_urlencode("abc"), "abc");
    }

    #[test]
    fn parses_search() {
        let html = r#"
        <div id="detail_block"><table><tbody>
          <tr><td><a href="soft.phtml?id=12345">Test Game</a></td></tr>
          <tr><td><p><a>BrandX</a> 発売日：2024/01/20</p></td></tr>
        </tbody></table></div>"#;
        let results = parse_search(html);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "12345");
        assert_eq!(results[0].name, "Test Game");
        assert_eq!(results[0].developers, vec!["BrandX"]);
        assert_eq!(results[0].release_date, "2024-01-20");
    }

    #[test]
    fn parses_metadata() {
        let html = r#"
        <h1 id="soft-title">Getchu Game</h1>
        <a id="brandsite">BrandY</a>
        <div class="tabletitle tabletitle_1">Story</div>
        <div><span>A long description.</span></div>"#;
        let meta = parse_metadata(html);
        assert_eq!(meta.name, "Getchu Game");
        assert_eq!(meta.original_name, "Getchu Game");
        assert_eq!(meta.developers, vec!["BrandY"]);
        assert_eq!(meta.description, "A long description.");
    }
}
