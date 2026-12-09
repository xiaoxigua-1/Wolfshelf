//! Glue between Wolfshelf settings and the `wolf-api` client.
//!
//! Launching a game mirrors wolf-ui's start flow: create a lobby for the game's
//! docker runner, then join it with the current Moonlight session so Wolf
//! switches the stream producer to the game. The API itself lives in the
//! `wolf-api` crate.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use wolf_api::{
    AudioSettings, Client, ClientBuilder, CreateLobbyRequest, JoinLobbyEvent, Runner,
    StopLobbyEvent, VideoSettings,
};

use tokio::sync::mpsc::UnboundedSender;

use crate::data::Game;
use crate::settings::AdminSettings;

#[derive(Debug, thiserror::Error)]
pub enum WolfError {
    #[error("launch image is not configured (Settings → Wolf)")]
    MissingImage,
    #[error("launch image is not available to Wolf: {0}")]
    ImageUnavailable(String),
    #[error("no active Wolf session found")]
    NoSession,
    #[error("game is not running (no matching Wolf lobby)")]
    NoLobby,
    #[error("no Wolf profile found")]
    NoProfile,
    #[error("profile name must not be empty")]
    EmptyProfileName,
    #[error(transparent)]
    Api(#[from] wolf_api::Error),
}

/// Ask Wolf to launch a game: create (or reuse) a lobby for its docker runner
/// and join it with the current session. `profile_id` is the Wolf profile the
/// user picked in the profile selector; when empty the first profile is used.
pub async fn start_game(
    settings: &AdminSettings,
    game: &Game,
    profile_id: Option<&str>,
) -> Result<(), WolfError> {
    let image = settings.wolf_image.trim();
    if image.is_empty() {
        return Err(WolfError::MissingImage);
    }

    // Wolf injects `WOLF_SESSION_ID` into the app's container (the Moonlight
    // session id). Fall back to the first active session when not set.
    let configured_session = resolve_session_id();

    let client = build_client(settings)?;
    // Avoid triggering Wolf's error path (which crashes when `container create`
    // fails): only launch if the image is actually present on the host. Wolf's
    // inspect proxy can fail transiently while podman is busy, so retry once
    // and log the real error instead of always reporting a missing image.
    if let Err(err) = client.inspect_image(image).await {
        if !matches!(&err, wolf_api::Error::Api(msg) if msg.starts_with("HTTP 404")) {
            log::warn!("inspect image {image} failed ({err}); retrying once");
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
        if let Err(err) = client.inspect_image(image).await {
            log::error!("launch image {image} is not available to Wolf: {err}");
            return Err(WolfError::ImageUnavailable(image.to_string()));
        }
    }

    // The active stream session (its ReflType exposes the session id as
    // `client_id`).
    let sessions = client.list_sessions().await?;
    let session = sessions
        .iter()
        .find(|s| {
            !configured_session.is_empty()
                && s.client_id.as_deref() == Some(configured_session.as_str())
        })
        .or_else(|| sessions.first())
        .ok_or(WolfError::NoSession)?;
    let moonlight_session_id = session
        .client_id
        .clone()
        .filter(|id| !id.is_empty())
        .ok_or(WolfError::NoSession)?;
    log::debug!(
        "start_game {}: moonlight session {moonlight_session_id}",
        game.id
    );

    let profiles = client.list_profiles().await?;
    // Never fall back to another user's profile: the lobby (and its state
    // folder) must belong to the profile that picked the game.
    let profile_id = match profile_id.map(str::trim).filter(|id| !id.is_empty()) {
        Some(id) => profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.id.clone())
            .ok_or(WolfError::NoProfile)?,
        None => profiles
            .first()
            .map(|p| p.id.clone())
            .ok_or(WolfError::NoProfile)?,
    };

    // Reuse a render node from any configured app (all share the same GPU).
    let apps = client.list_apps().await?;
    let render_node = apps
        .iter()
        .map(|a| a.render_node.clone())
        .find(|node| !node.trim().is_empty())
        .unwrap_or_else(|| "/dev/dri/renderD128".to_string());

    let name = runner_name(&game.id);
    let container_dir = format!("/games/{}", sanitize(&game.id));
    let mut mounts = Vec::new();
    let mut env = Vec::new();
    // All game containers share the launcher's data folders, so Proton builds
    // and the Steam runtime are downloaded once instead of per game.
    if let Some(state) = shared_host_state_dir().await {
        for (name, container_dir) in SHARED_DATA_DIRS {
            let host_dir = state.join(name);
            log::info!("sharing {container_dir} from {}", host_dir.display());
            mounts.push(format!("{}:{container_dir}:rw", host_dir.display()));
        }
    }
    let proton = game.proton_version.trim();
    let proton_path = if proton.is_empty() {
        "UMU-Proton"
    } else {
        proton
    };
    let debug_log = game.debug_log;
    if let Some((host_dir, exe)) = resolve_game_launch_target(game) {
        // The app usually runs inside a Wolf container, where the game path is
        // a container mount (e.g. `/games/...`). Wolf's runner mounts must use
        // the host path, so translate it the same way Wolf's introspect does.
        let host_dir = host_mount_path(&host_dir, &apps).await.unwrap_or(host_dir);
        mounts.push(format!("{}:{container_dir}:rw", host_dir.display()));
        if let Some(exe) = exe {
            let exe = exe.to_string_lossy().replace('\\', "/");
            let target_exe = format!("TARGET_EXE={container_dir}/{exe}");
            env.push(target_exe);
            env.push("RUN_GAMESCOPE=1".to_string());
            env.push(format!("PROTONPATH={proton_path}"));
            if debug_log {
                env.push("PROTON_LOG=1".to_string());
                env.push("PROTON_LOG_DIR=/home/retro/logs".to_string());
            }
        }
    }
    let runner = Runner::Docker {
        name: name.clone(),
        image: image.to_string(),
        mounts,
        env,
        devices: Vec::new(),
        ports: Vec::new(),
        base_create_json: None,
    };
    log::debug!("runner {name}: {runner:?}");

    // Remove any stale lobby of *this user* for this runner first (a previous
    // failed setup can leave a broken lobby behind), then create a fresh one.
    // Other profiles' lobbies must be left alone.
    for lobby in client.list_lobbies().await.unwrap_or_default() {
        if is_users_game_lobby(&lobby, &profile_id, &name) {
            log::debug!("stopping stale lobby {} for runner {name}", lobby.id);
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
        runner_state_folder: format!("profile-data/{profile_id}/{name}"),
        runner,
    };
    let lobby_id = client.create_lobby(&request).await?;
    log::info!("created lobby {lobby_id} for game {}", game.id);

    // Joining switches the Moonlight stream to the game.
    client
        .join_lobby(&JoinLobbyEvent {
            lobby_id: lobby_id.clone(),
            moonlight_session_id,
            pin: None,
        })
        .await?;
    log::info!("joined lobby {lobby_id} (game {})", game.id);
    Ok(())
}

/// Re-join the running lobby for a game with the current stream session (used
/// after the Moonlight client reconnects).
pub async fn reconnect_game(
    settings: &AdminSettings,
    profile_id: &str,
    game: &Game,
) -> Result<(), WolfError> {
    let configured = resolve_session_id();
    let client = build_client(settings)?;
    let name = runner_name(&game.id);
    let lobby = client
        .list_lobbies()
        .await?
        .into_iter()
        .find(|l| is_users_game_lobby(l, profile_id, &name))
        .ok_or_else(|| {
            log::warn!("reconnect {}: no lobby for runner {name}", game.id);
            WolfError::NoLobby
        })?;
    let sessions = client.list_sessions().await?;
    let session = sessions
        .iter()
        .find(|s| !configured.is_empty() && s.client_id.as_deref() == Some(configured.as_str()))
        .or_else(|| sessions.first())
        .ok_or(WolfError::NoSession)?;
    let moonlight_session_id = session
        .client_id
        .clone()
        .filter(|id| !id.is_empty())
        .ok_or(WolfError::NoSession)?;
    client
        .join_lobby(&JoinLobbyEvent {
            lobby_id: lobby.id.clone(),
            moonlight_session_id: moonlight_session_id.clone(),
            pin: None,
        })
        .await?;
    log::info!(
        "rejoined lobby {} for game {} (session {moonlight_session_id})",
        lobby.id,
        game.id
    );
    Ok(())
}

/// Subscribe to Wolf's `/events` SSE stream and notify `tx` whenever lobby or
/// container state changes. Reconnects automatically and triggers a full sync
/// after every (re)connection so missed events cannot leave stale status.
pub fn spawn_event_watcher(tx: UnboundedSender<()>) {
    crate::runtime::spawn(async move {
        loop {
            let settings = AdminSettings::load();
            if let Err(err) = watch_events(&settings, &tx).await {
                log::warn!("wolf events watcher: {err}");
            }
            let _ = tx.send(());
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        }
    });
}

async fn watch_events(settings: &AdminSettings, tx: &UnboundedSender<()>) -> Result<(), WolfError> {
    let client = build_client(settings)?;
    let mut response = client.events().await?;
    let _ = tx.send(());
    let mut buffer = String::new();
    while let Some(chunk) = response.chunk().await.map_err(wolf_api::Error::from)? {
        buffer.push_str(&String::from_utf8_lossy(&chunk).replace("\r\n", "\n"));
        while let Some(pos) = buffer.find("\n\n") {
            let block: String = buffer.drain(..pos + 2).collect();
            let event = block
                .lines()
                .find_map(|line| line.strip_prefix("event:").map(str::trim));
            if event.is_some_and(is_lifecycle_event) {
                let _ = tx.send(());
            }
        }
    }
    Ok(())
}

fn is_lifecycle_event(event: &str) -> bool {
    matches!(
        event.rsplit("::").next().unwrap_or(event),
        "CreateLobbyEvent" | "StopLobbyEvent" | "DockerContainerCreated" | "DockerContainerStopped"
    )
}

/// One Wolf profile as shown by the client's user selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserProfile {
    pub id: String,
    pub name: String,
}

/// List the Wolf profiles a client user can pick from.
pub async fn list_user_profiles(settings: &AdminSettings) -> Result<Vec<UserProfile>, WolfError> {
    let client = build_client(settings)?;
    Ok(client
        .list_profiles()
        .await?
        .into_iter()
        .map(|profile| UserProfile {
            id: profile.id,
            name: profile.name,
        })
        .collect())
}

/// A Wolf profile as the management GUI sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedProfile {
    pub id: String,
    pub name: String,
    /// Whether this profile's client TOML has a password set.
    pub has_password: bool,
    pub collection_count: usize,
}

