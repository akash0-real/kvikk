use std::convert::Infallible;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use hmac::{Hmac, Mac};
use kvikk_core::{
    BulkUpdateIssuesInput, CreateIssueInput, CreateProjectInput, CreateRetroInput,
    CreateSprintInput, IssueStatus, KvikkError, KvikkStore, MoveIssueInput, UpdateIssueInput,
    WorkspaceExport,
};
use rust_embed::Embed;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::sync::broadcast;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

use crate::auth::{self, AuthConfig, OAuthCallbackQuery};
use crate::mcp::{self, RpcRequest};

#[derive(Embed)]
#[folder = "../../web/dist/"]
struct WebAssets;

#[derive(Clone)]
struct AppState {
    store: KvikkStore,
    tx: broadcast::Sender<String>,
    auth: AuthConfig,
}

impl AppState {
    fn notify(&self, kind: &str) {
        let _ = self.tx.send(json!({ "kind": kind }).to_string());
    }
}

struct AppError(KvikkError);

impl From<KvikkError> for AppError {
    fn from(value: KvikkError) -> Self {
        Self(value)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = match &self.0 {
            KvikkError::NotFound(_) => StatusCode::NOT_FOUND,
            KvikkError::Validation(_) => StatusCode::BAD_REQUEST,
            KvikkError::Conflict(_) => StatusCode::CONFLICT,
            KvikkError::Forbidden(_) => StatusCode::FORBIDDEN,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(json!({ "error": self.0.to_string() }))).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, AppError>;

#[derive(Deserialize)]
struct ListIssuesQuery {
    project_id: Option<String>,
    status: Option<String>,
    sprint_id: Option<String>,
    #[serde(default)]
    backlog: bool,
    q: Option<String>,
}

#[derive(Deserialize)]
struct CompleteSprintBody {
    next_sprint_id: Option<String>,
}

#[derive(Deserialize)]
struct AddDodBody {
    label: String,
}

#[derive(Deserialize)]
struct ToggleDodBody {
    checked: bool,
    proof: Option<String>,
}

#[derive(Deserialize)]
struct ClaimBody {
    agent: String,
    ttl_ms: Option<i64>,
}

#[derive(Deserialize)]
struct RetroListQuery {
    project_id: Option<String>,
    sprint_id: Option<String>,
}

#[derive(Deserialize)]
struct StandupQuery {
    hours: Option<i64>,
}

#[derive(Deserialize)]
struct PokerVoteBody {
    voter: String,
    points: i64,
}

#[derive(Deserialize)]
struct PokerStateBody {
    #[serde(default)]
    revealed: bool,
    #[serde(default)]
    reset: bool,
    apply_points: Option<i64>,
}

#[derive(Deserialize)]
struct AddCommentBody {
    author: Option<String>,
    body: String,
}

#[derive(Deserialize)]
struct LoginBody {
    token: String,
}

pub fn router(store: KvikkStore) -> Router {
    let (tx, _) = broadcast::channel(64);
    let auth = AuthConfig::from_env();
    let state = AppState { store, tx, auth };

    let protected_api = Router::new()
        .route("/events", get(sse_events))
        .route("/projects", get(list_projects).post(create_project))
        .route("/projects/{project_id}/sprints", get(list_sprints))
        .route("/projects/{project_id}/health", get(project_health))
        .route("/projects/{project_id}/standup", get(project_standup))
        .route("/sprints", post(create_sprint))
        .route("/sprints/{sprint_id}/start", post(start_sprint))
        .route("/sprints/{sprint_id}/complete", post(complete_sprint))
        .route("/sprints/{sprint_id}/burndown", get(sprint_burndown))
        .route("/issues", get(list_issues).post(create_issue))
        .route("/issues/bulk", post(bulk_update_issues))
        .route("/issues/{key_or_id}", get(get_issue).patch(update_issue))
        .route("/issues/{key_or_id}/move", post(move_issue))
        .route("/issues/{key_or_id}/claim", post(claim_issue))
        .route("/issues/{key_or_id}/release", post(release_issue))
        .route("/issues/{key_or_id}/dod", post(add_dod))
        .route("/issues/{key_or_id}/comments", post(add_comment))
        .route("/comments/{comment_id}", delete(delete_comment))
        .route("/issues/{key_or_id}/poker/vote", post(cast_poker_vote))
        .route("/issues/{key_or_id}/poker/state", post(set_poker_state))
        .route("/dod/{dod_id}", patch(toggle_dod).delete(delete_dod))
        .route("/retro", get(list_retro).post(create_retro))
        .route("/retro/{retro_id}", delete(delete_retro))
        .route("/retro/{retro_id}/vote", post(vote_retro))
        .route("/retro/{retro_id}/convert", post(convert_retro))
        .route("/export", get(export_workspace))
        .route("/import", post(import_workspace))
        .layer(middleware::from_fn_with_state(state.clone(), require_auth));

    let public_api = Router::new()
        .route("/health", get(health))
        .route("/auth/status", get(auth_status))
        .route("/auth/login", post(auth_login))
        .route("/auth/logout", post(auth_logout))
        .route("/auth/github", get(auth_github_start))
        .route("/auth/github/callback", get(auth_github_callback))
        .route("/auth/oidc", get(auth_oidc_start))
        .route("/auth/oidc/callback", get(auth_oidc_callback))
        .route("/webhooks/github", post(github_webhook));

    let mcp_routes = Router::new()
        .route("/mcp", post(mcp_http_rw))
        .route("/mcp/readonly", post(mcp_http_ro))
        .layer(middleware::from_fn_with_state(state.clone(), require_auth));

    // shortcut: permissive CORS for local Vite dev proxy; restrict origin when deploying publicly.
    Router::new()
        .nest("/api", public_api.merge(protected_api))
        .merge(mcp_routes)
        .fallback(serve_spa)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

fn session_cookie_value(token: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(token.as_bytes()).expect("hmac accepts any key");
    mac.update(b"kvikk-session-v1");
    hex::encode(mac.finalize().into_bytes())
}

async fn resolve_auth(state: &AppState, headers: &HeaderMap) -> (bool, Option<kvikk_core::User>) {
    if !state.auth.any_auth_enabled() {
        return (true, None);
    }

    if let Some(ref expected) = state.auth.api_token {
        if let Some(auth_hdr) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            && let Some(bearer) = auth_hdr.strip_prefix("Bearer ")
            && bearer == expected
        {
            return (true, None);
        }

        if let Some(cookie) = auth::extract_cookie(headers, "kvikk_session")
            && cookie == session_cookie_value(expected)
        {
            return (true, None);
        }
    }

    if let Some(sid) = auth::extract_cookie(headers, "kvikk_uid")
        && let Ok(Some(user)) = state.store.get_session_user(&sid).await
    {
        return (true, Some(user));
    }

    (false, None)
}

async fn require_auth(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let (ok, _) = resolve_auth(&state, req.headers()).await;
    if !ok {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "authentication required" })),
        )
            .into_response();
    }
    next.run(req).await
}

