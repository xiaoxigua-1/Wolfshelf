//! DLsite scraper — ported from vnite `src/main/features/scraper/providers/dlsite`.
//!
//! API surface (mirrors vnite's common.ts):
//! - [`DlsiteClient::search`] — keyword search, or RJ/RE/VJ id extracted from name/path
//! - [`DlsiteClient::metadata`] — full work metadata from the product page
//! - [`DlsiteClient::score`] — rating via the ajax JSON API (0–10 scale)
//! - [`DlsiteClient::backgrounds`] / [`DlsiteClient::cover`] — image URLs
//! - [`DlsiteClient::exists`] — work existence check
//!
//! All requests carry a browser UA and `Cookie: adultchecked=1; locale=…`
//! (bypasses the age gate), with a 10s timeout, same as vnite.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use scraper::{Html, Selector};
use serde::Deserialize;

// Shared types live in `common`; re-exported here so existing
// `crate::scraper::dlsite::{GameMetadata, …}` import paths keep working.
pub use super::common::{GameMetadata, RelatedSite, Result, ScraperError, SearchResult};

/// DLsite UI locale. Determines the `locale` cookie/query and the localized
/// table headers used to locate metadata fields (vnite i18n scraper.json).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, strum::Display)]
pub enum Locale {
    #[strum(serialize = "ja")]
    Ja,
    #[default]
    #[strum(serialize = "zh-TW")]
    ZhTw,
    #[strum(serialize = "zh-CN")]
    ZhCn,
    #[strum(serialize = "en_US")]
    En,
    #[strum(serialize = "ko_KR")]
    Ko,
}

impl Locale {
    /// Map the app's UI language label to a DLsite locale, so tags and field
    /// labels come back in the language the user actually sees.
    pub fn from_language(language: &str) -> Self {
        let language = language.trim().to_lowercase();
        if language.contains('繁') || language.contains("traditional") || language == "zh-tw" {
            Self::ZhTw
        } else if language.contains('简')
            || language.contains('簡')
            || language.contains("simplified")
            || language == "zh-cn"
        {
            Self::ZhCn
        } else if language.contains("日本")
            || language.contains("japanese")
            || language == "ja"
            || language == "jp"
        {
            Self::Ja
        } else if language.contains("한국") || language.contains("korean") || language == "ko" {
            Self::Ko
        } else {
            Self::En
        }
    }

    fn accept_language(self) -> &'static str {
        match self {
            Self::Ja => "ja,en;q=0.8",
            Self::ZhTw => "zh-TW,zh;q=0.9,ja;q=0.8,en;q=0.7",
            Self::ZhCn => "zh-CN,zh;q=0.9,ja;q=0.8,en;q=0.7",
            Self::En => "en,ja;q=0.8,zh;q=0.7",
            Self::Ko => "ko,ja;q=0.8,en;q=0.7",
        }
    }

    fn work_type_term(self) -> &'static str {
        match self {
            Self::Ja | Self::ZhTw | Self::ZhCn => "作品形式",
            Self::En => "Product format",
            Self::Ko => "제품 형식",
        }
    }

    fn release_date_term(self) -> &'static str {
        match self {
            Self::Ja => "販売日",
            Self::ZhTw => "販賣日",
            Self::ZhCn => "发售日",
            Self::En => "Release date",
            Self::Ko => "발매 일자",
        }
    }

    fn series_term(self) -> &'static str {
        match self {
            Self::Ja => "シリーズ名",
            Self::ZhTw | Self::ZhCn => "系列名",
            Self::En => "Series name",
            Self::Ko => "시리즈 이름",
        }
    }

    fn maker_term(self) -> &'static str {
        match self {
            Self::Ja => "ブランド名",
            Self::ZhTw => "商標名",
            Self::ZhCn => "商标名",
            Self::En => "Brand",
            Self::Ko => "브랜드",
        }
    }
}

/// `GET /{section}/product/info/ajax?product_id=…` response (vnite types.ts).
#[derive(Debug, Deserialize)]
struct Rating {
    #[serde(default)]
    rate_average_2dp: Option<f64>,
    #[serde(default)]
    rate_average: Option<f64>,
    #[serde(default)]
    rate_count: u64,
}

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                  (KHTML, like Gecko) Chrome/96.0.4664.110 Safari/537.36";