/// List the Wolf profiles with their client-side state, for the user manager.
pub async fn list_managed_profiles(
    settings: &AdminSettings,
) -> Result<Vec<ManagedProfile>, WolfError> {
    let client = build_client(settings)?;
    let profiles = client.list_profiles().await?;
    Ok(profiles
        .into_iter()
        .map(|profile| {
            let user = crate::user_store::UserSettings::load(&profile.id);
            ManagedProfile {
                id: profile.id,
                name: profile.name,
                has_password: user.password_hash().is_some(),
                collection_count: user.collections.len(),
            }
        })
        .collect())
}

/// Create a new Wolf profile. Wolf requires the id up front, so a UUID is
/// generated here (a new profile starts with no apps).
pub async fn add_profile(settings: &AdminSettings, name: &str) -> Result<String, WolfError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(WolfError::EmptyProfileName);
    }
    let id = uuid::Uuid::new_v4().to_string();
    let profile = wolf_api::Profile {
        name: name.to_string(),
        id: id.clone(),
        icon_png_path: String::new(),
        pin: None,
        apps: Vec::new(),
    };
    build_client(settings)?.add_profile(&profile).await?;
    log::info!("created Wolf profile {name} ({id})");
    Ok(id)
}

/// Remove a Wolf profile and its per-user client settings.
pub async fn remove_profile(settings: &AdminSettings, id: &str) -> Result<(), WolfError> {
    build_client(settings)?.remove_profile(id).await?;
    crate::user_store::UserSettings::delete(id);
    log::info!("removed Wolf profile {id}");
    Ok(())
}

