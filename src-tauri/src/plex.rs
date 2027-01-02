#[path = "plex_discover.rs"]
mod discover;
#[path = "plex_source_info.rs"]
mod source_info;
mod listens;
pub use source_info::PlexFileInfo;
pub use discover::{PlexDiscoverPage, PlexDiscoverRecent, PlexDiscoverHub, PlexDiscoverArtistContent, PlexLibraryMixPage, PlexMixYears, PlexMixStyles, PlexStyleSelection};
use crate::audio::MediaLocator;
use crate::config::AppConfig;
use reqwest::{header::CONTENT_TYPE, RequestBuilder, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const PLEX_CLIENT_ID: &str = "sonante-audio-player";
const PLEX_PRODUCT_NAME: &str = "Sonante";
const PLEX_VERSION: &str = env!("CARGO_PKG_VERSION");
const PLEX_RESOURCES_URL: &str =
    "https://plex.tv/api/v2/resources?includeHttps=1&includeRelay=1";
const PLEX_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_PLEX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const PLEX_IMAGE_TRANSCODE_SIZE: u16 = 600;
const SUPPORTED_IMAGE_CONTENT_TYPES: &[&str] = &[
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/gif",
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum PlexErrorKind {
    SourceDisabled,
    Timeout,
    Transport,
    Unauthorized,
    NotFound,
    ServerError(u16),
    HttpError(u16),
    InvalidResponse,
    IdentityMismatch,
    ServerSelectionRequired,
    ServerNotFound,
    ConfigurationChanged,
    StateUnavailable,
    InvalidImageReference,
    UnsupportedImageType,
    ImageTooLarge,
}

/// Recognizes the two public messages of a request that had no answer. The screens do the same
/// in `src/utils/connectionRetry.ts`.
pub(crate) fn did_not_answer(message: &str) -> bool {
    message.starts_with("Tempo limite ao ") || message.ends_with("por erro de conexão.")
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlexError {
    operation: &'static str,
    kind: PlexErrorKind,
}

impl PlexError {
    fn from_transport(operation: &'static str, error: &reqwest::Error) -> Self {
        let kind = if error.is_timeout() {
            PlexErrorKind::Timeout
        } else {
            PlexErrorKind::Transport
        };
        Self { operation, kind }
    }

    fn from_status(operation: &'static str, status: StatusCode) -> Self {
        let kind = match status {
            StatusCode::UNAUTHORIZED => PlexErrorKind::Unauthorized,
            StatusCode::NOT_FOUND => PlexErrorKind::NotFound,
            status if status.is_server_error() => PlexErrorKind::ServerError(status.as_u16()),
            status => PlexErrorKind::HttpError(status.as_u16()),
        };
        Self { operation, kind }
    }

    fn invalid_response(operation: &'static str) -> Self {
        Self {
            operation,
            kind: PlexErrorKind::InvalidResponse,
        }
    }

    fn public_message(&self) -> String {
        match self.kind {
            PlexErrorKind::Timeout => {
                format!("Tempo limite ao {} no Plex.", self.operation)
            }
            PlexErrorKind::Transport => {
                format!("Não foi possível {} no Plex por erro de conexão.", self.operation)
            }
            PlexErrorKind::Unauthorized => {
                format!("O Plex recusou a autenticação ao {} (HTTP 401).", self.operation)
            }
            PlexErrorKind::NotFound => {
                format!("O recurso solicitado não foi encontrado ao {} no Plex (HTTP 404).", self.operation)
            }
            PlexErrorKind::ServerError(status) => {
                format!("O servidor Plex falhou ao {} (HTTP {}).", self.operation, status)
            }
            PlexErrorKind::HttpError(status) => {
                format!("O Plex recusou a operação de {} (HTTP {}).", self.operation, status)
            }
            PlexErrorKind::InvalidResponse => {
                format!("O Plex retornou uma resposta inválida ao {}.", self.operation)
            }
            PlexErrorKind::IdentityMismatch => {
                "A rota Plex respondeu como outro servidor e foi rejeitada.".to_string()
            }
            PlexErrorKind::ServerSelectionRequired => {
                "Não foi possível identificar com segurança o servidor Plex. Selecione o servidor novamente nas configurações.".to_string()
            }
            PlexErrorKind::ServerNotFound => {
                "O servidor Plex selecionado não foi encontrado na descoberta da conta.".to_string()
            }
            PlexErrorKind::ConfigurationChanged => {
                "A configuração Plex mudou durante a conexão. Tente novamente.".to_string()
            }
            PlexErrorKind::SourceDisabled => "SOURCE_DISABLED".to_string(),
            PlexErrorKind::StateUnavailable => {
                "O estado da conexão Plex está indisponível.".to_string()
            }
            PlexErrorKind::InvalidImageReference => {
                "A referência da imagem Plex é inválida.".to_string()
            }
            PlexErrorKind::UnsupportedImageType => {
                "O Plex retornou um formato de imagem não suportado.".to_string()
            }
            PlexErrorKind::ImageTooLarge => {
                "A imagem Plex excede o limite permitido.".to_string()
            }
        }
    }

    /// What the screens and the phone hear about a cover. Only `PLEX_ARTWORK_OFFLINE` is worth
    /// another try: the server did not answer, is still starting, or its route changed meanwhile.
    fn artwork_code(&self) -> &'static str {
        match self.kind {
            PlexErrorKind::Timeout | PlexErrorKind::Transport | PlexErrorKind::ConfigurationChanged
            | PlexErrorKind::ServerError(502..=504) => "PLEX_ARTWORK_OFFLINE",
            PlexErrorKind::Unauthorized | PlexErrorKind::HttpError(403) => "PLEX_ARTWORK_DENIED",
            PlexErrorKind::NotFound | PlexErrorKind::UnsupportedImageType | PlexErrorKind::ImageTooLarge => "PLEX_ARTWORK_MISSING",
            PlexErrorKind::InvalidImageReference => "PLEX_ARTWORK_INVALID",
            PlexErrorKind::SourceDisabled => "SOURCE_DISABLED",
            _ => "PLEX_ARTWORK_UNAVAILABLE",
        }
    }

    fn is_route_unavailable(&self) -> bool {
        matches!(self.kind, PlexErrorKind::Timeout | PlexErrorKind::Transport)
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct PlexImageRef {
    pub server_id: String,
    pub path: String,
}

impl PlexImageRef {
    fn from_connection(connection: &ResolvedPlexConnection, path: &str) -> Option<Self> {
        validate_plex_image_path(path).ok()?;
        Some(Self {
            server_id: connection.server_id.clone(),
            path: path.to_string(),
        })
    }

    pub(crate) fn is_valid(&self) -> bool {
        validate_plex_server_id(&self.server_id).is_ok()
            && validate_plex_image_path(&self.path).is_ok()
    }
}

fn invalid_image_reference() -> PlexError {
    PlexError {
        operation: "buscar a imagem",
        kind: PlexErrorKind::InvalidImageReference,
    }
}

fn validate_plex_server_id(server_id: &str) -> Result<(), PlexError> {
    if server_id.is_empty()
        || server_id.len() > 256
        || server_id.trim() != server_id
        || !server_id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'))
    {
        return Err(invalid_image_reference());
    }
    Ok(())
}

fn validate_plex_image_path(path: &str) -> Result<(), PlexError> {
    let lower = path.to_ascii_lowercase();
    let decoded_lower = urlencoding::decode(path)
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    if path.is_empty()
        || path.len() > 4096
        || !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['\\', '\0', '\r', '\n', '#'])
        || path.chars().any(char::is_whitespace)
        || lower.contains("://")
        || lower.contains("x-plex-token")
        || decoded_lower.contains("x-plex-token")
        || lower
            .split('?')
            .next()
            .is_some_and(|value| value.eq_ignore_ascii_case("/photo/:/transcode"))
        || decoded_lower
            .split('?')
            .next()
            .is_some_and(|value| value.eq_ignore_ascii_case("/photo/:/transcode"))
    {
        return Err(invalid_image_reference());
    }
    Ok(())
}

fn plex_image_transcode_path(path: &str) -> String {
    let encoded_path = urlencoding::encode(path);
    format!(
        "/photo/:/transcode?width={0}&height={0}&minSize=1&upscale=1&url={1}",
        PLEX_IMAGE_TRANSCODE_SIZE, encoded_path
    )
}

pub(crate) fn legacy_plex_image_ref(
    value: &str,
    server_id: Option<&str>,
) -> Option<PlexImageRef> {
    let server_id = server_id?.trim();
    validate_plex_server_id(server_id).ok()?;
    let url = reqwest::Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url
            .query_pairs()
            .any(|(name, _)| name.eq_ignore_ascii_case("X-Plex-Token"))
    {
        return None;
    }
    let path = url.path();
    validate_plex_image_path(path).ok()?;
    Some(PlexImageRef {
        server_id: server_id.to_string(),
        path: path.to_string(),
    })
}

pub(crate) fn contains_plex_token(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("x-plex-token")
        || urlencoding::decode(value)
            .map(|decoded| decoded.to_ascii_lowercase().contains("x-plex-token"))
            .unwrap_or(false)
}

async fn send_json<T: DeserializeOwned>(
    request: RequestBuilder,
    operation: &'static str,
) -> Result<T, PlexError> {
    let response = request
        .send()
        .await
        .map_err(|error| PlexError::from_transport(operation, &error))?;

    if !response.status().is_success() {
        return Err(PlexError::from_status(operation, response.status()));
    }

    let body = response
        .bytes()
        .await
        .map_err(|error| PlexError::from_transport(operation, &error))?;

    serde_json::from_slice(&body).map_err(|_| PlexError::invalid_response(operation))
}

fn media_container<'a>(
    json: &'a serde_json::Value,
    operation: &'static str,
) -> Result<&'a serde_json::Map<String, serde_json::Value>, PlexError> {
    json.get("MediaContainer")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| PlexError::invalid_response(operation))
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .pool_idle_timeout(Duration::from_secs(90))
            .pool_max_idle_per_host(10)
            .build()
            .expect("Plex HTTP client must disable automatic redirects")
    })
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlexPin {
    pub id: u64,
    pub code: String,
    pub auth_url: String,
}