/// RJ123456 / RE123456 / VJ123456 … (4+ digits), case-insensitive.
fn id_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(rj|re|vj)\d{4,}").unwrap())
}

/// Extract all DLsite ids contained in a name or path, uppercased, in order.
pub fn extract_ids(source: &str) -> Vec<String> {
    id_regex()
        .find_iter(source)
        .map(|m| m.as_str().to_uppercase())
        .collect()
}

/// VJ ids live under /pro/, everything else under /maniax/ (vnite buildDlsiteWorkUrl).
pub fn work_url(dlsite_id: &str, locale: Option<Locale>) -> String {
    let id = dlsite_id.trim().to_uppercase();
    let section = if id.starts_with("VJ") {
        "pro"
    } else {
        "maniax"
    };
    let locale_part = locale
        .map(|l| format!("?locale={l}"))
        .unwrap_or_default();
    format!("https://www.dlsite.com/{section}/work/=/product_id/{id}.html{locale_part}")
}

/// Percent-encode a search keyword like vnite: encodeURIComponent + space→'+'.
fn encode_keyword(query: &str) -> String {
    let mut out = String::new();
    for byte in query.trim().bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Normalize protocol-relative URLs (`//img.dlsite.jp/…` → `https://…`).
fn fix_url(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        url.to_string()
    }
}

/// Parse DLsite release-date text into ISO `YYYY-MM-DD` (vnite i18n.ts).
/// Handles ja/zh `2020年10月03日` and en `Oct/03/2020`; returns "" when unparsable.
pub fn parse_release_date(text: &str) -> String {
    static CJK: OnceLock<Regex> = OnceLock::new();
    static EN: OnceLock<Regex> = OnceLock::new();
    let cjk = CJK.get_or_init(|| Regex::new(r"(\d{4})年(\d{1,2})月(\d{1,2})日").unwrap());
    if let Some(c) = cjk.captures(text) {
        let (y, m, d) = (&c[1], &c[2], &c[3]);
        return format!("{y}-{m:0>2}-{d:0>2}");
    }
    let en = EN.get_or_init(|| Regex::new(r"(?i)([A-Za-z]{3})/(\d{1,2})/(\d{4})").unwrap());
    if let Some(c) = en.captures(text) {
        let month = match c[1].to_ascii_lowercase().as_str() {
            "jan" => 1,
            "feb" => 2,
            "mar" => 3,
            "apr" => 4,
            "may" => 5,
            "jun" => 6,
            "jul" => 7,
            "aug" => 8,
            "sep" => 9,
            "oct" => 10,
            "nov" => 11,
            "dec" => 12,
            _ => return String::new(),
        };
        let day: u32 = c[2].parse().unwrap_or(0);
        if day == 0 || day > 31 {
            return String::new();
        }
        return format!("{}-{month:02}-{day:02}", &c[3]);
    }
    String::new()
}

