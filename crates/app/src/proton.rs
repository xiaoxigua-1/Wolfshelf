//! GE-Proton release discovery for the per-game PROTONPATH setting.

use std::time::Duration;

const RELEASES_URL: &str =
    "https://api.github.com/repos/GloriousEggroll/proton-ge-custom/releases?per_page=100";

/// Fetch GE-Proton release tag names, newest first.
pub async fn ge_proton_versions() -> Vec<String> {
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
    else {
        return Vec::new();
    };
    let Ok(response) = client
        .get(RELEASES_URL)
        .header("User-Agent", "Wolfshelf")
        .send()
        .await
    else {
        return Vec::new();
    };
    let Ok(releases) = response.json::<Vec<serde_json::Value>>().await else {
        return Vec::new();
    };
    releases
        .into_iter()
        .filter(|release| {
            !release
                .get("draft")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
        })
        .filter_map(|release| {
            release
                .get("tag_name")
                .and_then(|v| v.as_str())
                .filter(|tag| tag.starts_with("GE-Proton"))
                .map(str::to_string)
        })
        .take(40)
        .collect()
}