async fn auth_status(State(state): State<AppState>, headers: HeaderMap) -> Json<Value> {
    let (authenticated, user) = resolve_auth(&state, &headers).await;
    Json(json!({
        "auth_enabled": state.auth.any_auth_enabled(),
        "authenticated": authenticated,
        "token_enabled": state.auth.api_token.is_some(),
        "github_enabled": state.auth.github_enabled(),
        "oidc_enabled": state.auth.oidc_enabled(),
        "user": user
    }))
}

async fn auth_login(State(state): State<AppState>, Json(body): Json<LoginBody>) -> Response {
    let Some(ref expected) = state.auth.api_token else {
        return Json(json!({ "authenticated": true })).into_response();
    };
    if body.token != *expected {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid access token" })),
        )
            .into_response();
    }
    let sig = session_cookie_value(expected);
    let cookie = format!("kvikk_session={sig}; HttpOnly; SameSite=Lax; Path=/; Max-Age=604800");
    (
        [(header::SET_COOKIE, cookie)],
        Json(json!({ "authenticated": true })),
    )
        .into_response()
}

async fn auth_logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(sid) = auth::extract_cookie(&headers, "kvikk_uid") {
        let _ = state.store.revoke_session(&sid).await;
    }
    (
        [
            (
                header::SET_COOKIE,
                "kvikk_session=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0",
            ),
            (
                header::SET_COOKIE,
                "kvikk_uid=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0",
            ),
        ],
        Json(json!({ "authenticated": false })),
    )
        .into_response()
}