/// Public client builder for the management GUI.
pub fn admin_client(settings: &AdminSettings) -> Result<Client, WolfError> {
    build_client(settings)
}

/// Build a Wolf client from the configured transport.
fn build_client(settings: &AdminSettings) -> Result<Client, WolfError> {
    let mut builder = ClientBuilder::new(api_base(settings));
    match resolve_socket(settings) {
        Some(socket) => {
            log::debug!("wolf transport: unix socket {}", socket.display());
            builder = builder.unix_socket(socket);
        }
        None => log::debug!("wolf transport: http {}", api_base(settings)),
    }
    Ok(builder.build()?)
}

/// The docker runner name used for a game. Wolf appends `_<session>` to it.
pub fn runner_name(game_id: &str) -> String {
    format!("wolfshelf-{}", sanitize(game_id))
}

/// Whether a lobby belongs to `profile_id` and runs the given docker runner.
///
/// Every lobby is owned by the Wolf profile that started it, so status,
/// reconnect and stop must only consider this user's lobbies.
fn is_users_game_lobby(lobby: &wolf_api::Lobby, profile_id: &str, runner: &str) -> bool {
    lobby.started_by_profile_id == profile_id
        && matches!(&lobby.runner, Runner::Docker { name, .. } if name == runner)
}

/// Which of `game_ids` currently have a running Wolf lobby/container started
/// by `profile_id` (other users' sessions are ignored).
pub async fn running_games(
    settings: &AdminSettings,
    profile_id: &str,
    game_ids: &[String],
) -> Result<Vec<String>, WolfError> {
    let client = build_client(settings)?;
    let lobbies = client.list_lobbies().await?;
    let running: HashSet<&str> = lobbies
        .iter()
        .filter(|lobby| lobby.started_by_profile_id == profile_id)
        .filter_map(|lobby| match &lobby.runner {
            Runner::Docker { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    log::trace!("wolf lobbies: {} total", lobbies.len());
    Ok(game_ids
        .iter()
        .filter(|id| running.contains(runner_name(id).as_str()))
        .cloned()
        .collect())
}

/// Stop this user's Wolf lobby (and therefore the container) for a game.
pub async fn stop_game(
    settings: &AdminSettings,
    profile_id: &str,
    game: &Game,
) -> Result<(), WolfError> {
    let client = build_client(settings)?;
    let name = runner_name(&game.id);
    for lobby in client.list_lobbies().await? {
        if is_users_game_lobby(&lobby, profile_id, &name) {
            log::info!("stopping lobby {} for game {}", lobby.id, game.id);
            client
                .stop_lobby(&StopLobbyEvent {
                    lobby_id: lobby.id,
                    pin: None,
                })
                .await?;
        }
    }
    Ok(())
}

/// Path to Wolf's UNIX socket: the configured value, then `WOLF_SOCKET_PATH`,
/// then `$XDG_RUNTIME_DIR/wolf/wolf.sock` when it exists.
fn resolve_socket(settings: &AdminSettings) -> Option<PathBuf> {
    let configured = settings.wolf_socket.trim();
    if !configured.is_empty() {
        return Some(socket_path(configured));
    }
    if let Ok(raw) = std::env::var("WOLF_SOCKET_PATH") {
        let raw = raw.trim();
        if !raw.is_empty() {
            return Some(socket_path(raw));
        }
    }
    let dir = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let path = PathBuf::from(dir).join("wolf").join("wolf.sock");
    path.exists().then_some(path)
}

/// Accept either the socket file or the directory containing `wolf.sock`.
fn socket_path(raw: &str) -> PathBuf {
    let path = PathBuf::from(raw);
    if path.is_dir() {
        path.join("wolf.sock")
    } else {
        path
    }
}

fn api_base(settings: &AdminSettings) -> String {
    let raw = settings.wolf_api_url.trim();
    let base = if raw.is_empty() {
        "http://127.0.0.1:47989"
    } else {
        raw
    };
    base.trim_end_matches('/').to_string()
}

/// The Moonlight session id Wolf injects into the app's container as
/// `WOLF_SESSION_ID`. Empty when the app isn't running under Wolf, in which
/// case callers fall back to the first active session.
fn resolve_session_id() -> String {
    std::env::var("WOLF_SESSION_ID")
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Produce a Docker-legal name fragment (`[a-zA-Z0-9][a-zA-Z0-9_.-]*`).
/// ASCII ids are unchanged; ids with path/non-ASCII characters get a stable
/// hash suffix so different games can't share a runner/container name.
fn sanitize(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    let mut changed = false;
    for c in id.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
            out.push(c);
        } else {
            changed = true;
            out.push('_');
        }
    }
    if changed {
        out.push('-');
        out.push_str(&crate::util::short_hash(id));
    }
    out
}

/// One mount entry from `/proc/self/mountinfo`, decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MountEntry {
    mount_point: String,
}

/// Container ID detection mirrors Wolf's `introspect.cpp`: look for a
/// 64+ hex segment followed eventually by `/host` (matches `/hostname`).
fn current_container_id() -> Option<String> {
    static PATTERN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        regex::Regex::new(r"/([a-fA-F0-9]{64,})/.*/host").expect("valid container id regex")
    });
    let content = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    content.lines().find_map(|line| {
        pattern
            .captures(line)
            .and_then(|captures| captures.get(1))
            .map(|id| id.as_str().to_string())
    })
}

