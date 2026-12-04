//! GE-Proton release discovery for the per-game PROTONPATH setting.

use std::time::Duration;

/// GitHub's Atom feed, used instead of the REST API so unauthenticated
/// requests are not subject to the 60/hour API rate limit.
const FEED_URL: &str = "https://github.com/GloriousEggroll/proton-ge-custom/releases.atom";
/// Server-rendered releases page, used as a fallback when the feed fails.
const RELEASES_URL: &str = "https://github.com/GloriousEggroll/proton-ge-custom/releases";

const VERSION_RE: &str = r"GE-Proton[0-9]+-[0-9]+(?:\.[0-9]+)?";

/// Fetch GE-Proton release versions, newest first.
pub async fn ge_proton_versions() -> Vec<String> {
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
    else {
        return Vec::new();
    };
    let versions = fetch_feed(&client).await;
    if !versions.is_empty() {
        return versions;
    }
    fetch_releases_page(&client).await
}

async fn fetch_feed(client: &reqwest::Client) -> Vec<String> {
    let Ok(response) = client
        .get(FEED_URL)
        .header("User-Agent", "Wolfshelf")
        .send()
        .await
    else {
        return Vec::new();
    };
    let Ok(body) = response.text().await else {
        return Vec::new();
    };
    parse_feed(&body)
}

fn parse_feed(body: &str) -> Vec<String> {
    let Ok(title) = regex::Regex::new(&format!(r"<title>\s*({VERSION_RE})")) else {
        return Vec::new();
    };
    title
        .captures_iter(body)
        .map(|capture| capture[1].to_string())
        .take(40)
        .collect()
}

async fn fetch_releases_page(client: &reqwest::Client) -> Vec<String> {
    let Ok(response) = client
        .get(RELEASES_URL)
        .header("User-Agent", "Wolfshelf")
        .send()
        .await
    else {
        return Vec::new();
    };
    let Ok(body) = response.text().await else {
        return Vec::new();
    };
    parse_releases(&body)
}

fn parse_releases(body: &str) -> Vec<String> {
    let Ok(tag) = regex::Regex::new(&format!(r"releases/tag/({VERSION_RE})")) else {
        return Vec::new();
    };
    let mut versions = Vec::new();
    for capture in tag.captures_iter(body) {
        let version = capture[1].to_string();
        if !versions.contains(&version) {
            versions.push(version);
        }
    }
    versions.truncate(40);
    versions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_feed_titles() {
        let feed = r#"<entry><title>GE-Proton11-16 Released</title></entry>
            <entry><title>GE-Proton11-9 Released</title></entry>"#;
        assert_eq!(parse_feed(feed), vec!["GE-Proton11-16", "GE-Proton11-9"]);
    }

    #[test]
    fn parses_release_links_without_duplicates() {
        let html = r#"
            <a href="/GloriousEggroll/proton-ge-custom/releases/tag/GE-Proton11-16">
            <a href="/GloriousEggroll/proton-ge-custom/releases/tag/GE-Proton11-16">
            <a href="/GloriousEggroll/proton-ge-custom/releases/tag/GE-Proton10-34">
        "#;
        assert_eq!(
            parse_releases(html),
            vec!["GE-Proton11-16", "GE-Proton10-34"]
        );
    }
}