async fn auth_github_start(State(state): State<AppState>) -> Response {
    let Some(ref client_id) = state.auth.github_client_id else {
        return (StatusCode::NOT_FOUND, "GitHub OAuth not configured").into_response();
    };
    let oauth_state = auth::new_oauth_state();
    let redirect_uri = format!("{}/api/auth/github/callback", state.auth.public_url);
    let url = format!(
        "https://github.com/login/oauth/authorize?client_id={client_id}&redirect_uri={redirect_uri}&scope=read:user%20user:email&state={oauth_state}"
    );
    let cookie =
        format!("kvikk_oauth_state={oauth_state}; HttpOnly; SameSite=Lax; Path=/; Max-Age=600");
    ([(header::SET_COOKIE, cookie)], Redirect::temporary(&url)).into_response()
}

async fn auth_github_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<OAuthCallbackQuery>,
) -> Response {
    let expected = auth::extract_cookie(&headers, "kvikk_oauth_state");
    if expected.as_deref() != Some(q.state.as_str()) {
        return (StatusCode::FORBIDDEN, "invalid OAuth state").into_response();
    }
    match auth::exchange_github_code(&state.auth, &q.code).await {
        Ok((sub, email, name)) => {
            match state
                .store
                .upsert_user_and_session("github", &sub, email.as_deref(), &name)
                .await
            {
                Ok((_, sid)) => {
                    let uid_cookie =
                        format!("kvikk_uid={sid}; HttpOnly; SameSite=Lax; Path=/; Max-Age=604800");
                    let clear_state =
                        "kvikk_oauth_state=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0".to_string();
                    (
                        [
                            (header::SET_COOKIE, uid_cookie),
                            (header::SET_COOKIE, clear_state),
                        ],
                        Redirect::temporary("/"),
                    )
                        .into_response()
                }
                Err(e) => AppError(e).into_response(),
            }
        }
        Err(msg) => (StatusCode::BAD_GATEWAY, msg).into_response(),
    }
}

async fn auth_oidc_start(State(state): State<AppState>) -> Response {
    let (Some(issuer), Some(client_id)) = (&state.auth.oidc_issuer, &state.auth.oidc_client_id)
    else {
        return (StatusCode::NOT_FOUND, "OIDC not configured").into_response();
    };
    let disc = match auth::discover_oidc(issuer).await {
        Ok(d) => d,
        Err(msg) => return (StatusCode::BAD_GATEWAY, msg).into_response(),
    };
    let oauth_state = auth::new_oauth_state();
    let redirect_uri = format!("{}/api/auth/oidc/callback", state.auth.public_url);
    let url = format!(
        "{}?response_type=code&client_id={client_id}&redirect_uri={redirect_uri}&scope=openid%20profile%20email&state={oauth_state}",
        disc.authorization_endpoint
    );
    let cookie =
        format!("kvikk_oauth_state={oauth_state}; HttpOnly; SameSite=Lax; Path=/; Max-Age=600");
    ([(header::SET_COOKIE, cookie)], Redirect::temporary(&url)).into_response()
}

async fn auth_oidc_callback(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<OAuthCallbackQuery>,
) -> Response {
    let expected = auth::extract_cookie(&headers, "kvikk_oauth_state");
    if expected.as_deref() != Some(q.state.as_str()) {
        return (StatusCode::FORBIDDEN, "invalid OAuth state").into_response();
    }
    match auth::exchange_oidc_code(&state.auth, &q.code).await {
        Ok((issuer, sub, email, name)) => {
            match state
                .store
                .upsert_user_and_session(&issuer, &sub, email.as_deref(), &name)
                .await
            {
                Ok((_, sid)) => {
                    let uid_cookie =
                        format!("kvikk_uid={sid}; HttpOnly; SameSite=Lax; Path=/; Max-Age=604800");
                    let clear_state =
                        "kvikk_oauth_state=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0".to_string();
                    (
                        [
                            (header::SET_COOKIE, uid_cookie),
                            (header::SET_COOKIE, clear_state),
                        ],
                        Redirect::temporary("/"),
                    )
                        .into_response()
                }
                Err(e) => AppError(e).into_response(),
            }
        }
        Err(msg) => (StatusCode::BAD_GATEWAY, msg).into_response(),
    }
}

