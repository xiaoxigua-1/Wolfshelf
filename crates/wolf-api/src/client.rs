//! Wolf API client. Supports both a UNIX socket (the recommended transport)
//! and plain HTTP.

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::models::*;

/// Errors returned by the Wolf client.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("request failed: {0}")]
    Request(#[from] reqwest::Error),
    #[error("Wolf API error: {0}")]
    Api(String),
    #[error("invalid response: {0}")]
    InvalidResponse(String),
}

#[derive(serde::Deserialize)]
struct Envelope {
    success: bool,
    #[serde(default)]
    error: Option<String>,
}

/// Builder for a [`Client`].
///
/// ```no_run
/// # async fn f() -> Result<(), wolf_api::Error> {
/// let client = wolf_api::ClientBuilder::new("http://127.0.0.1:47989")
///     .unix_socket("/run/user/1000/wolf/wolf.sock")
///     .build()?;
/// let apps = client.list_apps().await?;
/// # Ok(()) }
/// ```
#[derive(Debug, Clone)]
pub struct ClientBuilder {
    api_url: String,
    #[cfg(unix)]
    unix_socket: Option<std::path::PathBuf>,
}

impl ClientBuilder {
    /// Create a builder targeting an HTTP base URL (e.g. `http://host:47989`).
    pub fn new(api_url: impl Into<String>) -> Self {
        Self {
            api_url: api_url.into(),
            #[cfg(unix)]
            unix_socket: None,
        }
    }

    /// Talk to Wolf over a UNIX socket instead of TCP. Overrides `api_url`.
    #[cfg(unix)]
    pub fn unix_socket(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.unix_socket = Some(path.into());
        self
    }

    /// Build the client.
    pub fn build(self) -> Result<Client, Error> {
        #[cfg(unix)]
        if let Some(path) = self.unix_socket {
            let http = reqwest::Client::builder().unix_socket(path).build()?;
            return Ok(Client {
                http,
                base: "http://localhost".to_string(),
            });
        }
        let http = reqwest::Client::builder().build()?;
        Ok(Client {
            http,
            base: self.api_url.trim_end_matches('/').to_string(),
        })
    }
}

/// A Wolf API client.
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
}

impl Client {
    /// Create a client over plain HTTP.
    pub fn new(api_url: impl Into<String>) -> Result<Self, Error> {
        ClientBuilder::new(api_url).build()
    }

    /// Create a client over a UNIX socket (unix platforms only).
    #[cfg(unix)]
    pub fn unix(path: impl Into<std::path::PathBuf>) -> Result<Self, Error> {
        ClientBuilder::new("http://localhost")
            .unix_socket(path)
            .build()
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/v1{path}", self.base)
    }

