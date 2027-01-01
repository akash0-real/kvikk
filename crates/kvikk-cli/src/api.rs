use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, Uri, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use kvikk_core::{
    CreateIssueInput, CreateProjectInput, CreateSprintInput, IssueStatus, KvikkError, KvikkStore,
    MoveIssueInput, UpdateIssueInput,
};
use rust_embed::Embed;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

use crate::mcp::{self, RpcRequest};

#[derive(Embed)]
#[folder = "../../web/dist/"]
struct WebAssets;

#[derive(Clone)]
struct AppState {
    store: KvikkStore,
    tx: broadcast::Sender<String>,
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

pub fn router(store: KvikkStore) -> Router {
    let (tx, _) = broadcast::channel(64);
    let state = AppState { store, tx };

    let api = Router::new()
        .route("/health", get(health))
        .route("/events", get(sse_events))
        .route("/projects", get(list_projects).post(create_project))
        .route("/projects/{project_id}/sprints", get(list_sprints))
        .route("/sprints", post(create_sprint))
        .route("/sprints/{sprint_id}/start", post(start_sprint))
        .route("/sprints/{sprint_id}/complete", post(complete_sprint))
        .route("/issues", get(list_issues).post(create_issue))
        .route("/issues/{key_or_id}", get(get_issue).patch(update_issue))
        .route("/issues/{key_or_id}/move", post(move_issue))
        .route("/issues/{key_or_id}/claim", post(claim_issue))
        .route("/issues/{key_or_id}/release", post(release_issue))
        .route("/issues/{key_or_id}/dod", post(add_dod))
        .route("/dod/{dod_id}", patch(toggle_dod).delete(delete_dod))
        .route("/export", get(export_workspace));

    // shortcut: permissive CORS for local Vite dev proxy; restrict origin when adding OIDC auth.
    Router::new()
        .nest("/api", api)
        .route("/mcp", post(mcp_http_rw))
        .route("/mcp/readonly", post(mcp_http_ro))
        .fallback(serve_spa)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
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

async fn export_workspace(State(state): State<AppState>) -> ApiResult<kvikk_core::WorkspaceExport> {
    Ok(Json(state.store.export_workspace().await?))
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
