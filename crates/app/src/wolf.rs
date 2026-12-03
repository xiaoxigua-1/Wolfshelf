//! Glue between Wolfshelf settings and the `wolf-api` client.
//!
//! Launching a game mirrors wolf-ui's start flow: create a lobby for the game's
//! docker runner, then join it with the current Moonlight session so Wolf
//! switches the stream producer to the game. The API itself lives in the
//! `wolf-api` crate.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use wolf_api::{
    AudioSettings, ClientBuilder, CreateLobbyRequest, JoinLobbyEvent, Runner, StopLobbyEvent,
    VideoSettings,
};

use crate::data::Game;
use crate::settings::Settings;

#[derive(Debug, thiserror::Error)]
pub enum WolfError {
    #[error("launch image is not configured (Settings → Wolf)")]
    MissingImage,
    #[error("launch image is not available to Wolf: {0}")]
    ImageUnavailable(String),
    #[error("no Wolf session id (set it in Settings → Wolf or via WOLF_SESSION_ID)")]
    MissingSession,
    #[error("no active Wolf session found")]
    NoSession,
    #[error("no Wolf profile found")]
    NoProfile,
    #[error(transparent)]
    Api(#[from] wolf_api::Error),
}

/// Ask Wolf to launch a game: create (or reuse) a lobby for its docker runner
/// and join it with the current session.
pub async fn start_game(settings: &Settings, game: &Game) -> Result<(), WolfError> {
    let image = settings.wolf_image.trim();
    if image.is_empty() {
        return Err(WolfError::MissingImage);
    }

    let session_id = resolve_session_id(settings);
    if session_id.is_empty() {
        return Err(WolfError::MissingSession);
    }

    let mut builder = ClientBuilder::new(api_base(settings));
    match resolve_socket(settings) {
        Some(socket) => {
            eprintln!("[wolf] using unix socket {}", socket.display());
            builder = builder.unix_socket(socket);
        }
        None => eprintln!("[wolf] using http {}", api_base(settings)),
    }
    let client = builder.build()?;

    // Avoid triggering Wolf's error path (which crashes when `container create`
    // fails): only launch if the image is actually present on the host.
    if client.inspect_image(image).await.is_err() {
        return Err(WolfError::ImageUnavailable(image.to_string()));
    }

    // The active stream session (its ReflType exposes the session id as
    // `client_id`).
    let sessions = client.list_sessions().await?;
    let session = sessions
        .iter()
        .find(|s| s.client_id.as_deref() == Some(session_id.as_str()))
        .or_else(|| sessions.first())
        .ok_or(WolfError::NoSession)?;

    let profile_id = client
        .list_profiles()
        .await?
        .first()
        .map(|p| p.id.clone())
        .ok_or(WolfError::NoProfile)?;

    // Reuse a render node from any configured app (all share the same GPU).
    let render_node = client
        .list_apps()
        .await?
        .into_iter()
        .map(|a| a.render_node)
        .find(|node| !node.trim().is_empty())
        .unwrap_or_else(|| "/dev/dri/renderD128".to_string());

    let runner_name = format!("wolfshelf-{}", sanitize(&game.id));
    let container_dir = format!("/games/{}", sanitize(&game.id));
    let mut mounts = Vec::new();
    let mut env = Vec::new();
    if let Some((host_dir, exe)) = resolve_game_launch_target(game) {
        mounts.push(format!("{}:{container_dir}:rw", host_dir.display()));
        if let Some(exe) = exe {
            let exe = exe.to_string_lossy().replace('\\', "/");
            env.push(format!("TARGET_EXE={container_dir}/{exe}"));
        }
    }
    let runner = Runner::Docker {
        name: runner_name.clone(),
        image: image.to_string(),
        mounts,
        env,
        devices: Vec::new(),
        ports: Vec::new(),
        base_create_json: None,
    };

    // Remove any stale lobby for this runner first (a previous failed setup can
    // leave a broken lobby behind), then create a fresh one below.
    for lobby in client.list_lobbies().await.unwrap_or_default() {
        if matches!(&lobby.runner, Runner::Docker { name, .. } if name == &runner_name) {
            let _ = client
                .stop_lobby(&StopLobbyEvent {
                    lobby_id: lobby.id,
                    pin: None,
                })
                .await;
        }
    }

    let request = CreateLobbyRequest {
        profile_id: profile_id.clone(),
        name: game.title.clone(),
        icon_png_path: None,
        multi_user: false,
        pin: None,
        stop_when_everyone_leaves: false,
        video_settings: VideoSettings {
            width: session.video_width,
            height: session.video_height,
            refresh_rate: session.video_refresh_rate,
            wayland_render_node: render_node.clone(),
            runner_render_node: render_node,
            // The lobby video pipeline formats `... ! {caps}, width=...`;
            // an empty caps string makes GStreamer fail to parse. Use
            // the session env var when available, else the safe
            // system-memory caps Wolf uses as its default.
            video_producer_buffer_caps: std::env::var("WOLF_VIDEO_BUFFER_CAPS")
                .ok()
                .filter(|caps| !caps.trim().is_empty())
                .unwrap_or_else(|| "video/x-raw".to_string()),
        },
        audio_settings: AudioSettings {
            channel_count: session.audio_channel_count,
        },
        client_settings: session.client_settings.as_ref().map(|s| s.to_partial()),
        runner_state_folder: format!("profile-data/{profile_id}/{runner_name}"),
        runner,
    };
    let lobby_id = client.create_lobby(&request).await?;

    // Joining switches the Moonlight stream to the game.
    client
        .join_lobby(&JoinLobbyEvent {
            lobby_id,
            moonlight_session_id: session_id,
            pin: None,
        })
        .await?;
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

/// Produce a Docker-legal name fragment (`[a-zA-Z0-9][a-zA-Z0-9_.-]*`).
fn sanitize(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Resolve what to mount and which executable to launch for a game.
///
/// Returns `(host_dir, exe_relative)` where `host_dir` is mounted at
/// `/games/<id>` and `exe_relative` (if any) becomes `TARGET_EXE`. `dir_path`
/// is usually the game folder; if it points directly at an `.exe` its parent
/// is mounted instead.
fn resolve_game_launch_target(game: &Game) -> Option<(PathBuf, Option<PathBuf>)> {
    let raw = game.dir_path.trim();
    if raw.is_empty() {
        return None;
    }
    let path = Path::new(raw);
    if !path.exists() {
        eprintln!("[wolf] game path does not exist: {raw}");
        return None;
    }
    if path.is_file() {
        let host_dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| path.to_path_buf());
        let exe = path.file_name().map(PathBuf::from);
        return Some((host_dir, exe));
    }
    Some((path.to_path_buf(), find_exe(path)))
}

/// Breadth-first search for a plausible game executable, preferring shallow
/// files and skipping common helper executables.
fn find_exe(root: &Path) -> Option<PathBuf> {
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::from([(root.to_path_buf(), 0)]);
    while let Some((dir, depth)) = queue.pop_front() {
        if depth > 5 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut subdirs = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                subdirs.push(path);
            } else if is_exe(&path) && !is_ignored_exe(&path) {
                return path.strip_prefix(root).ok().map(Path::to_path_buf);
            }
        }
        for subdir in subdirs {
            queue.push_back((subdir, depth + 1));
        }
    }
    None
}

fn is_exe(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

fn is_ignored_exe(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    [
        "unins", "uninstall", "setup", "install", "config", "dxsetup", "vcredist", "crash",
        "updater", "update",
    ]
    .iter()
    .any(|needle| name.contains(needle))
}