async fn add_comment(
    State(state): State<AppState>,
    Path(key_or_id): Path<String>,
    Json(body): Json<AddCommentBody>,
) -> ApiResult<kvikk_core::IssueComment> {
    let author = body.author.as_deref().unwrap_or("human");
    let comment = state
        .store
        .add_comment(&key_or_id, author, &body.body)
        .await?;
    state.notify("comment_added");
    Ok(Json(comment))
}

async fn delete_comment(
    State(state): State<AppState>,
    Path(comment_id): Path<String>,
) -> Result<StatusCode, AppError> {
    state.store.delete_comment(&comment_id).await?;
    state.notify("comment_deleted");
    Ok(StatusCode::NO_CONTENT)
}

pub async fn serve(store: KvikkStore, host: &str, port: u16) -> Result<(), std::io::Error> {
    let addr = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("Kvikk running at http://{addr} (SSE: /api/events, MCP: /mcp & /mcp/readonly)");
    axum::serve(listener, router(store)).await
}

async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") }))
}

async fn sse_events(
    State(state): State<AppState>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let rx = state.tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(data) => Some(Ok(Event::default().event("kvikk").data(data))),
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(20))
            .text("ping"),
    )
}

async fn mcp_http_rw(State(state): State<AppState>, Json(req): Json<RpcRequest>) -> Response {
    handle_mcp_http(state, req, false).await
}

async fn mcp_http_ro(State(state): State<AppState>, Json(req): Json<RpcRequest>) -> Response {
    handle_mcp_http(state, req, true).await
}

async fn handle_mcp_http(state: AppState, req: RpcRequest, read_only: bool) -> Response {
    let project = match state.store.ensure_default_project().await {
        Ok(p) => p,
        Err(e) => return AppError(e).into_response(),
    };
    let is_write = !read_only && req.method == "tools/call";
    match mcp::dispatch_http(&state.store, &project.id, read_only, req).await {
        Some(payload) => {
            if is_write {
                state.notify("mcp_update");
            }
            Json(payload).into_response()
        }
        None => StatusCode::ACCEPTED.into_response(),
    }
}

async fn list_projects(State(state): State<AppState>) -> ApiResult<Vec<kvikk_core::Project>> {
    Ok(Json(state.store.list_projects().await?))
}

async fn create_project(
    State(state): State<AppState>,
    Json(input): Json<CreateProjectInput>,
) -> ApiResult<kvikk_core::Project> {
    let proj = state.store.create_project(input).await?;
    state.notify("project_created");
    Ok(Json(proj))
}

async fn list_sprints(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
) -> ApiResult<Vec<kvikk_core::Sprint>> {
    Ok(Json(state.store.list_sprints(&project_id).await?))
}

async fn create_sprint(
    State(state): State<AppState>,
    Json(input): Json<CreateSprintInput>,
) -> ApiResult<kvikk_core::Sprint> {
    let sprint = state.store.create_sprint(input).await?;
    state.notify("sprint_created");
    Ok(Json(sprint))
}

async fn start_sprint(
    State(state): State<AppState>,
    Path(sprint_id): Path<String>,
) -> ApiResult<kvikk_core::Sprint> {
    let sprint = state.store.start_sprint(&sprint_id).await?;
    state.notify("sprint_started");
    Ok(Json(sprint))
}

async fn complete_sprint(
    State(state): State<AppState>,
    Path(sprint_id): Path<String>,
    body: Option<Json<CompleteSprintBody>>,
) -> ApiResult<Value> {
    let next_id = body.and_then(|b| b.0.next_sprint_id);
    let rolled = state
        .store
        .complete_sprint(&sprint_id, next_id.as_deref())
        .await?;
    state.notify("sprint_completed");
    Ok(Json(json!({ "rolled_over": rolled })))
}

