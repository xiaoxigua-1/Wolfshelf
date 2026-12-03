//! Data models for the Wolf API (Wolf API v0.1).
//!
//! Mirrors the OpenAPI schema documented in `docs/wolf-api.md`. Required
//! nullable fields are modelled as `Option<T>` and are always serialized (so
//! `null` is sent explicitly, as Wolf expects).

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Runner (tagged union)
// ---------------------------------------------------------------------------

/// A Wolf runner: either a raw process command or a docker container.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Runner {
    Process {
        run_cmd: String,
    },
    Docker {
        name: String,
        image: String,
        #[serde(default)]
        mounts: Vec<String>,
        #[serde(default)]
        env: Vec<String>,
        #[serde(default)]
        devices: Vec<String>,
        #[serde(default)]
        ports: Vec<String>,
        #[serde(default)]
        base_create_json: Option<String>,
    },
}

impl Runner {
    /// A docker runner with no mounts/env/devices/ports.
    pub fn docker(name: impl Into<String>, image: impl Into<String>) -> Self {
        Runner::Docker {
            name: name.into(),
            image: image.into(),
            mounts: Vec::new(),
            env: Vec::new(),
            devices: Vec::new(),
            ports: Vec::new(),
            base_create_json: None,
        }
    }

    /// A process runner.
    pub fn process(run_cmd: impl Into<String>) -> Self {
        Runner::Process {
            run_cmd: run_cmd.into(),
        }
    }
}

// ---------------------------------------------------------------------------
// App / Profile
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct App {
    pub id: String,
    pub title: String,
    pub support_hdr: bool,
    pub icon_png_path: Option<String>,
    pub h264_gst_pipeline: String,
    pub hevc_gst_pipeline: String,
    pub av1_gst_pipeline: String,
    pub render_node: String,
    pub opus_gst_pipeline: String,
    pub start_virtual_compositor: bool,
    pub start_audio_server: bool,
    pub runner: Runner,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub id: String,
    pub icon_png_path: String,
    pub pin: Option<Vec<i64>>,
    pub apps: Vec<App>,
}

// ---------------------------------------------------------------------------
// Clients / pairing
// ---------------------------------------------------------------------------

/// Controller type override (`XBOX` | `PS` | `NINTENDO` | `AUTO`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Controller {
    Xbox,
    Ps,
    Nintendo,
    Auto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientSettings {
    pub run_uid: i64,
    pub run_gid: i64,
    pub controllers_override: Vec<Controller>,
    pub mouse_acceleration: f64,
    pub v_scroll_acceleration: f64,
    pub h_scroll_acceleration: f64,
    pub motion_controller_override: Controller,
}

/// Same as [`ClientSettings`] but every field is optional (only provided
/// fields are updated).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PartialClientSettings {
    pub run_uid: Option<i64>,
    pub run_gid: Option<i64>,
    pub controllers_override: Option<Vec<Controller>>,
    pub mouse_acceleration: Option<f64>,
    pub v_scroll_acceleration: Option<f64>,
    pub h_scroll_acceleration: Option<f64>,
    pub motion_controller_override: Option<Controller>,
}

