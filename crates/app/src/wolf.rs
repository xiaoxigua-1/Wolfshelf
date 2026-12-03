//! Glue between Wolfshelf settings and the `wolf-api` client.
//!
//! Resolves the Wolf socket/session from settings (or environment) and asks
//! Wolf to launch a game's docker runner. The API itself lives in the
//! `wolf-api` crate.

use std::path::PathBuf;

use wolf_api::{ClientBuilder, Runner, RunnerStartRequest};

use crate::data::Game;
use crate::settings::Settings;

#[derive(Debug, thiserror::Error)]
pub enum WolfError {
    #[error("launch image is not configured (Settings → Wolf)")]
    MissingImage,
    #[error("no Wolf session id (set it in Settings → Wolf or via WOLF_SESSION_ID)")]
    MissingSession,
    #[error(transparent)]
    Api(#[from] wolf_api::Error),
}

/// Ask Wolf to launch a game's docker runner in the configured session.
pub async fn start_game(settings: &Settings, game: &Game) -> Result<(), WolfError> {
    let image = settings.wolf_image.trim();
    if image.is_empty() {
        return Err(WolfError::MissingImage);
    }

    let session_id = resolve_session_id(settings);
    if session_id.is_empty() {
        return Err(WolfError::MissingSession);
    }

    let mut mounts = Vec::new();
    if !game.dir_path.trim().is_empty() {
        mounts.push(format!(
            "{}:/games/{}:rw",
            game.dir_path.trim(),
            sanitize(&game.id)
        ));
    }

    let runner = Runner::Docker {
        name: game.title.clone(),
        image: image.to_string(),
        mounts,
        env: Vec::new(),
        devices: Vec::new(),
        ports: Vec::new(),
        base_create_json: None,
    };

    let mut builder = ClientBuilder::new(api_base(settings));
    match resolve_socket(settings) {
        Some(socket) => {
            eprintln!("[wolf] using unix socket {}", socket.display());
            builder = builder.unix_socket(socket);
        }
        None => eprintln!("[wolf] using http {}", api_base(settings)),
    }
    let client = builder.build()?;

    let request = RunnerStartRequest {
        stop_stream_when_over: false,
        session_id,
        runner,
    };
    client.start_runner(&request).await?;
    Ok(())
}

/// Path to Wolf's UNIX socket: the configured value, then `WOLF_SOCKET_PATH`,
/// then `$XDG_RUNTIME_DIR/wolf/wolf.sock` when it exists.
fn resolve_socket(settings: &Settings) -> Option<PathBuf> {
    let configured = settings.wolf_socket.trim();
    if !configured.is_empty() {
        let path = PathBuf::from(configured);
        return Some(if path.is_dir() { path.join("wolf.sock") } else { path });
    }
    if let Ok(raw) = std::env::var("WOLF_SOCKET_PATH") {
        let raw = raw.trim();
        if !raw.is_empty() {
            let path = PathBuf::from(raw);
            return Some(if path.is_dir() { path.join("wolf.sock") } else { path });
        }
    }
    let dir = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let path = PathBuf::from(dir).join("wolf").join("wolf.sock");
    path.exists().then_some(path)
}

fn api_base(settings: &Settings) -> String {
    let raw = settings.wolf_api_url.trim();
    let base = if raw.is_empty() {
        "http://127.0.0.1:47989"
    } else {
        raw
    };
    base.trim_end_matches('/').to_string()
}

fn resolve_session_id(settings: &Settings) -> String {
    let configured = settings.wolf_session_id.trim();
    if !configured.is_empty() {
        return configured.to_string();
    }
    std::env::var("WOLF_SESSION_ID")
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Keep the container mount path simple/safe (no slashes in the folder name).
fn sanitize(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}