async fn list_issues(
    State(state): State<AppState>,
    Query(q): Query<ListIssuesQuery>,
) -> ApiResult<Vec<kvikk_core::Issue>> {
    let project_id = match q.project_id {
        Some(id) => id,
        None => state.store.ensure_default_project().await?.id,
    };

    if let Some(search) = q.q.as_deref().filter(|s| !s.trim().is_empty()) {
        return Ok(Json(state.store.search_issues(&project_id, search).await?));
    }

    let status = match q.status.as_deref() {
        Some(s) => Some(
            IssueStatus::parse(s)
                .ok_or_else(|| KvikkError::Validation(format!("invalid status: {s}")))?,
        ),
        None => None,
    };

    Ok(Json(
        state
            .store
            .list_issues(&project_id, status, q.sprint_id.as_deref(), q.backlog)
            .await?,
    ))
}

async fn create_issue(
    State(state): State<AppState>,
    Json(input): Json<CreateIssueInput>,
) -> ApiResult<kvikk_core::IssueDetail> {
    let detail = state.store.create_issue(input).await?;
    state.notify("issue_created");
    Ok(Json(detail))
}

async fn get_issue(
    State(state): State<AppState>,
    Path(key_or_id): Path<String>,
) -> ApiResult<kvikk_core::IssueDetail> {
    Ok(Json(state.store.get_issue_by_key_or_id(&key_or_id).await?))
}

async fn update_issue(
    State(state): State<AppState>,
    Path(key_or_id): Path<String>,
    Json(input): Json<UpdateIssueInput>,
) -> ApiResult<kvikk_core::IssueDetail> {
    let detail = state.store.update_issue(&key_or_id, input, false).await?;
    state.notify("issue_updated");
    Ok(Json(detail))
}

async fn move_issue(
    State(state): State<AppState>,
    Path(key_or_id): Path<String>,
    Json(input): Json<MoveIssueInput>,
) -> ApiResult<kvikk_core::IssueDetail> {
    let detail = state.store.move_issue(&key_or_id, input).await?;
    state.notify("issue_moved");
    Ok(Json(detail))
}

async fn claim_issue(
    State(state): State<AppState>,
    Path(key_or_id): Path<String>,
    Json(body): Json<ClaimBody>,
) -> ApiResult<kvikk_core::IssueDetail> {
    let detail = state
        .store
        .claim_ticket(&key_or_id, &body.agent, body.ttl_ms)
        .await?;
    state.notify("issue_claimed");
    Ok(Json(detail))
}

async fn release_issue(
    State(state): State<AppState>,
    Path(key_or_id): Path<String>,
) -> ApiResult<kvikk_core::IssueDetail> {
    let detail = state.store.release_lease(&key_or_id, "human").await?;
    state.notify("issue_released");
    Ok(Json(detail))
}

async fn add_dod(
    State(state): State<AppState>,
    Path(key_or_id): Path<String>,
    Json(body): Json<AddDodBody>,
) -> ApiResult<kvikk_core::DodItem> {
    let item = state.store.add_dod_item(&key_or_id, &body.label).await?;
    state.notify("dod_added");
    Ok(Json(item))
}

async fn toggle_dod(
    State(state): State<AppState>,
    Path(dod_id): Path<String>,
    Json(body): Json<ToggleDodBody>,
) -> ApiResult<kvikk_core::DodItem> {
    let item = state
        .store
        .toggle_dod_item(&dod_id, body.checked, body.proof, "human", false)
        .await?;
    state.notify("dod_toggled");
    Ok(Json(item))
}

async fn delete_dod(
    State(state): State<AppState>,
    Path(dod_id): Path<String>,
) -> Result<StatusCode, AppError> {
    state.store.delete_dod_item(&dod_id).await?;
    state.notify("dod_deleted");
    Ok(StatusCode::NO_CONTENT)
}

async fn export_workspace(State(state): State<AppState>) -> ApiResult<WorkspaceExport> {
    Ok(Json(state.store.export_workspace().await?))
}