fn decode_mountinfo_path(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let octal: String = chars.by_ref().take(3).collect();
        if let Ok(byte) = u8::from_str_radix(&octal, 8) {
            out.push(byte as char);
        } else {
            out.push('\\');
            out.push_str(&octal);
        }
    }
    out
}

fn parse_mountinfo(content: &str) -> Vec<MountEntry> {
    content
        .lines()
        .filter_map(|line| {
            let (pre, _) = line.split_once(" - ")?;
            let fields: Vec<&str> = pre.split_whitespace().collect();
            if fields.len() < 5 {
                return None;
            }
            Some(MountEntry {
                mount_point: decode_mountinfo_path(fields[4]),
            })
        })
        .collect()
}

/// Longest mount point that contains `local_path`.
fn mount_for_path<'a>(mounts: &'a [MountEntry], local_path: &Path) -> Option<&'a MountEntry> {
    mounts
        .iter()
        .filter(|mount| local_path.starts_with(Path::new(&mount.mount_point)))
        .max_by_key(|mount| mount.mount_point.len())
}

#[derive(Debug, Clone)]
struct HostMount {
    source: std::path::PathBuf,
    destination: std::path::PathBuf,
}

/// Podman/Docker socket mounted into the app container. Wolf itself talks to
/// the same API; the app only has the socket path, not the Docker CLI.
fn docker_socket_path() -> Option<std::path::PathBuf> {
    for var in ["DOCKER_HOST", "PODMAN_SOCKET"] {
        if let Ok(value) = std::env::var(var) {
            let path = value.strip_prefix("unix://").unwrap_or(&value);
            if !path.is_empty() && Path::new(path).exists() {
                return Some(std::path::PathBuf::from(path));
            }
        }
    }
    [
        "/run/user/1000/podman/podman.sock",
        "/run/podman/podman.sock",
        "/var/run/docker.sock",
        "/run/docker.sock",
    ]
    .into_iter()
    .map(std::path::PathBuf::from)
    .find(|path| path.exists())
}