    async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, Error> {
        log::debug!("wolf api: GET {path}");
        let response = self.http.get(self.url(path)).send().await?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            log::warn!("wolf api: GET {path} -> HTTP {}: {text}", status.as_u16());
            return Err(Error::Api(format!("HTTP {}: {text}", status.as_u16())));
        }
        serde_json::from_str(&text).map_err(|e| Error::InvalidResponse(e.to_string()))
    }

    async fn post_json<T: Serialize>(&self, path: &str, body: &T) -> Result<String, Error> {
        log::debug!("wolf api: POST {path}");
        let response = self.http.post(self.url(path)).json(body).send().await?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            log::warn!("wolf api: POST {path} -> HTTP {}: {text}", status.as_u16());
            return Err(Error::Api(format!("HTTP {}: {text}", status.as_u16())));
        }
        Ok(text)
    }

    async fn post_success<T: Serialize>(&self, path: &str, body: &T) -> Result<(), Error> {
        let text = self.post_json(path, body).await?;
        if let Ok(envelope) = serde_json::from_str::<Envelope>(&text) {
            if !envelope.success {
                return Err(Error::Api(
                    envelope
                        .error
                        .unwrap_or_else(|| "unknown error".to_string()),
                ));
            }
        }
        Ok(())
    }

    // ----- Apps ------------------------------------------------------------

    pub async fn list_apps(&self) -> Result<Vec<App>, Error> {
        Ok(self.get_json::<AppListResponse>("/apps").await?.apps)
    }

    pub async fn add_app(&self, app: &App) -> Result<(), Error> {
        self.post_success("/apps/add", app).await
    }

    pub async fn delete_app(&self, id: &str) -> Result<(), Error> {
        self.post_success("/apps/delete", &AppDeleteRequest { id: id.into() })
            .await
    }

    // ----- Profiles --------------------------------------------------------

    pub async fn list_profiles(&self) -> Result<Vec<Profile>, Error> {
        Ok(self
            .get_json::<ProfileListResponse>("/profiles")
            .await?
            .profiles)
    }

    pub async fn add_profile(&self, profile: &Profile) -> Result<(), Error> {
        self.post_success("/profiles/add", profile).await
    }

    pub async fn remove_profile(&self, id: &str) -> Result<(), Error> {
        self.post_success("/profiles/remove", &ProfileRemoveRequest { id: id.into() })
            .await
    }

    // ----- Clients & pairing ----------------------------------------------

    pub async fn list_clients(&self) -> Result<Vec<PairedClient>, Error> {
        Ok(self
            .get_json::<PairedClientsResponse>("/clients")
            .await?
            .clients)
    }

    pub async fn pending_pair_requests(&self) -> Result<Vec<PendingPairClient>, Error> {
        Ok(self
            .get_json::<PendingPairRequestsResponse>("/pair/pending")
            .await?
            .requests)
    }

    pub async fn pair_client(&self, pair_secret: &str, pin: &str) -> Result<(), Error> {
        self.post_success(
            "/pair/client",
            &PairRequest {
                pair_secret: pair_secret.into(),
                pin: pin.into(),
            },
        )
        .await
    }

    pub async fn unpair_client(&self, client_id: &str) -> Result<(), Error> {
        self.post_success(
            "/unpair/client",
            &UnpairClientRequest {
                client_id: client_id.into(),
            },
        )
        .await
    }

    pub async fn update_client_settings(
        &self,
        request: &UpdateClientSettingsRequest,
    ) -> Result<(), Error> {
        self.post_success("/clients/settings", request).await
    }

    // ----- Sessions --------------------------------------------------------

    pub async fn list_sessions(&self) -> Result<Vec<StreamSession>, Error> {
        Ok(self
            .get_json::<StreamSessionListResponse>("/sessions")
            .await?
            .sessions)
    }

    /// Create a session and return its `session_id`.
    pub async fn add_session(&self, session: &StreamSession) -> Result<String, Error> {
        let text = self.post_json("/sessions/add", session).await?;
        serde_json::from_str::<StreamSessionCreated>(&text)
            .map(|r| r.session_id)
            .map_err(|e| Error::InvalidResponse(e.to_string()))
    }

    pub async fn start_session(&self, request: &StreamSessionStartRequest) -> Result<(), Error> {
        self.post_success("/sessions/start", request).await
    }

    pub async fn pause_session(&self, session_id: &str) -> Result<(), Error> {
        self.post_success(
            "/sessions/pause",
            &StreamSessionPauseRequest {
                session_id: session_id.into(),
            },
        )
        .await
    }

    pub async fn stop_session(&self, session_id: &str) -> Result<(), Error> {
        self.post_success(
            "/sessions/stop",
            &StreamSessionStopRequest {
                session_id: session_id.into(),
            },
        )
        .await
    }

    pub async fn send_input(&self, session_id: &str, input_packet_hex: &str) -> Result<(), Error> {
        self.post_success(
            "/sessions/input",
            &StreamSessionHandleInputRequest {
                session_id: session_id.into(),
                input_packet_hex: input_packet_hex.into(),
            },
        )
        .await
    }

    // ----- Lobbies ---------------------------------------------------------

    pub async fn list_lobbies(&self) -> Result<Vec<Lobby>, Error> {
        Ok(self.get_json::<LobbiesResponse>("/lobbies").await?.lobbies)
    }

    /// Create a lobby and return its `lobby_id`.
    pub async fn create_lobby(&self, request: &CreateLobbyRequest) -> Result<String, Error> {
        let text = self.post_json("/lobbies/create", request).await?;
        serde_json::from_str::<LobbyCreateResponse>(&text)
            .map(|r| r.lobby_id)
            .map_err(|e| Error::InvalidResponse(e.to_string()))
    }

    pub async fn join_lobby(&self, request: &JoinLobbyEvent) -> Result<(), Error> {
        self.post_success("/lobbies/join", request).await
    }

    pub async fn leave_lobby(&self, request: &LeaveLobbyEvent) -> Result<(), Error> {
        self.post_success("/lobbies/leave", request).await
    }

    pub async fn stop_lobby(&self, request: &StopLobbyEvent) -> Result<(), Error> {
        self.post_success("/lobbies/stop", request).await
    }

    // ----- Runners ---------------------------------------------------------

    /// Start a runner in a session.
    ///
    /// Wolf's `/runners/start` handler fires the start event and then closes the
    /// connection **without sending an HTTP response** on success (only errors
    /// are returned as JSON). Treat the resulting "connection closed before
    /// message completed" as success.
    pub async fn start_runner(&self, request: &RunnerStartRequest) -> Result<(), Error> {
        let response = self
            .http
            .post(self.url("/runners/start"))
            .timeout(std::time::Duration::from_secs(15))
            .json(request)
            .send()
            .await;
        let response = match response {
            Ok(response) => response,
            Err(err) if is_incomplete_message(&err) => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(Error::Api(format!("HTTP {}: {text}", status.as_u16())));
        }
        if let Ok(envelope) = serde_json::from_str::<Envelope>(&text) {
            if !envelope.success {
                return Err(Error::Api(
                    envelope
                        .error
                        .unwrap_or_else(|| "unknown error".to_string()),
                ));
            }
        }
        Ok(())
    }

    // ----- Docker ----------------------------------------------------------

    /// Pull an image, returning the streamed NDJSON progress events.
    pub async fn pull_image(&self, image_name: &str) -> Result<Vec<serde_json::Value>, Error> {
        let mut response = self
            .http
            .post(self.url("/docker/images/pull"))
            .json(&DockerPullImageRequest {
                image_name: image_name.into(),
            })
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await?;
            return Err(Error::Api(format!("HTTP {}: {text}", status.as_u16())));
        }

        let mut buffer = String::new();
        let mut events = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(pos) = buffer.find('\n') {
                let line: String = buffer.drain(..=pos).collect();
                push_event(&mut events, line.trim());
            }
        }
        if !buffer.trim().is_empty() {
            push_event(&mut events, buffer.trim());
        }
        Ok(events)
    }

    /// Inspect a docker image (raw Docker API JSON).
    pub async fn inspect_image(&self, image_name: &str) -> Result<serde_json::Value, Error> {
        let response = self
            .http
            .get(self.url("/docker/images/inspect"))
            .query(&[("image_name", image_name)])
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(Error::Api(format!("HTTP {}: {text}", status.as_u16())));
        }
        serde_json::from_str(&text).map_err(|e| Error::InvalidResponse(e.to_string()))
    }

    // ----- Utils / meta ----------------------------------------------------

    /// Fetch an app icon PNG by its `icon_path`.
    pub async fn get_icon(&self, icon_path: &str) -> Result<Vec<u8>, Error> {
        let response = self
            .http
            .get(self.url("/utils/get-icon"))
            .query(&[("icon_path", icon_path)])
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await?;
            return Err(Error::Api(format!("HTTP {}: {text}", status.as_u16())));
        }
        Ok(response.bytes().await?.to_vec())
    }

    /// Open the SSE event stream. The caller reads chunks from the returned
    /// response (`server-sent events` framing).
    pub async fn events(&self) -> Result<reqwest::Response, Error> {
        let response = self.http.get(self.url("/events")).send().await?;
        let status = response.status();
        if !status.is_success() {
            let text = response.text().await?;
            return Err(Error::Api(format!("HTTP {}: {text}", status.as_u16())));
        }
        Ok(response)
    }

    /// Fetch the server's OpenAPI schema.
    pub async fn openapi_schema(&self) -> Result<serde_json::Value, Error> {
        self.get_json("/openapi-schema").await
    }
}

/// Whether the request failed because the server closed the connection before
/// completing the response (hyper's `IncompleteMessage`).
fn is_incomplete_message(err: &reqwest::Error) -> bool {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(err);
    while let Some(cause) = source {
        let msg = cause.to_string();
        if msg.contains("connection closed before message completed")
            || msg.contains("IncompleteMessage")
        {
            return true;
        }
        source = cause.source();
    }
    false
}

fn push_event(events: &mut Vec<serde_json::Value>, line: &str) {
    if line.is_empty() {
        return;
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(line) {
        events.push(value);
    }
}