async fn import_workspace(
    State(state): State<AppState>,
    Json(dump): Json<WorkspaceExport>,
) -> ApiResult<kvikk_core::ImportSummary> {
    let summary = state.store.import_workspace(dump).await?;
    state.notify("workspace_imported");
    Ok(Json(summary))
}

async fn bulk_update_issues(
    State(state): State<AppState>,
    Json(input): Json<BulkUpdateIssuesInput>,
) -> ApiResult<kvikk_core::BulkUpdateResult> {
    let result = state.store.bulk_update_issues(input).await?;
    state.notify("issues_bulk_updated");
    Ok(Json(result))
}

async fn sprint_burndown(
    State(state): State<AppState>,
    Path(sprint_id): Path<String>,
) -> ApiResult<kvikk_core::SprintBurndown> {
    Ok(Json(state.store.sprint_burndown(&sprint_id).await?))
}

async fn project_health(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
) -> ApiResult<kvikk_core::FlowHealth> {
    Ok(Json(state.store.project_health(&project_id).await?))
}

async fn project_standup(
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Query(q): Query<StandupQuery>,
) -> ApiResult<kvikk_core::StandupDigest> {
    Ok(Json(
        state
            .store
            .standup_digest(&project_id, q.hours.unwrap_or(24))
            .await?,
    ))
}

async fn cast_poker_vote(
    State(state): State<AppState>,
    Path(key_or_id): Path<String>,
    Json(body): Json<PokerVoteBody>,
) -> ApiResult<kvikk_core::IssueDetail> {
    let detail = state
        .store
        .cast_poker_vote(&key_or_id, &body.voter, body.points)
        .await?;
    state.notify("poker_voted");
    Ok(Json(detail))
}

async fn set_poker_state(
    State(state): State<AppState>,
    Path(key_or_id): Path<String>,
    Json(body): Json<PokerStateBody>,
) -> ApiResult<kvikk_core::IssueDetail> {
    let detail = state
        .store
        .set_poker_state(&key_or_id, body.revealed, body.reset, body.apply_points)
        .await?;
    state.notify("poker_updated");
    Ok(Json(detail))
}

async fn list_retro(
    State(state): State<AppState>,
    Query(q): Query<RetroListQuery>,
) -> ApiResult<Vec<kvikk_core::RetroItem>> {
    let project_id = match q.project_id {
        Some(id) => id,
        None => state.store.ensure_default_project().await?.id,
    };
    Ok(Json(
        state
            .store
            .list_retro_items(&project_id, q.sprint_id.as_deref())
            .await?,
    ))
}

async fn create_retro(
    State(state): State<AppState>,
    Json(input): Json<CreateRetroInput>,
) -> ApiResult<kvikk_core::RetroItem> {
    let item = state.store.create_retro_item(input).await?;
    state.notify("retro_created");
    Ok(Json(item))
}

async fn vote_retro(
    State(state): State<AppState>,
    Path(retro_id): Path<String>,
) -> ApiResult<kvikk_core::RetroItem> {
    let item = state.store.vote_retro_item(&retro_id).await?;
    state.notify("retro_voted");
    Ok(Json(item))
}

async fn delete_retro(
    State(state): State<AppState>,
    Path(retro_id): Path<String>,
) -> Result<StatusCode, AppError> {
    state.store.delete_retro_item(&retro_id).await?;
    state.notify("retro_deleted");
    Ok(StatusCode::NO_CONTENT)
}

async fn convert_retro(
    State(state): State<AppState>,
    Path(retro_id): Path<String>,
) -> ApiResult<kvikk_core::IssueDetail> {
    let detail = state.store.convert_retro_to_issue(&retro_id).await?;
    state.notify("retro_converted");
    Ok(Json(detail))
}