fn parse_container_mounts(json: &serde_json::Value) -> Vec<HostMount> {
    json.get("Mounts")
        .and_then(|mounts| mounts.as_array())
        .into_iter()
        .flatten()
        .filter_map(|mount| {
            Some(HostMount {
                source: std::path::PathBuf::from(mount.get("Source")?.as_str()?),
                destination: std::path::PathBuf::from(mount.get("Destination")?.as_str()?),
            })
        })
        .collect()
}

/// Inspect the current container through the Docker/Podman API (equivalent to
/// Wolf's `docker_api.get_by_id`), returning its host-visible mounts.
async fn docker_container_mounts(container_id: &str) -> Option<Vec<HostMount>> {
    let socket = docker_socket_path()?;
    let http = reqwest::Client::builder()
        .unix_socket(socket)
        .build()
        .ok()?;
    let base = "http://localhost";
    let mut versions = Vec::new();
    if let Ok(response) = http.get(format!("{base}/version")).send().await
        && let Ok(value) = response.json::<serde_json::Value>().await
        && let Some(api) = value.get("ApiVersion").and_then(|v| v.as_str())
    {
        versions.push(format!("v{}", api.trim_start_matches('v')));
    }
    versions.push("v1.40".to_string());
    versions.push(String::new());

    for version in versions {
        let url = if version.is_empty() {
            format!("{base}/containers/{container_id}/json")
        } else {
            format!("{base}/{version}/containers/{container_id}/json")
        };
        let Ok(response) = http.get(url).send().await else {
            continue;
        };
        if !response.status().is_success() {
            continue;
        }
        let Ok(json) = response.json::<serde_json::Value>().await else {
            continue;
        };
        return Some(parse_container_mounts(&json));
    }
    None
}