/// Clean the description HTML the way vnite does: drop script/style, strip
/// color styling, fix protocol-relative URLs, unwrap empty font tags, and
/// collapse inter-tag whitespace.
fn clean_description(html: &str) -> String {
    static RES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let res = RES.get_or_init(|| {
        vec![
            (Regex::new(r"(?is)<script[^>]*>.*?</script>").unwrap(), ""),
            (Regex::new(r"(?is)<style[^>]*>.*?</style>").unwrap(), ""),
            (
                Regex::new(r#"(?i)(src|href)="//"#).unwrap(),
                r#"$1="https://"#,
            ),
            // Remove color / background-color declarations inside style attrs.
            (
                Regex::new(r#"(?i)background-color\s*:\s*[^;"']+;?"#).unwrap(),
                "",
            ),
            (Regex::new(r#"(?i)color\s*:\s*[^;"']+;?"#).unwrap(), ""),
            (Regex::new(r#"(?i)\s+color="[^"]*""#).unwrap(), ""),
            (Regex::new(r"(?i)\s+color='[^']*'").unwrap(), ""),
            (Regex::new(r#"(?i)\sstyle="\s*""#).unwrap(), ""),
            (Regex::new(r"(?i)\sstyle='\s*'").unwrap(), ""),
            (Regex::new(r"(?is)<font\s*>(.*?)</font>").unwrap(), "$1"),
            (
                Regex::new(r"(?is)<font\s*([^>]*)>(.*?)</font>").unwrap(),
                "<span $1>$2</span>",
            ),
            (Regex::new(r">\s+<").unwrap(), "><"),
            (Regex::new(r"(\s)\s+").unwrap(), "$1"),
        ]
    });
    let mut out = html.to_string();
    for (re, rep) in res {
        out = re.replace_all(&out, *rep).into_owned();
    }
    out.trim().to_string()
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("valid selector")
}

fn text_of(el: scraper::ElementRef<'_>) -> String {
    el.text().collect::<String>().trim().to_string()
}

/// Find the `<td>` following a `<th>` whose text contains `term` (legacy layout).
fn table_field<'a>(doc: &'a Html, term: &str) -> Option<scraper::ElementRef<'a>> {
    let th = sel("th");
    doc.select(&th).find_map(|el| {
        if !text_of(el).contains(term) {
            return None;
        }
        // Walk forward past text nodes to the next element; accept only <td>.
        let mut sibling = el.next_sibling();
        while let Some(node) = sibling {
            if let Some(next) = scraper::ElementRef::wrap(node) {
                return (next.value().name() == "td").then_some(next);
            }
            sibling = node.next_sibling();
        }
        None
    })
}

/// Find the `<dd>` following a `<dt class="c-productInfo__key">` whose text
/// contains `term` (current DLsite layout, which replaced the `<th>/<td>`
/// table with description-list rows).
fn info_value<'a>(doc: &'a Html, term: &str) -> Option<scraper::ElementRef<'a>> {
    let dt = sel("dt.c-productInfo__key");
    doc.select(&dt).find_map(|el| {
        if !text_of(el).contains(term) {
            return None;
        }
        let mut sibling = el.next_sibling();
        while let Some(node) = sibling {
            if let Some(next) = scraper::ElementRef::wrap(node) {
                return (next.value().name() == "dd").then_some(next);
            }
            sibling = node.next_sibling();
        }
        None
    })
}

pub struct DlsiteClient {
    http: reqwest::Client,
    locale: Locale,
    /// vnite `game.scraper.dlsite.findIdInName`: try RJ/RE/VJ ids found in the
    /// name/path before falling back to keyword search.
    pub find_id_in_name: bool,
}

impl Default for DlsiteClient {
    fn default() -> Self {
        Self::new(Locale::default())
    }
}

impl DlsiteClient {
    pub fn new(locale: Locale) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent(UA)
            .build()
            .expect("reqwest client");
        Self {
            http,
            locale,
            find_id_in_name: true,
        }
    }

    pub fn locale(&self) -> Locale {
        self.locale
    }

    fn cookie(&self) -> String {
        format!("adultchecked=1; locale={}", self.locale)
    }

    /// GET a page with vnite's headers; maps non-2xx to [`ScraperError::HttpStatus`].
    async fn get_html(&self, url: &str) -> Result<String> {
        let response = self
            .http
            .get(url)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/webp,*/*;q=0.8",
            )
            .header("Accept-Language", self.locale.accept_language())
            .header("Cookie", self.cookie())
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            return Err(ScraperError::HttpStatus(status.as_u16()));
        }
        Ok(response.text().await?)
    }

    /// Search games by keyword (vnite searchDlsiteGames).
    /// When `find_id_in_name` is set, ids embedded in `game_path` (preferred)
    /// or `game_name` are resolved directly and the first hit is returned.
    pub async fn search(
        &self,
        game_name: &str,
        game_path: Option<&str>,
    ) -> Result<Vec<SearchResult>> {
        if self.find_id_in_name {
            let source = game_path.filter(|p| !p.is_empty()).unwrap_or(game_name);
            for id in extract_ids(source) {
                match self.metadata(&id).await {
                    Ok(Some(meta)) if !meta.name.is_empty() => {
                        return Ok(vec![SearchResult {
                            id,
                            name: meta.name,
                            release_date: meta.release_date,
                            developers: meta.developers,
                        }]);
                    }
                    Ok(_) => continue,
                    Err(e) if e.is_404() => continue,
                    Err(e) => return Err(e),
                }
            }
        }

        // Keyword search restricted to the game work category.
        let url = format!(
            "https://www.dlsite.com/maniax/fsr/=/language/jp/work_type_category%5B0%5D/game/keyword/{}/?locale={}",
            encode_keyword(game_name),
            self.locale
        );
        let html = self.get_html(&url).await?;
        Ok(parse_search_results(&html))
    }

    /// Fetch full metadata for a work id (vnite getDlsiteMetadata).
    /// Returns `Ok(None)` on 404.
    pub async fn metadata(&self, dlsite_id: &str) -> Result<Option<GameMetadata>> {
        let id = dlsite_id.trim().to_uppercase();
        let url = work_url(&id, Some(self.locale));
        let html = match self.get_html(&url).await {
            Ok(html) => html,
            Err(e) if e.is_404() => return Ok(None),
            Err(e) => return Err(e),
        };
        Ok(Some(parse_metadata(&html, &url, self.locale)))
    }

    /// Search then take the first match's metadata (vnite getDlsiteMetadataByName).
    pub async fn metadata_by_name(&self, game_name: &str) -> Result<Option<GameMetadata>> {
        let results = self.search(game_name, None).await?;
        match results.first() {
            Some(first) => self.metadata(&first.id).await,
            None => Ok(None),
        }
    }

    /// Rating on a 0–10 scale (vnite getDlsiteScore: rate_average × 2).
    /// `None` when unrated or the work is missing.
    pub async fn score(&self, dlsite_id: &str) -> Result<Option<f64>> {
        let id = dlsite_id.trim().to_uppercase();
        let section = if id.starts_with("VJ") {
            "pro"
        } else {
            "maniax"
        };
        let url = format!("https://www.dlsite.com/{section}/product/info/ajax?product_id={id}");
        let response = self
            .http
            .get(&url)
            .header("Cookie", self.cookie())
            .send()
            .await?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(ScraperError::HttpStatus(status.as_u16()));
        }
        let data: HashMap<String, Rating> = response.json().await?;
        Ok(data.get(&id).and_then(|r| {
            if r.rate_count == 0 {
                return None;
            }
            r.rate_average_2dp.or(r.rate_average).map(|v| v * 2.0)
        }))
    }

    /// Sample/screenshot image URLs (vnite getGameBackgrounds). Empty on 404.
    pub async fn backgrounds(&self, dlsite_id: &str) -> Result<Vec<String>> {
        let url = work_url(dlsite_id, None);
        let html = match self.get_html(&url).await {
            Ok(html) => html,
            Err(e) if e.is_404() => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        Ok(parse_backgrounds(&html))
    }

    /// Cover image URL: first `srcset` containing `img_main`, else the first
    /// sample image (vnite getGameCover). Empty string on 404/not found.
    pub async fn cover(&self, dlsite_id: &str) -> Result<String> {
        let url = work_url(dlsite_id, None);
        let html = match self.get_html(&url).await {
            Ok(html) => html,
            Err(e) if e.is_404() => return Ok(String::new()),
            Err(e) => return Err(e),
        };
        let doc = Html::parse_document(&html);
        let srcset = sel("img[srcset], source[srcset]");
        for el in doc.select(&srcset) {
            if let Some(value) = el.value().attr("srcset")
                && value.contains("img_main")
            {
                return Ok(fix_url(value.trim()));
            }
        }
        Ok(parse_backgrounds(&html)
            .first()
            .cloned()
            .unwrap_or_default())
    }

    /// Whether the work exists (vnite checkGameExists).
    pub async fn exists(&self, dlsite_id: &str) -> Result<bool> {
        let url = work_url(dlsite_id, None);
        match self.get_html(&url).await {
            Ok(html) => Ok(
                !html.contains("該当作品はございません") && !html.contains("作品は存在しません")
            ),
            Err(e) if e.is_404() => Ok(false),
            Err(e) => Err(e),
        }
    }
}

/// Parse the keyword-search result page (vnite cheerio block).
fn parse_search_results(html: &str) -> Vec<SearchResult> {
    static HREF_ID: OnceLock<Regex> = OnceLock::new();
    let href_id = HREF_ID.get_or_init(|| Regex::new(r"product_id/([^.]+)\.html").unwrap());
    let doc = Html::parse_document(html);
    let item = sel(".search_result_img_box_inner");
    let thumb = sel("a.work_thumb_inner");
    let name_sel = sel(".work_name a");
    let maker = sel(".maker_name a");

    let mut results = Vec::new();
    for el in doc.select(&item) {
        let id = el
            .value()
            .attr("data-list_item_product_id")
            .map(str::to_string)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                el.select(&thumb)
                    .next()
                    .and_then(|a| a.value().attr("href"))
                    .and_then(|href| href_id.captures(href))
                    .map(|c| c[1].to_string())
            })
            .unwrap_or_default();

        let name = el
            .select(&name_sel)
            .next()
            .map(|a| {
                a.value()
                    .attr("title")
                    .map(str::to_string)
                    .unwrap_or_else(|| text_of(a))
            })
            .unwrap_or_default();

        let developer = el.select(&maker).next().map(text_of).unwrap_or_default();

        if !id.is_empty() && !name.is_empty() {
            results.push(SearchResult {
                id,
                name,
                release_date: String::new(),
                developers: if developer.is_empty() {
                    vec![]
                } else {
                    vec![developer]
                },
            });
        }
    }
    results
}

/// Parse the work page into metadata (vnite getDlsiteMetadata cheerio block).
fn parse_metadata(html: &str, url: &str, locale: Locale) -> GameMetadata {
    let doc = Html::parse_document(html);

    let name = doc
        .select(&sel("#work_name"))
        .next()
        .map(text_of)
        .unwrap_or_default();

    // Description: current layout wraps it in `section.c-productContent`
    // blocks; older pages expose a single `[itemprop="description"]` node.
    // Concatenate the content sections so multi-image write-ups keep their
    // prose, and fall back to the legacy node when the new markup is absent.
    let mut description = String::new();
    let content_sel = sel("section.c-productContent");
    for section in doc.select(&content_sel) {
        let text_sel = sel(".c-productContent__text");
        if let Some(text_el) = section.select(&text_sel).next() {
            let cleaned = clean_description(&text_el.inner_html());
            if !cleaned.is_empty() {
                if !description.is_empty() {
                    description.push_str("\n\n");
                }
                description.push_str(&cleaned);
            }
        }
    }
    if description.is_empty()
        && let Some(el) = doc.select(&sel(r#"[itemprop="description"]"#)).next()
    {
        description = clean_description(&el.inner_html());
    }

    // Release date: new `dt/dd` rows first, then the legacy `th/td` table.
    let release_date = info_value(&doc, locale.release_date_term())
        .or_else(|| table_field(&doc, locale.release_date_term()))
        .map(|cell| parse_release_date(&text_of(cell)))
        .unwrap_or_default();

    // Brand/maker: current pages use `.c-productInfo__makerName`.
    let maker_sel = sel(".c-productInfo__makerName, .maker_name a");
    let maker_el = doc.select(&maker_sel).next();
    let developer = maker_el.map(text_of).unwrap_or_default();
    let developers = if developer.is_empty() {
        vec![]
    } else {
        vec![developer.clone()]
    };
    let publishers = developers.clone();

    // Genre tags. Current pages tag keywords with `a.tag_general` and the
    // work type with `a.tag_game`; older pages used `.main_genre a`. The
    // `tag_general` group also carries supported-language labels (中文/日文…),
    // which are not content tags, so drop those by their `options` href.
    let mut tags: Vec<String> = Vec::new();
    for a in doc.select(&sel(".tag_general")) {
        if a.value().attr("href").is_some_and(|h| h.contains("/options/")) {
            continue;
        }
        let tag = text_of(a);
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    for a in doc.select(&sel(".tag_game")) {
        let tag = text_of(a);
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    if tags.is_empty() {
        for a in doc.select(&sel(".main_genre a")) {
            let tag = text_of(a);
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
    }

    // Work-type genres (also merged into tags). The work-type cell now lives
    // in the `dt/dd` info list; links there carry `a.tag_game`.
    let mut genres: Vec<String> = Vec::new();
    if let Some(cell) = info_value(&doc, locale.work_type_term())
        .or_else(|| table_field(&doc, locale.work_type_term()))
    {
        for a in cell.select(&sel("a")) {
            let genre = text_of(a);
            if !genre.is_empty() && !genres.contains(&genre) {
                genres.push(genre.clone());
                if !tags.contains(&genre) {
                    tags.push(genre);
                }
            }
        }
    }

    // Related sites: work page, maker page, series page.
    let mut related_sites = vec![RelatedSite {
        label: "DLsite".into(),
        url: url.to_string(),
    }];
    if let Some(maker) = maker_el
        && !developer.is_empty()
        && let Some(href) = maker.value().attr("href")
    {
        related_sites.push(RelatedSite {
            label: format!("{developer} ({})", locale.maker_term()),
            url: fix_url(href),
        });
    }
    if let Some(cell) = info_value(&doc, locale.series_term())
        .or_else(|| table_field(&doc, locale.series_term()))
        && let Some(a) = cell.select(&sel("a")).next()
    {
        let series_name = text_of(a);
        if let Some(href) = a.value().attr("href")
            && !series_name.is_empty()
        {
            related_sites.push(RelatedSite {
                label: format!("{series_name} ({})", locale.series_term()),
                url: fix_url(href),
            });
        }
    }

    GameMetadata {
        original_name: name.clone(),
        name,
        release_date,
        description,
        developers,
        publishers,
        genres,
        tags,
        related_sites,
    }
}

/// Collect `_img_main` / `_img_smp` image URLs (vnite getGameBackgrounds).
///
/// Current DLsite pages expose these via `srcset` (one URL per attribute); the
/// older `data-src` markup is still supported.
fn parse_backgrounds(html: &str) -> Vec<String> {
    let doc = Html::parse_document(html);
    let mut screenshots: Vec<String> = Vec::new();
    let mut push = |raw: &str| {
        let url = fix_url(raw.trim());
        if (url.contains("_img_main") || url.contains("_img_smp")) && !screenshots.contains(&url) {
            screenshots.push(url);
        }
    };
    for el in doc.select(&sel("[data-src]")) {
        if let Some(src) = el.value().attr("data-src") {
            push(src);
        }
    }
    for el in doc.select(&sel("img[srcset], source[srcset]")) {
        if let Some(srcset) = el.value().attr("srcset") {
            // A srcset can list several candidates ("url 1x, url 2x").
            for candidate in srcset.split(',') {
                if let Some(url) = candidate.split_whitespace().next() {
                    push(url);
                }
            }
        }
    }
    screenshots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ids() {
        assert_eq!(extract_ids("game RJ123456 folder"), vec!["RJ123456"]);
        assert_eq!(
            extract_ids("/games/rj01234567/vj9999"),
            vec!["RJ01234567", "VJ9999"]
        );
        assert!(extract_ids("RJ123").is_empty()); // fewer than 4 digits
        assert!(extract_ids("no id here").is_empty());
    }

    #[test]
    fn builds_work_urls() {
        assert_eq!(
            work_url("rj123456", None),
            "https://www.dlsite.com/maniax/work/=/product_id/RJ123456.html"
        );
        assert_eq!(
            work_url("VJ009999", Some(Locale::Ja)),
            "https://www.dlsite.com/pro/work/=/product_id/VJ009999.html?locale=ja"
        );
    }

    #[test]
    fn maps_app_language_to_dlsite_locale() {
        assert_eq!(Locale::from_language("English"), Locale::En);
        assert_eq!(Locale::from_language("繁體中文"), Locale::ZhTw);
        assert_eq!(Locale::from_language("简体中文"), Locale::ZhCn);
        assert_eq!(Locale::from_language("日本語"), Locale::Ja);
        assert_eq!(Locale::En.to_string(), "en_US");
        assert_eq!(Locale::Ko.to_string(), "ko_KR");
    }

    #[test]
    fn parses_release_dates() {
        assert_eq!(parse_release_date("2020年10月03日"), "2020-10-03");
        assert_eq!(parse_release_date("2020年1月3日"), "2020-01-03");
        assert_eq!(parse_release_date("Release date Oct/03/2020"), "2020-10-03");
        assert_eq!(parse_release_date("garbage"), "");
    }

    #[test]
    fn encodes_keywords() {
        assert_eq!(encode_keyword("hello world"), "hello+world");
        assert_eq!(
            encode_keyword("サキュバス"),
            "%E3%82%B5%E3%82%AD%E3%83%A5%E3%83%90%E3%82%B9"
        );
    }

    #[test]
    fn cleans_description() {
        let html = r#"<div><script>alert(1)</script><font color="red">hi</font> <img src="//img.dlsite.jp/a.png"><span style="color: red; font-weight: bold">x</span></div>"#;
        let cleaned = clean_description(html);
        assert!(!cleaned.contains("script"));
        assert!(!cleaned.contains("color"));
        assert!(cleaned.contains(r#"src="https://img.dlsite.jp/a.png""#));
        assert!(cleaned.contains("font-weight: bold"));
    }

    #[test]
    fn parses_search_page() {
        let html = r#"
        <div class="search_result_img_box_inner" data-list_item_product_id="RJ111111">
          <div class="work_name"><a title="Test Game">Test Game</a></div>
          <div class="maker_name"><a>Test Maker</a></div>
        </div>
        <div class="search_result_img_box_inner">
          <a class="work_thumb_inner" href="//www.dlsite.com/maniax/work/=/product_id/RJ222222.html"></a>
          <div class="work_name"><a>Second Game</a></div>
          <div class="maker_name"><a>Maker2</a></div>
        </div>"#;
        let results = parse_search_results(html);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].id, "RJ111111");
        assert_eq!(results[0].name, "Test Game");
        assert_eq!(results[0].developers, vec!["Test Maker"]);
        assert_eq!(results[1].id, "RJ222222");
        assert_eq!(results[1].name, "Second Game");
    }

    #[test]
    fn parses_work_page() {
        let html = r#"
        <h1 id="work_name">サンプル作品</h1>
        <div itemprop="description"><p>desc</p></div>
        <table>
          <tr><th>販売日</th><td>2021年05月01日</td></tr>
          <tr><th>作品形式</th><td><a>ロールプレイング</a><a>アドベンチャー</a></td></tr>
          <tr><th>シリーズ名</th><td><a href="//www.dlsite.com/x">SeriesX</a></td></tr>
        </table>
        <div class="maker_name"><a href="//www.dlsite.com/maker">MakerName</a></div>
        <div class="main_genre"><a>RPG</a></div>
        <div data-src="//img.dlsite.jp/x_img_smp1.jpg"></div>
        <div data-src="//img.dlsite.jp/x_img_main.jpg"></div>"#;
        let meta = parse_metadata(html, "https://example", Locale::Ja);
        assert_eq!(meta.name, "サンプル作品");
        assert_eq!(meta.release_date, "2021-05-01");
        assert_eq!(meta.developers, vec!["MakerName"]);
        assert_eq!(meta.genres, vec!["ロールプレイング", "アドベンチャー"]);
        assert!(meta.tags.contains(&"RPG".to_string()));
        assert_eq!(meta.related_sites.len(), 3);
        assert!(meta.related_sites[2].url.starts_with("https://"));
        let bgs = parse_backgrounds(html);
        assert_eq!(bgs.len(), 2);
        assert!(bgs[0].starts_with("https://"));
    }

    #[test]
    fn parses_backgrounds_from_srcset() {
        let html = r#"
        <img srcset="//img.dlsite.jp/x_img_main.webp">
        <source srcset="//img.dlsite.jp/x_img_smp1.webp 1x, //img.dlsite.jp/x_img_smp1@2x.webp 2x">
        "#;
        let bgs = parse_backgrounds(html);
        assert_eq!(bgs[0], "https://img.dlsite.jp/x_img_main.webp");
        assert!(bgs.iter().any(|u| u.ends_with("_img_smp1.webp")));
        assert!(bgs.iter().any(|u| u.contains("@2x")));
    }

    /// Current DLsite layout: description lives in `section.c-productContent`
    /// blocks, info rows are `dt.c-productInfo__key` / `dd.c-productInfo__value`,
    /// tags are `a.tag_general` (dropping language options) + `a.tag_game`.
    #[test]
    fn parses_current_work_page_layout() {
        let html = r#"
        <h1 id="work_name" class="headline__title"> 晩ごはんの前に、妹をいただきます </h1>
        <section class="c-productContent">
          <div class="c-productContent__text">第一段簡介</div>
        </section>
        <section class="c-productContent">
          <div class="c-productContent__text">第二段簡介</div>
        </section>
        <dl class="c-productInfoPc__list--outline">
          <div class="c-productInfo__item">
            <dt class="c-productInfo__key">販賣日</dt>
            <dd class="c-productInfo__value"><a>2025年10月11日</a></dd>
          </div>
          <div class="c-productInfo__item">
            <dt class="c-productInfo__key">作品形式</dt>
            <dd class="c-productInfo__value"><a class="tag_game">模擬</a></dd>
          </div>
          <div class="c-productInfo__item">
            <dt class="c-productInfo__key">社團名</dt>
            <dd class="c-productInfo__value">
              <a class="c-productInfo__makerName" href="https://www.dlsite.com/maniax/circle/profile/=/maker_id/RG01.html">Takola</a>
            </dd>
          </div>
        </dl>
        <a class="tag_general" href="/maniax/fsr/=/work_category%5B0%5D/doujin/options/CHI_HANT/from/icon.work/">中文(繁體字)</a>
        <a class="tag_general" href="/maniax/fsr/=/genre/311/from/work.genre/ana_flg/all/">觸摸</a>
        <a class="tag_general" href="/maniax/fsr/=/genre/212/from/work.genre/ana_flg/all/">妹妹</a>"#;
        let meta = parse_metadata(html, "https://example", Locale::ZhTw);
        assert_eq!(meta.name, "晩ごはんの前に、妹をいただきます");
        assert!(meta.description.contains("第一段簡介"));
        assert!(meta.description.contains("第二段簡介"));
        assert_eq!(meta.release_date, "2025-10-11");
        assert_eq!(meta.developers, vec!["Takola"]);
        assert_eq!(meta.genres, vec!["模擬"]);
        // Content tags present, work-type tag present, language option dropped.
        assert!(meta.tags.contains(&"觸摸".to_string()));
        assert!(meta.tags.contains(&"妹妹".to_string()));
        assert!(meta.tags.contains(&"模擬".to_string()));
        assert!(!meta.tags.iter().any(|t| t.contains("中文")));
    }

    /// Live API smoke test — run explicitly with:
    /// `cargo test --release scraper::dlsite -- --ignored --nocapture`
    #[test]
    #[ignore = "hits the real DLsite API"]
    fn live_search_and_metadata() {
        let _ = env_logger::builder()
            .is_test(true)
            .filter_level(log::LevelFilter::Info)
            .try_init();
        let client = DlsiteClient::new(Locale::Ja);
        crate::runtime::block_on(async {
            let results = client.search("RJ01114453", None).await.unwrap();
            assert!(!results.is_empty());
            let meta = client.metadata(&results[0].id).await.unwrap().unwrap();
            assert!(!meta.name.is_empty());
            log::info!("name: {}", meta.name);
            log::info!("release_date: {}", meta.release_date);
            log::info!("developers: {:?}", meta.developers);
            log::info!("description len: {}", meta.description.len());
            log::info!("tags: {:?}", meta.tags);
            log::info!("genres: {:?}", meta.genres);
            log::info!(
                "score: {:?}",
                client.score(&results[0].id).await.unwrap()
            );
            log::info!("cover: {}", client.cover(&results[0].id).await.unwrap());
        });
    }

    /// Live check that current DLsite pages expose sample screenshots via
    /// `srcset`. Run with `--ignored --nocapture`.
    #[test]
    #[ignore = "hits the real DLsite API"]
    fn live_backgrounds() {
        let _ = env_logger::builder()
            .is_test(true)
            .filter_level(log::LevelFilter::Info)
            .try_init();
        let client = DlsiteClient::new(Locale::Ja);
        crate::runtime::block_on(async {
            let bgs = client.backgrounds("RJ01480824").await.unwrap();
            log::info!("backgrounds: {bgs:?}");
            assert!(bgs.iter().any(|u| u.contains("_img_smp")));
        });
    }
}