/// GitHub PR webhook auto-transitions:
/// - PR opened / ready_for_review -> in_review
/// - PR closed + merged -> done
///
/// Verifies X-Hub-Signature-256 when KVIKK_GITHUB_WEBHOOK_SECRET is configured.
async fn github_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> ApiResult<Value> {
    if let Ok(secret) = std::env::var("KVIKK_GITHUB_WEBHOOK_SECRET")
        && !secret.is_empty()
    {
        let sig_hdr = headers
            .get("x-hub-signature-256")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("sha256="))
            .ok_or_else(|| KvikkError::Forbidden("missing x-hub-signature-256".into()))?;

        let provided = hex::decode(sig_hdr)
            .map_err(|_| KvikkError::Forbidden("malformed webhook signature".into()))?;
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
            .map_err(|_| KvikkError::Forbidden("invalid webhook secret".into()))?;
        mac.update(&body);
        mac.verify_slice(&provided)
            .map_err(|_| KvikkError::Forbidden("invalid webhook signature".into()))?;
    }

    let event = headers
        .get("x-github-event")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if event != "pull_request" {
        return Ok(Json(json!({ "ignored": true, "event": event })));
    }

    let payload: Value = serde_json::from_slice(&body)
        .map_err(|e| KvikkError::Validation(format!("invalid json: {e}")))?;

    let action = payload.get("action").and_then(Value::as_str).unwrap_or("");
    let pr = payload.get("pull_request");
    let merged = pr
        .and_then(|p| p.get("merged"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let target_status = match (action, merged) {
        ("opened" | "ready_for_review", _) => Some(IssueStatus::InReview),
        ("closed", true) => Some(IssueStatus::Done),
        _ => None,
    };

    let Some(next_status) = target_status else {
        return Ok(Json(json!({ "updated": [] })));
    };

    let combined = format!(
        "{} {} {}",
        pr.and_then(|p| p.get("title"))
            .and_then(Value::as_str)
            .unwrap_or(""),
        pr.and_then(|p| p.get("body"))
            .and_then(Value::as_str)
            .unwrap_or(""),
        pr.and_then(|p| p.get("head"))
            .and_then(|h| h.get("ref"))
            .and_then(Value::as_str)
            .unwrap_or(""),
    );

    let mut updated = Vec::new();
    for key in extract_issue_keys(&combined) {
        if state
            .store
            .update_issue(
                &key,
                UpdateIssueInput {
                    title: None,
                    description: None,
                    status: Some(next_status),
                    priority: None,
                    sprint_id: None,
                    tags: None,
                    assignee_dev: None,
                    assignee_reviewer: None,
                    assignee_qa: None,
                    story_points: None,
                    expected_updated_at: None,
                    actor: Some("github-pr".into()),
                },
                false,
            )
            .await
            .is_ok()
        {
            updated.push(key);
        }
    }

    if !updated.is_empty() {
        state.notify("github_pr");
    }

    Ok(Json(json!({ "updated": updated, "status": next_status })))
}

fn extract_issue_keys(text: &str) -> Vec<String> {
    let mut keys = Vec::new();
    for raw in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
        let Some((prefix, num)) = raw.split_once('-') else {
            continue;
        };
        if !prefix.is_empty()
            && prefix.len() <= 8
            && prefix.chars().all(|c| c.is_ascii_alphanumeric())
            && !num.is_empty()
            && num.chars().all(|c| c.is_ascii_digit())
        {
            let normalized = format!("{}-{num}", prefix.to_ascii_uppercase());
            if !keys.contains(&normalized) {
                keys.push(normalized);
            }
        }
    }
    keys
}

async fn serve_spa(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let asset = if !path.is_empty() {
        WebAssets::get(path)
    } else {
        None
    };

    match asset.or_else(|| WebAssets::get("index.html")) {
        Some(content) => {
            let mime = if !path.is_empty() && WebAssets::get(path).is_some() {
                mime_guess::from_path(path).first_or_octet_stream()
            } else {
                mime_guess::mime::TEXT_HTML
            };
            (
                [(header::CONTENT_TYPE, mime.as_ref())],
                content.data.into_owned(),
            )
                .into_response()
        }
        None => (StatusCode::NOT_FOUND, "UI bundle missing").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::extract_issue_keys;

    #[test]
    fn extracts_deduplicated_issue_keys_from_pr_text() {
        let keys = extract_issue_keys("feat/kvk-12-wal: Closes KVK-12 and fixes API-4");
        assert_eq!(keys, vec!["KVK-12", "API-4"]);
    }
}