/// Host path translation can be turned off during development with
/// `WOLFSHELF_HOST_MOUNTS=0` (also accepts false/off/no).
fn host_mount_translation_enabled() -> bool {
    match std::env::var("WOLFSHELF_HOST_MOUNTS") {
        Ok(value) => !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => true,
    }
}

/// Host path for a path inside a container.
///
/// Wolf mounts host directories into app containers, so a game path chosen in
/// the admin app (e.g. `/games/RJ1/Game.exe`) means nothing on the host. The
/// mapping is resolved from this container's own mounts first, then from the
/// mounts Wolf reports for its configured apps: the client container does not
/// have to mount the game folder itself, while the admin container that picked
/// the game usually does.
async fn host_mount_path(local_path: &Path, apps: &[wolf_api::App]) -> Option<PathBuf> {
    if !host_mount_translation_enabled() {
        log::debug!("host mount translation disabled by WOLFSHELF_HOST_MOUNTS");
        return None;
    }
    if let Some(path) = own_container_mount_path(local_path).await {
        log::info!(
            "detected mounted {} in the host as {}",
            local_path.display(),
            path.display()
        );
        return Some(path);
    }
    if let Some(path) = app_mount_host_path(local_path, apps) {
        log::info!(
            "using Wolf app mount to translate {} to {}",
            local_path.display(),
            path.display()
        );
        return Some(path);
    }
    log::warn!(
        "unable to translate {} to a host path, using it as-is",
        local_path.display()
    );
    None
}

/// Folders shared by every game container inside Wolf's state folder, with the
/// path they are mounted at.
const SHARED_DATA_DIRS: [(&str, &str); 2] = [
    ("umu", "/home/retro/.local/share/umu"),
    ("steam", "/home/retro/.local/share/Steam"),
];
/// Wolf mounts an app's state folder here, whatever the container user's home.
const WOLF_HOME: &str = "/home/retro";

/// Host directory holding the shared launcher data.
///
/// Wolf keeps app state under `HOST_APPS_STATE_FOLDER` (`/etc/wolf` by
/// default). When that folder is mounted into this container it can be
/// translated directly; otherwise derive it from the home mount Wolf gives this
/// app (`<state>/<app state folder>/<app title>`).
async fn shared_host_state_dir() -> Option<PathBuf> {
    let state = std::env::var("HOST_APPS_STATE_FOLDER")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/etc/wolf".to_string());
    if let Some(host) = own_container_mount_path(Path::new(&state)).await {
        return Some(host);
    }
    let host_home = own_container_mount_path(Path::new(WOLF_HOME)).await?;
    state_root_from_home(&host_home).map(Path::to_path_buf)
}

/// Strip `<app state folder>/<app title>` from Wolf's home mount source.
fn state_root_from_home(host_home: &Path) -> Option<&Path> {
    host_home.parent()?.parent()
}

