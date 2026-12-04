//! Game metadata scrapers (ported from vnite's scraper providers).

pub mod bangumi;
pub mod common;
pub mod dlsite;
pub mod fanza;
pub mod getchu;
pub mod google;
pub mod steam;
pub mod vndb;

/// Resolve metadata from any provider by label. `query` may be a provider id
/// (RJ…, appid, vN…) or a name; ids are fetched directly, names are searched
/// and the first hit is used. `bangumi_token` is optional (Bangumi only).
pub async fn fetch_metadata(
    provider: &str,
    query: &str,
    bangumi_token: Option<String>,
    locale: dlsite::Locale,
) -> common::Result<Option<common::GameMetadata>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(None);
    }
    let all_digits = query.chars().all(|c| c.is_ascii_digit());
    match provider {
        "Steam" => {
            let client = steam::SteamClient::default();
            if all_digits {
                return client.metadata(query).await;
            }
            let results = client.search(query).await?;
            match results.first() {
                Some(r) => client.metadata(&r.id).await,
                None => Ok(None),
            }
        }
        "VNDB" => {
            let client = vndb::VndbClient::default();
            if query.starts_with('v') && query[1..].chars().all(|c| c.is_ascii_digit()) {
                return client.metadata(query).await;
            }
            let results = client.search(query).await?;
            match results.first() {
                Some(r) => client.metadata(&r.id).await,
                None => Ok(None),
            }
        }
        "FANZA" => {
            let client = fanza::FanzaClient::new();
            let results = client.search(query).await?;
            match results.first() {
                Some(r) => client.metadata(&r.id).await,
                None => Ok(None),
            }
        }
        "Getchu" => {
            let client = getchu::GetchuClient::new();
            if all_digits {
                return client.metadata(query).await;
            }
            let results = client.search(query).await?;
            match results.first() {
                Some(r) => client.metadata(&r.id).await,
                None => Ok(None),
            }
        }
        "Bangumi" => {
            let client = bangumi::BangumiClient::new(bangumi_token);
            if all_digits {
                return client.metadata(query).await;
            }
            let results = client.search(query).await?;
            match results.first() {
                Some(r) => client.metadata(&r.id).await,
                None => Ok(None),
            }
        }
        // Default: DLsite. RJ/RE/VJ ids resolve directly.
        _ => {
            let client = dlsite::DlsiteClient::new(locale);
            match dlsite::extract_ids(query).first() {
                Some(id) => client.metadata(id).await,
                None => client.metadata_by_name(query).await,
            }
        }
    }
}

/// Fetch a cover image URL for a known provider id. Returns empty when the
/// provider has no cover or the id is unknown. `bangumi_token` is optional.
pub async fn fetch_cover(
    provider: &str,
    id: &str,
    bangumi_token: Option<String>,
    locale: dlsite::Locale,
) -> common::Result<String> {
    let id = id.trim();
    if id.is_empty() {
        return Ok(String::new());
    }
    match provider {
        "Steam" => Ok(steam::SteamClient::default().cover(id).await),
        "VNDB" => vndb::VndbClient::default().cover(id).await,
        "Bangumi" => bangumi::BangumiClient::new(bangumi_token).cover(id).await,
        // DLsite (and default): RJ/RE/VJ work id.
        _ => dlsite::DlsiteClient::new(locale).cover(id).await,
    }
}

/// Fetch a wide banner/hero image URL for a known provider id. Only DLsite
/// exposes suitable 16:9 sample screenshots; other providers return empty.
pub async fn fetch_banner(
    provider: &str,
    id: &str,
    _bangumi_token: Option<String>,
    locale: dlsite::Locale,
) -> common::Result<String> {
    let id = id.trim();
    if id.is_empty() {
        return Ok(String::new());
    }
    match provider {
        "Steam" | "VNDB" | "Bangumi" => Ok(String::new()),
        // DLsite (and default): use the first `_img_smp` screenshot, else whatever
        // image is available. `_img_main` is the 4:3 cover, so prefer samples.
        _ => {
            let mut urls = match dlsite::DlsiteClient::new(locale).backgrounds(id).await {
                Ok(urls) => urls,
                Err(err) => {
                    log::warn!("banner lookup failed for {id}: {err}");
                    return Err(err);
                }
            };
            if let Some(pos) = urls.iter().position(|u| u.contains("_img_smp")) {
                let url = urls.swap_remove(pos);
                log::debug!("banner for {id}: {url}");
                return Ok(url);
            }
            let url = urls.into_iter().next().unwrap_or_default();
            log::debug!("banner for {id} (fallback): {url}");
            Ok(url)
        }
    }
}
