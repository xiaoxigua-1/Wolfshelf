//! FANZA (DMM dlsoft) scraper — ported from vnite `providers/fanza/common.ts`.
//!
//! Pitfalls handled: FANZA gates content behind an age check, so every request
//! carries `age_check_done=1; age_check_new_origin=1; ckcy=1` plus a random
//! `guest_id` cookie (vnite generateRandomFanzaId). 30s timeout (slow site).

use std::sync::OnceLock;

use scraper::{Html, Selector};

use super::common::{GameMetadata, Result, ScraperError, SearchResult, UA, http_client};

const BASE: &str = "https://dlsoft.dmm.co.jp";

/// Random 16-char guest id: 14 letters + "__" (vnite generateRandomFanzaId).
fn guest_id() -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    let mut out = String::with_capacity(16);
    for _ in 0..14 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        out.push(LETTERS[(state >> 33) as usize % LETTERS.len()] as char);
    }
    out.push_str("__");
    out
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("valid selector")
}

fn text_of(el: scraper::ElementRef<'_>) -> String {
    el.text().collect::<String>().trim().to_string()
}

pub struct FanzaClient {
    http: reqwest::Client,
}

impl Default for FanzaClient {
    fn default() -> Self {
        Self::new()
    }
}

impl FanzaClient {
    pub fn new() -> Self {
        Self {
            http: http_client(30),
        }
    }

    async fn get_html(&self, url: &str) -> Result<String> {
        let resp = self
            .http
            .get(url)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("Referer", format!("{BASE}/"))
            .header("User-Agent", UA)
            .header(
                "Cookie",
                format!(
                    "age_check_done=1; age_check_new_origin=1; ckcy=1; guest_id={}",
                    guest_id()
                ),
            )
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(ScraperError::HttpStatus(status.as_u16()));
        }
        Ok(resp.text().await?)
    }

    /// Search pcgame titles (vnite searchFanzaGames).
    pub async fn search(&self, name: &str) -> Result<Vec<SearchResult>> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{BASE}/search?service=pcgame&searchstr={}", urlencode(name));
        let html = self.get_html(&url).await?;
        Ok(parse_search(&html))
    }

    pub async fn metadata(&self, id: &str) -> Result<Option<GameMetadata>> {
        let url = format!("{BASE}/detail/{id}");
        let html = match self.get_html(&url).await {
            Ok(html) => html,
            Err(e) if e.is_404() => return Ok(None),
            Err(e) => return Err(e),
        };
        Ok(Some(parse_metadata(&html)))
    }

    pub async fn exists(&self, id: &str) -> Result<bool> {
        match self.get_html(&format!("{BASE}/detail/{id}")).await {
            Ok(_) => Ok(true),
            Err(e) if e.is_404() => Ok(false),
            Err(e) => Err(e),
        }
    }
}

fn parse_search(html: &str) -> Vec<SearchResult> {
    static ID_RE: OnceLock<regex::Regex> = OnceLock::new();
    let id_re = ID_RE.get_or_init(|| regex::Regex::new(r"/detail/(\w+)/").unwrap());
    let doc = Html::parse_document(html);
    let item = sel("ul.component-legacy-productTile > li.component-legacy-productTile__item");
    let anchor = sel("a.component-legacy-productTile__detailLink");
    let title = sel("span.component-legacy-productTile__title");
    let mut results = Vec::new();
    for el in doc.select(&item) {
        let Some(a) = el.select(&anchor).next() else {
            continue;
        };
        let id = a
            .value()
            .attr("href")
            .and_then(|h| id_re.captures(h))
            .map(|c| c[1].to_string())
            .unwrap_or_default();
        let name = a.select(&title).next().map(text_of).unwrap_or_default();
        if !id.is_empty() && !name.is_empty() {
            results.push(SearchResult {
                id,
                name,
                release_date: String::new(),
                developers: Vec::new(),
            });
        }
    }
    results
}

fn parse_metadata(html: &str) -> GameMetadata {
    let doc = Html::parse_document(html);
    let name = doc
        .select(&sel("h1.productTitle__item"))
        .next()
        .map(text_of)
        .unwrap_or_default();
    // Brand: the table cell following the one containing "ブランド".
    let mut brand = String::new();
    let left = sel("div.contentsDetailTop__tableDataLeft");
    for el in doc.select(&left) {
        if text_of(el).contains("ブランド") {
            let mut sib = el.next_sibling();
            while let Some(node) = sib {
                if let Some(next) = scraper::ElementRef::wrap(node) {
                    brand = text_of(next);
                    break;
                }
                sib = node.next_sibling();
            }
            break;
        }
    }
    let description = doc
        .select(&sel("section.universalSection div.area-detail-read p"))
        .next()
        .map(|el| el.inner_html())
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
    fn guest_id_shape() {
        let id = guest_id();
        assert_eq!(id.len(), 16);
        assert!(id.ends_with("__"));
        assert!(id[..14].chars().all(|c| c.is_ascii_alphabetic()));
    }

    #[test]
    fn parses_search() {
        let html = r#"
        <ul class="component-legacy-productTile">
          <li class="component-legacy-productTile__item">
            <a class="component-legacy-productTile__detailLink" href="/detail/abc_123/">
              <span class="component-legacy-productTile__title">Test Game</span>
            </a>
          </li>
        </ul>"#;
        let results = parse_search(html);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, "abc_123");
        assert_eq!(results[0].name, "Test Game");
    }

    #[test]
    fn parses_metadata() {
        let html = r#"
        <h1 class="productTitle__item">FANZA Game</h1>
        <div class="contentsDetailTop__table">
          <div class="contentsDetailTop__tableDataLeft">ブランド</div>
          <div class="contentsDetailTop__tableDataRight">BrandX</div>
        </div>
        <section class="universalSection"><div class="area-detail-read"><p>Some <b>desc</b></p></div></section>"#;
        let meta = parse_metadata(html);
        assert_eq!(meta.name, "FANZA Game");
        assert_eq!(meta.original_name, "FANZA Game");
        assert_eq!(meta.developers, vec!["BrandX"]);
        assert!(meta.description.contains("Some <b>desc</b>"));
    }
}