/// Translate through the mounts of this very container (Docker/Podman API).
async fn own_container_mount_path(local_path: &Path) -> Option<PathBuf> {
    let container_id = current_container_id()?;
    let mountinfo = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    let mounts = parse_mountinfo(&mountinfo);
    let mount = mount_for_path(&mounts, local_path)?;
    let host_mounts = docker_container_mounts(&container_id).await?;
    let mount_point = Path::new(&mount.mount_point);
    let remainder = local_path.strip_prefix(mount_point).ok()?;
    host_mounts
        .iter()
        .find(|host_mount| host_mount.destination == mount_point)
        .map(|host_mount| host_mount.source.join(remainder))
}

/// Translate through the mount table of Wolf's configured apps (`src:dst[:opts]`).
fn app_mount_host_path(local_path: &Path, apps: &[wolf_api::App]) -> Option<PathBuf> {
    let mut best: Option<(&str, &str)> = None;
    for app in apps {
        let wolf_api::Runner::Docker { mounts, .. } = &app.runner else {
            continue;
        };
        for mount in mounts {
            let Some((source, destination)) = parse_mount_spec(mount) else {
                continue;
            };
            if !local_path.starts_with(destination) {
                continue;
            }
            if best.is_none_or(|(_, current)| destination.len() > current.len()) {
                best = Some((source, destination));
            }
        }
    }
    let (source, destination) = best?;
    let remainder = local_path.strip_prefix(destination).ok()?;
    Some(Path::new(source).join(remainder))
}

/// Split a Wolf mount spec (`/host/path:/container/path:rw`) into source and
/// destination.
fn parse_mount_spec(spec: &str) -> Option<(&str, &str)> {
    let mut parts = spec.split(':');
    let source = parts.next()?.trim();
    let destination = parts.next()?.trim();
    (!source.is_empty() && destination.starts_with('/')).then_some((source, destination))
}

