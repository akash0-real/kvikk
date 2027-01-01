use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use kvikk_core::{
    CreateIssueInput, CreateProjectInput, CreateSprintInput, IssueStatus, KvikkError, KvikkStore,
    MoveIssueInput, UpdateIssueInput,
};
use rust_embed::Embed;
use serde::Deserialize;
use serde_json::json;
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;

#[derive(Embed)]
#[folder = "../../web/dist/"]
struct WebAssets;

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
    let api = Router::new()
        .route("/health", get(health))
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

    // shortcut: permissive CORS for local Vite dev proxy; restrict origin in Phase 2 self-hosted mode.
    Router::new()
        .nest("/api", api)
        .fallback(serve_spa)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(store)
}

pub async fn serve(store: KvikkStore, host: &str, port: u16) -> Result<(), std::io::Error> {
    let addr = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("Kvikk running at http://{addr}");
    axum::serve(listener, router(store)).await
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") }))
}

async fn list_projects(State(store): State<KvikkStore>) -> ApiResult<Vec<kvikk_core::Project>> {
    Ok(Json(store.list_projects().await?))
}

async fn create_project(
    State(store): State<KvikkStore>,
    Json(input): Json<CreateProjectInput>,
) -> ApiResult<kvikk_core::Project> {
    Ok(Json(store.create_project(input).await?))
}

async fn list_sprints(
    State(store): State<KvikkStore>,
    Path(project_id): Path<String>,
) -> ApiResult<Vec<kvikk_core::Sprint>> {
    Ok(Json(store.list_sprints(&project_id).await?))
}

async fn create_sprint(
    State(store): State<KvikkStore>,
    Json(input): Json<CreateSprintInput>,
) -> ApiResult<kvikk_core::Sprint> {
    Ok(Json(store.create_sprint(input).await?))
}

async fn start_sprint(
    State(store): State<KvikkStore>,
    Path(sprint_id): Path<String>,
) -> ApiResult<kvikk_core::Sprint> {
    Ok(Json(store.start_sprint(&sprint_id).await?))
}

async fn complete_sprint(
    State(store): State<KvikkStore>,
    Path(sprint_id): Path<String>,
    body: Option<Json<CompleteSprintBody>>,
) -> ApiResult<serde_json::Value> {
    let next_id = body.and_then(|b| b.0.next_sprint_id);
    let rolled = store
        .complete_sprint(&sprint_id, next_id.as_deref())
        .await?;
    Ok(Json(json!({ "rolled_over": rolled })))
}

async fn list_issues(
    State(store): State<KvikkStore>,
    Query(q): Query<ListIssuesQuery>,
) -> ApiResult<Vec<kvikk_core::Issue>> {
    let project_id = match q.project_id {
        Some(id) => id,
        None => store.ensure_default_project().await?.id,
    };

    if let Some(search) = q.q.as_deref().filter(|s| !s.trim().is_empty()) {
        return Ok(Json(store.search_issues(&project_id, search).await?));
    }

    let status = match q.status.as_deref() {
        Some(s) => Some(
            IssueStatus::parse(s)
                .ok_or_else(|| KvikkError::Validation(format!("invalid status: {s}")))?,
        ),
        None => None,
    };

    Ok(Json(
        store
            .list_issues(&project_id, status, q.sprint_id.as_deref(), q.backlog)
            .await?,
    ))
}

async fn create_issue(
    State(store): State<KvikkStore>,
    Json(input): Json<CreateIssueInput>,
) -> ApiResult<kvikk_core::IssueDetail> {
    Ok(Json(store.create_issue(input).await?))
}

async fn get_issue(
    State(store): State<KvikkStore>,
    Path(key_or_id): Path<String>,
) -> ApiResult<kvikk_core::IssueDetail> {
    Ok(Json(store.get_issue_by_key_or_id(&key_or_id).await?))
}

async fn update_issue(
    State(store): State<KvikkStore>,
    Path(key_or_id): Path<String>,
    Json(input): Json<UpdateIssueInput>,
) -> ApiResult<kvikk_core::IssueDetail> {
    Ok(Json(store.update_issue(&key_or_id, input, false).await?))
}

async fn move_issue(
    State(store): State<KvikkStore>,
    Path(key_or_id): Path<String>,
    Json(input): Json<MoveIssueInput>,
) -> ApiResult<kvikk_core::IssueDetail> {
    Ok(Json(store.move_issue(&key_or_id, input).await?))
}

async fn claim_issue(
    State(store): State<KvikkStore>,
    Path(key_or_id): Path<String>,
    Json(body): Json<ClaimBody>,
) -> ApiResult<kvikk_core::IssueDetail> {
    Ok(Json(
        store
            .claim_ticket(&key_or_id, &body.agent, body.ttl_ms)
            .await?,
    ))
}

async fn release_issue(
    State(store): State<KvikkStore>,
    Path(key_or_id): Path<String>,
) -> ApiResult<kvikk_core::IssueDetail> {
    Ok(Json(store.release_lease(&key_or_id, "human").await?))
}

async fn add_dod(
    State(store): State<KvikkStore>,
    Path(key_or_id): Path<String>,
    Json(body): Json<AddDodBody>,
) -> ApiResult<kvikk_core::DodItem> {
    Ok(Json(store.add_dod_item(&key_or_id, &body.label).await?))
}

async fn toggle_dod(
    State(store): State<KvikkStore>,
    Path(dod_id): Path<String>,
    Json(body): Json<ToggleDodBody>,
) -> ApiResult<kvikk_core::DodItem> {
    Ok(Json(
        store
            .toggle_dod_item(&dod_id, body.checked, body.proof, "human", false)
            .await?,
    ))
}

async fn delete_dod(
    State(store): State<KvikkStore>,
    Path(dod_id): Path<String>,
) -> Result<StatusCode, AppError> {
    store.delete_dod_item(&dod_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn export_workspace(
    State(store): State<KvikkStore>,
) -> ApiResult<kvikk_core::WorkspaceExport> {
    Ok(Json(store.export_workspace().await?))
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