impl ClientSettings {
    /// Convert full settings into the partial form used by lobby/settings APIs.
    pub fn to_partial(&self) -> PartialClientSettings {
        PartialClientSettings {
            run_uid: Some(self.run_uid),
            run_gid: Some(self.run_gid),
            controllers_override: Some(self.controllers_override.clone()),
            mouse_acceleration: Some(self.mouse_acceleration),
            v_scroll_acceleration: Some(self.v_scroll_acceleration),
            h_scroll_acceleration: Some(self.h_scroll_acceleration),
            motion_controller_override: Some(self.motion_controller_override),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedClient {
    pub client_id: String,
    pub app_state_folder: String,
    pub settings: ClientSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPairClient {
    pub pair_secret: String,
    pub client_ip: String,
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

/// A stream session as returned by `GET /sessions` (no `session_id`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSession {
    pub client_ip: String,
    pub aes_key: String,
    pub aes_iv: String,
    pub rtsp_fake_ip: String,
    pub video_width: i64,
    pub video_height: i64,
    pub video_refresh_rate: i64,
    pub audio_channel_count: i64,
    pub app_id: Option<String>,
    pub client_id: Option<String>,
    pub client_settings: Option<ClientSettings>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayMode {
    pub width: i64,
    pub height: i64,
    #[serde(rename = "refreshRate")]
    pub refresh_rate: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ColorRange {
    Jpeg,
    Mpeg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ColorSpace {
    Bt601,
    Bt709,
    Bt2020,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoSession {
    pub display_mode: DisplayMode,
    pub gst_pipeline: String,
    pub render_node: String,
    pub session_id: String,
    pub port: i64,
    pub timeout_ms: i64,
    pub wait_for_ping: bool,
    pub packet_size: i64,
    pub frames_with_invalid_ref_threshold: i64,
    pub fec_percentage: i64,
    pub min_required_fec_packets: i64,
    pub bitrate_kbps: i64,
    pub slices_per_frame: i64,
    pub color_range: ColorRange,
    pub color_space: ColorSpace,
    pub client_ip: String,
    pub rtp_secret_payload: Vec<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Speaker {
    FrontLeft,
    FrontRight,
    FrontCenter,
    LowFrequency,
    BackLeft,
    BackRight,
    SideLeft,
    SideRight,
    MaxSpeakers,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioMode {
    pub channels: i64,
    pub streams: i64,
    pub coupled_streams: i64,
    pub speakers: Vec<Speaker>,
    pub bitrate: i64,
    pub sample_rate: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSession {
    pub gst_pipeline: String,
    pub session_id: String,
    pub encrypt_audio: bool,
    pub aes_key: String,
    pub aes_iv: String,
    pub port: i64,
    pub wait_for_ping: bool,
    pub client_ip: String,
    pub rtp_secret_payload: Vec<i64>,
    pub packet_duration: i64,
    pub audio_mode: AudioMode,
}

// ---------------------------------------------------------------------------
// Lobby
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoSettings {
    pub width: i64,
    pub height: i64,
    pub refresh_rate: i64,
    pub wayland_render_node: String,
    pub runner_render_node: String,
    pub video_producer_buffer_caps: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSettings {
    pub channel_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lobby {
    pub id: String,
    pub name: String,
    pub icon_png_path: Option<String>,
    pub multi_user: bool,
    pub started_by_profile_id: String,
    pub pin_required: bool,
    pub stop_when_everyone_leaves: bool,
    pub runner: Runner,
    pub connected_sessions: Vec<String>,
}

// ---------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppDeleteRequest {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileRemoveRequest {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairRequest {
    pub pair_secret: String,
    pub pin: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnpairClientRequest {
    pub client_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateClientSettingsRequest {
    pub client_id: String,
    pub app_state_folder: Option<String>,
    pub settings: Option<PartialClientSettings>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerStartRequest {
    pub stop_stream_when_over: bool,
    pub session_id: String,
    pub runner: Runner,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSessionStartRequest {
    pub session_id: String,
    pub video_session: VideoSession,
    pub audio_session: AudioSession,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSessionPauseRequest {
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSessionStopRequest {
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSessionHandleInputRequest {
    pub session_id: String,
    pub input_packet_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateLobbyRequest {
    pub profile_id: String,
    pub name: String,
    pub icon_png_path: Option<String>,
    pub multi_user: bool,
    pub pin: Option<Vec<i64>>,
    pub stop_when_everyone_leaves: bool,
    pub video_settings: VideoSettings,
    pub audio_settings: AudioSettings,
    pub client_settings: Option<PartialClientSettings>,
    pub runner_state_folder: String,
    pub runner: Runner,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JoinLobbyEvent {
    pub lobby_id: String,
    pub moonlight_session_id: String,
    pub pin: Option<Vec<i64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeaveLobbyEvent {
    pub lobby_id: String,
    pub moonlight_session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StopLobbyEvent {
    pub lobby_id: String,
    pub pin: Option<Vec<i64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerPullImageRequest {
    pub image_name: String,
}

// ---------------------------------------------------------------------------
// Responses
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenericSuccessResponse {
    pub success: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenericErrorResponse {
    pub success: bool,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppListResponse {
    pub success: bool,
    pub apps: Vec<App>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileListResponse {
    pub success: bool,
    pub profiles: Vec<Profile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedClientsResponse {
    pub success: bool,
    pub clients: Vec<PairedClient>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingPairRequestsResponse {
    pub success: bool,
    pub requests: Vec<PendingPairClient>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSessionListResponse {
    pub success: bool,
    pub sessions: Vec<StreamSession>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSessionCreated {
    pub success: bool,
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LobbiesResponse {
    pub success: bool,
    pub lobbies: Vec<Lobby>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LobbyCreateResponse {
    pub success: bool,
    pub lobby_id: String,
}