/// Resolve what to mount and which executable to launch for a game.
///
/// Returns `(host_dir, exe_relative)` where `host_dir` is mounted at
/// `/games/<id>` and `exe_relative` (if any) becomes `TARGET_EXE`. This
/// mirrors the known-good launch:
/// `podman run -e TARGET_EXE=/games/<id>/<exe> -v <dir>:/games/<id> <image>`.
///
/// Paths are returned as configured and are NOT required to exist in this
/// process: the app may itself run in a container while Wolf, on the host,
/// performs the mount.
fn resolve_game_launch_target(game: &Game) -> Option<(PathBuf, Option<PathBuf>)> {
    let raw = game.dir_path.trim();
    if raw.is_empty() {
        return None;
    }
    let path = Path::new(raw);
    // Legacy: `dir_path` points directly at an executable; mount its parent.
    if path.is_file() {
        let host_dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.to_path_buf());
        let exe = path.file_name().map(PathBuf::from);
        return Some((host_dir, exe));
    }
    // Otherwise `dir_path` is the game folder, mounted as-is. Prefer the
    // executable chosen when the game was added; only auto-detect when the
    // folder is visible locally (and nothing was chosen).
    let chosen = game.exe_path.trim();
    let exe = if !chosen.is_empty() {
        Some(PathBuf::from(chosen))
    } else if path.exists() {
        crate::exe::find_best_exe(path).map(PathBuf::from)
    } else {
        None
    };
    Some((path.to_path_buf(), exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_matches_the_users_game_lobby() {
        let lobby = wolf_api::Lobby {
            id: "l1".into(),
            name: "Game".into(),
            icon_png_path: None,
            multi_user: false,
            started_by_profile_id: "user-a".into(),
            pin_required: false,
            stop_when_everyone_leaves: false,
            runner: Runner::Docker {
                name: "wolfshelf-RJ1".into(),
                image: "img".into(),
                mounts: Vec::new(),
                env: Vec::new(),
                devices: Vec::new(),
                ports: Vec::new(),
                base_create_json: None,
            },
            connected_sessions: Vec::new(),
        };
        assert!(is_users_game_lobby(&lobby, "user-a", "wolfshelf-RJ1"));
        assert!(!is_users_game_lobby(&lobby, "user-b", "wolfshelf-RJ1"));
        assert!(!is_users_game_lobby(&lobby, "user-a", "wolfshelf-RJ2"));
    }

    #[test]
    fn sanitize_keeps_ascii_and_hashes_others() {
        assert_eq!(sanitize("RJ01480824"), "RJ01480824");
        assert_eq!(sanitize("1145360"), "1145360");
        let a = sanitize("local:/games/遊戲");
        assert!(a.starts_with("local__games_"));
        let b = sanitize("local:/games/映画");
        assert_ne!(a, b);
        assert_eq!(a, sanitize("local:/games/遊戲"));
    }

    #[test]
    fn decodes_and_selects_the_longest_mount() {
        let content = "1 0 8:1 /home/user/Game\040Dir /games rw - ext4 /dev/sda1 rw\n\
2 0 0:1 / / rw - overlay overlay rw\n";
        let mounts = parse_mountinfo(content);
        assert_eq!(mounts[0].mount_point, "/games");
        let selected = mount_for_path(&mounts, Path::new("/games/RJ001/file.exe")).unwrap();
        assert_eq!(selected.mount_point, "/games");
    }

    #[test]
    fn parses_podman_container_mounts() {
        let json = serde_json::json!({
            "Mounts": [
                {"Source": "/home/user/Games", "Destination": "/games"},
                {"Source": "/tmp", "Destination": "/run/tmp"}
            ]
        });
        let mounts = parse_container_mounts(&json);
        assert_eq!(mounts.len(), 2);
        assert_eq!(mounts[0].source, Path::new("/home/user/Games"));
        assert_eq!(mounts[0].destination, Path::new("/games"));
    }

    #[test]
    fn parses_mount_specs() {
        assert_eq!(
            parse_mount_spec("/home/user/Games:/games:rw"),
            Some(("/home/user/Games", "/games"))
        );
        assert_eq!(
            parse_mount_spec("/home/user/Games:/games"),
            Some(("/home/user/Games", "/games"))
        );
        assert_eq!(
            parse_mount_spec("lutris:/var/lutris/:rw"),
            Some(("lutris", "/var/lutris/"))
        );
        assert_eq!(parse_mount_spec(""), None);
        assert_eq!(parse_mount_spec("/only-a-source"), None);
    }

    #[test]
    fn translates_with_a_configured_app_mount() {
        let app: wolf_api::App = serde_json::from_value(serde_json::json!({
            "id": "a1",
            "title": "Wolfshelf-admin",
            "support_hdr": false,
            "icon_png_path": null,
            "h264_gst_pipeline": "",
            "hevc_gst_pipeline": "",
            "av1_gst_pipeline": "",
            "render_node": "/dev/dri/renderD128",
            "opus_gst_pipeline": "",
            "start_virtual_compositor": true,
            "start_audio_server": false,
            "runner": {
                "type": "docker",
                "name": "Wolfshelf-admin",
                "image": "localhost/wolfshelf-admin:latest",
                "mounts": ["/home/user/Download/HGame:/games:rw"]
            }
        }))
        .unwrap();
        assert_eq!(
            app_mount_host_path(Path::new("/games/RJ1/Game.exe"), &[app]),
            Some(PathBuf::from("/home/user/Download/HGame/RJ1/Game.exe"))
        );
        assert_eq!(
            app_mount_host_path(Path::new("/elsewhere/Game.exe"), &[]),
            None
        );
    }

    #[test]
    fn derives_the_state_root_from_the_home_mount() {
        assert_eq!(
            state_root_from_home(Path::new("/srv/wolf/2091706230687987967/Wolfshelf-client")),
            Some(Path::new("/srv/wolf"))
        );
        assert_eq!(state_root_from_home(Path::new("/")), None);
    }

    #[test]
    fn recognizes_namespaced_lifecycle_events() {
        assert!(is_lifecycle_event("wolf::core::events::CreateLobbyEvent"));
        assert!(is_lifecycle_event(
            "wolf::core::events::DockerContainerStopped"
        ));
        assert!(!is_lifecycle_event("wolf::core::events::IDRRequestEvent"));
    }
}