pub(crate) fn is_valid_auth_url(value: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    if url.scheme() != "https"
        || url.host_str() != Some("app.plex.tv")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/auth"
        || url.query().is_some()
    {
        return false;
    }

    let Some(fragment) = url.fragment() else {
        return false;
    };
    let fragment_prefix = format!("?clientID={PLEX_CLIENT_ID}&code=");
    let Some(code_and_context) = fragment.strip_prefix(&fragment_prefix) else {
        return false;
    };
    let Some((code, context)) = code_and_context
        .split_once("&context%5Bdevice%5D%5Bproduct%5D=")
    else {
        return false;
    };
    let expected_context = format!(
        "{PLEX_PRODUCT_NAME}&context%5Bdevice%5D%5Bplatform%5D=Linux&context%5Bdevice%5D%5Bdevice%5D=PC"
    );
    !code.is_empty()
        && code.len() <= 64
        && code.bytes().all(|byte| byte.is_ascii_alphanumeric())
        && context == expected_context
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlexConnection {
    pub uri: String,
    pub local: bool,
    pub address: String,
    pub port: u16,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlexServerResource {
    pub name: String,
    pub client_identifier: String,
    pub connections: Vec<PlexConnection>,
    pub chosen_uri: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlexServerIdentity {
    pub machine_identifier: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlexConnectionCandidate {
    pub base_url: String,
    pub local: bool,
    pub relay: bool,
    pub protocol: String,
    address: String,
    port: u16,
}

#[derive(Clone, PartialEq, Eq)]
struct DiscoveredPlexServer {
    identity: PlexServerIdentity,
    connections: Vec<PlexConnectionCandidate>,
    resource_access_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawConnection {
    uri: String,
    #[serde(default)]
    local: bool,
    #[serde(default)]
    relay: bool,
    #[serde(default)]
    protocol: String,
    address: String,
    port: u16,
}

#[derive(Deserialize)]
struct RawResource {
    name: String,
    #[serde(rename = "clientIdentifier")]
    client_identifier: String,
    provides: String,
    #[serde(rename = "accessToken")]
    access_token: Option<String>,
    #[serde(default)]
    connections: Vec<RawConnection>,
}

fn parse_discovered_servers(resources: Vec<RawResource>) -> Vec<DiscoveredPlexServer> {
    resources
        .into_iter()
        .filter(|resource| {
            resource
                .provides
                .split(',')
                .any(|provided| provided.trim() == "server")
        })
        .map(|resource| DiscoveredPlexServer {
            identity: PlexServerIdentity {
                machine_identifier: resource.client_identifier,
                display_name: resource.name,
            },
            connections: resource
                .connections
                .into_iter()
                .map(|connection| PlexConnectionCandidate {
                    base_url: connection.uri,
                    local: connection.local,
                    relay: connection.relay,
                    protocol: connection.protocol,
                    address: connection.address,
                    port: connection.port,
                })
                .collect(),
            resource_access_token: resource.access_token,
        })
        .collect()
}

fn into_public_server_resource(server: DiscoveredPlexServer) -> PlexServerResource {
    let mut connections: Vec<PlexConnection> = server
        .connections
        .into_iter()
        .map(|candidate| PlexConnection {
            uri: candidate.base_url,
            local: candidate.local,
            address: candidate.address,
            port: candidate.port,
        })
        .collect();

    // Compatibilidade: a API pública continua priorizando a primeira conexão marcada como local.
    connections.sort_by_key(|connection| if connection.local { 0 } else { 1 });
    let chosen_uri = connections
        .first()
        .map(|connection| connection.uri.clone())
        .unwrap_or_default();

    PlexServerResource {
        name: server.identity.display_name,
        client_identifier: server.identity.machine_identifier,
        connections,
        chosen_uri,
    }
}

async fn discover_plex_servers(
    client: &reqwest::Client,
    resources_url: &str,
    auth_token: &str,
) -> Result<Vec<DiscoveredPlexServer>, PlexError> {
    let request = client
        .get(resources_url)
        .header("X-Plex-Client-Identifier", PLEX_CLIENT_ID)
        .header("X-Plex-Token", auth_token)
        .header("Accept", "application/json");
    let resources: Vec<RawResource> = send_json(request, "consultar os servidores").await?;
    Ok(parse_discovered_servers(resources))
}

#[derive(Clone)]
struct ResolvedPlexConnection {
    server_id: String,
    base_url: String,
    token: String,
    generation: u64,
}

#[derive(Clone)]
struct PlexConnectionSnapshot {
    identity: Option<PlexServerIdentity>,
    current_base_url: Option<String>,
    legacy_base_url: Option<String>,
    account_token: String,
    resolved_token: Option<String>,
    generation: u64,
}

struct PlexConnectionState {
    enabled: bool,
    identity: Option<PlexServerIdentity>,
    current_base_url: Option<String>,
    legacy_base_url: Option<String>,
    account_token: String,
    resolved_token: Option<String>,
    generation: u64,
}

struct PlexConnectionManager {
    state: Mutex<PlexConnectionState>,
    http: reqwest::Client,
    probe_http: reqwest::Client,
    resources_url: String,
}

impl PlexConnectionManager {
    fn from_config(config: &AppConfig) -> Self {
        let probe_http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(PLEX_PROBE_TIMEOUT)
            .build()
            .unwrap_or_else(|_| http_client().clone());
        Self::with_clients(
            config,
            http_client().clone(),
            probe_http,
            PLEX_RESOURCES_URL.to_string(),
        )
    }

    fn with_clients(
        config: &AppConfig,
        http: reqwest::Client,
        probe_http: reqwest::Client,
        resources_url: String,
    ) -> Self {
        let identity = config
            .plex_server_id
            .as_ref()
            .filter(|id| !id.trim().is_empty())
            .map(|machine_identifier| PlexServerIdentity {
                machine_identifier: machine_identifier.clone(),
                display_name: config.plex_server_name.clone().unwrap_or_default(),
            });
        let legacy_base_url = normalized_base_url(&config.plex_url);
        Self {
            state: Mutex::new(PlexConnectionState {
                enabled: config.sources.unwrap_or_default().plex,
                identity,
                current_base_url: None,
                legacy_base_url,
                account_token: config.plex_token.clone(),
                resolved_token: None,
                generation: 0,
            }),
            http,
            probe_http,
            resources_url,
        }
    }

    fn snapshot(&self) -> Result<PlexConnectionSnapshot, PlexError> {
        if !crate::music_sources::plex() { return Err(PlexError { operation: "fonte desabilitada", kind: PlexErrorKind::SourceDisabled }); }
        let state = self.state.lock().map_err(|_| PlexError {
            operation: "acessar o estado da conexão",
            kind: PlexErrorKind::StateUnavailable,
        })?;
        if !state.enabled { return Err(PlexError {operation:"fonte desabilitada",kind:PlexErrorKind::SourceDisabled}); }
        Ok(PlexConnectionSnapshot {
            identity: state.identity.clone(),
            current_base_url: state.current_base_url.clone(),
            legacy_base_url: state.legacy_base_url.clone(),
            account_token: state.account_token.clone(),
            resolved_token: state.resolved_token.clone(),
            generation: state.generation,
        })
    }

    fn update_config(&self, config: &AppConfig) {
        let mut state = match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        };
        let identity = config
            .plex_server_id
            .as_ref()
            .filter(|id| !id.trim().is_empty())
            .map(|machine_identifier| PlexServerIdentity {
                machine_identifier: machine_identifier.clone(),
                display_name: config.plex_server_name.clone().unwrap_or_default(),
            });
        let legacy_base_url = normalized_base_url(&config.plex_url);
        let connection_changed = state.enabled != config.sources.unwrap_or_default().plex || state.identity != identity
            || state.legacy_base_url != legacy_base_url
            || state.account_token != config.plex_token;

        if connection_changed {
            state.generation = state.generation.wrapping_add(1);
            state.current_base_url = None;
            state.resolved_token = None;
        }
        state.enabled = config.sources.unwrap_or_default().plex;
        state.identity = identity;
        state.legacy_base_url = legacy_base_url;
        state.account_token = config.plex_token.clone();
    }

    async fn resolve(&self) -> Result<ResolvedPlexConnection, PlexError> {
        let snapshot = self.snapshot()?;
        if let Some(base_url) = snapshot.current_base_url.clone() {
            let server_id = snapshot
                .identity
                .as_ref()
                .map(|identity| identity.machine_identifier.clone())
                .ok_or(PlexError {
                    operation: "resolver o servidor",
                    kind: PlexErrorKind::ServerSelectionRequired,
                })?;
            return Ok(ResolvedPlexConnection {
                server_id,
                base_url,
                token: snapshot
                    .resolved_token
                    .clone()
                    .unwrap_or_else(|| snapshot.account_token.clone()),
                generation: snapshot.generation,
            });
        }

        let Some(legacy_base_url) = snapshot.legacy_base_url.clone() else {
            return Err(PlexError {
                operation: "resolver o servidor",
                kind: PlexErrorKind::ServerSelectionRequired,
            });
        };
        if snapshot.account_token.trim().is_empty() {
            return Err(PlexError {
                operation: "autenticar no servidor",
                kind: PlexErrorKind::Unauthorized,
            });
        }

        match self
            .validate_candidate(
                &legacy_base_url,
                &snapshot.account_token,
                snapshot.identity.as_ref().map(|identity| identity.machine_identifier.as_str()),
            )
            .await
        {
            Ok(observed_identity) => {
                let identity = snapshot.identity.clone().unwrap_or(PlexServerIdentity {
                    machine_identifier: observed_identity,
                    display_name: String::new(),
                });
                self.publish_connection(
                    snapshot.generation,
                    identity,
                    legacy_base_url,
                    snapshot.account_token.clone(),
                )
            }
            Err(error)
                if snapshot.identity.is_some()
                    && (error.is_route_unavailable()
                        || error.kind == PlexErrorKind::IdentityMismatch) =>
            {
                self.refresh(snapshot.generation).await
            }
            Err(error) if snapshot.identity.is_none() && error.is_route_unavailable() => {
                Err(PlexError {
                    operation: "resolver o servidor legado",
                    kind: PlexErrorKind::ServerSelectionRequired,
                })
            }
            Err(error) => Err(error),
        }
    }

    async fn refresh(&self, expected_generation: u64) -> Result<ResolvedPlexConnection, PlexError> {
        let snapshot = self.snapshot()?;
        if snapshot.generation != expected_generation {
            return Err(PlexError {
                operation: "publicar a conexão resolvida",
                kind: PlexErrorKind::ConfigurationChanged,
            });
        }
        let expected_identity = snapshot.identity.clone().ok_or(PlexError {
            operation: "redescobrir o servidor",
            kind: PlexErrorKind::ServerSelectionRequired,
        })?;

        let servers = discover_plex_servers(
            &self.probe_http,
            &self.resources_url,
            &snapshot.account_token,
        )
        .await?;
        let server = servers
            .into_iter()
            .find(|server| {
                server.identity.machine_identifier == expected_identity.machine_identifier
            })
            .ok_or(PlexError {
                operation: "redescobrir o servidor",
                kind: PlexErrorKind::ServerNotFound,
            })?;
        let credential = server
            .resource_access_token
            .clone()
            .unwrap_or_else(|| snapshot.account_token.clone());
        let candidates = prioritized_candidates(
            server.connections,
            snapshot.current_base_url.as_deref().or(snapshot.legacy_base_url.as_deref()),
        );

        let mut last_route_error = None;
        for candidate in candidates {
            match self
                .validate_candidate(
                    &candidate.base_url,
                    &credential,
                    Some(&expected_identity.machine_identifier),
                )
                .await
            {
                Ok(_) => {
                    return self.publish_connection(
                        expected_generation,
                        expected_identity,
                        candidate.base_url,
                        credential,
                    );
                }
                Err(error)
                    if error.is_route_unavailable()
                        || error.kind == PlexErrorKind::IdentityMismatch =>
                {
                    last_route_error = Some(error);
                }
                Err(error) => return Err(error),
            }
        }

        Err(last_route_error.unwrap_or(PlexError {
            operation: "conectar ao servidor selecionado",
            kind: PlexErrorKind::Transport,
        }))
    }

    async fn validate_candidate(
        &self,
        base_url: &str,
        token: &str,
        expected_machine_identifier: Option<&str>,
    ) -> Result<String, PlexError> {
        let identity_url = format!("{}/identity", base_url.trim_end_matches('/'));
        let identity_json: serde_json::Value = send_json(
            self.probe_http
                .get(identity_url)
                .header("X-Plex-Token", token)
                .header("Accept", "application/json"),
            "validar a identidade do servidor",
        )
        .await?;
        let container = media_container(&identity_json, "validar a identidade do servidor")?;
        let observed = container
            .get("machineIdentifier")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| PlexError::invalid_response("validar a identidade do servidor"))?;
        if expected_machine_identifier.is_some_and(|expected| expected != observed) {
            return Err(PlexError {
                operation: "validar a identidade do servidor",
                kind: PlexErrorKind::IdentityMismatch,
            });
        }

        let authenticated_url = format!("{}/library/sections", base_url.trim_end_matches('/'));
        let authenticated_json: serde_json::Value = send_json(
            self.probe_http
                .get(authenticated_url)
                .header("X-Plex-Token", token)
                .header("Accept", "application/json"),
            "validar o acesso autenticado ao servidor",
        )
        .await?;
        media_container(
            &authenticated_json,
            "validar o acesso autenticado ao servidor",
        )?;
        Ok(observed.to_string())
    }

    fn publish_connection(
        &self,
        expected_generation: u64,
        identity: PlexServerIdentity,
        base_url: String,
        token: String,
    ) -> Result<ResolvedPlexConnection, PlexError> {
        let mut state = self.state.lock().map_err(|_| PlexError {
            operation: "publicar a conexão resolvida",
            kind: PlexErrorKind::StateUnavailable,
        })?;
        if state.generation != expected_generation {
            return Err(PlexError {
                operation: "publicar a conexão resolvida",
                kind: PlexErrorKind::ConfigurationChanged,
            });
        }
        let server_id = identity.machine_identifier.clone();
        state.identity = Some(identity);
        state.current_base_url = Some(base_url.clone());
        state.resolved_token = Some(token.clone());
        Ok(ResolvedPlexConnection {
            server_id,
            base_url,
            token,
            generation: expected_generation,
        })
    }

    async fn request_json<T: DeserializeOwned>(
        &self,
        path_and_query: &str,
        operation: &'static str,
    ) -> Result<(T, ResolvedPlexConnection), PlexError> {
        let connection = self.resolve().await?;
        let first = self
            .send_authenticated(&connection, path_and_query, operation)
            .await;
        match first {
            Ok(value) => Ok((value, connection)),
            Err(error) if error.is_route_unavailable() => {
                let refreshed = self.refresh(connection.generation).await?;
                let value = self
                    .send_authenticated(&refreshed, path_and_query, operation)
                    .await?;
                Ok((value, refreshed))
            }
            Err(error) => Err(error),
        }
    }

    async fn request_image(&self, image: &PlexImageRef) -> Result<Vec<u8>, PlexError> {
        validate_plex_server_id(&image.server_id)?;
        validate_plex_image_path(&image.path)?;
        let snapshot = self.snapshot()?;
        if snapshot
            .identity
            .as_ref()
            .map(|identity| identity.machine_identifier.as_str())
            != Some(image.server_id.as_str())
        {
            return Err(invalid_image_reference());
        }

        let connection = self.resolve().await?;
        let first = self.send_authenticated_image(&connection, &image.path).await;
        let (connection, original_result) = match first {
            result @ Ok(_) => (connection, result),
            Err(error) if error.is_route_unavailable() => {
                let refreshed = self.refresh(connection.generation).await?;
                if refreshed.server_id != image.server_id {
                    return Err(invalid_image_reference());
                }
                let result = self.send_authenticated_image(&refreshed, &image.path).await;
                (refreshed, result)
            }
            result @ Err(_) => (connection, result),
        };

        match original_result {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind == PlexErrorKind::ImageTooLarge => {
                let transcode_path = plex_image_transcode_path(&image.path);
                self.send_authenticated_image(&connection, &transcode_path)
                    .await
            }
            Err(error) => Err(error),
        }
    }

    async fn request_remote_thumbnail(&self, image: &PlexImageRef) -> Result<Vec<u8>, PlexError> {
        validate_plex_server_id(&image.server_id)?;
        validate_plex_image_path(&image.path)?;
        let snapshot = self.snapshot()?;
        if snapshot.identity.as_ref().map(|identity| identity.machine_identifier.as_str())
            != Some(image.server_id.as_str())
        {
            return Err(invalid_image_reference());
        }

        let connection = self.resolve().await?;
        let path = plex_image_transcode_path(&image.path);
        let first = self.send_authenticated_image(&connection, &path).await;
        let (connection, result) = match first {
            result @ Ok(_) => (connection, result),
            Err(error) if error.is_route_unavailable() => {
                let refreshed = self.refresh(connection.generation).await?;
                if refreshed.server_id != image.server_id { return Err(invalid_image_reference()); }
                let result = self.send_authenticated_image(&refreshed, &path).await;
                (refreshed, result)
            }
            result @ Err(_) => (connection, result),
        };
        self.validate_source_connection(&connection)?;
        result
    }

    async fn send_authenticated_image(
        &self,
        connection: &ResolvedPlexConnection,
        path: &str,
    ) -> Result<Vec<u8>, PlexError> {
        self.validate_source_connection(connection)?;
        let operation = "buscar a imagem";
        let mut response = self
            .http
            .get(format!("{}{}", connection.base_url, path))
            .header("X-Plex-Token", &connection.token)
            .header("Accept", "image/jpeg,image/png,image/webp,image/gif")
            .send()
            .await
            .map_err(|error| PlexError::from_transport(operation, &error))?;
        if !response.status().is_success() {
            return Err(PlexError::from_status(operation, response.status()));
        }
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(|value| value.trim().to_ascii_lowercase())
            .unwrap_or_default();
        if !SUPPORTED_IMAGE_CONTENT_TYPES.contains(&content_type.as_str()) {
            return Err(PlexError {
                operation,
                kind: PlexErrorKind::UnsupportedImageType,
            });
        }
        if response
            .content_length()
            .is_some_and(|length| length > MAX_PLEX_IMAGE_BYTES as u64)
        {
            return Err(PlexError {
                operation,
                kind: PlexErrorKind::ImageTooLarge,
            });
        }

        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| PlexError::from_transport(operation, &error))?
        {
            if bytes.len().saturating_add(chunk.len()) > MAX_PLEX_IMAGE_BYTES {
                return Err(PlexError {
                    operation,
                    kind: PlexErrorKind::ImageTooLarge,
                });
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }

    fn validate_source_connection(&self, connection: &ResolvedPlexConnection) -> Result<(),PlexError> {
        let snapshot=self.snapshot()?;
        if snapshot.generation != connection.generation { return Err(PlexError{operation:"fonte alterada",kind:PlexErrorKind::ConfigurationChanged}); }
        Ok(())
    }
    async fn send_authenticated<T: DeserializeOwned>(
        &self,
        connection: &ResolvedPlexConnection,
        path_and_query: &str,
        operation: &'static str,
    ) -> Result<T, PlexError> {
        self.validate_source_connection(connection)?;
        let separator = if path_and_query.contains('?') { '&' } else { '?' };
        let url = format!(
            "{}{}{}X-Plex-Token={}",
            connection.base_url,
            path_and_query,
            separator,
            connection.token
        );
        let result=send_json(
            self.http.get(url).header("Accept", "application/json"),
            operation,
        )
        .await;
        self.validate_source_connection(connection)?;
        result
    }
}

fn normalized_base_url(value: &str) -> Option<String> {
    let normalized = value.trim().trim_end_matches('/');
    (!normalized.is_empty()).then(|| normalized.to_string())
}

fn is_valid_plex_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains(['\0', '\r', '\n'])
        && !path.contains("://")
}

fn json_boolean(value: Option<&serde_json::Value>) -> Option<bool> {
    match value? {
        serde_json::Value::Bool(value) => Some(*value),
        serde_json::Value::Number(value) => value.as_u64().and_then(|value| match value {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }),
        _ => None,
    }
}

fn authenticated_plex_url(base_url: &str, path_and_query: &str, token: &str) -> String {
    let separator = if path_and_query.contains('?') { '&' } else { '?' };
    format!(
        "{}{}{}X-Plex-Token={}",
        base_url.trim_end_matches('/'),
        path_and_query,
        separator,
        token
    )
}

fn prioritized_candidates(
    candidates: Vec<PlexConnectionCandidate>,
    previous_base_url: Option<&str>,
) -> Vec<PlexConnectionCandidate> {
    let mut candidates = candidates;
    candidates.sort_by_key(|candidate| {
        let previous_rank = usize::from(previous_base_url != Some(candidate.base_url.as_str()));
        let class_rank = if candidate.local && !candidate.relay {
            0
        } else if !candidate.local && !candidate.relay {
            1
        } else {
            2
        };
        let is_https = candidate.protocol.eq_ignore_ascii_case("https")
            || candidate.base_url.to_ascii_lowercase().starts_with("https://");
        let protocol_rank = usize::from(!is_https);
        (previous_rank, class_rank, protocol_rank)
    });

    let mut seen = HashSet::new();
    candidates
        .into_iter()
        .filter(|candidate| seen.insert(candidate.base_url.clone()))
        .collect()
}

pub async fn request_plex_pin() -> Result<PlexPin, String> {
    let client = http_client();
    let request = client
        .post("https://plex.tv/api/v2/pins")
        .header("X-Plex-Product", PLEX_PRODUCT_NAME)
        .header("X-Plex-Version", PLEX_VERSION)
        .header("X-Plex-Client-Identifier", PLEX_CLIENT_ID)
        .header("X-Plex-Platform", "Linux")
        .header("X-Plex-Device", "PC")
        .header("X-Plex-Device-Name", "Sonante (Linux)")
        .header("Accept", "application/json")
        .query(&[("strong", "true")]);

    #[derive(Deserialize)]
    struct RawPin {
        id: u64,
        code: String,
    }

    let pin: RawPin = send_json(request, "solicitar um PIN")
        .await
        .map_err(|error| error.public_message())?;

    // URL oficial moderna do Plex OAuth (usa '#?' sem exclamação e parâmetros estritamente alinhados)
    let auth_url = format!(
        "https://app.plex.tv/auth#?clientID={}&code={}&context%5Bdevice%5D%5Bproduct%5D={}&context%5Bdevice%5D%5Bplatform%5D=Linux&context%5Bdevice%5D%5Bdevice%5D=PC",
        PLEX_CLIENT_ID, pin.code, PLEX_PRODUCT_NAME
    );

    Ok(PlexPin {
        id: pin.id,
        code: pin.code,
        auth_url,
    })
}

pub async fn check_plex_pin(pin_id: u64) -> Result<Option<String>, String> {
    let client = http_client();
    let url = format!("https://plex.tv/api/v2/pins/{}", pin_id);
    let request = client
        .get(&url)
        .header("X-Plex-Product", PLEX_PRODUCT_NAME)
        .header("X-Plex-Version", PLEX_VERSION)
        .header("X-Plex-Client-Identifier", PLEX_CLIENT_ID)
        .header("Accept", "application/json");

    #[derive(Deserialize)]
    struct RawPinCheck {
        #[serde(rename = "authToken")]
        auth_token: Option<String>,
    }

    let data: RawPinCheck = send_json(request, "consultar o status do PIN")
        .await
        .map_err(|error| error.public_message())?;

    Ok(data.auth_token)
}

pub async fn get_plex_servers(auth_token: &str) -> Result<Vec<PlexServerResource>, String> {
    let servers = discover_plex_servers(http_client(), PLEX_RESOURCES_URL, auth_token)
        .await
        .map_err(|error| error.public_message())?;

    Ok(servers
        .into_iter()
        .map(into_public_server_resource)
        .collect())
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlexArtistResult {
    pub rating_key: String,
    pub name: String,
    pub thumb: Option<PlexImageRef>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread::{self, JoinHandle};

    const MIXED_ORDER_REMOTE_FIRST: &str =
        include_str!("../tests/fixtures/plex_resources_remote_first.json");
    const MIXED_ORDER_LOCAL_FIRST: &str =
        include_str!("../tests/fixtures/plex_resources_local_first.json");

    #[test]
    fn plex_auth_url_validator_accepts_only_the_generated_pin_fragment() {
        let generated = format!(
            "https://app.plex.tv/auth#?clientID={PLEX_CLIENT_ID}&code=A1B2&context%5Bdevice%5D%5Bproduct%5D={PLEX_PRODUCT_NAME}&context%5Bdevice%5D%5Bplatform%5D=Linux&context%5Bdevice%5D%5Bdevice%5D=PC"
        );
        assert!(is_valid_auth_url(&generated));

        let invalid = [
            generated.replace("https:", "http:"),
            generated.replace("app.plex.tv", "plex.tv"),
            generated.replace("app.plex.tv", "app.plex.tv.attacker.invalid"),
            generated.replace("app.plex.tv", "app.plex.tv:444"),
            generated.replace("https://", "https://user:password@"),
            generated.replace("/auth#", "/other#"),
            generated.replace("#?clientID=", "?next=https://attacker.invalid/#?clientID="),
            generated.replace("clientID=sonante-audio-player", "clientID=other"),
            generated.replace("code=A1B2", "code=A1%2F2"),
            generated.replace("product%5D=Sonante", "product%5D=Other"),
            format!("file:///auth{}", generated.split_once('#').unwrap().1),
            format!("{generated}&next=https://attacker.invalid"),
        ];
        for candidate in invalid {
            assert!(!is_valid_auth_url(&candidate), "accepted {candidate}");
        }
    }

    fn parse_fixture(payload: &str) -> Vec<DiscoveredPlexServer> {
        let resources: Vec<RawResource> = serde_json::from_str(payload).unwrap();
        parse_discovered_servers(resources)
    }

    fn spawn_http_response(
        status_line: &'static str,
        content_type: &'static str,
        body: &'static str,
        delay: Duration,
    ) -> (String, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 4096];
            let _ = stream.read(&mut request);
            thread::sleep(delay);
            let response = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        });
        (format!("http://{address}"), handle)
    }

    fn test_request(
        status_line: &'static str,
        content_type: &'static str,
        body: &'static str,
        delay: Duration,
        timeout: Duration,
    ) -> Result<serde_json::Value, PlexError> {
        let (base_url, server) = spawn_http_response(status_line, content_type, body, delay);
        let client = reqwest::Client::builder().timeout(timeout).build().unwrap();
        let url = format!("{base_url}/fixture?X-Plex-Token=TEST_SECRET_TOKEN");
        let result = tauri::async_runtime::block_on(send_json(
            client.get(url),
            "consultar o fixture",
        ));
        server.join().unwrap();
        result
    }

    struct MockResponse {
        status_line: &'static str,
        content_type: &'static str,
        body: String,
        delay: Duration,
        location: Option<String>,
    }

    impl MockResponse {
        fn json(status_line: &'static str, body: serde_json::Value) -> Self {
            Self {
                status_line,
                content_type: "application/json",
                body: body.to_string(),
                delay: Duration::ZERO,
                location: None,
            }
        }

        fn redirect(location: String) -> Self {
            Self {
                status_line: "302 Found",
                content_type: "text/plain",
                body: String::new(),
                delay: Duration::ZERO,
                location: Some(location),
            }
        }
    }

    struct MockServer {
        base_url: String,
        address: std::net::SocketAddr,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl MockServer {
        fn start<F>(handler: F) -> Self
        where
            F: Fn(&str) -> MockResponse + Send + Sync + 'static,
        {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let address = listener.local_addr().unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let thread_stop = stop.clone();
            let handler = Arc::new(handler);
            let handle = thread::spawn(move || {
                while !thread_stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let mut request = [0_u8; 8192];
                            let size = stream.read(&mut request).unwrap_or(0);
                            let request = String::from_utf8_lossy(&request[..size]);
                            let path = request
                                .lines()
                                .next()
                                .and_then(|line| line.split_whitespace().nth(1))
                                .unwrap_or("/");
                            let response = handler(path);
                            thread::sleep(response.delay);
                            let location = response
                                .location
                                .as_deref()
                                .map(|value| format!("Location: {value}\r\n"))
                                .unwrap_or_default();
                            let payload = format!(
                                "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n{}",
                                response.status_line,
                                response.content_type,
                                response.body.len(),
                                location,
                                response.body
                            );
                            let _ = stream.write_all(payload.as_bytes());
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(2));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                base_url: format!("http://{address}"),
                address,
                stop,
                handle: Some(handle),
            }
        }
    }

    impl Drop for MockServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            let _ = TcpStream::connect(self.address);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn pms_server(
        machine_identifier: &'static str,
        content_status: &'static str,
        content_requests: Arc<AtomicUsize>,
    ) -> MockServer {
        MockServer::start(move |path| {
            if path.starts_with("/identity") {
                MockResponse::json(
                    "200 OK",
                    serde_json::json!({
                        "MediaContainer": { "machineIdentifier": machine_identifier }
                    }),
                )
            } else if path == "/library/sections" {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {}}))
            } else {
                content_requests.fetch_add(1, Ordering::SeqCst);
                MockResponse::json(
                    content_status,
                    serde_json::json!({"MediaContainer": {"Metadata": []}}),
                )
            }
        })
    }

    fn unreachable_base_url() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        format!("http://{address}")
    }

    fn connection_json(base_url: &str, local: bool, relay: bool) -> serde_json::Value {
        let address = base_url.trim_start_matches("http://");
        serde_json::json!({
            "protocol": "http",
            "address": address,
            "port": 80,
            "uri": base_url,
            "local": local,
            "relay": relay
        })
    }

    fn resource_json(
        machine_identifier: &str,
        name: &str,
        connections: Vec<serde_json::Value>,
    ) -> serde_json::Value {
        serde_json::json!({
            "name": name,
            "clientIdentifier": machine_identifier,
            "provides": "server",
            "accessToken": "TEST_RESOURCE_TOKEN",
            "connections": connections
        })
    }

    fn resources_server(resources: Vec<serde_json::Value>) -> MockServer {
        let payload = serde_json::Value::Array(resources);
        MockServer::start(move |_| MockResponse::json("200 OK", payload.clone()))
    }

    #[test]
    fn source_switch_fences_connection_generation_without_deleting_credentials() {
        let mut config=AppConfig::default();config.plex_token="fixture-only-token".into();
        let manager=test_manager(&config,"http://127.0.0.1:1/unused".into());
        let before=manager.snapshot().unwrap().generation;
        config.sources=Some(crate::config::EnabledSources{local:true,plex:false,navidrome:true,jellyfin:false});
        manager.update_config(&config);
        assert!(matches!(manager.snapshot(),Err(PlexError{kind:PlexErrorKind::SourceDisabled,..})));
        assert_eq!(manager.state.lock().unwrap().account_token,"fixture-only-token");
        config.sources.as_mut().unwrap().plex=true;manager.update_config(&config);
        assert_ne!(manager.snapshot().unwrap().generation,before);
    }

    fn manager_config(base_url: &str, machine_identifier: Option<&str>) -> AppConfig {
        AppConfig {
            plex_url: base_url.to_string(),
            plex_token: "TEST_ACCOUNT_TOKEN".to_string(),
            plex_server_id: machine_identifier.map(str::to_string),
            plex_server_name: machine_identifier.map(|_| "Selected Server".to_string()),
            ..AppConfig::default()
        }
    }

    fn test_manager(config: &AppConfig, resources_url: String) -> PlexConnectionManager {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_millis(250))
            .build()
            .unwrap();
        let probe_http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_millis(80))
            .build()
            .unwrap();
        PlexConnectionManager::with_clients(config, http, probe_http, resources_url)
    }

    fn plex_client_for_test(content_status: &'static str) -> (PlexClient, MockServer) {
        let content_requests = Arc::new(AtomicUsize::new(0));
        let server = pms_server("fixture-machine-id", content_status, content_requests);
        let config = manager_config(&server.base_url, Some("fixture-machine-id"));
        let manager = test_manager(&config, unreachable_base_url());
        (
            PlexClient {
                connection_manager: Arc::new(manager),
                playback_mode: "http".to_string(),
                path_mappings: HashMap::new(),
            },
            server,
        )
    }

    fn availability_client_for_test(
        content_status: &'static str,
        content_body: serde_json::Value,
    ) -> (PlexClient, MockServer) {
        let server = MockServer::start(move |path| {
            if path.starts_with("/identity") {
                MockResponse::json(
                    "200 OK",
                    serde_json::json!({
                        "MediaContainer": { "machineIdentifier": "fixture-machine-id" }
                    }),
                )
            } else if path == "/library/sections" {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {}}))
            } else {
                MockResponse::json(content_status, content_body.clone())
            }
        });
        let config = manager_config(&server.base_url, Some("fixture-machine-id"));
        let manager = test_manager(&config, unreachable_base_url());
        (
            PlexClient {
                connection_manager: Arc::new(manager),
                playback_mode: "http".to_string(),
                path_mappings: HashMap::new(),
            },
            server,
        )
    }

    pub(super) fn media_client_for_test(config: &AppConfig) -> PlexClient {
        let mut path_mappings = HashMap::new();
        if config.playback_mode == "local"
            && !config.remote_share_path.is_empty()
            && !config.local_mount_path.is_empty()
        {
            path_mappings.insert(
                config.remote_share_path.clone(),
                config.local_mount_path.clone(),
            );
        }
        PlexClient {
            connection_manager: Arc::new(test_manager(
                config,
                "http://127.0.0.1:9/api/v2/resources".to_string(),
            )),
            playback_mode: config.playback_mode.clone(),
            path_mappings,
        }
    }

    #[tokio::test]
    async fn collection_exact_album_lookup_handles_http_and_source_scope() {
        let body=serde_json::json!({"MediaContainer":{"machineIdentifier":"fixture-machine-id","Metadata":[{"type":"album","ratingKey":"42","librarySectionID":"7","title":"Album","parentTitle":"Artist","thumb":"/library/metadata/42/thumb/1"}]}});
        let (client, _server)=availability_client_for_test("200 OK",body.clone());
        let (member, image, _session)=client.collection_album_with_artwork("fixture-machine-id","7","42").await.unwrap();
        assert_eq!(image.unwrap().path, "/library/metadata/42/thumb/1");
        let mut poisoned = body.clone();
        poisoned["MediaContainer"]["Metadata"][0]["thumb"] = serde_json::json!("/library/metadata/42/thumb?X-Plex-Token=secret");
        let (unsafe_client, _unsafe_server) = availability_client_for_test("200 OK", poisoned);
        let (_, unsafe_art, _) = unsafe_client.collection_album_with_artwork("fixture-machine-id", "7", "42").await.unwrap();
        assert!(unsafe_art.is_none());
        let mut encoded = body.clone();
        encoded["MediaContainer"]["Metadata"][0]["thumb"] = serde_json::json!("/library/metadata/42/thumb?value=TEST%5FACCOUNT%5FTOKEN");
        let (encoded_client, _encoded_server) = availability_client_for_test("200 OK", encoded);
        let (_, encoded_art, _) = encoded_client.collection_album_with_artwork("fixture-machine-id", "7", "42").await.unwrap();
        assert!(encoded_art.is_none());
        assert_eq!(member.reference,"v1:42");
        let dir=tempfile::tempdir().unwrap();
        let mut catalog=sonante_sqlite_catalog::Catalog::open(dir.path().join("catalog.sqlite")).unwrap();
        let collection=catalog.collection_create("Test").unwrap();
        let member_id=catalog.collection_add(collection,member).unwrap();
        let before=catalog.collection_member(collection,member_id).unwrap();
        assert!(!format!("{}{}{}{}",before.scope,before.reference,before.title,before.artist.as_deref().unwrap_or("")).contains("TEST_ACCOUNT_TOKEN"));
        assert_eq!(client.collection_album("other-server","7","42").await.unwrap_err(),"unavailable");
        assert_eq!(catalog.collection_member(collection,member_id).unwrap(),before);
        assert_eq!(client.collection_album("fixture-machine-id","8","42").await.unwrap_err(),"unresolved");
        let (missing, _server)=availability_client_for_test("404 Not Found",body.clone());
        assert_eq!(missing.collection_album("fixture-machine-id","7","42").await.unwrap_err(),"unresolved");
        let (failed, _server)=availability_client_for_test("500 Internal Server Error",body);
        assert_eq!(failed.collection_album("fixture-machine-id","7","42").await.unwrap_err(),"unavailable");
    }

    fn plex_locator(
        server_id: &str,
        part_key: &str,
        rating_key: Option<&str>,
        file_path: Option<&str>,
    ) -> MediaLocator {
        MediaLocator::Plex {
            server_id: server_id.to_string(),
            part_key: part_key.to_string(),
            rating_key: rating_key.map(str::to_string),
            file_path: file_path.map(str::to_string),
        }
    }

    #[test]
    fn parsed_plex_track_contains_stable_reference_instead_of_authenticated_uri() {
        let mut config = manager_config("http://route.invalid", Some("server-1"));
        config.playback_mode = "local".to_string();
        let client = media_client_for_test(&config);
        let connection = ResolvedPlexConnection {
            server_id: "server-1".to_string(),
            base_url: "http://route.invalid".to_string(),
            token: "SECRET".to_string(),
            generation: 0,
        };
        let item = serde_json::json!({
            "ratingKey": "track-1",
            "title": "Faixa",
            "Media": [{
                "Part": [{
                    "key": "/library/parts/1/file.flac",
                    "file": "/srv/music/file.flac"
                }]
            }]
        });

        let track = client.parse_track_item(&connection, &item).unwrap();

        assert_eq!(
            track.media_locator,
            plex_locator(
                "server-1",
                "/library/parts/1/file.flac",
                Some("track-1"),
                Some("/srv/music/file.flac")
            )
        );
        let serialized = serde_json::to_string(&track).unwrap();
        assert!(!serialized.contains("SECRET"));
        assert!(!serialized.contains("route.invalid"));
    }

    #[test]
    fn queue_album_identity_uses_only_safe_optional_pms_parent_without_rejecting_tracks() {
        let client = media_client_for_test(&manager_config("http://route.invalid", Some("server-1")));
        let connection = ResolvedPlexConnection { server_id: "server-1".into(), base_url: "http://route.invalid".into(), token: "123456".into(), generation: 0 };
        let mut item = serde_json::json!({"ratingKey":"track-1","title":"Synthetic", "Media":[{"Part":[{"key":"/library/parts/1/file.flac"}]}]});
        for (parent, expected) in [(serde_json::json!("42"), Some("42")), (serde_json::Value::Null, None), (serde_json::json!("../42"),None), (serde_json::json!("42?token=private"),None), (serde_json::json!("123456"),None)] {
            item["parentRatingKey"] = parent;
            let track = client.parse_track_item(&connection, &item).unwrap();
            assert_eq!(track.album_rating_key.as_deref(), expected);
            let dto = serde_json::to_string(&track).unwrap();
            assert!(!dto.contains("123456") && !dto.contains("private"));
        }
    }

    fn navigation_metadata() -> serde_json::Value {
        serde_json::json!({"MediaContainer": {"Metadata": [{
            "type": "track", "ratingKey": "track-1",
            "parentRatingKey": "album-2", "grandparentRatingKey": "artist-3",
            "parentTitle": "Álbum homônimo", "grandparentTitle": "Artista",
            "thumb": "https://private.invalid/image?X-Plex-Token=SECRET",
            "Media": [{"Part": [{"key": "/library/parts/1/file.flac", "file": "/private/music.flac"}]}]
        }]}})
    }

    fn album_catalog_page(offset: usize, total: Option<usize>, ids: &[&str]) -> serde_json::Value {
        let mut body = serde_json::json!({"MediaContainer": {"offset": offset, "size": ids.len(),
            "Metadata": ids.iter().map(|id| serde_json::json!({"ratingKey": id, "title": id})).collect::<Vec<_>>()}});
        if let Some(total) = total {
            body["MediaContainer"]["totalSize"] = serde_json::json!(total);
        }
        body
    }

    fn fixture_album_catalog(
        responses: Vec<MockResponse>,
        change_after: Option<usize>,
    ) -> (Result<PlexAlbumCatalog, PlexAlbumCatalogError>, Vec<String>) {
        let client = media_client_for_test(&manager_config(
            "http://127.0.0.1:9",
            Some("fixture-machine-id"),
        ));
        let initial = client.connection_manager.snapshot().unwrap();
        let mut responses = responses.into_iter();
        let paths = Arc::new(Mutex::new(Vec::new()));
        let recorded = paths.clone();
        let manager = client.connection_manager.clone();
        let result = tauri::async_runtime::block_on(read_album_catalog(
            "1",
            "added",
            initial,
            move |path| {
                recorded.lock().unwrap().push(path);
                let response = responses
                    .next()
                    .expect("unexpected additional catalog request");
                let index = recorded.lock().unwrap().len();
                let snapshot = manager.snapshot().unwrap();
                let connection = ResolvedPlexConnection {
                    server_id: "fixture-machine-id".to_string(),
                    base_url: String::new(),
                    token: String::new(),
                    generation: snapshot.generation,
                };
                if change_after == Some(index) {
                    manager.update_config(&AppConfig::default());
                }
                std::future::ready(if response.status_line.starts_with("200 ") {
                    serde_json::from_str(&response.body)
                        .map(|json| (json, connection))
                        .map_err(|_| PlexError::invalid_response("consultar os álbuns"))
                } else {
                    Err(PlexError::from_status(
                        "consultar os álbuns",
                        StatusCode::from_u16(
                            response
                                .status_line
                                .split(' ')
                                .next()
                                .unwrap()
                                .parse()
                                .unwrap(),
                        )
                        .unwrap(),
                    ))
                })
            },
            || client.connection_manager.snapshot(),
        ));
        let paths = paths.lock().unwrap().clone();
        (result, paths)
    }

    #[test]
    fn album_catalog_retains_optional_added_timestamp_for_smart_rules_without_an_extra_request() {
        let mut page=album_catalog_page(0,Some(2),&["1","2"]);
        page["MediaContainer"]["Metadata"][0]["addedAt"]=serde_json::json!(1793404800u64);
        page["MediaContainer"]["Metadata"][1]["addedAt"]=serde_json::json!(-1);
        let (result,paths)=fixture_album_catalog(vec![MockResponse::json("200 OK",page)],None);
        let result=result.unwrap();assert_eq!(paths.len(),1);assert_eq!(result.albums[0].added_at,Some(1793404800));assert_eq!(result.albums[1].added_at,None);
    }
    #[test]
    fn album_catalog_empty_and_multiple_pages_are_complete_only_after_verified_termination() {
        for pages in [
            vec![album_catalog_page(0, Some(0), &[])],
            vec![
                album_catalog_page(0, Some(3), &["1", "2"]),
                album_catalog_page(2, Some(3), &["3"]),
            ],
            vec![
                album_catalog_page(0, None, &["1"]),
                album_catalog_page(1, None, &[]),
            ],
        ] {
            let expected = pages
                .iter()
                .map(|p| p["MediaContainer"]["size"].as_u64().unwrap() as usize)
                .sum::<usize>();
            let page_count = pages.len();
            let (result, paths) = fixture_album_catalog(
                pages
                    .into_iter()
                    .map(|p| MockResponse::json("200 OK", p))
                    .collect(),
                None,
            );
            let catalog = result.unwrap();
            assert_eq!(catalog.completeness, AlbumCatalogCompleteness::Complete);
            assert_eq!(catalog.total, expected);
            assert_eq!(catalog.albums.len(), expected);
            assert_eq!(catalog.server_id, "fixture-machine-id");
            assert_eq!(catalog.library_id, "1");
            assert_eq!(paths.len(), page_count);
            assert!(paths[0].contains("X-Plex-Container-Start=0&X-Plex-Container-Size=200"));
            if expected == 3 {
                assert!(paths[1].contains("X-Plex-Container-Start=2&"));
            }
        }
    }

    #[test]
    fn album_catalog_starts_again_once_when_the_library_changes_under_it() {
        let changes = [
            // An album was added: another total.
            vec![album_catalog_page(0, Some(2), &["1"]), album_catalog_page(1, Some(3), &["2"])],
            // The order moved: an album comes twice.
            vec![album_catalog_page(0, Some(2), &["1"]), album_catalog_page(1, Some(2), &["1"])],
            // An album was removed: nothing where one was promised.
            vec![album_catalog_page(0, Some(2), &["1"]), album_catalog_page(1, Some(2), &[])],
        ];
        for first in changes {
            let again = [album_catalog_page(0, Some(3), &["1", "2"]), album_catalog_page(2, Some(3), &["3"])];
            let pages = first.iter().cloned().chain(again).map(|page| MockResponse::json("200 OK", page)).collect();
            let (result, paths) = fixture_album_catalog(pages, None);
            assert_eq!(result.unwrap().total, 3);
            assert_eq!(paths.len(), 4);
            assert!(paths[2].contains("X-Plex-Container-Start=0&"));
            // Changed again: today's error.
            let pages = first.iter().cloned().chain(first.iter().cloned()).map(|page| MockResponse::json("200 OK", page)).collect();
            let (result, paths) = fixture_album_catalog(pages, None);
            assert!(result.unwrap_err().message.contains("inválida"));
            assert_eq!(paths.len(), 4);
        }
    }

    #[test]
    fn album_catalog_rejects_repetition_no_progress_duplicate_ids_and_inconsistent_totals() {
        for pages in [
            vec![
                album_catalog_page(0, Some(2), &["1"]),
                album_catalog_page(0, Some(2), &["1"]),
            ],
            vec![album_catalog_page(0, Some(2), &["1", "1"])],
            vec![album_catalog_page(0, Some(1), &["1", "2"])],
            vec![album_catalog_page(
                0,
                Some(MAX_ALBUM_PAGES * ALBUM_PAGE_SIZE + 1),
                &["1"],
            )],
            vec![album_catalog_page(0, Some(1), &[""])],
        ] {
            let (result, _) = fixture_album_catalog(
                pages
                    .into_iter()
                    .map(|p| MockResponse::json("200 OK", p))
                    .collect(),
                None,
            );
            let error = result.unwrap_err();
            assert_ne!(error.completeness, AlbumCatalogCompleteness::Complete);
            assert!(error.message.contains("inválida"));
        }
    }

    #[test]
    fn album_catalog_missing_or_malformed_pagination_is_not_an_empty_success() {
        for body in [
            serde_json::json!({"MediaContainer": {"Metadata": []}}),
            serde_json::json!({"MediaContainer": {"offset": 0, "size": "0"}}),
            serde_json::json!({"MediaContainer": {"offset": 0, "size": 1, "totalSize": 1}}),
            serde_json::json!({"MediaContainer": {"offset": 0, "size": 0, "totalSize": -1}}),
            serde_json::json!({"MediaContainer": {"offset": 0, "size": 0, "Metadata": null}}),
            serde_json::json!({"unexpected": true}),
        ] {
            let (result, _) = fixture_album_catalog(vec![MockResponse::json("200 OK", body)], None);
            let error = result.unwrap_err();
            assert_eq!(error.completeness, AlbumCatalogCompleteness::Unknown);
            assert_eq!(error.received, 0);
        }
    }

    #[test]
    fn album_catalog_http_auth_and_parse_failures_preserve_partial_classification() {
        for status in [
            "500 Internal Server Error",
            "401 Unauthorized",
            "403 Forbidden",
            "200 OK",
        ] {
            for intermediate in [false, true] {
                let mut responses = Vec::new();
                if intermediate {
                    responses.push(MockResponse::json(
                        "200 OK",
                        album_catalog_page(0, Some(2), &["1"]),
                    ));
                }
                responses.push(MockResponse {
                    status_line: status,
                    content_type: "application/json",
                    body: "not json".to_string(),
                    delay: Duration::ZERO,
                    location: None,
                });
                let (result, _) = fixture_album_catalog(responses, None);
                let error = result.unwrap_err();
                assert_eq!(
                    error.completeness,
                    if intermediate {
                        AlbumCatalogCompleteness::Partial
                    } else {
                        AlbumCatalogCompleteness::Unknown
                    }
                );
                assert_eq!(error.received, usize::from(intermediate));
                if status != "200 OK" {
                    assert!(error.message.contains(status.split(' ').next().unwrap()));
                }
                assert!(!error.message.contains("TEST_SECRET"));
            }
        }
    }

    #[test]
    fn album_catalog_discards_a_final_page_after_connection_context_changes() {
        let (result, paths) = fixture_album_catalog(
            vec![
                MockResponse::json("200 OK", album_catalog_page(0, Some(2), &["1"])),
                MockResponse::json("200 OK", album_catalog_page(1, Some(2), &["2"])),
            ],
            Some(2),
        );
        let error = result.unwrap_err();
        assert_eq!(error.completeness, AlbumCatalogCompleteness::Partial);
        assert_eq!(error.received, 1);
        assert!(error.message.contains("configuração Plex mudou"));
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn album_catalog_without_a_terminal_page_stops_at_the_request_budget() {
        let responses = (0..MAX_ALBUM_PAGES)
            .map(|offset| {
                MockResponse::json(
                    "200 OK",
                    album_catalog_page(offset, None, &[&(offset + 1).to_string()]),
                )
            })
            .collect();
        let (result, paths) = fixture_album_catalog(responses, None);
        let error = result.unwrap_err();
        assert_eq!(paths.len(), MAX_ALBUM_PAGES);
        assert_eq!(error.received, MAX_ALBUM_PAGES);
        assert_eq!(error.completeness, AlbumCatalogCompleteness::Partial);
        assert!(error.message.contains("limite de páginas"));
        assert!(serde_json::to_value(error).unwrap().get("albums").is_none());
    }

    #[test]
    fn plex_catalog_genres_use_existing_album_responses_and_preserve_legacy_contract() {
        let mut body = serde_json::json!({"MediaContainer": {"Metadata": [
            {"ratingKey": "1", "title": "Same", "Genre": [{"tag": "Rock"}, {"tag": "Jazz"}, {"tag": "rock"}]},
            {"ratingKey": "2", "title": "Same"},
            {"ratingKey": "3", "Genre": [{"tag": null}, {"tag": 42}, {"tag": ""}, {"tag": "TEST_ACCOUNT_TOKEN"}, {"tag": "https://private/?X-Plex-Token=SECRET"}]},
            {"ratingKey": "4", "Genre": "Rock"}
        ]}});
        body["MediaContainer"]["offset"] = serde_json::json!(0);
        body["MediaContainer"]["size"] = serde_json::json!(4);
        body["MediaContainer"]["totalSize"] = serde_json::json!(4);
        body["MediaContainer"]["Hub"] = serde_json::json!([{
            "type": "album", "Metadata": body["MediaContainer"]["Metadata"].clone()
        }]);
        let (client, _server) = availability_client_for_test("200 OK", body);
        let albums = tauri::async_runtime::block_on(client.get_albums("1", "added"))
            .unwrap()
            .albums;
        assert_eq!(albums[0].genres, ["Rock", "Jazz"]);
        for album in &albums[1..] {
            assert!(album.genres.is_empty());
        }
        assert_ne!(albums[0].rating_key, albums[1].rating_key);
        assert!(!serde_json::to_string(&albums)
            .unwrap()
            .contains("TEST_ACCOUNT_TOKEN"));
        let collection = tauri::async_runtime::block_on(client.get_collection_albums("1")).unwrap();
        let artist = tauri::async_runtime::block_on(client.get_artist_albums("1")).unwrap();
        assert_eq!(collection[0].genres, albums[0].genres);
        assert_eq!(artist[0].genres, albums[0].genres);
        let search = tauri::async_runtime::block_on(client.search("Same", Some("1"))).unwrap();
        assert_eq!(search.albums[0].genres, albums[0].genres);
        let mut legacy = serde_json::to_value(&albums[0]).unwrap();
        legacy.as_object_mut().unwrap().remove("genres");
        let restored: PlexAlbum = serde_json::from_value(legacy).unwrap();
        assert_eq!(restored.rating_key, albums[0].rating_key);
        assert!(restored.genres.is_empty());
    }

    fn portrait_fixture(
        body: serde_json::Value,
        change: bool,
        failure: bool,
    ) -> Result<Option<PlexImageRef>, String> {
        let client = media_client_for_test(&manager_config(
            "http://127.0.0.1:9",
            Some("fixture-machine-id"),
        ));
        tauri::async_runtime::block_on(read_artist_portrait(
            "fixture-machine-id",
            "artist-3",
            |path| {
                assert_eq!(path, "/library/metadata/artist-3");
                if change {
                    client
                        .connection_manager
                        .update_config(&AppConfig::default());
                }
                std::future::ready(if failure {
                    Err(PlexError::from_status(
                        "resolver o retrato do artista",
                        StatusCode::UNAUTHORIZED,
                    ))
                } else {
                    Ok((body, navigation_connection()))
                })
            },
            || client.connection_manager.snapshot(),
        ))
    }

    #[test]
    fn artist_portrait_exact_artist_and_absence_use_only_its_own_thumb() {
        let body = serde_json::json!({"MediaContainer": {"Metadata": [{"type":"artist", "ratingKey":"artist-3",
            "thumb":"/library/metadata/artist-3/thumb/123", "parentThumb":"/library/metadata/album-2/thumb/123"}]}});
        let image = portrait_fixture(body.clone(), false, false)
            .unwrap()
            .unwrap();
        assert_eq!(
            image,
            PlexImageRef {
                server_id: "fixture-machine-id".into(),
                path: "/library/metadata/artist-3/thumb/123".into()
            }
        );
        for absent in [serde_json::Value::Null, serde_json::json!("")] {
            let mut no_photo = body.clone();
            no_photo["MediaContainer"]["Metadata"][0]["thumb"] = absent;
            assert_eq!(portrait_fixture(no_photo, false, false).unwrap(), None);
        }
        let mut no_photo = body;
        no_photo["MediaContainer"]["Metadata"][0]
            .as_object_mut()
            .unwrap()
            .remove("thumb");
        assert_eq!(portrait_fixture(no_photo, false, false).unwrap(), None);
    }

    #[test]
    fn artist_portrait_rejects_wrong_identity_album_artwork_credentials_and_invalid_metadata() {
        let body = serde_json::json!({"MediaContainer": {"Metadata": [{"type":"artist", "ratingKey":"artist-3", "thumb":"/library/metadata/artist-3/thumb/1"}]}});
        for (key, value) in [
            ("type", "album"),
            ("ratingKey", "other"),
            ("thumb", "/library/metadata/album-2/thumb/1"),
            ("thumb", "https://private/image?X-Plex-Token=SECRET"),
            ("thumb", "/library/metadata/artist-3/thumb/1?token=SECRET"),
            (
                "thumb",
                "/library/metadata/artist-3/thumb/1?value=TEST_ACCOUNT_TOKEN",
            ),
            (
                "thumb",
                "/library/metadata/artist-3/thumb/1?value=%54EST_ACCOUNT_TOKEN",
            ),
            ("thumb", "/library/metadata/artist-3/thumb/../private"),
        ] {
            let mut bad = body.clone();
            bad["MediaContainer"]["Metadata"][0][key] = serde_json::json!(value);
            let error = portrait_fixture(bad, false, false).unwrap_err();
            assert!(
                !error.contains("SECRET")
                    && !error.contains("private")
                    && !error.contains("TEST_ACCOUNT_TOKEN")
            );
        }
        assert!(portrait_fixture(
            serde_json::json!({"MediaContainer":{"Metadata":[]}}),
            false,
            false
        )
        .is_err());
    }

    #[test]
    fn artist_portrait_auth_failure_and_context_change_are_errors_not_absence() {
        let body = serde_json::json!({"MediaContainer": {"Metadata": [{"type":"artist", "ratingKey":"artist-3"}]}});
        assert!(portrait_fixture(body.clone(), false, true)
            .unwrap_err()
            .contains("401"));
        assert!(portrait_fixture(body, true, false)
            .unwrap_err()
            .contains("configuração Plex mudou"));
    }

    // Simulated layer: canned Plex JSON; no server or network.
    #[test]
    fn remote_artist_album_total_comes_from_the_children_container_and_a_missing_count_stays_unknown() {
        let listed = serde_json::json!({"MediaContainer":{"offset":0,"size":1,"totalSize":1,"Metadata":[
            {"type":"artist","ratingKey":"7","title":"Artist","librarySectionID":"3"}]}});
        let (rows, _) = parse_remote_categories(&listed, "3", true, 0, 36, &[]).unwrap();
        assert_eq!(rows[0].2, None, "the listing has no count to report");
        assert_eq!(parse_remote_children_total(&serde_json::json!({"MediaContainer":{"size":0,"totalSize":12}})), Some(12));
        assert_eq!(parse_remote_children_total(&serde_json::json!({"MediaContainer":{"size":4}})), Some(4));
        assert_eq!(parse_remote_children_total(&serde_json::json!({"MediaContainer":{}})), None);
    }

    #[test]
    fn remote_plex_categories_and_filtered_pages_reject_secrets_foreign_membership_and_zero_progress() {
        let connection=navigation_connection();
        let tokens=["account-token","server-token"];
        let album=serde_json::json!({"type":"album","ratingKey":"42","parentRatingKey":"7","title":"Album","parentTitle":"Artist","librarySectionID":"3"});
        let category=serde_json::json!({"type":"artist","ratingKey":"7","title":"Artist","librarySectionID":"3"});
        let page=|field:&str,row:serde_json::Value|serde_json::json!({"MediaContainer":{"offset":0,"size":1,"totalSize":1,field:[row]}});
        assert_eq!(parse_remote_filtered_albums(&page("Metadata",album.clone()),&connection,"3",Some("7"),0,36,&tokens).unwrap().albums.len(),1);
        assert_eq!(parse_remote_categories(&page("Metadata",category.clone()),"3",true,0,36,&tokens).unwrap().0.len(),1);
        for bad in ["account-token","%61ccount-token","server-token","%73erver-token"] {
            for key in ["title","parentTitle"] {
                let mut row=album.clone();row[key]=serde_json::json!(bad);
                assert!(parse_remote_filtered_albums(&page("Metadata",row),&connection,"3",Some("7"),0,36,&tokens).is_err());
            }
            for artist in [true,false] {
                let mut row=category.clone();row["title"]=serde_json::json!(bad);row["key"]=serde_json::json!("6");
                assert!(parse_remote_categories(&page(if artist {"Metadata"} else {"Directory"},row),"3",artist,0,36,&tokens).is_err());
            }
        }
        let mut foreign=album.clone();foreign["librarySectionID"]=serde_json::json!("9");
        assert!(parse_remote_filtered_albums(&page("Metadata",foreign),&connection,"3",Some("7"),0,36,&tokens).is_err());
        let mut wrong=album;wrong["parentRatingKey"]=serde_json::json!("99");
        assert!(parse_remote_filtered_albums(&page("Metadata",wrong),&connection,"3",Some("7"),0,36,&tokens).is_err());
        for invalid in [serde_json::json!({"size":0,"offset":0,"totalSize":2}),serde_json::json!({"size":0,"Directory":{},"totalSize":0}),
                        serde_json::json!({"size":0,"offset":0,"totalSize":100001})] {
            assert!(parse_remote_categories(&serde_json::json!({"MediaContainer":invalid}),"3",false,0,36,&tokens).is_err());
        }
    }

    #[test]
    fn remote_artist_parent_requires_native_identity_and_exact_library_scope() {
        let artist = serde_json::json!({"MediaContainer":{"Metadata":[{
            "type":"artist","ratingKey":"7","librarySectionID":"3","title":"Homonym"
        }]}});
        assert_eq!(validate_remote_artist_parent(&artist, "3", "7"), Ok(()));
        assert_eq!(validate_remote_artist_parent(&artist, "9", "7").unwrap_err(), "REMOTE_CHANGED");
        assert_eq!(validate_remote_artist_parent(&artist, "3", "8").unwrap_err(), "REMOTE_CHANGED");
        let mut wrong_type = artist.clone();
        wrong_type["MediaContainer"]["Metadata"][0]["type"] = serde_json::json!("album");
        assert_eq!(validate_remote_artist_parent(&wrong_type, "3", "7").unwrap_err(), "REMOTE_CHANGED");
        let incomplete = serde_json::json!({"MediaContainer":{"Metadata":[]}});
        assert_eq!(validate_remote_artist_parent(&incomplete, "3", "7").unwrap_err(), "REMOTE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn remote_favorite_artist_reference_loads_scoped_plex_children() {
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured = requests.clone();
        let server = MockServer::start(move |path| {
            captured.lock().unwrap().push(path.to_owned());
            if path.starts_with("/identity") {
                MockResponse::json("200 OK", serde_json::json!({
                    "MediaContainer": {"machineIdentifier":"fixture-machine-id"}
                }))
            } else if path == "/library/sections" {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {}}))
            } else if path.starts_with("/library/metadata/album-42?") {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {
                    "machineIdentifier":"fixture-machine-id",
                    "Metadata":[{"type":"album","ratingKey":"album-42","librarySectionID":"3",
                    "title":"Favorite album","parentTitle":"Shared artist","parentRatingKey":"7"}]
                }}))
            } else if path == "/library/metadata/7" {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {
                    "machineIdentifier":"fixture-machine-id",
                    "Metadata":[{"type":"artist","ratingKey":"7","librarySectionID":"3","title":"Shared artist"}]
                }}))
            } else if path.starts_with("/library/metadata/7/children?") {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {
                    "machineIdentifier":"fixture-machine-id","offset":0,"size":1,"totalSize":1,
                    "Metadata":[{"type":"album","ratingKey":"album-42","librarySectionID":"3",
                        "parentTitle":"Shared artist","parentRatingKey":"7","title":"Favorite album"}]
                }}))
            } else {
                MockResponse::json("404 Not Found", serde_json::json!({"MediaContainer": {}}))
            }
        });
        let config = manager_config(&server.base_url, Some("fixture-machine-id"));
        let client = media_client_for_test(&config);

        let favorite = client.get_album_metadata("album-42").await.unwrap();
        assert_eq!(favorite.server_id.as_deref(), Some("fixture-machine-id"));
        assert_eq!(favorite.library_id.as_deref(), Some("3"));
        let artist_id = favorite.artist_rating_key.as_deref().unwrap();
        let page = client.remote_filtered_albums(
            favorite.server_id.as_deref().unwrap(), favorite.library_id.as_deref().unwrap(),
            true, artist_id, 0, 36, "titleSort:asc",
        ).await.unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.albums.len(), 1);
        assert_eq!(page.albums[0].rating_key, "album-42");
        assert_eq!(page.albums[0].artist_rating_key.as_deref(), Some("7"));
        assert_eq!(page.albums[0].library_id.as_deref(), Some("3"));

        let paths = requests.lock().unwrap();
        assert!(paths.iter().any(|path| path.starts_with("/library/metadata/album-42?")));
        assert!(paths.iter().any(|path| path == "/library/metadata/7"));
        assert!(paths.iter().any(|path| path.starts_with(
            "/library/metadata/7/children?X-Plex-Container-Start=0&X-Plex-Container-Size=36"
        )));
        assert!(!paths.iter().any(|path| path.contains("artist.id=")));
    }

    #[tokio::test]
    async fn remote_artist_children_query_error_is_returned_not_as_an_empty_page() {
        let server = MockServer::start(|path| {
            if path.starts_with("/identity") {
                MockResponse::json("200 OK", serde_json::json!({
                    "MediaContainer": {"machineIdentifier":"fixture-machine-id"}
                }))
            } else if path == "/library/sections" {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {}}))
            } else if path == "/library/metadata/7" {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {
                    "machineIdentifier":"fixture-machine-id",
                    "Metadata":[{"type":"artist","ratingKey":"7","librarySectionID":"3","title":"Shared artist"}]
                }}))
            } else if path.starts_with("/library/metadata/7/children?") {
                MockResponse::json("503 Service Unavailable", serde_json::json!({"MediaContainer": {}}))
            } else {
                MockResponse::json("404 Not Found", serde_json::json!({"MediaContainer": {}}))
            }
        });
        let config = manager_config(&server.base_url, Some("fixture-machine-id"));
        let client = media_client_for_test(&config);
        assert_eq!(client.remote_filtered_albums("fixture-machine-id", "3", true, "7", 0, 36, "titleSort:asc")
            .await.unwrap_err(), "PLEX_DISCOVER_UNAVAILABLE");
    }

    fn navigation_connection() -> ResolvedPlexConnection {
        ResolvedPlexConnection {
            server_id: "fixture-machine-id".to_string(),
            base_url: "https://private-route.invalid".to_string(),
            token: "SECRET".to_string(),
            generation: 0,
        }
    }

    #[test]
    fn exact_favorite_album_metadata_keeps_native_artist_and_library_scope() {
        let connection = navigation_connection();
        let response = serde_json::json!({"MediaContainer": {
            "machineIdentifier": "fixture-machine-id",
            "Metadata": [{"type":"album", "ratingKey":"album-42", "librarySectionID":7,
                "title":"Fixture album", "parentTitle":"Fixture artist", "parentRatingKey":"artist-9",
                "thumb":"/library/metadata/album-42/thumb/1", "year":1974}]
        }});
        let album = parse_exact_remote_album(&response, &connection, "album-42").unwrap();
        assert_eq!(album.server_id.as_deref(), Some("fixture-machine-id"));
        assert_eq!(album.library_id.as_deref(), Some("7"));
        assert_eq!(album.artist_rating_key.as_deref(), Some("artist-9"));
        assert_eq!(album.artist, "Fixture artist");
        assert!(parse_exact_remote_album(&response, &connection, "album-43").is_err());

        let mut container_scope = response.clone();
        container_scope["MediaContainer"]["librarySectionID"] = serde_json::json!(7);
        container_scope["MediaContainer"]["Metadata"][0].as_object_mut().unwrap().remove("librarySectionID");
        assert_eq!(parse_exact_remote_album(&container_scope, &connection, "album-42").unwrap().library_id.as_deref(), Some("7"));

        let mut foreign = response.clone();
        foreign["MediaContainer"]["Metadata"][0]["librarySectionID"] = serde_json::Value::Null;
        assert!(parse_exact_remote_album(&foreign, &connection, "album-42").is_err());

        let mut no_native_artist = response;
        no_native_artist["MediaContainer"]["Metadata"][0]["parentRatingKey"] = serde_json::json!("../artist");
        let album = parse_exact_remote_album(&no_native_artist, &connection, "album-42").unwrap();
        assert_eq!(album.artist_rating_key, None, "invalid IDs do not become artist links");
    }

    #[test]
    fn bounded_plex_album_page_validates_offsets_totals_and_opaque_metadata() {
        let connection = navigation_connection();
        let response = serde_json::json!({"MediaContainer": {
            "offset": 36, "size": 1, "totalSize": 37,
            "Metadata": [{"ratingKey":"album-37","title":"Fixture","parentTitle":"Artist","year":1974,
                "Genre":[{"tag":"Jazz"},{"tag":"SECRET"}],"thumb":"/library/metadata/album-37/thumb/1"}]
        }});
        let page = parse_plex_album_page(&response, &connection, "4", 36, 36).unwrap();
        assert_eq!(page.total, 37);
        assert_eq!(page.albums[0].library_id.as_deref(), Some("4"));
        assert_eq!(page.albums[0].genres, ["Jazz"]);
        assert_eq!(page.albums[0].thumb.as_ref().unwrap().server_id, "fixture-machine-id");

        let mut mismatched_offset = response.clone();
        mismatched_offset["MediaContainer"]["offset"] = serde_json::json!(0);
        assert!(parse_plex_album_page(&mismatched_offset, &connection, "4", 36, 36).is_err());
        let mut excessive_total = response.clone();
        excessive_total["MediaContainer"]["totalSize"] = serde_json::json!(200_001);
        assert!(parse_plex_album_page(&excessive_total, &connection, "4", 36, 36).is_err());
        let mut invalid_identity = response;
        invalid_identity["MediaContainer"]["Metadata"][0]["ratingKey"] = serde_json::json!("../private");
        assert!(parse_plex_album_page(&invalid_identity, &connection, "4", 36, 36).is_err());
    }

    #[test]
    fn player_navigation_album_thumb_prioritizes_parent_and_uses_only_album_fallback() {
        let connection = navigation_connection();
        for (parent, fallback, expected) in [
            (
                Some("/library/metadata/album-2/thumb/1"),
                Some("/library/metadata/album-2/thumb/2"),
                Some("/library/metadata/album-2/thumb/1"),
            ),
            (
                None,
                Some("/library/metadata/album-2/thumb/2"),
                Some("/library/metadata/album-2/thumb/2"),
            ),
            (
                Some("invalid"),
                Some("/library/metadata/album-2/thumb"),
                Some("/library/metadata/album-2/thumb"),
            ),
            (None, Some("/library/metadata/track-1/thumb/2"), None),
            (None, Some("/library/metadata/artist-3/thumb/2"), None),
        ] {
            let mut body = navigation_metadata();
            body["MediaContainer"]["Metadata"][0]["parentThumb"] = serde_json::json!(parent);
            body["MediaContainer"]["Metadata"][0]["thumb"] = serde_json::json!(fallback);
            let result =
                parse_track_navigation(&body, "track-1", "/library/parts/1/file.flac", &connection)
                    .unwrap();
            assert_eq!(
                result.album.thumb.as_ref().map(|image| image.path.as_str()),
                expected
            );
            if let Some(image) = result.album.thumb {
                assert_eq!(image.server_id, connection.server_id);
                assert!(image.is_valid());
            }
        }
    }

    #[test]
    fn player_navigation_absent_invalid_or_authenticated_images_do_not_prevent_navigation() {
        for value in [
            serde_json::Value::Null,
            serde_json::json!(42),
            serde_json::json!(""),
            serde_json::json!("/private/music/cover.jpg"),
            serde_json::json!("https://host/image?X-Plex-Token=SECRET"),
            serde_json::json!("//host/library/metadata/album-2/thumb/1"),
            serde_json::json!("/library/metadata/album-2/thumb/../private"),
            serde_json::json!("/library/metadata/album-2/thumb/1?X-Plex-Token=SECRET"),
            serde_json::json!("/library/metadata/album-2/thumb/1?%58-Plex-Token=SECRET"),
            serde_json::json!("/library/metadata/album-2/thumb/1?token=SECRET"),
            serde_json::json!("/library/metadata/album-2/thumb/1\n"),
        ] {
            let mut body = navigation_metadata();
            body["MediaContainer"]["Metadata"][0]["parentThumb"] = value.clone();
            body["MediaContainer"]["Metadata"][0]["thumb"] = value;
            let result = parse_track_navigation(
                &body,
                "track-1",
                "/library/parts/1/file.flac",
                &navigation_connection(),
            )
            .unwrap();
            assert!(result.album.thumb.is_none());
            let serialized = serde_json::to_string(&result).unwrap();
            assert!(!serialized.contains("SECRET"));
            assert!(!serialized.contains("/private/"));
            assert!(!serialized.contains("X-Plex-Token"));
        }
        // Even a credential that resembles a valid thumbnail timestamp must be discarded.
        let mut connection = navigation_connection();
        connection.token = "12345".to_string();
        let mut body = navigation_metadata();
        body["MediaContainer"]["Metadata"][0]["parentThumb"] =
            serde_json::json!("/library/metadata/album-2/thumb/12345");
        assert!(
            parse_track_navigation(&body, "track-1", "/library/parts/1/file.flac", &connection)
                .unwrap()
                .album
                .thumb
                .is_none()
        );
    }

    #[test]
    fn player_navigation_returns_album_image_from_existing_metadata_connection() {
        let mut body = navigation_metadata();
        body["MediaContainer"]["Metadata"][0]["parentThumb"] =
            serde_json::json!("/library/metadata/album-2/thumb/1");
        let requests = Arc::new(AtomicUsize::new(0));
        let observed = requests.clone();
        let (client, _server) = image_client_with_handler(move |path| {
            assert_eq!(path.split('?').next(), Some("/library/metadata/track-1"));
            observed.fetch_add(1, Ordering::SeqCst);
            MockResponse::json("200 OK", body.clone())
        });
        let locator = plex_locator(
            "fixture-machine-id",
            "/library/parts/1/file.flac",
            Some("track-1"),
            None,
        );
        let result = tauri::async_runtime::block_on(client.resolve_track_navigation(&locator)).unwrap();
        assert_eq!(
            result.album.thumb,
            Some(image_ref("/library/metadata/album-2/thumb/1"))
        );
        let serialized = serde_json::to_string(&result).unwrap();
        assert!(!serialized.contains("TEST_ACCOUNT_TOKEN"));
        assert!(!serialized.contains("private.invalid"));
        assert!(!serialized.contains("/private/"));
        assert_eq!(requests.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn player_navigation_validates_metadata_over_managed_connection_without_returning_secrets() {
        let (client, _server) = availability_client_for_test("200 OK", navigation_metadata());
        let locator = plex_locator(
            "fixture-machine-id",
            "/library/parts/1/file.flac",
            Some("track-1"),
            None,
        );
        let result =
            tauri::async_runtime::block_on(client.resolve_track_navigation(&locator)).unwrap();
        assert_eq!(result.album.rating_key, "album-2");
        assert_eq!(result.artist_rating_key, "artist-3");
        assert_eq!(result.album.artist_rating_key.as_deref(), Some("artist-3"));
        let serialized = serde_json::to_string(&result).unwrap();
        for private in [
            "SECRET",
            "X-Plex-Token",
            "private.invalid",
            "/private/",
            "/library/parts/",
        ] {
            assert!(!serialized.contains(private));
        }
    }

    #[test]
    fn player_navigation_rejects_wrong_server_legacy_identity_and_authenticated_references() {
        let (client, _server) = availability_client_for_test("200 OK", navigation_metadata());
        for locator in [
            plex_locator(
                "other-server",
                "/library/parts/1/file.flac",
                Some("track-1"),
                None,
            ),
            plex_locator(
                "fixture-machine-id",
                "/library/parts/1/file.flac",
                None,
                None,
            ),
            plex_locator(
                "fixture-machine-id",
                "/library/parts/1/file.flac?X-Plex-Token=SECRET",
                Some("track-1"),
                None,
            ),
            plex_locator(
                "fixture-machine-id",
                "/library/parts/1/file.flac",
                Some("../secret"),
                None,
            ),
        ] {
            assert_eq!(
                tauri::async_runtime::block_on(client.resolve_track_navigation(&locator))
                    .unwrap_err(),
                "PLAYER_NAVIGATION_UNAVAILABLE"
            );
        }
        let wrong_route = MockServer::start(|_| {
            MockResponse::json(
                "200 OK",
                serde_json::json!({"MediaContainer": {"machineIdentifier": "different-server"}}),
            )
        });
        let config = manager_config(&wrong_route.base_url, Some("fixture-machine-id"));
        let wrong_client = media_client_for_test(&config);
        let locator = plex_locator(
            "fixture-machine-id",
            "/library/parts/1/file.flac",
            Some("track-1"),
            None,
        );
        assert!(
            tauri::async_runtime::block_on(wrong_client.resolve_track_navigation(&locator))
                .is_err()
        );
        let mut foreign_metadata = navigation_metadata();
        foreign_metadata["MediaContainer"]["machineIdentifier"] =
            serde_json::json!("another-server");
        let (client, _server) = availability_client_for_test("200 OK", foreign_metadata);
        assert_eq!(
            tauri::async_runtime::block_on(client.resolve_track_navigation(&locator)).unwrap_err(),
            "PLAYER_NAVIGATION_UNAVAILABLE"
        );
    }

    #[test]
    fn player_navigation_rejects_missing_incompatible_or_ambiguous_metadata() {
        let valid = navigation_metadata();
        let mut cases = vec![
            serde_json::json!({}),
            serde_json::json!({"MediaContainer": {"Metadata": []}}),
        ];
        for (field, value) in [
            ("type", serde_json::json!("album")),
            ("ratingKey", serde_json::json!("another-track")),
            ("parentRatingKey", serde_json::Value::Null),
            ("grandparentRatingKey", serde_json::Value::Null),
            ("parentRatingKey", serde_json::json!("artist-3")),
            (
                "parentRatingKey",
                serde_json::json!("https://host/?X-Plex-Token=SECRET"),
            ),
            ("parentTitle", serde_json::Value::Null),
            (
                "grandparentTitle",
                serde_json::json!("https://host/?X-Plex-Token=SECRET"),
            ),
            ("Media", serde_json::Value::Null),
        ] {
            let mut body = valid.clone();
            body["MediaContainer"]["Metadata"][0][field] = value;
            cases.push(body);
        }
        let mut wrong_part = valid.clone();
        wrong_part["MediaContainer"]["Metadata"][0]["Media"][0]["Part"][0]["key"] =
            serde_json::json!("/library/parts/other/file.flac");
        cases.push(wrong_part);
        let mut duplicate = valid.clone();
        let part = duplicate["MediaContainer"]["Metadata"][0]["Media"][0]["Part"][0].clone();
        duplicate["MediaContainer"]["Metadata"][0]["Media"][0]["Part"]
            .as_array_mut()
            .unwrap()
            .push(part);
        cases.push(duplicate);
        let mut multiple = valid.clone();
        let track = multiple["MediaContainer"]["Metadata"][0].clone();
        multiple["MediaContainer"]["Metadata"]
            .as_array_mut()
            .unwrap()
            .push(track);
        cases.push(multiple);
        for body in cases {
            assert_eq!(
                parse_track_navigation(
                    &body,
                    "track-1",
                    "/library/parts/1/file.flac",
                    &navigation_connection()
                )
                .unwrap_err(),
                "PLAYER_NAVIGATION_UNAVAILABLE"
            );
        }
        // Names never disambiguate homonymous albums: only the parent identity does.
        let mut other = valid.clone();
        other["MediaContainer"]["Metadata"][0]["parentRatingKey"] = serde_json::json!("album-99");
        assert_ne!(
            parse_track_navigation(
                &valid,
                "track-1",
                "/library/parts/1/file.flac",
                &navigation_connection()
            )
            .unwrap()
            .album
            .rating_key,
            parse_track_navigation(
                &other,
                "track-1",
                "/library/parts/1/file.flac",
                &navigation_connection()
            )
            .unwrap()
            .album
            .rating_key
        );
    }

    #[test]
    fn player_navigation_http_and_metadata_failures_are_explicit_and_sanitized() {
        let locator = plex_locator(
            "fixture-machine-id",
            "/library/parts/1/file.flac",
            Some("track-1"),
            None,
        );
        for (status, body) in [
            ("401 Unauthorized", navigation_metadata()),
            ("500 Internal Server Error", navigation_metadata()),
            ("200 OK", serde_json::json!({})),
        ] {
            let (client, _server) = availability_client_for_test(status, body);
            assert_eq!(
                tauri::async_runtime::block_on(client.resolve_track_navigation(&locator))
                    .unwrap_err(),
                "PLAYER_NAVIGATION_UNAVAILABLE"
            );
        }
        let mut credential_in_title = navigation_metadata();
        credential_in_title["MediaContainer"]["Metadata"][0]["parentTitle"] =
            serde_json::json!("TEST_ACCOUNT_TOKEN");
        let (client, _server) = availability_client_for_test("200 OK", credential_in_title);
        assert_eq!(
            tauri::async_runtime::block_on(client.resolve_track_navigation(&locator)).unwrap_err(),
            "PLAYER_NAVIGATION_UNAVAILABLE"
        );
    }

    #[test]
    fn player_navigation_rejects_server_selection_changed_during_metadata_request() {
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let release_rx = Mutex::new(release_rx);
        let server = MockServer::start(move |path| {
            if path.starts_with("/identity") {
                MockResponse::json(
                    "200 OK",
                    serde_json::json!({"MediaContainer": {"machineIdentifier": "fixture-machine-id"}}),
                )
            } else if path.starts_with("/library/sections") {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {}}))
            } else {
                assert_eq!(path.split('?').next(), Some("/library/metadata/track-1"));
                started_tx.send(()).unwrap();
                release_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap();
                MockResponse::json("200 OK", navigation_metadata())
            }
        });
        let config = manager_config(&server.base_url, Some("fixture-machine-id"));
        let client = media_client_for_test(&config);
        let manager = client.connection_manager.clone();
        let worker = thread::spawn(move || {
            let locator = plex_locator(
                "fixture-machine-id",
                "/library/parts/1/file.flac",
                Some("track-1"),
                None,
            );
            tauri::async_runtime::block_on(client.resolve_track_navigation(&locator))
        });
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        manager.update_config(&manager_config(&server.base_url, Some("other-server")));
        release_tx.send(()).unwrap();
        assert_eq!(
            worker.join().unwrap().unwrap_err(),
            "PLAYER_NAVIGATION_UNAVAILABLE"
        );
    }

    #[test]
    fn media_availability_uses_metadata_for_available_and_confirmed_missing() {
        let existing_body = serde_json::json!({
            "MediaContainer": {
                "Metadata": [{
                    "ratingKey": "track-1",
                    "parentThumb": "/library/metadata/album-1/thumb/1",
                    "Media": [{"Part": [{
                        "key": "/library/parts/1/file.flac",
                        "exists": true
                    }]}]
                }]
            }
        });
        let (existing_client, _existing_server) =
            availability_client_for_test("200 OK", existing_body);
        let existing = plex_locator(
            "fixture-machine-id",
            "/library/parts/1/file.flac",
            Some("track-1"),
            None,
        );
        let (availability, artwork) = tauri::async_runtime::block_on(
            existing_client.media_availability_with_artwork(&existing),
        );
        assert_eq!(availability, PlexMediaAvailability::Available);
        assert_eq!(artwork.unwrap().path, "/library/metadata/album-1/thumb/1");

        let (missing_client, _missing_server) = availability_client_for_test(
            "404 Not Found",
            serde_json::json!({"MediaContainer": {}}),
        );
        let missing = plex_locator(
            "fixture-machine-id",
            "/library/parts/404/file.flac",
            Some("track-404"),
            None,
        );
        assert_eq!(
            tauri::async_runtime::block_on(missing_client.media_availability(&missing)),
            PlexMediaAvailability::Missing
        );
    }

    #[test]
    fn plex_server_and_network_errors_are_unavailable_not_missing() {
        let locator = plex_locator(
            "fixture-machine-id",
            "/library/parts/1/file.flac",
            Some("track-1"),
            None,
        );
        let (server_error_client, _server) = availability_client_for_test(
            "500 Internal Server Error",
            serde_json::json!({"MediaContainer": {}}),
        );
        assert!(matches!(
            tauri::async_runtime::block_on(server_error_client.media_availability(&locator)),
            PlexMediaAvailability::Unavailable(_)
        ));

        let config = manager_config(&unreachable_base_url(), Some("fixture-machine-id"));
        let network_client = media_client_for_test(&config);
        assert!(matches!(
            tauri::async_runtime::block_on(network_client.media_availability(&locator)),
            PlexMediaAvailability::Unavailable(_)
        ));
    }

    #[test]
    fn unsupported_or_unexpected_plex_responses_are_unavailable() {
        let locator = plex_locator(
            "fixture-machine-id",
            "/library/parts/1/file.flac",
            Some("track-1"),
            None,
        );
        let (method_client, _method_server) = availability_client_for_test(
            "405 Method Not Allowed",
            serde_json::json!({"MediaContainer": {}}),
        );
        assert!(matches!(
            tauri::async_runtime::block_on(method_client.media_availability(&locator)),
            PlexMediaAvailability::Unavailable(_)
        ));

        let (unexpected_client, _unexpected_server) = availability_client_for_test(
            "200 OK",
            serde_json::json!({
                "MediaContainer": {
                    "size": 1,
                    "Metadata": [{"ratingKey": "different-track"}]
                }
            }),
        );
        assert!(matches!(
            tauri::async_runtime::block_on(unexpected_client.media_availability(&locator)),
            PlexMediaAvailability::Unavailable(_)
        ));
    }

    #[test]
    fn initial_stream_permission_requires_selected_server_and_typed_plex_references() {
        let config = manager_config("http://127.0.0.1:9", Some("server-1"));
        let mut client = media_client_for_test(&config);
        let make = |locator| crate::audio::TrackMetadata {
            title: "Fixture".into(), artist: "Fixture".into(), album: "Fixture".into(),
            thumb: None, plex_image: None, uri: "http://untrusted-front-end-uri".into(),
            media_locator: locator, duration: None,
        };
        let valid = make(Some(plex_locator("server-1", "/library/parts/1/file.flac", None, None)));
        assert!(client.initial_stream_references(&[valid.clone()]));
        assert!(!client.initial_stream_references(&[]));
        assert!(!client.initial_stream_references(&[make(None)]));
        assert!(!client.initial_stream_references(&[make(Some(MediaLocator::Local { uri: "local/a.flac".into() }))]));
        assert!(!client.initial_stream_references(&[make(Some(plex_locator("other-server", "/library/parts/1/file.flac", None, None)))]));
        assert!(!client.initial_stream_references(&[make(Some(plex_locator("server-1", "https://untrusted", None, None)))]));
        assert!(!client.initial_stream_references(&[valid.clone(), make(None)]));
        client.playback_mode = "local".into();
        assert!(!client.initial_stream_references(&[valid]));
    }

    #[test]
    fn same_media_reference_uses_current_route_and_current_token() {
        let mut config = manager_config("http://lan-route", Some("server-1"));
        config.plex_token = "TOKEN_A".to_string();
        let manager = Arc::new(test_manager(
            &config,
            "http://127.0.0.1:9/api/v2/resources".to_string(),
        ));
        manager
            .publish_connection(
                0,
                PlexServerIdentity {
                    machine_identifier: "server-1".to_string(),
                    display_name: "Server".to_string(),
                },
                "http://lan-route".to_string(),
                "TOKEN_A".to_string(),
            )
            .unwrap();
        let mut client = PlexClient {
            connection_manager: manager.clone(),
            playback_mode: "http".to_string(),
            path_mappings: HashMap::new(),
        };
        let locator = plex_locator("server-1", "/library/parts/1/file.flac", None, None);

        let first = tauri::async_runtime::block_on(client.resolve_media_locator(&locator)).unwrap();

        config.plex_url = "https://remote-route".to_string();
        config.plex_token = "TOKEN_B".to_string();
        client.update_config(&config);
        manager
            .publish_connection(
                1,
                PlexServerIdentity {
                    machine_identifier: "server-1".to_string(),
                    display_name: "Server".to_string(),
                },
                "https://remote-route".to_string(),
                "TOKEN_B".to_string(),
            )
            .unwrap();
        let second =
            tauri::async_runtime::block_on(client.resolve_media_locator(&locator)).unwrap();

        assert!(first.starts_with("http://lan-route"));
        assert!(first.ends_with("X-Plex-Token=TOKEN_A"));
        assert!(second.starts_with("https://remote-route"));
        assert!(second.ends_with("X-Plex-Token=TOKEN_B"));
        assert!(!second.contains("TOKEN_A"));
    }

    #[test]
    fn media_reference_for_different_server_is_rejected_without_sensitive_details() {
        let config = manager_config("http://selected-route.invalid", Some("server-1"));
        let client = media_client_for_test(&config);
        let locator = plex_locator("server-2", "/library/parts/1/file.flac", None, None);

        let error = tauri::async_runtime::block_on(client.resolve_media_locator(&locator))
            .unwrap_err();

        assert!(!error.contains("TEST_ACCOUNT_TOKEN"));
        assert!(!error.contains("selected-route.invalid"));
        assert!(!error.contains("X-Plex-Token"));
    }

    #[test]
    fn legacy_local_playback_mode_maps_file_path_without_forcing_http() {
        let mut config = manager_config("http://unreachable.invalid", Some("server-1"));
        config.playback_mode = "local".to_string();
        config.remote_share_path = "/srv/music".to_string();
        config.local_mount_path = "/mnt/plex".to_string();
        let client = media_client_for_test(&config);
        let locator = plex_locator(
            "server-1",
            "/library/parts/1/file.flac",
            None,
            Some("/srv/music/album/file.flac"),
        );

        let uri = tauri::async_runtime::block_on(client.resolve_media_locator(&locator)).unwrap();

        assert_eq!(uri, "/mnt/plex/album/file.flac");
    }

    #[test]
    fn resources_capture_identity_connections_and_resource_token_internally() {
        let servers = parse_fixture(MIXED_ORDER_REMOTE_FIRST);
        assert_eq!(servers.len(), 1);

        let server = &servers[0];
        assert_eq!(server.identity.machine_identifier, "fixture-machine-id");
        assert_eq!(server.identity.display_name, "Fixture Music Server");
        assert_eq!(
            server.resource_access_token.as_deref(),
            Some("TEST_RESOURCE_ACCESS_TOKEN")
        );
        assert_eq!(server.connections.len(), 3);
        assert_eq!(
            server.connections[0].base_url,
            "https://remote.example.invalid:443"
        );
        assert_eq!(server.connections[0].protocol, "https");
        assert!(!server.connections[0].local);
        assert!(!server.connections[0].relay);
        assert_eq!(
            server.connections[1].base_url,
            "https://relay.example.invalid:443"
        );
        assert_eq!(server.connections[1].protocol, "https");
        assert!(!server.connections[1].local);
        assert!(server.connections[1].relay);
        assert_eq!(
            server.connections[2].base_url,
            "https://lan.example.invalid:32400"
        );
        assert_eq!(server.connections[2].protocol, "https");
        assert!(server.connections[2].local);
        assert!(!server.connections[2].relay);
    }

    #[test]
    fn public_dto_preserves_existing_local_first_selection_for_variable_api_order() {
        for fixture in [MIXED_ORDER_REMOTE_FIRST, MIXED_ORDER_LOCAL_FIRST] {
            let server = parse_fixture(fixture).pop().unwrap();
            let public = into_public_server_resource(server);

            assert_eq!(public.client_identifier, "fixture-machine-id");
            assert_eq!(public.chosen_uri, "https://lan.example.invalid:32400");
            assert!(public.connections[0].local);
        }
    }

    #[test]
    fn public_server_dto_does_not_expose_internal_credentials_or_connection_details() {
        let server = parse_fixture(MIXED_ORDER_REMOTE_FIRST).pop().unwrap();
        let public = serde_json::to_value(into_public_server_resource(server)).unwrap();
        let public_server = public.as_object().unwrap();
        let public_connection = public_server["connections"][0].as_object().unwrap();

        assert!(!public_server.contains_key("resource_access_token"));
        assert!(!public_server.contains_key("accessToken"));
        assert!(!public_connection.contains_key("relay"));
        assert!(!public_connection.contains_key("protocol"));
    }

    #[test]
    fn http_200_with_valid_json_is_parsed() {
        let json = test_request(
            "200 OK",
            "application/json",
            r#"{"MediaContainer":{"size":0}}"#,
            Duration::ZERO,
            Duration::from_secs(1),
        )
        .unwrap();

        assert_eq!(json["MediaContainer"]["size"], 0);
    }

    #[test]
    fn http_401_is_explicit_and_public_error_is_sanitized() {
        let error = test_request(
            "401 Unauthorized",
            "application/json",
            r#"{"error":"TEST_SECRET_TOKEN"}"#,
            Duration::ZERO,
            Duration::from_secs(1),
        )
        .unwrap_err();

        assert_eq!(error.kind, PlexErrorKind::Unauthorized);
        let public = error.public_message();
        assert!(public.contains("401"));
        assert!(!public.contains("TEST_SECRET_TOKEN"));
        assert!(!public.contains("X-Plex-Token"));
        assert!(!public.contains("http://"));
        assert!(!public.contains('?'));
    }

    #[test]
    fn http_404_is_explicit() {
        let error = test_request(
            "404 Not Found",
            "application/json",
            "{}",
            Duration::ZERO,
            Duration::from_secs(1),
        )
        .unwrap_err();

        assert_eq!(error.kind, PlexErrorKind::NotFound);
    }

    #[test]
    fn http_500_is_explicit() {
        let error = test_request(
            "500 Internal Server Error",
            "application/json",
            "{}",
            Duration::ZERO,
            Duration::from_secs(1),
        )
        .unwrap_err();

        assert_eq!(error.kind, PlexErrorKind::ServerError(500));
    }

    #[test]
    fn successful_non_json_response_is_invalid_protocol() {
        let error = test_request(
            "200 OK",
            "text/plain",
            "not json",
            Duration::ZERO,
            Duration::from_secs(1),
        )
        .unwrap_err();

        assert_eq!(error.kind, PlexErrorKind::InvalidResponse);
    }

    #[test]
    fn slow_response_is_classified_as_timeout() {
        let error = test_request(
            "200 OK",
            "application/json",
            "{}",
            Duration::from_millis(150),
            Duration::from_millis(25),
        )
        .unwrap_err();

        assert_eq!(error.kind, PlexErrorKind::Timeout);
    }

    #[test]
    fn media_container_is_required_for_plex_content_responses() {
        let error = media_container(&serde_json::json!({"unexpected": true}), "testar protocolo")
            .unwrap_err();

        assert_eq!(error.kind, PlexErrorKind::InvalidResponse);
    }

    #[test]
    fn collections_do_not_turn_http_404_into_an_empty_list() {
        let (client, _server) = plex_client_for_test("404 Not Found");

        let error = tauri::async_runtime::block_on(client.get_collections("1")).unwrap_err();

        assert!(error.contains("404"));
        assert!(!error.contains("TEST_SECRET_TOKEN"));
        assert!(!error.contains("X-Plex-Token"));
    }

    #[test]
    fn top_tracks_does_not_fall_back_after_http_401() {
        let (client, _server) = plex_client_for_test("401 Unauthorized");

        let error =
            tauri::async_runtime::block_on(client.get_artist_top_tracks("artist-1")).unwrap_err();

        assert!(error.contains("401"));
        assert!(!error.contains("TEST_SECRET_TOKEN"));
        assert!(!error.contains("X-Plex-Token"));
    }

    #[test]
    fn resolver_uses_working_lan_route() {
        let requests = Arc::new(AtomicUsize::new(0));
        let lan = pms_server("selected-server", "200 OK", requests);
        let config = manager_config(&lan.base_url, Some("selected-server"));
        let manager = test_manager(&config, unreachable_base_url());

        let resolved = tauri::async_runtime::block_on(manager.resolve()).unwrap();

        assert_eq!(resolved.base_url, lan.base_url);
        assert_eq!(resolved.token, "TEST_ACCOUNT_TOKEN");
    }

    #[test]
    fn working_legacy_route_learns_identity_without_guessing_a_server() {
        let requests = Arc::new(AtomicUsize::new(0));
        let legacy = pms_server("legacy-server", "200 OK", requests);
        let config = manager_config(&legacy.base_url, None);
        let manager = test_manager(&config, unreachable_base_url());

        let resolved = tauri::async_runtime::block_on(manager.resolve()).unwrap();
        let snapshot = manager.snapshot().unwrap();

        assert_eq!(resolved.base_url, legacy.base_url);
        assert_eq!(
            snapshot.identity.unwrap().machine_identifier,
            "legacy-server"
        );
    }

    #[test]
    fn previously_working_lan_is_refreshed_after_transport_failure() {
        let lan_requests = Arc::new(AtomicUsize::new(0));
        let lan = pms_server("selected-server", "200 OK", lan_requests);
        let remote_requests = Arc::new(AtomicUsize::new(0));
        let remote = pms_server("selected-server", "200 OK", remote_requests);
        let resources = resources_server(vec![resource_json(
            "selected-server",
            "Selected Server",
            vec![
                connection_json(&lan.base_url, true, false),
                connection_json(&remote.base_url, false, false),
            ],
        )]);
        let config = manager_config(&lan.base_url, Some("selected-server"));
        let manager = test_manager(&config, format!("{}/api/v2/resources", resources.base_url));

        let initial = tauri::async_runtime::block_on(manager.resolve()).unwrap();
        assert_eq!(initial.base_url, lan.base_url);
        drop(lan);

        let (_, refreshed) = tauri::async_runtime::block_on(
            manager.request_json::<serde_json::Value>("/library/test", "consultar conteúdo"),
        )
        .unwrap();

        assert_eq!(refreshed.base_url, remote.base_url);
        assert_eq!(refreshed.token, "TEST_RESOURCE_TOKEN");
    }

    #[test]
    fn inaccessible_lan_falls_back_to_matching_remote_direct_route() {
        let lan = unreachable_base_url();
        let requests = Arc::new(AtomicUsize::new(0));
        let remote = pms_server("selected-server", "200 OK", requests);
        let resources = resources_server(vec![resource_json(
            "selected-server",
            "Selected Server",
            vec![
                connection_json(&lan, true, false),
                connection_json(&remote.base_url, false, false),
            ],
        )]);
        let config = manager_config(&lan, Some("selected-server"));
        let manager = test_manager(&config, format!("{}/api/v2/resources", resources.base_url));

        let resolved = tauri::async_runtime::block_on(manager.resolve()).unwrap();

        assert_eq!(resolved.base_url, remote.base_url);
        assert_eq!(resolved.token, "TEST_RESOURCE_TOKEN");
    }

    #[test]
    fn resolver_uses_relay_after_lan_and_remote_direct_fail() {
        let lan = unreachable_base_url();
        let remote = unreachable_base_url();
        let requests = Arc::new(AtomicUsize::new(0));
        let relay = pms_server("selected-server", "200 OK", requests);
        let resources = resources_server(vec![resource_json(
            "selected-server",
            "Selected Server",
            vec![
                connection_json(&relay.base_url, false, true),
                connection_json(&remote, false, false),
                connection_json(&lan, true, false),
            ],
        )]);
        let config = manager_config(&lan, Some("selected-server"));
        let manager = test_manager(&config, format!("{}/api/v2/resources", resources.base_url));

        let resolved = tauri::async_runtime::block_on(manager.resolve()).unwrap();

        assert_eq!(resolved.base_url, relay.base_url);
    }

    #[test]
    fn candidate_with_different_identity_is_rejected() {
        let legacy = unreachable_base_url();
        let wrong_requests = Arc::new(AtomicUsize::new(0));
        let wrong = pms_server("different-server", "200 OK", wrong_requests);
        let right_requests = Arc::new(AtomicUsize::new(0));
        let right = pms_server("selected-server", "200 OK", right_requests);
        let resources = resources_server(vec![resource_json(
            "selected-server",
            "Selected Server",
            vec![
                connection_json(&wrong.base_url, true, false),
                connection_json(&right.base_url, false, false),
            ],
        )]);
        let config = manager_config(&legacy, Some("selected-server"));
        let manager = test_manager(&config, format!("{}/api/v2/resources", resources.base_url));

        let resolved = tauri::async_runtime::block_on(manager.resolve()).unwrap();

        assert_eq!(resolved.base_url, right.base_url);
    }

    #[test]
    fn all_unreachable_routes_return_explicit_sanitized_error() {
        let lan = unreachable_base_url();
        let remote = unreachable_base_url();
        let resources = resources_server(vec![resource_json(
            "selected-server",
            "Selected Server",
            vec![
                connection_json(&lan, true, false),
                connection_json(&remote, false, false),
            ],
        )]);
        let config = manager_config(&lan, Some("selected-server"));
        let manager = test_manager(&config, format!("{}/api/v2/resources", resources.base_url));

        let error = tauri::async_runtime::block_on(manager.resolve())
            .err()
            .unwrap();
        let public = error.public_message();

        assert!(error.is_route_unavailable());
        assert!(!public.contains("TEST_ACCOUNT_TOKEN"));
        assert!(!public.contains("X-Plex-Token"));
        assert!(!public.contains("http://"));
    }

    #[test]
    fn unauthorized_known_route_does_not_trigger_discovery() {
        let discovery_requests = Arc::new(AtomicUsize::new(0));
        let discovery_counter = discovery_requests.clone();
        let resources = MockServer::start(move |_| {
            discovery_counter.fetch_add(1, Ordering::SeqCst);
            MockResponse::json("200 OK", serde_json::json!([]))
        });
        let pms = MockServer::start(|path| {
            if path.starts_with("/identity") {
                MockResponse::json(
                    "200 OK",
                    serde_json::json!({
                        "MediaContainer": { "machineIdentifier": "selected-server" }
                    }),
                )
            } else {
                MockResponse::json("401 Unauthorized", serde_json::json!({}))
            }
        });
        let config = manager_config(&pms.base_url, Some("selected-server"));
        let manager = test_manager(&config, format!("{}/api/v2/resources", resources.base_url));

        let error = tauri::async_runtime::block_on(manager.resolve())
            .err()
            .unwrap();

        assert_eq!(error.kind, PlexErrorKind::Unauthorized);
        assert_eq!(discovery_requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn content_404_does_not_invalidate_resolved_connection() {
        let content_requests = Arc::new(AtomicUsize::new(0));
        let pms = pms_server(
            "selected-server",
            "404 Not Found",
            content_requests.clone(),
        );
        let config = manager_config(&pms.base_url, Some("selected-server"));
        let manager = test_manager(&config, unreachable_base_url());

        let error = tauri::async_runtime::block_on(
            manager.request_json::<serde_json::Value>("/missing", "consultar conteúdo"),
        )
        .err()
        .unwrap();
        let snapshot = manager.snapshot().unwrap();

        assert_eq!(error.kind, PlexErrorKind::NotFound);
        assert_eq!(snapshot.current_base_url.as_deref(), Some(pms.base_url.as_str()));
        assert_eq!(content_requests.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stale_generation_cannot_publish_connection() {
        let identity_started = Arc::new(AtomicBool::new(false));
        let server_started = identity_started.clone();
        let server = MockServer::start(move |path| {
            if path.starts_with("/identity") {
                server_started.store(true, Ordering::SeqCst);
                MockResponse {
                    status_line: "200 OK",
                    content_type: "application/json",
                    body: serde_json::json!({
                        "MediaContainer": { "machineIdentifier": "server-a" }
                    })
                    .to_string(),
                    delay: Duration::from_millis(80),
                    location: None,
                }
            } else {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {}}))
            }
        });
        let initial = manager_config(&server.base_url, Some("server-a"));
        let manager = Arc::new(test_manager(&initial, unreachable_base_url()));
        let worker_manager = manager.clone();
        let worker = thread::spawn(move || tauri::async_runtime::block_on(worker_manager.resolve()));

        for _ in 0..100 {
            if identity_started.load(Ordering::SeqCst) {
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        assert!(identity_started.load(Ordering::SeqCst));
        let updated = manager_config("http://new.invalid", Some("server-b"));
        manager.update_config(&updated);

        let error = worker
            .join()
            .unwrap()
            .err()
            .unwrap();
        let snapshot = manager.snapshot().unwrap();

        assert_eq!(error.kind, PlexErrorKind::ConfigurationChanged);
        assert_eq!(snapshot.identity.unwrap().machine_identifier, "server-b");
        assert!(snapshot.current_base_url.is_none());
        assert!(snapshot.resolved_token.is_none());
    }

    #[test]
    fn resources_order_never_selects_a_different_server() {
        let legacy = unreachable_base_url();
        let wrong_requests = Arc::new(AtomicUsize::new(0));
        let wrong = pms_server("different-server", "200 OK", wrong_requests.clone());
        let right_requests = Arc::new(AtomicUsize::new(0));
        let right = pms_server("selected-server", "200 OK", right_requests);
        let resources = resources_server(vec![
            resource_json(
                "different-server",
                "Wrong Server",
                vec![connection_json(&wrong.base_url, true, false)],
            ),
            resource_json(
                "selected-server",
                "Selected Server",
                vec![connection_json(&right.base_url, false, false)],
            ),
        ]);
        let config = manager_config(&legacy, Some("selected-server"));
        let manager = test_manager(&config, format!("{}/api/v2/resources", resources.base_url));

        let resolved = tauri::async_runtime::block_on(manager.resolve()).unwrap();

        assert_eq!(resolved.base_url, right.base_url);
        assert_eq!(wrong_requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn legacy_route_failure_without_identity_requires_server_reselection() {
        let legacy = unreachable_base_url();
        let config = manager_config(&legacy, None);
        let manager = test_manager(&config, unreachable_base_url());

        let error = tauri::async_runtime::block_on(manager.resolve())
            .err()
            .unwrap();

        assert_eq!(error.kind, PlexErrorKind::ServerSelectionRequired);
    }

    fn image_client(
        status_line: &'static str,
        content_type: &'static str,
        body: String,
    ) -> (PlexClient, MockServer) {
        image_client_with_handler(move |_| MockResponse {
            status_line,
            content_type,
            body: body.clone(),
            delay: Duration::ZERO,
            location: None,
        })
    }

    fn image_client_with_handler<F>(handler: F) -> (PlexClient, MockServer)
    where
        F: Fn(&str) -> MockResponse + Send + Sync + 'static,
    {
        let server = MockServer::start(move |path| {
            if path.starts_with("/identity") {
                MockResponse::json(
                    "200 OK",
                    serde_json::json!({
                        "MediaContainer": { "machineIdentifier": "fixture-machine-id" }
                    }),
                )
            } else if path == "/library/sections" {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {}}))
            } else {
                handler(path)
            }
        });
        let config = manager_config(&server.base_url, Some("fixture-machine-id"));
        (media_client_for_test(&config), server)
    }

    fn image_ref(path: &str) -> PlexImageRef {
        PlexImageRef {
            server_id: "fixture-machine-id".to_string(),
            path: path.to_string(),
        }
    }

    #[test]
    fn public_image_reference_contains_only_server_identity_and_relative_path() {
        let connection = ResolvedPlexConnection {
            server_id: "fixture-machine-id".to_string(),
            base_url: "https://private-route.invalid".to_string(),
            token: "SECRET".to_string(),
            generation: 0,
        };
        let image = PlexImageRef::from_connection(
            &connection,
            "/library/metadata/42/thumb/1?width=300",
        )
        .unwrap();
        let json = serde_json::to_string(&image).unwrap();

        assert_eq!(image.server_id, "fixture-machine-id");
        assert_eq!(image.path, "/library/metadata/42/thumb/1?width=300");
        assert!(!json.contains("private-route.invalid"));
        assert!(!json.contains("SECRET"));
        assert!(!json.contains("X-Plex-Token"));
    }

    #[test]
    fn valid_image_reference_returns_only_response_bytes() {
        let transcode_requests = Arc::new(AtomicUsize::new(0));
        let observed = transcode_requests.clone();
        let (client, _server) = image_client_with_handler(move |path| {
            if path.starts_with("/photo/:/transcode?") {
                observed.fetch_add(1, Ordering::SeqCst);
            }
            MockResponse {
                status_line: "200 OK",
                content_type: "image/jpeg",
                body: "jpeg-bytes".to_string(),
                delay: Duration::ZERO,
                location: None,
            }
        });
        let bytes = tauri::async_runtime::block_on(
            client.get_image(&image_ref("/library/metadata/42/thumb/1")),
        )
        .unwrap();
        assert_eq!(bytes, b"jpeg-bytes");
        assert_eq!(transcode_requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn remote_thumbnail_uses_server_transcoding_for_a_validated_image_ref() {
        let observed = Arc::new(Mutex::new(None::<String>));
        let capture = observed.clone();
        let (client, _server) = image_client_with_handler(move |path| {
            *capture.lock().unwrap() = Some(path.to_string());
            MockResponse {
                status_line: "200 OK",
                content_type: "image/jpeg",
                body: "jpeg-thumbnail".to_string(),
                delay: Duration::ZERO,
                location: None,
            }
        });

        let bytes = tauri::async_runtime::block_on(
            client.get_remote_thumbnail(&image_ref("/library/metadata/42/thumb/1?quality=high")),
        ).unwrap();

        assert_eq!(bytes, b"jpeg-thumbnail");
        assert_eq!(observed.lock().unwrap().as_deref(), Some(
            "/photo/:/transcode?width=600&height=600&minSize=1&upscale=1&url=%2Flibrary%2Fmetadata%2F42%2Fthumb%2F1%3Fquality%3Dhigh"
        ));
    }

    #[test]
    fn authenticated_image_redirect_is_not_followed_to_another_origin() {
        let destination_requests = Arc::new(AtomicUsize::new(0));
        let observed_destination = destination_requests.clone();
        let destination = MockServer::start(move |_| {
            observed_destination.fetch_add(1, Ordering::SeqCst);
            MockResponse::json("200 OK", serde_json::json!({"unexpected": true}))
        });
        let redirect_location = format!("{}/stolen", destination.base_url);
        let source = MockServer::start(move |path| {
            if path.starts_with("/identity") {
                MockResponse::json(
                    "200 OK",
                    serde_json::json!({
                        "MediaContainer": { "machineIdentifier": "fixture-machine-id" }
                    }),
                )
            } else if path == "/library/sections" {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {}}))
            } else {
                MockResponse::redirect(redirect_location.clone())
            }
        });
        let config = manager_config(&source.base_url, Some("fixture-machine-id"));
        let client = PlexClient::from_config(&config);

        let result = tauri::async_runtime::block_on(
            client.get_image(&image_ref("/library/metadata/42/thumb/1")),
        );

        assert!(result.is_err());
        assert_eq!(destination_requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn authenticated_identity_probe_redirect_is_not_followed_to_another_origin() {
        let destination_requests = Arc::new(AtomicUsize::new(0));
        let observed_destination = destination_requests.clone();
        let destination = MockServer::start(move |_| {
            observed_destination.fetch_add(1, Ordering::SeqCst);
            MockResponse::json(
                "200 OK",
                serde_json::json!({
                    "MediaContainer": { "machineIdentifier": "fixture-machine-id" }
                }),
            )
        });
        let redirect_location = format!("{}/identity", destination.base_url);
        let source = MockServer::start(move |path| {
            if path.starts_with("/identity") {
                MockResponse::redirect(redirect_location.clone())
            } else {
                MockResponse::json("200 OK", serde_json::json!({"MediaContainer": {}}))
            }
        });
        let config = manager_config(&source.base_url, Some("fixture-machine-id"));
        let client = PlexClient::from_config(&config);

        let result = tauri::async_runtime::block_on(
            client.get_image(&image_ref("/library/metadata/42/thumb/1")),
        );

        assert!(result.is_err());
        assert_eq!(destination_requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn oversized_image_uses_encoded_transcode_path_and_returns_its_bytes() {
        let transcode_path = Arc::new(Mutex::new(None));
        let observed_path = transcode_path.clone();
        let oversized = "x".repeat(MAX_PLEX_IMAGE_BYTES + 1);
        let (client, _server) = image_client_with_handler(move |path| {
            if path.starts_with("/photo/:/transcode?") {
                *observed_path.lock().unwrap() = Some(path.to_string());
                MockResponse {
                    status_line: "200 OK",
                    content_type: "image/jpeg",
                    body: "transcoded-image".to_string(),
                    delay: Duration::ZERO,
                    location: None,
                }
            } else {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "image/jpeg",
                    body: oversized.clone(),
                    delay: Duration::ZERO,
                    location: None,
                }
            }
        });
        let original_path = "/library/metadata/42/thumb/1?quality=high&crop=1";

        let bytes = tauri::async_runtime::block_on(client.get_image(&image_ref(original_path)))
            .unwrap();
        let requested_path = transcode_path.lock().unwrap().clone().unwrap();

        assert_eq!(bytes, b"transcoded-image");
        assert_eq!(
            requested_path,
            "/photo/:/transcode?width=600&height=600&minSize=1&upscale=1&url=%2Flibrary%2Fmetadata%2F42%2Fthumb%2F1%3Fquality%3Dhigh%26crop%3D1"
        );
        assert!(!requested_path
            .to_ascii_lowercase()
            .contains("x-plex-token"));
        assert!(!requested_path.contains("TEST_ACCOUNT_TOKEN"));
    }

    #[test]
    fn oversized_transcode_response_is_still_rejected() {
        let oversized = "x".repeat(MAX_PLEX_IMAGE_BYTES + 1);
        let (client, _server) = image_client("200 OK", "image/jpeg", oversized);

        let error = tauri::async_runtime::block_on(
            client.get_image(&image_ref("/library/metadata/42/thumb/1")),
        )
        .unwrap_err();

        assert_eq!(error, "PLEX_ARTWORK_MISSING");
    }

    #[test]
    fn invalid_transcode_content_type_is_rejected() {
        let oversized = "x".repeat(MAX_PLEX_IMAGE_BYTES + 1);
        let (client, _server) = image_client_with_handler(move |path| {
            if path.starts_with("/photo/:/transcode?") {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "text/html",
                    body: "SECRET TRANSCODE BODY".to_string(),
                    delay: Duration::ZERO,
                    location: None,
                }
            } else {
                MockResponse {
                    status_line: "200 OK",
                    content_type: "image/jpeg",
                    body: oversized.clone(),
                    delay: Duration::ZERO,
                    location: None,
                }
            }
        });

        let error = tauri::async_runtime::block_on(
            client.get_image(&image_ref("/library/metadata/42/thumb/1")),
        )
        .unwrap_err();

        assert_eq!(error, "PLEX_ARTWORK_MISSING");
        assert!(!error.contains("SECRET"));
    }

    #[test]
    fn image_reference_rejects_wrong_server_absolute_url_and_token() {
        let config = manager_config("http://127.0.0.1:9", Some("fixture-machine-id"));
        let client = media_client_for_test(&config);
        for image in [
            PlexImageRef {
                server_id: "another-server".to_string(),
                path: "/library/metadata/42/thumb/1".to_string(),
            },
            image_ref("https://outside.invalid/image.jpg"),
            image_ref("//outside.invalid/image.jpg"),
            image_ref("/library/metadata/42/thumb/1?x-plex-token=SECRET"),
            image_ref("/photo/:/transcode?width=600&height=600&url=%2Flibrary%2Fmetadata%2F42"),
        ] {
            let error = tauri::async_runtime::block_on(client.get_image(&image)).unwrap_err();
            assert_eq!(error, "PLEX_ARTWORK_INVALID");
            assert!(!error.contains("SECRET"));
            assert!(!error.contains("outside.invalid"));
        }
    }

    #[test]
    fn image_http_errors_are_sanitized() {
        for (status, code) in [("401 Unauthorized", "PLEX_ARTWORK_DENIED"), ("403 Forbidden", "PLEX_ARTWORK_DENIED"),
            ("404 Not Found", "PLEX_ARTWORK_MISSING"), ("500 Internal Server Error", "PLEX_ARTWORK_UNAVAILABLE"),
            ("503 Service Unavailable", "PLEX_ARTWORK_OFFLINE")] {
            let transcode_requests = Arc::new(AtomicUsize::new(0));
            let observed = transcode_requests.clone();
            let (client, _server) = image_client_with_handler(move |path| {
                if path.starts_with("/photo/:/transcode?") {
                    observed.fetch_add(1, Ordering::SeqCst);
                }
                MockResponse {
                    status_line: status,
                    content_type: "text/plain",
                    body: "SECRET RESPONSE BODY".to_string(),
                    delay: Duration::ZERO,
                    location: None,
                }
            });
            let error = tauri::async_runtime::block_on(
                client.get_image(&image_ref("/library/metadata/42/thumb/1")),
            )
            .unwrap_err();
            assert_eq!(error, code);
            assert_eq!(transcode_requests.load(Ordering::SeqCst), 0);
        }
    }

    #[test]
    fn a_cover_that_the_network_kept_away_says_so_and_nothing_else_does() {
        for (kind, again) in [
            (PlexErrorKind::Timeout, true), (PlexErrorKind::Transport, true), (PlexErrorKind::ConfigurationChanged, true),
            (PlexErrorKind::Unauthorized, false), (PlexErrorKind::NotFound, false), (PlexErrorKind::IdentityMismatch, false),
            (PlexErrorKind::SourceDisabled, false), (PlexErrorKind::ServerNotFound, false), (PlexErrorKind::ServerError(500), false),
        ] {
            let error = PlexError { operation: "carregar a imagem", kind };
            assert_eq!(error.artwork_code() == "PLEX_ARTWORK_OFFLINE", again, "{error:?}");
        }
        // The lists still answer in words; the screens know a connection failure by these texts.
        for kind in [PlexErrorKind::Timeout, PlexErrorKind::Transport] {
            let text = PlexError { operation: "listar as bibliotecas", kind }.public_message();
            assert!(did_not_answer(&text), "{text}");
        }
        assert!(!did_not_answer(&PlexError { operation: "listar as bibliotecas", kind: PlexErrorKind::Unauthorized }.public_message()));
    }

    #[test]
    fn image_type_and_size_are_limited() {
        let (client, _server) = image_client("200 OK", "text/html", "not an image".to_string());
        let error = tauri::async_runtime::block_on(
            client.get_image(&image_ref("/library/metadata/42/thumb/1")),
        )
        .unwrap_err();
        assert_eq!(error, "PLEX_ARTWORK_MISSING");
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlexSearchResults {
    pub artists: Vec<PlexArtistResult>,
    pub albums: Vec<PlexAlbum>,
    pub tracks: Vec<PlexTrack>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlexLibrary {
    pub key: String,
    pub title: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlexAlbum {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_id: Option<String>,
    pub rating_key: String,
    pub title: String,
    pub artist: String,
    pub artist_rating_key: Option<String>,
    pub year: Option<u32>,
    #[serde(default)]
    pub genres: Vec<String>,
    pub thumb: Option<PlexImageRef>,
}

const ALBUM_PAGE_SIZE: usize = 200;
const MAX_ALBUM_PAGES: usize = 1_000;
const ALBUM_CATALOG_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AlbumCatalogCompleteness {
    Complete,
    Partial,
    Unknown,
}

#[derive(Debug, Serialize)]
pub struct PlexAlbumCatalog {
    pub server_id: String,
    pub library_id: String,
    pub completeness: AlbumCatalogCompleteness,
    pub total: usize,
    pub albums: Vec<PlexAlbum>,
}

#[derive(Debug, Serialize)]
pub struct PlexAlbumPage {
    pub total: usize,
    pub albums: Vec<PlexAlbum>,
}

// Incomplete inventories are errors, never consumable album lists.
#[derive(Debug, Serialize)]
pub struct PlexAlbumCatalogError {
    pub completeness: AlbumCatalogCompleteness,
    pub received: usize,
    pub message: String,
}

impl PlexAlbumCatalogError {
    fn new(received: usize, message: String) -> Self {
        Self {
            completeness: if received == 0 {
                AlbumCatalogCompleteness::Unknown
            } else {
                AlbumCatalogCompleteness::Partial
            },
            received,
            message,
        }
    }
}

#[derive(Default)]
struct AlbumCatalogPages {
    albums: Vec<PlexAlbum>,
    ids: HashSet<String>,
    total: Option<usize>,
    /// The library changed between two pages: another total, or an album seen already.
    changed: bool,
}

impl AlbumCatalogPages {
    fn accept(
        &mut self,
        json: &serde_json::Value,
        connection: &ResolvedPlexConnection,
    ) -> Result<bool, String> {
        let invalid =
            || PlexError::invalid_response("validar a paginação dos álbuns").public_message();
        let container =
            media_container(json, "consultar os álbuns").map_err(|e| e.public_message())?;
        let number = |key: &str| -> Result<Option<usize>, String> {
            container
                .get(key)
                .map(|value| {
                    value
                        .as_u64()
                        .and_then(|v| usize::try_from(v).ok())
                        .ok_or_else(&invalid)
                })
                .transpose()
        };
        let offset = number("offset")?.ok_or_else(|| {
            "Completude Plex desconhecida: resposta sem offset de paginação.".to_string()
        })?;
        let size = number("size")?.ok_or_else(|| {
            "Completude Plex desconhecida: resposta sem size de paginação.".to_string()
        })?;
        let reported_total = number("totalSize")?;
        if offset != self.albums.len() || size > ALBUM_PAGE_SIZE {
            return Err(invalid());
        }
        if self
            .total
            .zip(reported_total)
            .is_some_and(|(old, new)| old != new)
        {
            self.changed = true;
            return Err(invalid());
        }
        let total = reported_total.or(self.total);
        if total.is_some_and(|total| total > MAX_ALBUM_PAGES * ALBUM_PAGE_SIZE) {
            return Err(invalid());
        }
        let end = offset.checked_add(size).ok_or_else(&invalid)?;
        if total.is_some_and(|total| end > total || (size == 0 && end != total)) {
            self.changed = offset > 0;
            return Err(invalid());
        }
        let metadata = match container.get("Metadata") {
            Some(value) => value.as_array().ok_or_else(&invalid)?.as_slice(),
            None if size == 0 => &[],
            None => return Err(invalid()),
        };
        if metadata.len() != size {
            return Err(invalid());
        }
        let mut page_ids = HashSet::new();
        let mut page = Vec::with_capacity(size);
        for item in metadata {
            let id = item["ratingKey"]
                .as_str()
                .filter(|id| navigation_rating_key(id))
                .ok_or_else(&invalid)?;
            if self.ids.contains(id) {
                self.changed = true;
                return Err(invalid());
            }
            if !page_ids.insert(id.to_string()) {
                return Err(invalid());
            }
            page.push(PlexAlbum {
                added_at: item["addedAt"].as_u64().filter(|v| *v > 0 && *v <= 253_402_300_799),
                server_id: Some(connection.server_id.clone()),
                library_id: source_info::source_library(item),
                rating_key: id.to_string(),
                title: item["title"].as_str().unwrap_or("Desconhecido").to_string(),
                artist: item["parentTitle"]
                    .as_str()
                    .unwrap_or("Vários Artistas")
                    .to_string(),
                artist_rating_key: item["parentRatingKey"].as_str().map(str::to_string),
                year: item["year"]
                    .as_u64()
                    .and_then(|year| u32::try_from(year).ok()),
                genres: plex_album_genres(item, connection),
                thumb: item["thumb"]
                    .as_str()
                    .and_then(|path| PlexImageRef::from_connection(connection, path)),
            });
        }
        self.total = total;
        self.ids.extend(page_ids);
        self.albums.extend(page);
        // A short page alone proves nothing. Without totalSize, require an explicit
        // empty page at the requested offset after traversing all preceding pages.
        Ok(total == Some(end) || size == 0)
    }
}

// Both the real client and fixture transport run this exact sequence.
async fn read_album_catalog<F, Fut, S>(
    section_key: &str,
    sort_by: &str,
    initial: PlexConnectionSnapshot,
    mut request: F,
    snapshot: S,
) -> Result<PlexAlbumCatalog, PlexAlbumCatalogError>
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<
        Output = Result<(serde_json::Value, ResolvedPlexConnection), PlexError>,
    >,
    S: Fn() -> Result<PlexConnectionSnapshot, PlexError>,
{
    let mut pages = AlbumCatalogPages::default();
    let fail = |received, message| PlexAlbumCatalogError::new(received, message);
    if !navigation_rating_key(section_key) {
        return Err(fail(
            0,
            PlexError::invalid_response("consultar a biblioteca").public_message(),
        ));
    }
    let mut started = Instant::now();
    let mut restarted = false;
    let mut server_id: Option<String> = None;
    let sort = match sort_by {
        "title" => "titleSort:asc",
        "year" => "originallyAvailableAt:desc",
        _ => "addedAt:desc",
    };
    let mut requests = 0;
    while requests < MAX_ALBUM_PAGES * if restarted { 2 } else { 1 } {
        requests += 1;
        let current = snapshot().map_err(|e| fail(pages.albums.len(), e.public_message()))?;
        if current.generation != initial.generation {
            return Err(fail(
                pages.albums.len(),
                PlexError {
                    operation: "consultar os álbuns",
                    kind: PlexErrorKind::ConfigurationChanged,
                }
                .public_message(),
            ));
        }
        if started.elapsed() >= ALBUM_CATALOG_TIMEOUT {
            break;
        }
        let path = format!("/library/sections/{section_key}/all?type=9&sort={sort}&X-Plex-Container-Start={}&X-Plex-Container-Size={ALBUM_PAGE_SIZE}", pages.albums.len());
        let (json, connection): (serde_json::Value, _) = request(path)
            .await
            .map_err(|e| fail(pages.albums.len(), e.public_message()))?;
        let current = snapshot().map_err(|e| fail(pages.albums.len(), e.public_message()))?;
        if connection.generation != initial.generation
            || current.generation != initial.generation
            || server_id
                .as_ref()
                .is_some_and(|id| id != &connection.server_id)
            || initial
                .identity
                .as_ref()
                .is_some_and(|id| id.machine_identifier != connection.server_id)
        {
            return Err(fail(
                pages.albums.len(),
                PlexError {
                    operation: "consultar os álbuns",
                    kind: PlexErrorKind::ConfigurationChanged,
                }
                .public_message(),
            ));
        }
        if started.elapsed() >= ALBUM_CATALOG_TIMEOUT {
            break;
        }
        server_id = Some(connection.server_id.clone());
        let complete = match pages.accept(&json, &connection) {
            Ok(complete) => complete,
            // Read the whole library again, once: what is on screen meanwhile stays.
            Err(_) if pages.changed && !restarted => {
                restarted = true;
                pages = AlbumCatalogPages::default();
                started = Instant::now();
                continue;
            }
            Err(message) => return Err(fail(pages.albums.len(), message)),
        };
        if complete {
            for album in &mut pages.albums { album.library_id = Some(section_key.to_string()); }
            return Ok(PlexAlbumCatalog {
                server_id: connection.server_id,
                library_id: section_key.to_string(),
                completeness: AlbumCatalogCompleteness::Complete,
                total: pages.albums.len(),
                albums: pages.albums,
            });
        }
    }
    Err(fail(
        pages.albums.len(),
        "Catálogo Plex incompleto: limite de páginas ou tempo atingido.".to_string(),
    ))
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlexCollection {
    pub server_id: String,
    pub rating_key: String,
    pub title: String,
    pub child_count: u32,
    pub thumb: Option<PlexImageRef>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct PlexTrack {
    pub rating_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_rating_key: Option<String>,
    pub title: String,
    pub album_title: Option<String>,
    pub artist: Option<String>,
    pub thumb: Option<PlexImageRef>,
    pub track_index: u32,
    pub duration_ms: u64,
    pub media_locator: MediaLocator,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_info: Option<PlexFileInfo>,
}

/// Navigation only: artwork is a safe server-relative reference, never a playback URL or file path.
#[derive(Debug, Serialize, Clone)]
pub struct PlexTrackNavigation {
    pub album: PlexAlbum,
    pub artist_rating_key: String,
    pub artist_name: String,
}

fn plex_album_genres(item: &serde_json::Value, connection: &ResolvedPlexConnection) -> Vec<String> {
    let mut genres = Vec::new();
    if let Some(entries) = item["Genre"].as_array() {
        for entry in entries {
            if let Some(value) = entry["tag"].as_str() {
                if connection.token.is_empty() || !value.contains(&connection.token) {
                    crate::catalog_genres::add_genre(&mut genres, value);
                }
            }
        }
    }
    genres
}

fn parse_plex_album_page(
    json: &serde_json::Value,
    connection: &ResolvedPlexConnection,
    section_key: &str,
    offset: usize,
    page_size: usize,
) -> Result<PlexAlbumPage, String> {
    let invalid = || PlexError::invalid_response("validar a página de álbuns").public_message();
    if !navigation_rating_key(section_key) || page_size != 36 || offset > 200_000 { return Err(invalid()); }
    let container = media_container(json, "consultar uma página de álbuns").map_err(|error| error.public_message())?;
    let number = |key: &str| container.get(key).and_then(serde_json::Value::as_u64).and_then(|value| usize::try_from(value).ok());
    let response_size = number("size").filter(|size| *size <= page_size).ok_or_else(&invalid)?;
    if number("offset") != Some(offset) { return Err(invalid()); }
    let metadata: &[serde_json::Value] = match container.get("Metadata") {
        Some(value) => value.as_array().ok_or_else(&invalid)?.as_slice(),
        None if response_size == 0 => &[],
        None => return Err(invalid()),
    };
    if metadata.len() != response_size { return Err(invalid()); }
    let mut page_ids = HashSet::new();
    let albums = metadata.iter().map(|item| {
        let rating_key = item["ratingKey"].as_str().filter(|id| navigation_rating_key(id)).ok_or_else(&invalid)?;
        if !page_ids.insert(rating_key.to_owned()) { return Err(invalid()); }
        Ok(PlexAlbum {
            added_at: item["addedAt"].as_u64().filter(|value| *value > 0 && *value <= 253_402_300_799),
            server_id: Some(connection.server_id.clone()),
            library_id: Some(section_key.to_owned()),
            rating_key: rating_key.to_owned(),
            title: item["title"].as_str().unwrap_or("Desconhecido").to_owned(),
            artist: item["parentTitle"].as_str().unwrap_or("Vários Artistas").to_owned(),
            artist_rating_key: item["parentRatingKey"].as_str().map(str::to_owned),
            year: item["year"].as_u64().and_then(|year| u32::try_from(year).ok()),
            genres: plex_album_genres(item, connection),
            thumb: item["thumb"].as_str().and_then(|path| PlexImageRef::from_connection(connection, path)),
        })
    }).collect::<Result<Vec<_>, String>>()?;
    let end = offset.checked_add(albums.len()).ok_or_else(invalid)?;
    let reported_total = number("totalSize");
    if reported_total.is_some_and(|total| total > 200_000 || total < end) { return Err(invalid()); }
    let total = reported_total.unwrap_or_else(|| end.saturating_add(if albums.len() == page_size { page_size } else { 0 }));
    Ok(PlexAlbumPage { total, albums })
}

fn remote_plex_page<'a>(json: &'a serde_json::Value, field: &str, offset: usize, limit: usize)
    -> Result<(&'a [serde_json::Value],usize), String> {
    let container = json.get("MediaContainer").filter(|c| c.is_object()).ok_or("REMOTE_UNAVAILABLE")?;
    if !container.get("offset").map_or(offset==0, |n|n.as_u64()==Some(offset as u64)) {return Err("REMOTE_CHANGED".into());}
    let size = container["size"].as_u64().filter(|v| *v <= limit as u64).ok_or("REMOTE_UNAVAILABLE")? as usize;
    let records = match container.get(field) {
        Some(value) => value.as_array().map(Vec::as_slice).ok_or("REMOTE_UNAVAILABLE")?,
        None if size==0 => &[],
        None => return Err("REMOTE_UNAVAILABLE".into()),
    };
    let end=offset+size;
    let total = match container.get("totalSize") {
        Some(n) => n.as_u64().filter(|n| *n>=end as u64 && *n<=100_000).ok_or("REMOTE_UNAVAILABLE")? as usize,
        None => (end+usize::from(size==limit)).min(100_000),
    };
    if records.len()!=size || (size==0 && total>offset) || end>total {return Err("REMOTE_UNAVAILABLE".into());}
    Ok((records,total))
}

fn parse_remote_categories(json: &serde_json::Value, section: &str, artists: bool, offset: usize, limit: usize, tokens: &[&str])
    -> Result<(Vec<(String,String,Option<u32>)>,usize),String> {
    let (records,total) = remote_plex_page(json,if artists {"Metadata"} else {"Directory"},offset,limit)?;
    let items=records.iter().map(|row| {
        if row.get("librarySectionID").is_some() && source_info::source_library(row).as_deref()!=Some(section)
            || artists && row["type"].as_str()!=Some("artist") {return Err("REMOTE_CHANGED".into());}
        let id=discover::text(row,if artists {"ratingKey"} else {"key"},tokens).filter(|id|navigation_rating_key(id)).ok_or("REMOTE_UNAVAILABLE")?;
        let name=discover::text(row,"title",tokens).filter(|name|name.len()<=192 && !name.contains("://")).ok_or("REMOTE_UNAVAILABLE")?;
        Ok((id,name,row["childCount"].as_u64().and_then(|n|u32::try_from(n).ok())))
    }).collect::<Result<Vec<_>,String>>()?;
    Ok((items,total))
}

// Only the fixed set the Remote maps from its sort modes ever reaches the Plex query string.
fn plex_remote_sort_allowed(sort: &str) -> bool {
    matches!(sort, "titleSort:asc" | "titleSort:desc" | "artist.titleSort:asc" | "artist.titleSort:desc"
        | "originallyAvailableAt:asc" | "originallyAvailableAt:desc" | "addedAt:desc")
}

fn parse_remote_children_total(json: &serde_json::Value) -> Option<u32> {
    let container = json.get("MediaContainer").filter(|c| c.is_object())?;
    container.get("totalSize").or_else(|| container.get("size"))?
        .as_u64().filter(|n| *n <= 100_000).and_then(|n| u32::try_from(n).ok())
}

fn parse_remote_filtered_albums(json: &serde_json::Value, connection: &ResolvedPlexConnection, section: &str, artist: Option<&str>, offset:usize, limit:usize, tokens:&[&str])
    -> Result<PlexAlbumPage,String> {
    let (records,total) = remote_plex_page(json,"Metadata",offset,limit)?;
    let mut seen=HashSet::new();
    let albums=records.iter().map(|row|{
        if row["type"].as_str()!=Some("album") || row.get("librarySectionID").is_some() && source_info::source_library(row).as_deref()!=Some(section)
            || artist.is_some_and(|id|row["parentRatingKey"].as_str()!=Some(id)) {return Err("REMOTE_CHANGED".into());}
        let id=discover::text(row,"ratingKey",tokens).filter(|id|navigation_rating_key(id)).ok_or("REMOTE_UNAVAILABLE")?;
        if !seen.insert(id.clone()) {return Err("REMOTE_CHANGED".into());}
        let title=discover::text(row,"title",tokens).ok_or("REMOTE_UNAVAILABLE")?;
        let parent=match row.get("parentTitle") {None=>String::new(),Some(_)=>discover::text(row,"parentTitle",tokens).ok_or("REMOTE_UNAVAILABLE")?};
        let genres=plex_album_genres(row,connection);
        if genres.iter().any(|genre|discover::text(&serde_json::json!({"genre":genre}),"genre",tokens).is_none()) {return Err("REMOTE_UNAVAILABLE".into());}
        Ok(PlexAlbum {
            rating_key:id,title,artist:parent,artist_rating_key:discover::text(row,"parentRatingKey",tokens).filter(|id|navigation_rating_key(id)),
            thumb:discover::text(row,"thumb",tokens).and_then(|path|PlexImageRef::from_connection(connection,&path)),
            genres,year:row["year"].as_u64().and_then(|n|u32::try_from(n).ok()),
            added_at:row["addedAt"].as_u64().filter(|n|*n>0 && *n<=253_402_300_799),
            library_id:Some(section.to_owned()),server_id:Some(connection.server_id.clone()),
        })
    }).collect::<Result<Vec<_>,String>>()?;
    Ok(PlexAlbumPage{total,albums})
}

fn validate_remote_artist_parent(json: &serde_json::Value, section: &str, artist: &str) -> Result<(), String> {
    let parent = json["MediaContainer"]["Metadata"].as_array()
        .filter(|items| items.len() == 1)
        .and_then(|items| items.first())
        .ok_or("REMOTE_UNAVAILABLE")?;
    if parent["ratingKey"].as_str() != Some(artist)
        || parent["type"].as_str() != Some("artist")
        || source_info::source_library(parent).as_deref() != Some(section)
    {
        return Err("REMOTE_CHANGED".into());
    }
    Ok(())
}

fn navigation_rating_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
}

fn parse_exact_remote_album(
    json: &serde_json::Value,
    connection: &ResolvedPlexConnection,
    requested_rating_key: &str,
) -> Result<PlexAlbum, String> {
    let invalid = || PlexError::invalid_response("validar o álbum favoritado").public_message();
    if !navigation_rating_key(requested_rating_key) {
        return Err(invalid());
    }
    let container = media_container(json, "consultar o álbum favoritado")
        .map_err(|error| error.public_message())?;
    if container.get("machineIdentifier").is_some_and(|id| id.as_str() != Some(&connection.server_id)) {
        return Err(invalid());
    }
    let metadata = container.get("Metadata").and_then(serde_json::Value::as_array)
        .filter(|items| items.len() == 1).ok_or_else(invalid)?;
    let item = &metadata[0];
    if item["type"].as_str() != Some("album")
        || item["ratingKey"].as_str() != Some(requested_rating_key)
    {
        return Err(invalid());
    }
    let library_id = source_info::source_library(item).or_else(|| {
        let value = container.get("librarySectionID")?;
        let id = value.as_str().map(str::to_owned)
            .or_else(|| value.as_u64().map(|number| number.to_string()))?;
        navigation_rating_key(&id).then_some(id)
    }).ok_or_else(invalid)?;
    let secrets = [connection.token.as_str()];
    let title = discover::text(item, "title", &secrets).ok_or_else(invalid)?;
    let artist = match item.get("parentTitle") {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(_) => discover::text(item, "parentTitle", &secrets).unwrap_or_default(),
    };
    let artist_rating_key = ( !artist.is_empty() )
        .then(|| discover::text(item, "parentRatingKey", &secrets))
        .flatten()
        .filter(|key| navigation_rating_key(key));
    let thumb = discover::text(item, "thumb", &secrets)
        .and_then(|path| PlexImageRef::from_connection(connection, &path));
    Ok(PlexAlbum {
        added_at: item["addedAt"].as_u64().filter(|value| *value > 0 && *value <= 253_402_300_799),
        server_id: Some(connection.server_id.clone()),
        library_id: Some(library_id),
        rating_key: requested_rating_key.to_owned(),
        title,
        artist,
        artist_rating_key,
        year: item["year"].as_u64().and_then(|year| u32::try_from(year).ok()),
        genres: plex_album_genres(item, connection),
        thumb,
    })
}

fn navigation_text(value: &serde_json::Value) -> Result<String, String> {
    value
        .as_str()
        .filter(|text| {
            !text.trim().is_empty()
                && text.len() <= 4096
                && !text.chars().any(char::is_control)
                && !contains_plex_token(text)
                && !text.contains("://")
        })
        .map(str::to_string)
        .ok_or_else(|| "PLAYER_NAVIGATION_UNAVAILABLE".to_string())
}

fn parse_track_navigation(
    json: &serde_json::Value,
    rating_key: &str,
    part_key: &str,
    connection: &ResolvedPlexConnection,
) -> Result<PlexTrackNavigation, String> {
    let invalid = || "PLAYER_NAVIGATION_UNAVAILABLE".to_string();
    let metadata = json["MediaContainer"]["Metadata"]
        .as_array()
        .ok_or_else(invalid)?;
    if metadata.len() != 1 {
        return Err(invalid());
    }
    let track = &metadata[0];
    if track["type"].as_str() != Some("track") || track["ratingKey"].as_str() != Some(rating_key) {
        return Err(invalid());
    }
    let mut matches = 0;
    for media in track["Media"].as_array().ok_or_else(invalid)? {
        for part in media["Part"].as_array().ok_or_else(invalid)? {
            if part["key"].as_str() == Some(part_key) {
                matches += 1;
            }
        }
    }
    if matches != 1 {
        return Err(invalid());
    }
    let album_key = track["parentRatingKey"]
        .as_str()
        .filter(|key| navigation_rating_key(key))
        .ok_or_else(invalid)?;
    let artist_key = track["grandparentRatingKey"]
        .as_str()
        .filter(|key| navigation_rating_key(key))
        .ok_or_else(invalid)?;
    if album_key == rating_key || artist_key == rating_key || album_key == artist_key {
        return Err(invalid());
    }
    let artist_name = navigation_text(&track["grandparentTitle"])?;
    Ok(PlexTrackNavigation {
        album: PlexAlbum {
            added_at: None,
            server_id: Some(connection.server_id.clone()),
            library_id: source_info::source_library(track),
            rating_key: album_key.to_string(),
            title: navigation_text(&track["parentTitle"])?,
            artist: artist_name.clone(),
            artist_rating_key: Some(artist_key.to_string()),
            year: None,
            genres: Vec::new(),
            thumb: navigation_album_thumb(track, album_key, connection),
        },
        artist_rating_key: artist_key.to_string(),
        artist_name,
    })
}

fn navigation_album_thumb(
    track: &serde_json::Value,
    album_key: &str,
    connection: &ResolvedPlexConnection,
) -> Option<PlexImageRef> {
    let prefix = format!("/library/metadata/{album_key}/thumb");
    ["parentThumb", "thumb"].into_iter().find_map(|field| {
        let path = track[field].as_str()?;
        // Only an album thumbnail endpoint proves that a fallback belongs to this album.
        // Exclude filesystem paths, query credentials and encoded/traversal suffixes.
        let suffix = path.strip_prefix(&prefix)?;
        if !suffix.is_empty()
            && !suffix.strip_prefix('/').is_some_and(|timestamp| {
                !timestamp.is_empty() && timestamp.bytes().all(|byte| byte.is_ascii_digit())
            })
        {
            return None;
        }
        if !connection.token.is_empty() && path.contains(&connection.token) {
            return None;
        }
        PlexImageRef::from_connection(connection, path)
    })
}

// Read one exact artist, never an album thumbnail or a nominal search match.
async fn read_artist_portrait<F, Fut, S>(
    server_id: &str,
    rating_key: &str,
    request: F,
    snapshot: S,
) -> Result<Option<PlexImageRef>, String>
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<
        Output = Result<(serde_json::Value, ResolvedPlexConnection), PlexError>,
    >,
    S: Fn() -> Result<PlexConnectionSnapshot, PlexError>,
{
    let operation = "resolver o retrato do artista";
    let invalid = || PlexError::invalid_response(operation).public_message();
    if validate_plex_server_id(server_id).is_err() || !navigation_rating_key(rating_key) {
        return Err(invalid());
    }
    let initial = snapshot().map_err(|error| error.public_message())?;
    if initial
        .identity
        .as_ref()
        .map(|identity| identity.machine_identifier.as_str())
        != Some(server_id)
    {
        return Err(invalid());
    }
    let (json, connection) = request(format!(
        "/library/metadata/{}",
        urlencoding::encode(rating_key)
    ))
    .await
    .map_err(|error| error.public_message())?;
    let current = snapshot().map_err(|error| error.public_message())?;
    if initial.generation != current.generation
        || initial.generation != connection.generation
        || connection.server_id != server_id
        || current
            .identity
            .as_ref()
            .map(|identity| identity.machine_identifier.as_str())
            != Some(server_id)
    {
        return Err(PlexError {
            operation,
            kind: PlexErrorKind::ConfigurationChanged,
        }
        .public_message());
    }
    let container = media_container(&json, operation).map_err(|error| error.public_message())?;
    if container
        .get("machineIdentifier")
        .is_some_and(|id| id.as_str() != Some(server_id))
    {
        return Err(invalid());
    }
    let items = container
        .get("Metadata")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(&invalid)?;
    if items.len() != 1
        || items[0]["type"].as_str() != Some("artist")
        || items[0]["ratingKey"].as_str() != Some(rating_key)
    {
        return Err(invalid());
    }
    let path = match items[0].get("thumb") {
        None | Some(serde_json::Value::Null) => return Ok(None),
        Some(value) => value.as_str().ok_or_else(&invalid)?,
    };
    if path.is_empty() {
        return Ok(None);
    }
    let prefix = format!("/library/metadata/{rating_key}/thumb");
    let suffix = path
        .split('?')
        .next()
        .and_then(|path| path.strip_prefix(&prefix))
        .ok_or_else(&invalid)?;
    if !suffix.is_empty()
        && !suffix.strip_prefix('/').is_some_and(|value| {
            !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err(invalid());
    }
    let decoded_path = urlencoding::decode(path).map_err(|_| invalid())?;
    for token in [
        connection.token.as_str(),
        initial.account_token.as_str(),
        current.account_token.as_str(),
        current.resolved_token.as_deref().unwrap_or(""),
    ] {
        if !token.is_empty() && (path.contains(token) || decoded_path.contains(token)) {
            return Err(invalid());
        }
    }
    PlexImageRef::from_connection(&connection, path)
        .map(Some)
        .ok_or_else(invalid)
}

#[derive(Clone)]
pub struct PlexClient {
    connection_manager: Arc<PlexConnectionManager>,
    playback_mode: String,
    path_mappings: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlexMediaAvailability {
    Available,
    Missing,
    Unavailable(String),
}

impl PlexClient {
    #[cfg(test)]
    pub(crate) fn playback_client_for_test(config: &AppConfig) -> Self {
        // Keep rediscovery local even when a delayed mock probe fails.
        tests::media_client_for_test(config)
    }

    pub(crate) fn remote_collection_session(&self, server: &str) -> Option<u64> {
        let session = self.connection_manager.snapshot().ok()?;
        (crate::music_sources::plex()
            && session.identity.as_ref()?.machine_identifier == server).then_some(session.generation)
    }

    pub fn navigation_server_is_selected(&self, server_id: &str) -> bool {
        self.connection_manager
            .snapshot()
            .ok()
            .and_then(|snapshot| snapshot.identity)
            .is_some_and(|identity| identity.machine_identifier == server_id)
    }

    /// Keep provider-private tokens native, including tokens embedded in
    /// ordinary title/artist/genre strings by an unexpected upstream record.
    pub(crate) fn validate_remote_metadata(&self, server: &str, value: impl Serialize) -> Result<(),String> {
        let snapshot=self.connection_manager.snapshot().map_err(|_| "REMOTE_UNAVAILABLE")?;
        if snapshot.identity.as_ref().map(|i|i.machine_identifier.as_str())!=Some(server) {return Err("REMOTE_CHANGED".into());}
        let payload=serde_json::to_value(value).map_err(|_| "REMOTE_UNAVAILABLE")?;
        let secrets=[snapshot.account_token.as_str(),snapshot.resolved_token.as_deref().unwrap_or("")];
        crate::remote::validate_provider_text(&payload,&secrets)
    }

    pub fn selected_server_id(&self) -> Option<String> {
        self.connection_manager.snapshot().ok()
            .and_then(|snapshot| snapshot.identity.map(|identity| identity.machine_identifier))
    }

    /// Tells one server and account from another, for what is kept in memory. Not a secret.
    pub fn owner_mark(&self) -> Option<String> {
        let snapshot = self.connection_manager.snapshot().ok()?;
        let server = snapshot.identity?.machine_identifier;
        Some(crate::remote::digest(format!("plex-owner-v1:{server}:{}", snapshot.account_token).as_bytes()))
    }

    pub async fn resolve_track_navigation(
        &self,
        locator: &MediaLocator,
    ) -> Result<PlexTrackNavigation, String> {
        let invalid = || "PLAYER_NAVIGATION_UNAVAILABLE".to_string();
        let MediaLocator::Plex {
            server_id,
            part_key,
            rating_key: Some(rating_key),
            ..
        } = locator
        else {
            return Err(invalid());
        };
        if validate_plex_server_id(server_id).is_err()
            || !is_valid_plex_path(part_key)
            || part_key.len() > 4096
            || part_key.contains(['?', '#'])
            || contains_plex_token(part_key)
            || !navigation_rating_key(rating_key)
        {
            return Err(invalid());
        }
        let snapshot = self.connection_manager.snapshot().map_err(|_| invalid())?;
        if snapshot
            .identity
            .as_ref()
            .map(|identity| identity.machine_identifier.as_str())
            != Some(server_id.as_str())
        {
            return Err(invalid());
        }
        let path = format!("/library/metadata/{}", urlencoding::encode(rating_key));
        let (json, connection): (serde_json::Value, _) = self
            .connection_manager
            .request_json(&path, "resolver a navegação da faixa")
            .await
            .map_err(|_| invalid())?;
        // Both the resolved route and the current selection must still belong to this server.
        let current = self.connection_manager.snapshot().map_err(|_| invalid())?;
        if connection.server_id != *server_id
            || current.generation != connection.generation
            || current
                .identity
                .as_ref()
                .map(|identity| identity.machine_identifier.as_str())
                != Some(server_id.as_str())
        {
            return Err(invalid());
        }
        if let Some(identity) = json["MediaContainer"].get("machineIdentifier") {
            if identity.as_str() != Some(server_id.as_str()) {
                return Err(invalid());
            }
        }
        let mut result = parse_track_navigation(&json, rating_key, part_key, &connection)?;
        // Do not publish a credential even if a malformed server places it in a display field.
        let fields = [
            result.album.title.as_str(),
            result.album.artist.as_str(),
            result.album.rating_key.as_str(),
            result.artist_rating_key.as_str(),
            part_key.as_str(),
        ];
        for token in [
            connection.token.as_str(),
            current.account_token.as_str(),
            current.resolved_token.as_deref().unwrap_or(""),
        ] {
            if !token.is_empty() && fields.iter().any(|field| field.contains(token)) {
                return Err(invalid());
            }
            if !token.is_empty()
                && result
                    .album
                    .thumb
                    .as_ref()
                    .is_some_and(|image| image.path.contains(token))
            {
                result.album.thumb = None;
            }
        }
        Ok(result)
    }

    pub async fn media_availability(&self, locator: &MediaLocator) -> PlexMediaAvailability {
        self.media_availability_with_artwork(locator).await.0
    }

    pub async fn media_availability_with_artwork(
        &self,
        locator: &MediaLocator,
    ) -> (PlexMediaAvailability, Option<PlexImageRef>) {
        let mut artwork = None;
        let availability = self.media_availability_inner(locator, &mut artwork, &mut None).await;
        (availability, artwork)
    }

    /// The same question for a selection, telling a server that is away or wants a new
    /// sign-in (`Err`) from an answer about the track.
    pub(crate) async fn selection_availability(
        &self,
        locator: &MediaLocator,
    ) -> Result<(PlexMediaAvailability, Option<PlexImageRef>), String> {
        let (mut artwork, mut failure) = (None, None);
        let availability = self.media_availability_inner(locator, &mut artwork, &mut failure).await;
        match failure {
            Some(PlexErrorKind::Timeout | PlexErrorKind::Transport | PlexErrorKind::ServerError(_)
                | PlexErrorKind::ServerNotFound | PlexErrorKind::ServerSelectionRequired
                | PlexErrorKind::InvalidResponse) =>
                Err(crate::server_lookup::PLEX_NO_ANSWER.into()),
            Some(PlexErrorKind::Unauthorized) => Err(crate::server_lookup::PLEX_SIGN_IN.into()),
            _ => Ok((availability, artwork)),
        }
    }

    async fn media_availability_inner(
        &self,
        locator: &MediaLocator,
        artwork: &mut Option<PlexImageRef>,
        failure: &mut Option<PlexErrorKind>,
    ) -> PlexMediaAvailability {
        let MediaLocator::Plex {
            server_id,
            part_key,
            rating_key,
            ..
        } = locator
        else {
            return PlexMediaAvailability::Unavailable(
                "A referência informada não é uma faixa Plex.".to_string(),
            );
        };
        if !is_valid_plex_path(part_key) || contains_plex_token(part_key) {
            return PlexMediaAvailability::Unavailable(
                "A referência Plex é inválida ou contém credencial.".to_string(),
            );
        }
        let Some(rating_key) = rating_key.as_deref() else {
            return PlexMediaAvailability::Unavailable(
                "A referência Plex legada não possui identidade de metadata para validação segura."
                    .to_string(),
            );
        };
        if rating_key.trim().is_empty()
            || rating_key.contains(['\0', '\r', '\n', '/', '?', '#'])
        {
            return PlexMediaAvailability::Unavailable(
                "A identidade de metadata Plex é inválida.".to_string(),
            );
        }
        let snapshot = match self.connection_manager.snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => return PlexMediaAvailability::Unavailable(error.public_message()),
        };
        let Some(selected_server_id) = snapshot
            .identity
            .as_ref()
            .map(|identity| identity.machine_identifier.as_str())
        else {
            return PlexMediaAvailability::Unavailable(
                "Não foi possível identificar o servidor Plex selecionado.".to_string(),
            );
        };
        if selected_server_id != server_id {
            return PlexMediaAvailability::Unavailable(
                "A referência pertence a outro servidor Plex.".to_string(),
            );
        }

        let operation = "validar a disponibilidade da faixa";
        let path = format!(
            "/library/metadata/{}?checkFileAvailability=1",
            urlencoding::encode(rating_key)
        );
        let (json, connection): (serde_json::Value, _) =
            match self.connection_manager.request_json(&path, operation).await {
                Ok(result) => result,
                Err(error)
                    if error.kind == PlexErrorKind::NotFound && error.operation == operation =>
                {
                    return PlexMediaAvailability::Missing;
                }
                Err(error) => {
                    let message = error.public_message();
                    // A strange answer about one track is that track's problem; a strange answer
                    // while finding the server means that something else holds its address.
                    if !(error.kind == PlexErrorKind::InvalidResponse && error.operation == operation) {
                        *failure = Some(error.kind);
                    }
                    return PlexMediaAvailability::Unavailable(message);
                }
            };
        if connection.server_id != *server_id {
            return PlexMediaAvailability::Unavailable(
                "A rota Plex respondeu como outro servidor e foi rejeitada.".to_string(),
            );
        }
        let container = match media_container(&json, operation) {
            Ok(container) => container,
            Err(error) => return PlexMediaAvailability::Unavailable(error.public_message()),
        };
        let Some(metadata) = container
            .get("Metadata")
            .and_then(serde_json::Value::as_array)
        else {
            return PlexMediaAvailability::Unavailable(
                PlexError::invalid_response(operation).public_message(),
            );
        };
        let Some(track) = metadata.iter().find(|item| {
            item.get("ratingKey").and_then(serde_json::Value::as_str) == Some(rating_key)
        }) else {
            return if metadata.is_empty()
                && container
                    .get("size")
                    .and_then(|size| size.as_u64().or_else(|| size.as_str()?.parse().ok()))
                    == Some(0)
            {
                PlexMediaAvailability::Missing
            } else {
                PlexMediaAvailability::Unavailable(
                    "O Plex retornou metadata inesperada para a faixa consultada.".to_string(),
                )
            };
        };
        *artwork = track["thumb"]
            .as_str()
            .or_else(|| track["parentThumb"].as_str())
            .and_then(|path| PlexImageRef::from_connection(&connection, path));
        let Some(media_items) = track
            .get("Media")
            .and_then(serde_json::Value::as_array)
        else {
            return PlexMediaAvailability::Unavailable(
                "O Plex retornou metadata sem a lista de mídias da faixa.".to_string(),
            );
        };
        let mut parts = Vec::new();
        for media in media_items {
            let Some(media_parts) = media.get("Part").and_then(serde_json::Value::as_array) else {
                return PlexMediaAvailability::Unavailable(
                    "O Plex retornou metadata sem a lista de arquivos da faixa.".to_string(),
                );
            };
            parts.extend(media_parts);
        }
        let matching_part = parts.into_iter().find(|part| {
            part.get("key").and_then(serde_json::Value::as_str) == Some(part_key.as_str())
        });
        let Some(part) = matching_part else {
            return PlexMediaAvailability::Missing;
        };
        match json_boolean(part.get("exists")) {
            Some(true) => PlexMediaAvailability::Available,
            Some(false) => PlexMediaAvailability::Missing,
            None => PlexMediaAvailability::Unavailable(
                "O Plex não confirmou a existência do arquivo da faixa.".to_string(),
            ),
        }
    }

    pub async fn search(&self, query: &str, section_key: Option<&str>) -> Result<PlexSearchResults, String> {
        let mut path = format!("/hubs/search?query={}&limit=12", urlencoding::encode(query));

        if let Some(sec) = section_key {
            path.push_str(&format!("&sectionId={}", sec));
        }

        let operation = "pesquisar a biblioteca";
        let (json, connection): (serde_json::Value, _) = self
            .connection_manager
            .request_json(&path, operation)
            .await
            .map_err(|error| error.public_message())?;
        let container = media_container(&json, operation)
            .map_err(|error| error.public_message())?;

        let mut artists = Vec::new();
        let mut albums = Vec::new();
        let mut tracks = Vec::new();

        if let Some(hubs) = container.get("Hub").and_then(serde_json::Value::as_array) {
            for hub in hubs {
                let hub_type = hub["type"].as_str().unwrap_or("");
                if let Some(meta) = hub["Metadata"].as_array() {
                    for item in meta {
                        match hub_type {
                            "artist" => {
                                let rating_key = item["ratingKey"].as_str().unwrap_or("").to_string();
                                let name = item["title"].as_str().unwrap_or("").to_string();
                                let thumb = item["thumb"]
                                    .as_str()
                                    .and_then(|thumb| PlexImageRef::from_connection(&connection, thumb));
                                artists.push(PlexArtistResult { rating_key, name, thumb });
                            }
                            "album" => {
                                let rating_key = item["ratingKey"].as_str().unwrap_or("").to_string();
                                let title = item["title"].as_str().unwrap_or("Desconhecido").to_string();
                                let artist = item["parentTitle"].as_str().unwrap_or("Vários Artistas").to_string();
                                let artist_rating_key = item["parentRatingKey"].as_str().map(|s| s.to_string());
                                let year = item["year"].as_u64().map(|y| y as u32);
                                let thumb = item["thumb"]
                                    .as_str()
                                    .and_then(|thumb| PlexImageRef::from_connection(&connection, thumb));

                                albums.push(PlexAlbum {
                    added_at: item["addedAt"].as_u64().filter(|v| *v > 0 && *v <= 253_402_300_799),
                    server_id: Some(connection.server_id.clone()),
                    library_id: source_info::source_library(item),
                                    rating_key,
                                    title,
                                    artist,
                                    artist_rating_key,
                                    year,
                                    genres: plex_album_genres(item, &connection),
                                    thumb,
                                });
                            }
                            "track" => {
                                if let Some(t) = self.parse_track_item(&connection, item) {
                                    tracks.push(t);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        Ok(PlexSearchResults { artists, albums, tracks })
    }
    pub fn from_config(cfg: &AppConfig) -> Self {
        let mut path_mappings = HashMap::new();
        if cfg.playback_mode == "local" && !cfg.remote_share_path.is_empty() && !cfg.local_mount_path.is_empty() {
            path_mappings.insert(
                cfg.remote_share_path.clone(),
                cfg.local_mount_path.clone(),
            );
        }
        Self {
            connection_manager: Arc::new(PlexConnectionManager::from_config(cfg)),
            playback_mode: cfg.playback_mode.clone(),
            path_mappings,
        }
    }

    /// As `from_config`, with plex.tv replaced by a closed port.
    #[cfg(test)]
    pub(crate) fn for_test_server(cfg: &AppConfig) -> Self {
        let probe = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(PLEX_PROBE_TIMEOUT).build().unwrap();
        Self {
            connection_manager: Arc::new(PlexConnectionManager::with_clients(cfg, http_client().clone(), probe,
                "http://127.0.0.1:9/api/v2/resources".to_string())),
            playback_mode: "http".to_string(),
            path_mappings: HashMap::new(),
        }
    }

    pub fn update_config(&mut self, cfg: &AppConfig) {
        self.connection_manager.update_config(cfg);
        self.playback_mode = cfg.playback_mode.clone();
        self.path_mappings.clear();
        if self.playback_mode == "local" && !cfg.remote_share_path.is_empty() && !cfg.local_mount_path.is_empty() {
            self.path_mappings.insert(
                cfg.remote_share_path.clone(),
                cfg.local_mount_path.clone(),
            );
        }
    }

    pub(crate) fn initial_stream_references(&self, tracks: &[crate::audio::TrackMetadata]) -> bool {
        self.playback_mode != "local" && self.playback_references_match(tracks)
    }
    pub(crate) fn playback_references_match(&self, tracks: &[crate::audio::TrackMetadata]) -> bool {
        if tracks.is_empty() { return false; }
        let Ok(snapshot) = self.connection_manager.snapshot() else { return false; };
        let Some(identity) = snapshot.identity.as_ref() else { return false; };
        tracks.iter().all(|track| matches!(&track.media_locator,
            Some(MediaLocator::Plex { server_id, part_key, .. })
            if server_id == &identity.machine_identifier && is_valid_plex_path(part_key)))
    }

    /// The address of a saved Plex track, telling a server that is away, or that wants a new
    /// sign-in, apart from every other failure. Used where one server being away must not
    /// take the rest of the queue with it.
    pub(crate) async fn saved_track_address(&self, locator: &MediaLocator) -> Result<String, String> {
        let mut failure = None;
        match tokio::time::timeout(crate::server_lookup::SILENCE_LIMIT, self.media_address(locator, &mut failure)).await {
            Err(_) => Err(crate::server_lookup::PLEX_NO_ANSWER.into()),
            Ok(Ok(uri)) => Ok(uri),
            Ok(Err(error)) => Err(match failure {
                Some(PlexErrorKind::Unauthorized) => crate::server_lookup::PLEX_SIGN_IN.into(),
                Some(PlexErrorKind::Timeout | PlexErrorKind::Transport | PlexErrorKind::ServerError(_)
                    | PlexErrorKind::ServerNotFound | PlexErrorKind::ServerSelectionRequired
                    | PlexErrorKind::IdentityMismatch
                    // Only finding the server sets this here: something else answers at its address.
                    | PlexErrorKind::InvalidResponse) => crate::server_lookup::PLEX_NO_ANSWER.into(),
                _ => error,
            }),
        }
    }

    pub async fn resolve_media_locator(
        &self,
        locator: &MediaLocator,
    ) -> Result<String, String> {
        self.media_address(locator, &mut None).await
    }

    async fn media_address(
        &self,
        locator: &MediaLocator,
        failure: &mut Option<PlexErrorKind>,
    ) -> Result<String, String> {
        crate::music_sources::require_locator(locator)?;
        let MediaLocator::Plex {
            server_id,
            part_key,
            file_path,
            ..
        } = locator
        else {
            return match locator {
                MediaLocator::Local { uri } => Ok(uri.clone()),
                MediaLocator::Upnp { session_id } => crate::upnp_bridge::resolve(session_id),
                MediaLocator::Radio { .. } => Err("RADIO_STATION_EXPIRED".into()),
                MediaLocator::Navidrome { connection_id, song_id, .. } => crate::navidrome::resolve(connection_id, song_id),
                MediaLocator::Jellyfin { connection_id, song_id, .. } => crate::jellyfin::resolve(connection_id, song_id),
                MediaLocator::Plex { .. } => unreachable!(),
            };
        };

        let snapshot = self
            .connection_manager
            .snapshot()
            .map_err(|error| error.public_message())?;
        let mut note = |kind: PlexErrorKind| {
            let message = PlexError { operation: "resolver a faixa", kind: kind.clone() }.public_message();
            *failure = Some(kind);
            message
        };
        let selected_server_id = snapshot
            .identity
            .as_ref()
            .map(|identity| identity.machine_identifier.as_str())
            .ok_or_else(|| note(PlexErrorKind::ServerSelectionRequired))?;
        if selected_server_id != server_id {
            return Err(note(PlexErrorKind::IdentityMismatch));
        }

        if self.playback_mode == "local" {
            if let Some(file_path) = file_path {
                for (remote, mount) in &self.path_mappings {
                    if file_path.starts_with(remote) {
                        return Ok(file_path.replacen(remote, mount, 1));
                    }
                }
            }
        }

        if !is_valid_plex_path(part_key) {
            return Err(PlexError::invalid_response("resolver a faixa").public_message());
        }
        let connection = self
            .connection_manager
            .resolve()
            .await
            .map_err(|error| {
                let message = error.public_message();
                *failure = Some(error.kind);
                message
            })?;
        if connection.server_id != *server_id {
            *failure = Some(PlexErrorKind::IdentityMismatch);
            return Err(PlexError { operation: "resolver a faixa", kind: PlexErrorKind::IdentityMismatch }.public_message());
        }
        Ok(authenticated_plex_url(
            &connection.base_url,
            part_key,
            &connection.token,
        ))
    }

    pub async fn get_image(&self, image: &PlexImageRef) -> Result<Vec<u8>, String> {
        self.connection_manager
            .request_image(image)
            .await
            .map_err(|error| error.artwork_code().into())
    }

    pub(crate) async fn get_remote_thumbnail(&self, image: &PlexImageRef) -> Result<Vec<u8>, String> {
        self.connection_manager
            .request_remote_thumbnail(image)
            .await
            .map_err(|error| error.artwork_code().into())
    }

    /// Helper reutilizável para converter itens brutos do JSON do Plex em PlexTrack
    fn parse_track_item(
        &self,
        connection: &ResolvedPlexConnection,
        item: &serde_json::Value,
    ) -> Option<PlexTrack> {
        let rating_key = item["ratingKey"].as_str()?.to_string();
        let title = item["title"].as_str().unwrap_or("Faixa").to_string();
        let album_title = item["parentTitle"].as_str().map(|s| s.to_string());
        let artist = item["grandparentTitle"].as_str().map(|s| s.to_string());
        let track_index = item["index"].as_u64().unwrap_or(1) as u32;
        let duration_ms = item["duration"].as_u64().unwrap_or(0);

        let thumb = item["thumb"]
            .as_str()
            .or_else(|| item["parentThumb"].as_str())
            .and_then(|thumb| PlexImageRef::from_connection(connection, thumb));

        let media = item["Media"].as_array()?.first()?;
        let part = media["Part"].as_array()?.first()?;
        let file_path = part["file"].as_str().unwrap_or("");
        let part_key = part["key"].as_str().filter(|key| !key.is_empty())?;

        Some(PlexTrack {
            album_rating_key: item["parentRatingKey"].as_str().filter(|key| navigation_rating_key(key) && (connection.token.is_empty() || !key.contains(&connection.token))).map(str::to_owned),
            audio_info: source_info::track_file_info(item, &rating_key, part_key),
            rating_key: rating_key.clone(),
            title,
            album_title,
            artist,
            thumb,
            track_index,
            duration_ms,
            media_locator: MediaLocator::Plex {
                server_id: connection.server_id.clone(),
                part_key: part_key.to_string(),
                rating_key: Some(rating_key.clone()),
                file_path: (self.playback_mode == "local" && !file_path.is_empty())
                    .then(|| file_path.to_string()),
            },
        })
    }

    pub async fn get_music_libraries(&self) -> Result<Vec<PlexLibrary>, String> {
        let operation = "consultar as bibliotecas";
        let (json, _connection): (serde_json::Value, _) = self
            .connection_manager
            .request_json("/library/sections", operation)
            .await
            .map_err(|error| error.public_message())?;
        let container = media_container(&json, operation)
            .map_err(|error| error.public_message())?;
        let mut libraries = Vec::new();

        if let Some(dirs) = container
            .get("Directory")
            .and_then(serde_json::Value::as_array)
        {
            for dir in dirs {
                if dir["type"].as_str() == Some("artist") {
                    if let (Some(key), Some(title)) = (dir["key"].as_str(), dir["title"].as_str()) {
                        libraries.push(PlexLibrary {
                            key: key.to_string(),
                            title: title.to_string(),
                        });
                    }
                }
            }
        }

        Ok(libraries)
    }

    pub async fn get_albums(
        &self,
        section_key: &str,
        sort_by: &str,
    ) -> Result<PlexAlbumCatalog, PlexAlbumCatalogError> {
        let initial = self
            .connection_manager
            .snapshot()
            .map_err(|e| PlexAlbumCatalogError::new(0, e.public_message()))?;
        read_album_catalog(
            section_key,
            sort_by,
            initial,
            |path| async move {
                self.connection_manager
                    .request_json(&path, "consultar os álbuns")
                    .await
            },
            || self.connection_manager.snapshot(),
        )
        .await
    }

    /// Read one bounded album page without constructing the full Plex catalog.
    /// The same connection generation and server identity checks used by the
    /// complete catalog reader are applied around the request.
    pub async fn get_albums_page(
        &self,
        section_key: &str,
        offset: usize,
        page_size: usize,
        sort: &str,
    ) -> Result<PlexAlbumPage, String> {
        if !navigation_rating_key(section_key) || offset > 200_000 || page_size != 36 || !plex_remote_sort_allowed(sort) {
            return Err("Plex album page parameters are invalid.".into());
        }
        let initial = self.connection_manager.snapshot().map_err(|error| error.public_message())?;
        let path = format!(
            "/library/sections/{section_key}/all?type=9&sort={sort}&X-Plex-Container-Start={offset}&X-Plex-Container-Size={page_size}"
        );
        let (json, connection) = self.connection_manager.request_json(&path, "consultar uma página de álbuns").await
            .map_err(|error| error.public_message())?;
        let current = self.connection_manager.snapshot().map_err(|error| error.public_message())?;
        let server_id = connection.server_id.clone();
        if connection.generation != initial.generation
            || current.generation != initial.generation
            || initial.identity.as_ref().is_some_and(|identity| identity.machine_identifier != server_id)
        {
            return Err("A conexão Plex mudou durante a consulta.".into());
        }
        parse_plex_album_page(&json, &connection, section_key, offset, page_size)
    }

    pub(crate) async fn remote_categories(&self, server: &str, section: &str, artists: bool, offset: usize, limit: usize)
        -> Result<(Vec<(String, String, Option<u32>)>, usize), String> {
        if !navigation_rating_key(section) || offset >= 100_000 || limit != 36 { return Err("REMOTE_INVALID".into()); }
        let resource = if artists { "all?type=8&sort=titleSort:asc" } else { "genre?type=9" };
        let path = format!("/library/sections/{section}/{resource}&X-Plex-Container-Start={offset}&X-Plex-Container-Size={limit}");
        let (json, connection, _) = self.discover_json(server, section, &path, "en", "categories").await.map_err(|_| "REMOTE_UNAVAILABLE")?;
        let tokens = self.discover_tokens(&connection)?;
        let (mut rows, total) = parse_remote_categories(&json, section, artists, offset, limit, &tokens.iter().map(String::as_str).collect::<Vec<_>>())?;
        if artists {
            // The Plex section listing does not carry an album count for artists
            // (`childCount` is absent), so ask each artist for its album total.
            // An unanswered request leaves the count unknown, never a false zero.
            for row in rows.iter_mut().filter(|row| row.2.is_none()) {
                row.2 = self.remote_artist_album_total(server, section, &row.0).await;
            }
        }
        Ok((rows, total))
    }

    async fn remote_artist_album_total(&self, server: &str, section: &str, artist: &str) -> Option<u32> {
        if !navigation_rating_key(artist) { return None; }
        let path = format!("/library/metadata/{artist}/children?X-Plex-Container-Start=0&X-Plex-Container-Size=0");
        let (json, _, _) = self.discover_json(server, section, &path, "en", "artist_album_total").await.ok()?;
        parse_remote_children_total(&json)
    }

    pub(crate) async fn remote_filtered_albums(&self, server: &str, section: &str, artist: bool, id: &str, offset: usize, limit: usize, sort: &str)
        -> Result<PlexAlbumPage, String> {
        if !navigation_rating_key(section) || !navigation_rating_key(id) || offset >= 100_000 || limit != 36 || !plex_remote_sort_allowed(sort) { return Err("REMOTE_INVALID".into()); }
        if artist {
            return self.remote_artist_album_page(server, section, id, offset, limit).await;
        }
        // Keep the filter under its section. Never reinterpret a metadata
        // child's missing section as evidence of membership in this source.
        let path = format!("/library/sections/{section}/all?type=9&genre={id}&sort={sort}&X-Plex-Container-Start={offset}&X-Plex-Container-Size={limit}");
        let (json, connection, _) = self.discover_json(server, section, &path, "en", "filtered_albums").await.map_err(|error| error.public_code())?;
        let tokens = self.discover_tokens(&connection)?;
        parse_remote_filtered_albums(&json, &connection, section, None, offset, limit, &tokens.iter().map(String::as_str).collect::<Vec<_>>())
    }

    async fn remote_artist_album_page(&self, server: &str, section: &str, artist: &str, offset: usize, limit: usize)
        -> Result<PlexAlbumPage, String> {
        // Use the same native artist children route as the library artist page.
        // Validate that the artist itself belongs to this server/library first;
        // a Plex ratingKey alone is not a library-scoped reference.
        let artist_path = format!("/library/metadata/{artist}");
        let (artist_json, artist_connection, _) = self.discover_json(
            server, section, &artist_path, "en", "artist_albums",
        ).await.map_err(|error| error.public_code())?;
        validate_remote_artist_parent(&artist_json, section, artist)?;

        let path = format!(
            "/library/metadata/{artist}/children?X-Plex-Container-Start={offset}&X-Plex-Container-Size={limit}"
        );
        let (json, connection, _) = self.discover_json(
            server, section, &path, "en", "artist_albums",
        ).await.map_err(|error| error.public_code())?;
        if connection.generation != artist_connection.generation
            || connection.server_id != artist_connection.server_id
        {
            return Err("REMOTE_CHANGED".into());
        }
        let tokens = self.discover_tokens(&connection)?;
        parse_remote_filtered_albums(
            &json, &connection, section, Some(artist), offset, limit,
            &tokens.iter().map(String::as_str).collect::<Vec<_>>(),
        )
    }

    pub async fn get_collections(&self, section_key: &str) -> Result<Vec<PlexCollection>, String> {
        let path = format!("/library/sections/{}/collections", section_key);

        let operation = "consultar as coleções";
        let (json, connection): (serde_json::Value, _) = self
            .connection_manager
            .request_json(&path, operation)
            .await
            .map_err(|error| error.public_message())?;
        let container = media_container(&json, operation)
            .map_err(|error| error.public_message())?;
        let mut collections = Vec::new();

        if let Some(meta) = container
            .get("Metadata")
            .and_then(serde_json::Value::as_array)
        {
            for item in meta {
                let rating_key = item["ratingKey"].as_str().unwrap_or("").to_string();
                let title = item["title"].as_str().unwrap_or("").to_string();
                let child_count = item["childCount"].as_u64().unwrap_or(0) as u32;
                let thumb = item["thumb"]
                    .as_str()
                    .and_then(|thumb| PlexImageRef::from_connection(&connection, thumb));

                collections.push(PlexCollection {
                    server_id: connection.server_id.clone(),
                    rating_key,
                    title,
                    child_count,
                    thumb,
                });
            }
        }

        Ok(collections)
    }

    pub async fn get_collection_albums(&self, collection_rating_key: &str) -> Result<Vec<PlexAlbum>, String> {
        let path = format!("/library/collections/{}/children", collection_rating_key);

        let operation = "consultar os álbuns da coleção";
        let (json, connection): (serde_json::Value, _) = self
            .connection_manager
            .request_json(&path, operation)
            .await
            .map_err(|error| error.public_message())?;
        let container = media_container(&json, operation)
            .map_err(|error| error.public_message())?;
        let mut albums = Vec::new();

        if let Some(meta) = container
            .get("Metadata")
            .and_then(serde_json::Value::as_array)
        {
            for item in meta {
                let rating_key = item["ratingKey"].as_str().unwrap_or("").to_string();
                let title = item["title"].as_str().unwrap_or("Desconhecido").to_string();
                let artist = item["parentTitle"].as_str().unwrap_or("Vários Artistas").to_string();
                let artist_rating_key = item["parentRatingKey"].as_str().map(|s| s.to_string());
                let year = item["year"].as_u64().map(|y| y as u32);
                let thumb = item["thumb"]
                    .as_str()
                    .and_then(|thumb| PlexImageRef::from_connection(&connection, thumb));

                albums.push(PlexAlbum {
                    added_at: item["addedAt"].as_u64().filter(|v| *v > 0 && *v <= 253_402_300_799),
                    server_id: Some(connection.server_id.clone()),
                    library_id: source_info::source_library(item),
                    rating_key,
                    title,
                    artist,
                    artist_rating_key,
                    year,
                    genres: plex_album_genres(item, &connection),
                    thumb,
                });
            }
        }

        Ok(albums)
    }

    pub async fn get_artist_portrait(
        &self,
        server_id: &str,
        rating_key: &str,
    ) -> Result<Option<PlexImageRef>, String> {
        read_artist_portrait(
            server_id,
            rating_key,
            |path| async move {
                self.connection_manager
                    .request_json(&path, "resolver o retrato do artista")
                    .await
            },
            || self.connection_manager.snapshot(),
        )
        .await
    }

    pub async fn get_artist_albums(&self, artist_rating_key: &str) -> Result<Vec<PlexAlbum>, String> {
        let path = format!("/library/metadata/{}/children", artist_rating_key);

        let operation = "consultar os álbuns do artista";
        let (json, connection): (serde_json::Value, _) = self
            .connection_manager
            .request_json(&path, operation)
            .await
            .map_err(|error| error.public_message())?;
        let container = media_container(&json, operation)
            .map_err(|error| error.public_message())?;
        let mut albums = Vec::new();

        if let Some(meta) = container
            .get("Metadata")
            .and_then(serde_json::Value::as_array)
        {
            for item in meta {
                let rating_key = item["ratingKey"].as_str().unwrap_or("").to_string();
                let title = item["title"].as_str().unwrap_or("Desconhecido").to_string();
                let artist = item["parentTitle"].as_str().unwrap_or("").to_string();
                let year = item["year"].as_u64().map(|y| y as u32);
                let thumb = item["thumb"]
                    .as_str()
                    .and_then(|thumb| PlexImageRef::from_connection(&connection, thumb));

                albums.push(PlexAlbum {
                    added_at: item["addedAt"].as_u64().filter(|v| *v > 0 && *v <= 253_402_300_799),
                    server_id: Some(connection.server_id.clone()),
                    library_id: source_info::source_library(item),
                    rating_key,
                    title,
                    artist,
                    artist_rating_key: Some(artist_rating_key.to_string()),
                    year,
                    genres: plex_album_genres(item, &connection),
                    thumb,
                });
            }
        }

        Ok(albums)
    }

    pub async fn get_artist_top_tracks(&self, artist_rating_key: &str) -> Result<Vec<PlexTrack>, String> {
        // Tentativa 1: Endpoint direto nativo do Plex para faixas populares
        let path_top = format!("/library/metadata/{}/topTracks", artist_rating_key);
        let top_operation = "consultar as faixas populares do artista";
        match self
            .connection_manager
            .request_json::<serde_json::Value>(&path_top, top_operation)
            .await
        {
            Ok((json, connection)) => {
                let container = media_container(&json, top_operation)
                    .map_err(|error| error.public_message())?;
                if let Some(meta) = container
                    .get("Metadata")
                    .and_then(serde_json::Value::as_array)
                {
                    let tracks: Vec<PlexTrack> = meta
                        .iter()
                        .filter_map(|track| self.parse_track_item(&connection, track))
                        .collect();
                    if !tracks.is_empty() {
                        return Ok(tracks);
                    }
                }
            }
            Err(error) if error.kind == PlexErrorKind::NotFound => {}
            Err(error) => return Err(error.public_message()),
        }

        // Tentativa 2: Hubs do artista (usado pelo Plex Web para renderizar o card Populares)
        let path_hub = format!("/hubs/metadata/{}", artist_rating_key);
        let hub_operation = "consultar os hubs do artista";
        match self
            .connection_manager
            .request_json::<serde_json::Value>(&path_hub, hub_operation)
            .await
        {
            Ok((json, connection)) => {
                let container = media_container(&json, hub_operation)
                    .map_err(|error| error.public_message())?;
                if let Some(hubs) = container
                    .get("Hub")
                    .and_then(serde_json::Value::as_array)
                {
                    for hub in hubs {
                        let hub_id = hub["hubIdentifier"].as_str().unwrap_or("");
                        let hub_type = hub["type"].as_str().unwrap_or("");
                        if hub_id == "artist.topTracks" || hub_type == "track" {
                            if let Some(meta) = hub["Metadata"].as_array() {
                                let tracks: Vec<PlexTrack> = meta
                                    .iter()
                                    .filter_map(|track| self.parse_track_item(&connection, track))
                                    .collect();
                                if !tracks.is_empty() {
                                    return Ok(tracks);
                                }
                            }
                        }
                    }
                }
            }
            Err(error) if error.kind == PlexErrorKind::NotFound => {}
            Err(error) => return Err(error.public_message()),
        }

        // Tentativa 3: allLeaves com ordenação manual em memória por popularidade
        let path_all = format!("/library/metadata/{}/allLeaves", artist_rating_key);

        let operation = "consultar todas as faixas do artista";
        let (json, connection): (serde_json::Value, _) = self
            .connection_manager
            .request_json(&path_all, operation)
            .await
            .map_err(|error| error.public_message())?;
        let container = media_container(&json, operation)
            .map_err(|error| error.public_message())?;
        let mut scored_tracks = Vec::new();

        if let Some(meta) = container
            .get("Metadata")
            .and_then(serde_json::Value::as_array)
        {
            for item in meta {
                let rating_count = item["ratingCount"].as_u64().unwrap_or(0);
                let view_count = item["viewCount"].as_u64().unwrap_or(0);
                if let Some(track) = self.parse_track_item(&connection, item) {
                    scored_tracks.push((rating_count, view_count, track));
                }
            }
        }

        // Ordena por popularidade global do Last.fm e desempata pelo número de reproduções locais
        scored_tracks.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

        let tracks = scored_tracks.into_iter().map(|(_, _, t)| t).collect();
        Ok(tracks)
    }


    async fn ab_inventory(&self, server:&str, library:&str, album:&str) -> Result<(serde_json::Value,ResolvedPlexConnection),String> {
        if !crate::music_sources::plex() || !self.navigation_server_is_selected(server) || !navigation_rating_key(library) || !navigation_rating_key(album) {return Err("AB_CHANGED".into());}
        let path=format!("/library/metadata/{album}/children?X-Plex-Container-Start=0&X-Plex-Container-Size=500");
        let (json,connection):(serde_json::Value,_)=self.connection_manager.request_json(&path,"preparar comparação").await.map_err(|_|"AB_NETWORK")?;
        if connection.server_id!=server || crate::album_file_sizes::plex_profile(&json,library,album).is_none(){return Err("AB_TRACKS".into());}
        self.connection_manager.validate_source_connection(&connection).map_err(|_|"AB_CHANGED")?;
        Ok((json,connection))
    }
    pub(crate) async fn ab_tracks(&self,server:&str,library:&str,album:&str)->Result<Vec<crate::ab_comparison::Track>,String>{
        let (json,_)=self.ab_inventory(server,library,album).await?;
        json["MediaContainer"]["Metadata"].as_array().ok_or("AB_TRACKS")?.iter().enumerate().map(|(i,row)|{
            let key=row["ratingKey"].as_str().ok_or("AB_TRACKS")?;
            crate::ab_comparison::track(key,row["title"].as_str().ok_or("AB_TRACKS")?,row["duration"].as_f64().map(|n|n/1000.),i+1)
        }).collect()
    }
    pub(crate) async fn ab_input(&self,server:&str,library:&str,album:&str,key:&str,current:crate::ab_comparison::Check)->Result<crate::ab_comparison::Input,String>{
        use std::io::{Seek,SeekFrom};use tokio::io::AsyncWriteExt;
        let (json,connection)=self.ab_inventory(server,library,album).await?;
        let rows=json["MediaContainer"]["Metadata"].as_array().ok_or("AB_TRACKS")?;
        let row=rows.iter().enumerate().find_map(|(i,row)|{
            let track=crate::ab_comparison::track(row["ratingKey"].as_str()?,row["title"].as_str()?,row["duration"].as_f64().map(|n|n/1000.),i+1).ok()?;
            (track.key==key).then_some(row)
        }).ok_or("AB_CHANGED")?;
        let path=row["Media"][0]["Part"][0]["key"].as_str().ok_or("AB_TRACKS")?;
        if !crate::ab_comparison::valid_part_path(path){return Err("AB_TRACKS".into());}
        let manager=self.connection_manager.clone();let captured=connection.clone();
        let alive:crate::ab_comparison::Check=std::sync::Arc::new(move||crate::music_sources::plex()&&manager.validate_source_connection(&captured).is_ok());
        let http=reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(45)).build().map_err(|_|"AB_NETWORK")?;
        let mut response=http.get(format!("{}{}",connection.base_url,path)).header("X-Plex-Token",&connection.token).send().await.map_err(|_|"AB_NETWORK")?;
        if !response.status().is_success(){return Err("AB_NETWORK".into());}
        if response.content_length().is_some_and(|n|n>crate::ab_comparison::MAX_SOURCE_BYTES as u64){return Err("AB_LIMIT".into());}
        let file=tempfile::tempfile().map_err(|_|"AB_STORAGE")?;let mut file=tokio::fs::File::from_std(file);let mut count=0usize;
        while let Some(chunk)=response.chunk().await.map_err(|_|"AB_NETWORK")?{
            if !current()||!alive(){return Err("AB_CHANGED".into());}
            count=count.checked_add(chunk.len()).ok_or("AB_LIMIT")?;if count>crate::ab_comparison::MAX_SOURCE_BYTES{return Err("AB_LIMIT".into());}
            file.write_all(&chunk).await.map_err(|_|"AB_STORAGE")?;
        }
        file.flush().await.map_err(|_|"AB_STORAGE")?;let mut file=file.into_std().await;file.seek(SeekFrom::Start(0)).map_err(|_|"AB_STORAGE")?;
        if !current()||!alive(){return Err("AB_CHANGED".into());}
        Ok(crate::ab_comparison::Input{media:Box::new(file),alive:alive.clone(),validate:alive,identity:format!("plex:{server}:{key}")})
    }

    pub(crate) async fn edition_profile(&self, server: &str, library: &str, album: &str) -> Result<Option<crate::album_file_sizes::Profile>, String> {
        if !crate::music_sources::plex() || !self.navigation_server_is_selected(server)
            || !navigation_rating_key(library) || !navigation_rating_key(album) {return Err("EDITIONS_SOURCE".into());}
        let path=format!("/library/metadata/{album}/children?X-Plex-Container-Start=0&X-Plex-Container-Size=500");
        let (json,connection):(serde_json::Value,_)=self.connection_manager.request_json(&path,"consultar tamanhos do álbum").await.map_err(|e|e.public_message())?;
        if connection.server_id!=server || !self.navigation_server_is_selected(server) || !crate::music_sources::plex(){return Err("EDITIONS_SOURCE".into());}
        Ok(crate::album_file_sizes::plex_profile(&json,library,album))
    }

    pub async fn get_album_metadata(&self, album_rating_key: &str) -> Result<PlexAlbum, String> {
        if !navigation_rating_key(album_rating_key) || !crate::music_sources::plex() {
            return Err("REMOTE_CHANGED".into());
        }
        let initial = self.connection_manager.snapshot().map_err(|_| "REMOTE_UNAVAILABLE")?;
        let server_id = initial.identity.as_ref().map(|identity| identity.machine_identifier.as_str())
            .filter(|server| validate_plex_server_id(server).is_ok())
            .ok_or("REMOTE_CHANGED")?.to_owned();
        let path = format!("/library/metadata/{}", urlencoding::encode(album_rating_key));
        let (json, connection): (serde_json::Value, _) = self.connection_manager
            .request_json(&path, "consultar o álbum favoritado")
            .await.map_err(|error| error.public_message())?;
        let current = self.connection_manager.snapshot().map_err(|_| "REMOTE_UNAVAILABLE")?;
        if !crate::music_sources::plex()
            || initial.generation != connection.generation
            || current.generation != connection.generation
            || connection.server_id != server_id
            || current.identity.as_ref().map(|identity| identity.machine_identifier.as_str()) != Some(server_id.as_str())
        {
            return Err("REMOTE_CHANGED".into());
        }
        let album = parse_exact_remote_album(&json, &connection, album_rating_key)?;
        self.validate_remote_metadata(&server_id, &album)?;
        Ok(album)
    }

    /// What the server itself calls similar to an album; often empty.
    /// `GET /library/metadata/{ids}/similar` of the Plex Media Server API.
    pub(crate) async fn similar_keys(&self, album_rating_key: &str) -> Result<Vec<String>, String> {
        if !navigation_rating_key(album_rating_key) { return Err("REMOTE_INVALID".into()); }
        let path = format!("/library/metadata/{album_rating_key}/similar?count=50");
        let (json, _): (serde_json::Value, _) = self.connection_manager.request_json(&path, "consultar álbuns semelhantes")
            .await.map_err(|error| error.public_message())?;
        Ok(json["MediaContainer"]["Metadata"].as_array().into_iter().flatten()
            .filter_map(|item| item["ratingKey"].as_str().filter(|key| navigation_rating_key(key)).map(str::to_owned)).collect())
    }

    pub async fn get_album_tracks(&self, album_rating_key: &str) -> Result<Vec<PlexTrack>, String> {
        let path = format!("/library/metadata/{}/children", album_rating_key);

        let operation = "consultar as faixas do álbum";
        let (json, connection): (serde_json::Value, _) = self
            .connection_manager
            .request_json(&path, operation)
            .await
            .map_err(|error| error.public_message())?;
        let container = media_container(&json, operation)
            .map_err(|error| error.public_message())?;
        let mut tracks = Vec::new();

        if let Some(meta) = container
            .get("Metadata")
            .and_then(serde_json::Value::as_array)
        {
            for track in meta {
                if let Some(t) = self.parse_track_item(&connection, track) {
                    tracks.push(t);
                }
            }
        }

        Ok(tracks)
    }
}

fn collection_request_failure(error: PlexError) -> &'static str {
    match error.kind {
        PlexErrorKind::NotFound
        | PlexErrorKind::InvalidResponse
        | PlexErrorKind::IdentityMismatch => "unresolved",
        _ => "unavailable",
    }
}

/// An exact album lookup, scoped to a selected Plex server and music library.
fn collection_album_from_response(
    json: &serde_json::Value,
    server: &str,
    library: &str,
    rating: &str,
    secrets: &[&str],
) -> Result<sonante_sqlite_catalog::collections::NewMember, &'static str> {
    if validate_plex_server_id(server).is_err()
        || !navigation_rating_key(library)
        || !navigation_rating_key(rating)
    {
        return Err("unresolved");
    }
    let container = json
        .get("MediaContainer")
        .and_then(serde_json::Value::as_object)
        .ok_or("unresolved")?;
    if container
        .get("machineIdentifier")
        .is_some_and(|v| v.as_str() != Some(server))
    {
        return Err("unresolved");
    }
    let items = container
        .get("Metadata")
        .and_then(serde_json::Value::as_array)
        .ok_or("unresolved")?;
    if items.len() != 1 {
        return Err("unresolved");
    }
    let item = &items[0];
    if item["type"].as_str() != Some("album")
        || item["ratingKey"].as_str() != Some(rating)
        || source_info::source_library(item).as_deref() != Some(library)
    {
        return Err("unresolved");
    }
    let title = navigation_text(&item["title"]).map_err(|_| "unresolved")?;
    let artist = item
        .get("parentTitle")
        .and_then(|v| navigation_text(v).ok());
    let fields = [
        server,
        library,
        rating,
        title.as_str(),
        artist.as_deref().unwrap_or(""),
    ];
    if secrets
        .iter()
        .any(|s| !s.is_empty() && fields.iter().any(|v| v.contains(s)))
    {
        return Err("unresolved");
    }
    Ok(sonante_sqlite_catalog::collections::NewMember {
        source: "plex".into(),
        scope: format!("v1:{server}:{library}"),
        reference: format!("v1:{rating}"),
        title,
        artist,
    })
}

impl PlexClient {
    pub(crate) async fn collection_album(
        &self, server: &str, library: &str, rating: &str,
    ) -> Result<sonante_sqlite_catalog::collections::NewMember, &'static str> {
        self.collection_album_with_artwork(server, library, rating).await.map(|(member, _, _)| member)
    }

    pub(crate) async fn collection_album_with_artwork(
        &self, server: &str, library: &str, rating: &str,
    ) -> Result<(sonante_sqlite_catalog::collections::NewMember, Option<PlexImageRef>, String), &'static str> {
        if validate_plex_server_id(server).is_err()
            || !navigation_rating_key(library)
            || !navigation_rating_key(rating)
        {
            return Err("unresolved");
        }
        if !crate::music_sources::plex() {
            return Err("unavailable");
        }
        let initial = self
            .connection_manager
            .snapshot()
            .map_err(|_| "unavailable")?;
        if initial
            .identity
            .as_ref()
            .map(|i| i.machine_identifier.as_str())
            != Some(server)
        {
            return Err("unavailable");
        }
        let path = format!("/library/metadata/{}", urlencoding::encode(rating));
        let (json, connection): (serde_json::Value, _) = self
            .connection_manager
            .request_json(&path, "consultar álbum da coleção")
            .await
            .map_err(collection_request_failure)?;
        let current = self
            .connection_manager
            .snapshot()
            .map_err(|_| "unavailable")?;
        if !crate::music_sources::plex()
            || initial.generation != current.generation
            || current.generation != connection.generation
            || connection.server_id != server
            || current
                .identity
                .as_ref()
                .map(|i| i.machine_identifier.as_str())
                != Some(server)
        {
            return Err("unavailable");
        }
        let secrets = [&connection.token[..], &current.account_token[..], current.resolved_token.as_deref().unwrap_or("")];
        let member = collection_album_from_response(&json, server, library, rating, &secrets)?;
        let artwork = json["MediaContainer"]["Metadata"][0]["thumb"].as_str()
            .filter(|path| {
                let decoded = urlencoding::decode(path).unwrap_or_default();
                !secrets.iter().any(|secret| !secret.is_empty() && (path.contains(secret) || decoded.contains(secret)))
            })
            .and_then(|path| PlexImageRef::from_connection(&connection, path));
        Ok((member, artwork, current.generation.to_string()))
    }
}

#[cfg(test)]
mod collection_album_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn validates_server_library_type_album_and_never_stores_secrets() {
        let response = json!({"MediaContainer":{"machineIdentifier":"server-1","Metadata":[{"type":"album","ratingKey":"42","librarySectionID":7,"title":"Album","parentTitle":"Artist"}]}});
        let parse = |server, library, rating| {
            collection_album_from_response(&response, server, library, rating, &["private-token"])
        };
        let member = parse("server-1", "7", "42").unwrap();
        assert_eq!(member.scope, "v1:server-1:7");
        assert_eq!(member.reference, "v1:42");
        assert!(parse("server-2", "7", "42").is_err());
        let mut other = response.clone();
        other["MediaContainer"]["machineIdentifier"] = json!("server-2");
        let other_member =
            collection_album_from_response(&other, "server-2", "7", "42", &[]).unwrap();
        assert_ne!(member.scope, other_member.scope);
        assert_eq!(member.reference, other_member.reference);
        assert_eq!(
            collection_request_failure(PlexError::from_status("fixture", StatusCode::NOT_FOUND)),
            "unresolved"
        );
        assert_eq!(
            collection_request_failure(PlexError::from_status(
                "fixture",
                StatusCode::INTERNAL_SERVER_ERROR
            )),
            "unavailable"
        );
        assert_eq!(
            collection_request_failure(PlexError {
                operation: "fixture",
                kind: PlexErrorKind::Transport
            }),
            "unavailable"
        );
        assert!(parse("server-1", "8", "42").is_err());
        assert!(parse("server-1", "7", "43").is_err());
        assert!(parse("server-1", "7", "bad/42").is_err());
        let mut wrong = response.clone();
        wrong["MediaContainer"]["Metadata"][0]["type"] = json!("track");
        assert!(collection_album_from_response(&wrong, "server-1", "7", "42", &[]).is_err());
        let mut poisoned = response.clone();
        poisoned["MediaContainer"]["Metadata"][0]["title"] = json!("private-token");
        assert!(collection_album_from_response(
            &poisoned,
            "server-1",
            "7",
            "42",
            &["private-token"]
        )
        .is_err());
    }
}
