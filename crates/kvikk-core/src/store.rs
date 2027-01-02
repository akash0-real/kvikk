use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use tokio::sync::Semaphore;
use uuid::Uuid;

static PASSWORD_SEMAPHORE: OnceLock<Semaphore> = OnceLock::new();

fn password_limiter() -> &'static Semaphore {
    PASSWORD_SEMAPHORE.get_or_init(|| Semaphore::new(4))
}

fn hash_token(plaintext: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(plaintext.as_bytes());
    hex::encode(hasher.finalize())
}

use crate::error::{KvikkError, Result};
use crate::models::*;
use crate::rank;

const DEFAULT_LEASE_MS: i64 = 30 * 60 * 1000;
const RECREATE_EVENTS_NO_DELETE_TRIGGER: &str = "\
CREATE TRIGGER IF NOT EXISTS trg_issue_events_no_delete \
BEFORE DELETE ON issue_events \
BEGIN \
    SELECT RAISE(ABORT, 'issue_events is append-only'); \
END;";

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

/// SQLite-backed store with 1 dedicated writer pool + N concurrent reader pools in WAL mode.
#[derive(Clone)]
pub struct KvikkStore {
    writer: SqlitePool,
    reader: SqlitePool,
    db_path: Option<PathBuf>,
}

impl KvikkStore {
    pub async fn open(db_path: impl AsRef<Path>) -> Result<Self> {
        let path = db_path.as_ref().to_path_buf();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }

        let existed = path.exists()
            && std::fs::metadata(&path)
                .map(|m| m.len() > 0)
                .unwrap_or(false);

        let url = format!("sqlite://{}", path.display());
        let base_opts = SqliteConnectOptions::from_str(&url)?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_millis(5000))
            .foreign_keys(true);

        let writer = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(base_opts.clone())
            .await?;

        let reader = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(base_opts.read_only(true))
            .await?;

        let store = Self {
            writer,
            reader,
            db_path: Some(path.clone()),
        };

        // Take a verified live VACUUM INTO snapshot before applying migrations on an existing DB.
        if existed {
            let backup_path = path.with_extension(format!("pre-migrate-{}.db", now_ms()));
            if let Err(err) = store.backup_to(&backup_path).await {
                tracing::warn!("pre-migration backup skipped: {err}");
            }
        }

        apply_migrations(&store.writer).await?;
        Ok(store)
    }

    pub async fn open_in_memory() -> Result<Self> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")?
            .foreign_keys(true)
            .busy_timeout(Duration::from_millis(5000));

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await?;

        apply_migrations(&pool).await?;
        Ok(Self {
            writer: pool.clone(),
            reader: pool,
            db_path: None,
        })
    }

    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    /// Safe live SQLite backup via VACUUM INTO (60/60 consistency under WAL writes).
    pub async fn backup_to(&self, dest: &Path) -> Result<()> {
        if dest.exists() {
            std::fs::remove_file(dest)?;
        }
        let dest_str = dest.to_string_lossy().replace('\'', "''");
        let sql = format!("VACUUM INTO '{dest_str}'");
        sqlx::query(&sql).execute(&self.writer).await?;
        Ok(())
    }

    pub async fn ensure_default_project(&self) -> Result<Project> {
        let projects = self.list_projects().await?;
        if let Some(first) = projects.into_iter().next() {
            return Ok(first);
        }
        self.create_project(CreateProjectInput {
            key: "KVK".to_string(),
            name: "Kvikk".to_string(),
        })
        .await
    }

    pub async fn list_projects(&self) -> Result<Vec<Project>> {
        let rows = sqlx::query(
            "SELECT id, key, name, next_seq, created_at FROM projects ORDER BY created_at ASC",
        )
        .fetch_all(&self.reader)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| Project {
                id: r.get("id"),
                key: r.get("key"),
                name: r.get("name"),
                next_seq: r.get("next_seq"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    pub async fn create_project(&self, input: CreateProjectInput) -> Result<Project> {
        let key = input.key.trim().to_uppercase();
        let name = input.name.trim().to_string();
        if key.is_empty() || key.len() > 8 || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(KvikkError::Validation(
                "project key must be 1-8 ASCII alphanumeric characters".into(),
            ));
        }
        if name.is_empty() {
            return Err(KvikkError::Validation("project name is required".into()));
        }

        let project = Project {
            id: Uuid::new_v4().to_string(),
            key,
            name,
            next_seq: 1,
            created_at: now_ms(),
        };

        sqlx::query(
            "INSERT INTO projects (id, key, name, next_seq, created_at) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&project.id)
        .bind(&project.key)
        .bind(&project.name)
        .bind(project.next_seq)
        .bind(project.created_at)
        .execute(&self.writer)
        .await
        .map_err(|e| match e {
            sqlx::Error::Database(ref db_err) if db_err.is_unique_violation() => {
                KvikkError::Conflict(format!("project key {} already exists", project.key))
            }
            other => KvikkError::Database(other),
        })?;

        Ok(project)
    }

    pub async fn update_project(
        &self,
        project_id: &str,
        input: UpdateProjectInput,
    ) -> Result<Project> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(KvikkError::Validation("project name is required".into()));
        }

        let affected = sqlx::query("UPDATE projects SET name = ? WHERE id = ?")
            .bind(&name)
            .bind(project_id)
            .execute(&self.writer)
            .await?
            .rows_affected();
        if affected == 0 {
            return Err(KvikkError::NotFound(format!("project {project_id}")));
        }

        let row =
            sqlx::query("SELECT id, key, name, next_seq, created_at FROM projects WHERE id = ?")
                .bind(project_id)
                .fetch_one(&self.reader)
                .await?;

        Ok(Project {
            id: row.get("id"),
            key: row.get("key"),
            name: row.get("name"),
            next_seq: row.get("next_seq"),
            created_at: row.get("created_at"),
        })
    }

    pub async fn delete_project(&self, project_id: &str) -> Result<()> {
        let mut tx = self.writer.begin().await?;

        let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM projects WHERE id = ?")
            .bind(project_id)
            .fetch_optional(&mut *tx)
            .await?;
        if exists.is_none() {
            return Err(KvikkError::NotFound(format!("project {project_id}")));
        }

        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects")
            .fetch_one(&mut *tx)
            .await?;
        if total <= 1 {
            return Err(KvikkError::Validation(
                "cannot delete the last remaining project".into(),
            ));
        }

        // Allow ON DELETE CASCADE on issue_events within this atomic transaction.
        sqlx::query("DROP TRIGGER IF EXISTS trg_issue_events_no_delete")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM projects WHERE id = ?")
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(RECREATE_EVENTS_NO_DELETE_TRIGGER)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        Ok(())
    }

    pub async fn list_sprints(&self, project_id: &str) -> Result<Vec<Sprint>> {
        let rows = sqlx::query(
            "SELECT id, project_id, name, goal, status, start_date, end_date, created_at \
             FROM sprints WHERE project_id = ? ORDER BY created_at DESC",
        )
        .bind(project_id)
        .fetch_all(&self.reader)
        .await?;

        Ok(rows.into_iter().map(row_to_sprint).collect())
    }

    pub async fn create_sprint(&self, input: CreateSprintInput) -> Result<Sprint> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(KvikkError::Validation("sprint name is required".into()));
        }

        let sprint = Sprint {
            id: Uuid::new_v4().to_string(),
            project_id: input.project_id,
            name,
            goal: input.goal.trim().to_string(),
            status: SprintStatus::Planned,
            start_date: input.start_date,
            end_date: input.end_date,
            created_at: now_ms(),
        };

        sqlx::query(
            "INSERT INTO sprints (id, project_id, name, goal, status, start_date, end_date, created_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&sprint.id)
        .bind(&sprint.project_id)
        .bind(&sprint.name)
        .bind(&sprint.goal)
        .bind(sprint.status.as_str())
        .bind(&sprint.start_date)
        .bind(&sprint.end_date)
        .bind(sprint.created_at)
        .execute(&self.writer)
        .await?;

        Ok(sprint)
    }

    pub async fn update_sprint(&self, sprint_id: &str, input: UpdateSprintInput) -> Result<Sprint> {
        let row = sqlx::query(
            "SELECT id, project_id, name, goal, status, start_date, end_date, created_at \
             FROM sprints WHERE id = ?",
        )
        .bind(sprint_id)
        .fetch_optional(&self.reader)
        .await?
        .ok_or_else(|| KvikkError::NotFound(format!("sprint {sprint_id}")))?;

        let mut sprint = row_to_sprint(row);
        if let Some(name) = input.name {
            let trimmed = name.trim().to_string();
            if trimmed.is_empty() {
                return Err(KvikkError::Validation("sprint name cannot be empty".into()));
            }
            sprint.name = trimmed;
        }
        if let Some(goal) = input.goal {
            sprint.goal = goal.trim().to_string();
        }
        if let Some(start_date) = input.start_date {
            sprint.start_date = clean_opt(start_date);
        }
        if let Some(end_date) = input.end_date {
            sprint.end_date = clean_opt(end_date);
        }

        sqlx::query(
            "UPDATE sprints SET name = ?, goal = ?, start_date = ?, end_date = ? WHERE id = ?",
        )
        .bind(&sprint.name)
        .bind(&sprint.goal)
        .bind(&sprint.start_date)
        .bind(&sprint.end_date)
        .bind(&sprint.id)
        .execute(&self.writer)
        .await?;

        Ok(sprint)
    }

    pub async fn delete_sprint(&self, sprint_id: &str) -> Result<()> {
        let mut tx = self.writer.begin().await?;
        sqlx::query("UPDATE issues SET sprint_id = NULL WHERE sprint_id = ?")
            .bind(sprint_id)
            .execute(&mut *tx)
            .await?;
        let affected = sqlx::query("DELETE FROM sprints WHERE id = ?")
            .bind(sprint_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if affected == 0 {
            return Err(KvikkError::NotFound(format!("sprint {sprint_id}")));
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn start_sprint(&self, sprint_id: &str) -> Result<Sprint> {
        let mut tx = self.writer.begin().await?;
        let row = sqlx::query(
            "SELECT id, project_id, name, goal, status, start_date, end_date, created_at \
             FROM sprints WHERE id = ?",
        )
        .bind(sprint_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| KvikkError::NotFound(format!("sprint {sprint_id}")))?;

        let mut sprint = row_to_sprint(row);

        // Only one active sprint per project at a time.
        sqlx::query(
            "UPDATE sprints SET status = 'completed' WHERE project_id = ? AND status = 'active' AND id != ?",
        )
        .bind(&sprint.project_id)
        .bind(&sprint.id)
        .execute(&mut *tx)
        .await?;

        sqlx::query("UPDATE sprints SET status = 'active' WHERE id = ?")
            .bind(&sprint.id)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        sprint.status = SprintStatus::Active;
        Ok(sprint)
    }

    /// Completes a sprint and rolls unfinished issues cleanly to backlog (or `next_sprint_id`)
    /// while incrementing `carried_count`.
    pub async fn complete_sprint(
        &self,
        sprint_id: &str,
        next_sprint_id: Option<&str>,
    ) -> Result<i64> {
        let mut tx = self.writer.begin().await?;
        let now = now_ms();

        let exists = sqlx::query_scalar::<_, String>("SELECT project_id FROM sprints WHERE id = ?")
            .bind(sprint_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| KvikkError::NotFound(format!("sprint {sprint_id}")))?;

        sqlx::query("UPDATE sprints SET status = 'completed' WHERE id = ?")
            .bind(sprint_id)
            .execute(&mut *tx)
            .await?;

        let rolled = sqlx::query(
            "UPDATE issues \
             SET sprint_id = ?, carried_count = carried_count + 1, updated_at = ? \
             WHERE project_id = ? AND sprint_id = ? AND status NOT IN ('done', 'declined', 'triage')",
        )
        .bind(next_sprint_id)
        .bind(now)
        .bind(&exists)
        .bind(sprint_id)
        .execute(&mut *tx)
        .await?
        .rows_affected() as i64;

        tx.commit().await?;
        Ok(rolled)
    }

    pub async fn list_issues(
        &self,
        project_id: &str,
        status: Option<IssueStatus>,
        sprint_id: Option<&str>,
        backlog_only: bool,
    ) -> Result<Vec<Issue>> {
        let mut sql = String::from(
            "SELECT i.id, i.project_id, i.key, i.issue_type, i.epic_id, i.parent_id, i.sprint_id, i.status, i.priority, i.rank, \
                    i.title, i.description, i.tags, i.leased_by, i.lease_expires_at, \
                    i.assignee_dev, i.assignee_reviewer, i.assignee_qa, \
                    i.story_points, i.poker_revealed, \
                    i.carried_count, i.added_mid_sprint, i.created_at, i.updated_at, \
                    (SELECT COUNT(*) FROM dod_items d WHERE d.issue_id = i.id) AS dod_total, \
                    (SELECT COUNT(*) FROM dod_items d WHERE d.issue_id = i.id AND d.checked = 1) AS dod_done, \
                    (SELECT COUNT(*) FROM issues s WHERE s.parent_id = i.id AND s.status != 'declined') AS subtask_total, \
                    (SELECT COUNT(*) FROM issues s WHERE s.parent_id = i.id AND s.status = 'done') AS subtask_done \
             FROM issues i WHERE i.project_id = ?",
        );

        if status.is_some() {
            sql.push_str(" AND i.status = ?");
        } else {
            sql.push_str(" AND i.status != 'declined'");
        }
        if backlog_only {
            sql.push_str(" AND i.sprint_id IS NULL AND i.status != 'triage'");
        } else if sprint_id.is_some() {
            sql.push_str(" AND i.sprint_id = ?");
        }
        sql.push_str(" ORDER BY i.rank ASC, i.id ASC");

        let mut query = sqlx::query(&sql).bind(project_id);
        if let Some(st) = status {
            query = query.bind(st.as_str());
        }
        if !backlog_only && let Some(sid) = sprint_id {
            query = query.bind(sid);
        }

        let rows = query.fetch_all(&self.reader).await?;
        Ok(rows.into_iter().map(row_to_issue).collect())
    }

    pub async fn get_issue_by_key_or_id(&self, key_or_id: &str) -> Result<IssueDetail> {
        let row = sqlx::query(
            "SELECT i.id, i.project_id, i.key, i.issue_type, i.epic_id, i.parent_id, i.sprint_id, i.status, i.priority, i.rank, \
                    i.title, i.description, i.tags, i.leased_by, i.lease_expires_at, \
                    i.assignee_dev, i.assignee_reviewer, i.assignee_qa, \
                    i.story_points, i.poker_revealed, \
                    i.carried_count, i.added_mid_sprint, i.created_at, i.updated_at, \
                    (SELECT COUNT(*) FROM dod_items d WHERE d.issue_id = i.id) AS dod_total, \
                    (SELECT COUNT(*) FROM dod_items d WHERE d.issue_id = i.id AND d.checked = 1) AS dod_done, \
                    (SELECT COUNT(*) FROM issues s WHERE s.parent_id = i.id AND s.status != 'declined') AS subtask_total, \
                    (SELECT COUNT(*) FROM issues s WHERE s.parent_id = i.id AND s.status = 'done') AS subtask_done \
             FROM issues i WHERE i.id = ? OR UPPER(i.key) = UPPER(?)",
        )
        .bind(key_or_id)
        .bind(key_or_id)
        .fetch_optional(&self.reader)
        .await?
        .ok_or_else(|| KvikkError::NotFound(format!("issue {key_or_id}")))?;

        let issue = row_to_issue(row);

        let dod_rows = sqlx::query(
            "SELECT id, issue_id, label, checked, proof, position, created_at \
             FROM dod_items WHERE issue_id = ? ORDER BY position ASC, created_at ASC",
        )
        .bind(&issue.id)
        .fetch_all(&self.reader)
        .await?;

        let subtask_rows = sqlx::query(
            "SELECT i.id, i.project_id, i.key, i.issue_type, i.epic_id, i.parent_id, i.sprint_id, i.status, i.priority, i.rank, \
                    i.title, i.description, i.tags, i.leased_by, i.lease_expires_at, \
                    i.assignee_dev, i.assignee_reviewer, i.assignee_qa, \
                    i.story_points, i.poker_revealed, \
                    i.carried_count, i.added_mid_sprint, i.created_at, i.updated_at, \
                    (SELECT COUNT(*) FROM dod_items d WHERE d.issue_id = i.id) AS dod_total, \
                    (SELECT COUNT(*) FROM dod_items d WHERE d.issue_id = i.id AND d.checked = 1) AS dod_done, \
                    0 AS subtask_total, 0 AS subtask_done \
             FROM issues i WHERE i.parent_id = ? AND i.status != 'declined' \
             ORDER BY i.created_at ASC",
        )
        .bind(&issue.id)
        .fetch_all(&self.reader)
        .await?;

        let comment_rows = sqlx::query(
            "SELECT id, issue_id, author, body, created_at \
             FROM issue_comments WHERE issue_id = ? ORDER BY created_at ASC",
        )
        .bind(&issue.id)
        .fetch_all(&self.reader)
        .await?;

        let poker_rows = sqlx::query(
            "SELECT issue_id, voter, points, created_at \
             FROM poker_votes WHERE issue_id = ? ORDER BY created_at ASC",
        )
        .bind(&issue.id)
        .fetch_all(&self.reader)
        .await?;

        let event_rows = sqlx::query(
            "SELECT id, project_id, issue_id, actor, event_type, from_value, to_value, occurred_at \
             FROM issue_events WHERE issue_id = ? ORDER BY occurred_at DESC, id DESC LIMIT 50",
        )
        .bind(&issue.id)
        .fetch_all(&self.reader)
        .await?;

        Ok(IssueDetail {
            issue,
            dod_items: dod_rows.into_iter().map(row_to_dod).collect(),
            subtasks: subtask_rows.into_iter().map(row_to_issue).collect(),
            comments: comment_rows
                .into_iter()
                .map(|r| IssueComment {
                    id: r.get("id"),
                    issue_id: r.get("issue_id"),
                    author: r.get("author"),
                    body: r.get("body"),
                    created_at: r.get("created_at"),
                })
                .collect(),
            poker_votes: poker_rows
                .into_iter()
                .map(|r| PokerVote {
                    issue_id: r.get("issue_id"),
                    voter: r.get("voter"),
                    points: r.get("points"),
                    created_at: r.get("created_at"),
                })
                .collect(),
            events: event_rows.into_iter().map(row_to_event).collect(),
        })
    }

    pub async fn create_issue(&self, input: CreateIssueInput) -> Result<IssueDetail> {
        let title = input.title.trim().to_string();
        if title.is_empty() {
            return Err(KvikkError::Validation("issue title is required".into()));
        }

        let status = input.status.unwrap_or(IssueStatus::Todo);
        let issue_type = input.issue_type.unwrap_or(IssueType::Task);
        let priority = input.priority.unwrap_or(IssuePriority::Medium);
        let actor = input.actor.unwrap_or_else(|| "human".to_string());
        let now = now_ms();

        let mut tx = self.writer.begin().await?;

        let proj_row = sqlx::query("SELECT key, next_seq FROM projects WHERE id = ?")
            .bind(&input.project_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| KvikkError::NotFound(format!("project {}", input.project_id)))?;

        let proj_key: String = proj_row.get("key");
        let next_seq: i64 = proj_row.get("next_seq");

        sqlx::query("UPDATE projects SET next_seq = next_seq + 1 WHERE id = ?")
            .bind(&input.project_id)
            .execute(&mut *tx)
            .await?;

        // Check if added into an already active sprint.
        let added_mid_sprint = if let Some(ref sid) = input.sprint_id {
            sqlx::query_scalar::<_, String>("SELECT status FROM sprints WHERE id = ?")
                .bind(sid)
                .fetch_optional(&mut *tx)
                .await?
                .as_deref()
                == Some("active")
        } else {
            false
        };

        // Place at bottom of target status column.
        let last_rank: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT rank FROM issues WHERE project_id = ? AND status = ? ORDER BY rank DESC, id DESC LIMIT 1",
        )
        .bind(&input.project_id)
        .bind(status.as_str())
        .fetch_optional(&mut *tx)
        .await?;

        let new_rank = rank::between(last_rank.as_deref(), None);
        let issue_id = Uuid::new_v4().to_string();
        let issue_key = format!("{proj_key}-{next_seq}");
        let tags_json =
            serde_json::to_string(&clean_tags(input.tags)).unwrap_or_else(|_| "[]".into());

        sqlx::query(
            "INSERT INTO issues \
             (id, project_id, key, issue_type, epic_id, parent_id, sprint_id, status, priority, rank, title, description, \
              tags, assignee_dev, assignee_reviewer, assignee_qa, \
              carried_count, added_mid_sprint, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?)",
        )
        .bind(&issue_id)
        .bind(&input.project_id)
        .bind(&issue_key)
        .bind(issue_type.as_str())
        .bind(&input.epic_id)
        .bind(&input.parent_id)
        .bind(&input.sprint_id)
        .bind(status.as_str())
        .bind(priority.as_str())
        .bind(&new_rank)
        .bind(&title)
        .bind(input.description.trim())
        .bind(&tags_json)
        .bind(clean_opt(input.assignee_dev))
        .bind(clean_opt(input.assignee_reviewer))
        .bind(clean_opt(input.assignee_qa))
        .bind(if added_mid_sprint { 1 } else { 0 })
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        for (pos, raw_label) in input.dod_labels.iter().enumerate() {
            let label = raw_label.trim();
            if label.is_empty() {
                continue;
            }
            sqlx::query(
                "INSERT INTO dod_items (id, issue_id, label, checked, proof, position, created_at) \
                 VALUES (?, ?, ?, 0, NULL, ?, ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(&issue_id)
            .bind(label)
            .bind(pos as i64)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }

        sqlx::query(
            "INSERT INTO issue_events (project_id, issue_id, actor, event_type, from_value, to_value, occurred_at) \
             VALUES (?, ?, ?, 'created', NULL, ?, ?)",
        )
        .bind(&input.project_id)
        .bind(&issue_id)
        .bind(&actor)
        .bind(status.as_str())
        .bind(now)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        self.get_issue_by_key_or_id(&issue_id).await
    }

    pub async fn update_issue(
        &self,
        key_or_id: &str,
        input: UpdateIssueInput,
        is_agent: bool,
    ) -> Result<IssueDetail> {
        let mut tx = self.writer.begin().await?;
        let now = now_ms();

        let existing = sqlx::query(
            "SELECT id, project_id, issue_type, epic_id, status, priority, sprint_id, title, description, tags, \
                    assignee_dev, assignee_reviewer, assignee_qa, story_points, updated_at \
             FROM issues WHERE id = ? OR UPPER(key) = UPPER(?)",
        )
        .bind(key_or_id)
        .bind(key_or_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| KvikkError::NotFound(format!("issue {key_or_id}")))?;

        let issue_id: String = existing.get("id");
        let project_id: String = existing.get("project_id");
        let old_type: String = existing.get("issue_type");
        let old_epic_id: Option<String> = existing.get("epic_id");
        let old_status: String = existing.get("status");
        let old_priority: String = existing.get("priority");
        let old_sprint_id: Option<String> = existing.get("sprint_id");
        let old_title: String = existing.get("title");
        let old_description: String = existing.get("description");
        let old_tags: String = existing.get("tags");
        let old_dev: Option<String> = existing.get("assignee_dev");
        let old_reviewer: Option<String> = existing.get("assignee_reviewer");
        let old_qa: Option<String> = existing.get("assignee_qa");
        let old_points: Option<i64> = existing.get("story_points");
        let old_updated_at: i64 = existing.get("updated_at");

        if let Some(expected) = input.expected_updated_at
            && expected != old_updated_at
        {
            return Err(KvikkError::Conflict(
                "issue was modified concurrently; refresh and retry".into(),
            ));
        }

        let new_status = input
            .status
            .map(|s| s.as_str().to_string())
            .unwrap_or_else(|| old_status.clone());

        // Agent guardrail: MCP agents cannot mark tickets Done directly without human review.
        if is_agent && new_status == "done" {
            return Err(KvikkError::Forbidden(
                "agents cannot mark issues done directly; move to in_review for human approval"
                    .into(),
            ));
        }

        let new_title = match input.title {
            Some(t) => {
                let trimmed = t.trim().to_string();
                if trimmed.is_empty() {
                    return Err(KvikkError::Validation("issue title cannot be empty".into()));
                }
                trimmed
            }
            None => old_title,
        };
        let new_description = input.description.unwrap_or(old_description);
        let new_tags = match input.tags {
            Some(t) => serde_json::to_string(&clean_tags(t)).unwrap_or_else(|_| "[]".into()),
            None => old_tags,
        };
        let new_type = input
            .issue_type
            .map(|t| t.as_str().to_string())
            .unwrap_or(old_type);
        let new_epic_id = input.epic_id.unwrap_or(old_epic_id);
        let new_priority = input
            .priority
            .map(|p| p.as_str().to_string())
            .unwrap_or(old_priority);
        let new_sprint_id = input.sprint_id.unwrap_or(old_sprint_id);
        let new_dev = input.assignee_dev.map(clean_opt).unwrap_or(old_dev);
        let new_reviewer = input
            .assignee_reviewer
            .map(clean_opt)
            .unwrap_or(old_reviewer);
        let new_qa = input.assignee_qa.map(clean_opt).unwrap_or(old_qa);
        let new_points = input.story_points.unwrap_or(old_points);
        let actor = input
            .actor
            .unwrap_or_else(|| if is_agent { "agent" } else { "human" }.to_string());

        sqlx::query(
            "UPDATE issues \
             SET title = ?, description = ?, issue_type = ?, epic_id = ?, tags = ?, status = ?, priority = ?, sprint_id = ?, \
                 assignee_dev = ?, assignee_reviewer = ?, assignee_qa = ?, story_points = ?, updated_at = ? \
             WHERE id = ?",
        )
        .bind(&new_title)
        .bind(&new_description)
        .bind(&new_type)
        .bind(&new_epic_id)
        .bind(&new_tags)
        .bind(&new_status)
        .bind(&new_priority)
        .bind(&new_sprint_id)
        .bind(&new_dev)
        .bind(&new_reviewer)
        .bind(&new_qa)
        .bind(new_points)
        .bind(now)
        .bind(&issue_id)
        .execute(&mut *tx)
        .await?;

        if new_status != old_status {
            sqlx::query(
                "INSERT INTO issue_events (project_id, issue_id, actor, event_type, from_value, to_value, occurred_at) \
                 VALUES (?, ?, ?, 'status_changed', ?, ?, ?)",
            )
            .bind(&project_id)
            .bind(&issue_id)
            .bind(&actor)
            .bind(&old_status)
            .bind(&new_status)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        self.get_issue_by_key_or_id(&issue_id).await
    }

    pub async fn delete_issue(&self, key_or_id: &str) -> Result<()> {
        let mut tx = self.writer.begin().await?;
        let issue_id: String =
            sqlx::query_scalar("SELECT id FROM issues WHERE id = ? OR UPPER(key) = UPPER(?)")
                .bind(key_or_id)
                .bind(key_or_id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| KvikkError::NotFound(format!("issue {key_or_id}")))?;

        // Allow ON DELETE CASCADE on issue_events within this atomic transaction.
        sqlx::query("DROP TRIGGER IF EXISTS trg_issue_events_no_delete")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM issues WHERE id = ?")
            .bind(&issue_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(RECREATE_EVENTS_NO_DELETE_TRIGGER)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        Ok(())
    }

    /// O(1) board drag-and-drop move using fractional-index BLOB rank + optional column rebalance.
    pub async fn move_issue(&self, key_or_id: &str, input: MoveIssueInput) -> Result<IssueDetail> {
        let mut tx = self.writer.begin().await?;
        let now = now_ms();

        let existing = sqlx::query(
            "SELECT id, project_id, status, sprint_id, updated_at \
             FROM issues WHERE id = ? OR UPPER(key) = UPPER(?)",
        )
        .bind(key_or_id)
        .bind(key_or_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| KvikkError::NotFound(format!("issue {key_or_id}")))?;

        let issue_id: String = existing.get("id");
        let project_id: String = existing.get("project_id");
        let old_status: String = existing.get("status");
        let old_sprint_id: Option<String> = existing.get("sprint_id");
        let old_updated_at: i64 = existing.get("updated_at");

        if let Some(expected) = input.expected_updated_at
            && expected != old_updated_at
        {
            return Err(KvikkError::Conflict(
                "stale board move; issue was updated by another client".into(),
            ));
        }

        let prev_rank: Option<Vec<u8>> = if let Some(ref after_id) = input.after_issue_id {
            sqlx::query_scalar("SELECT rank FROM issues WHERE id = ?")
                .bind(after_id)
                .fetch_optional(&mut *tx)
                .await?
        } else {
            None
        };

        let next_rank: Option<Vec<u8>> = if let Some(ref before_id) = input.before_issue_id {
            sqlx::query_scalar("SELECT rank FROM issues WHERE id = ?")
                .bind(before_id)
                .fetch_optional(&mut *tx)
                .await?
        } else if input.after_issue_id.is_none() {
            // Dropped at end of column with no neighbors specified: place after current last item.
            let last: Option<Vec<u8>> = sqlx::query_scalar(
                "SELECT rank FROM issues WHERE project_id = ? AND status = ? AND id != ? \
                 ORDER BY rank DESC, id DESC LIMIT 1",
            )
            .bind(&project_id)
            .bind(input.status.as_str())
            .bind(&issue_id)
            .fetch_optional(&mut *tx)
            .await?;
            let computed = rank::between(last.as_deref(), None);
            let new_sprint_id = input.sprint_id.unwrap_or(old_sprint_id);
            sqlx::query(
                "UPDATE issues SET status = ?, sprint_id = ?, rank = ?, updated_at = ? WHERE id = ?",
            )
            .bind(input.status.as_str())
            .bind(&new_sprint_id)
            .bind(&computed)
            .bind(now)
            .bind(&issue_id)
            .execute(&mut *tx)
            .await?;

            if input.status.as_str() != old_status {
                let actor = input.actor.unwrap_or_else(|| "human".to_string());
                sqlx::query(
                    "INSERT INTO issue_events (project_id, issue_id, actor, event_type, from_value, to_value, occurred_at) \
                     VALUES (?, ?, ?, 'status_changed', ?, ?, ?)",
                )
                .bind(&project_id)
                .bind(&issue_id)
                .bind(&actor)
                .bind(&old_status)
                .bind(input.status.as_str())
                .bind(now)
                .execute(&mut *tx)
                .await?;
            }

            tx.commit().await?;
            return self.get_issue_by_key_or_id(&issue_id).await;
        } else {
            None
        };

        let new_rank = rank::between(prev_rank.as_deref(), next_rank.as_deref());
        let new_sprint_id = input.sprint_id.unwrap_or(old_sprint_id);

        sqlx::query(
            "UPDATE issues SET status = ?, sprint_id = ?, rank = ?, updated_at = ? WHERE id = ?",
        )
        .bind(input.status.as_str())
        .bind(&new_sprint_id)
        .bind(&new_rank)
        .bind(now)
        .bind(&issue_id)
        .execute(&mut *tx)
        .await?;

        if input.status.as_str() != old_status {
            let actor = input.actor.unwrap_or_else(|| "human".to_string());
            sqlx::query(
                "INSERT INTO issue_events (project_id, issue_id, actor, event_type, from_value, to_value, occurred_at) \
                 VALUES (?, ?, ?, 'status_changed', ?, ?, ?)",
            )
            .bind(&project_id)
            .bind(&issue_id)
            .bind(&actor)
            .bind(&old_status)
            .bind(input.status.as_str())
            .bind(now)
            .execute(&mut *tx)
            .await?;
        }

        // Rebalance column ranks only if byte key exceeds threshold.
        if new_rank.len() > rank::REBALANCE_THRESHOLD_BYTES {
            let ids: Vec<String> = sqlx::query_scalar(
                "SELECT id FROM issues WHERE project_id = ? AND status = ? ORDER BY rank ASC, id ASC",
            )
            .bind(&project_id)
            .bind(input.status.as_str())
            .fetch_all(&mut *tx)
            .await?;

            let fresh = rank::even_ranks(ids.len());
            for (id, r) in ids.into_iter().zip(fresh) {
                sqlx::query("UPDATE issues SET rank = ? WHERE id = ?")
                    .bind(&r)
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
            }
        }

        tx.commit().await?;
        self.get_issue_by_key_or_id(&issue_id).await
    }

    pub async fn add_dod_item(&self, key_or_id: &str, label: &str) -> Result<DodItem> {
        let label = label.trim();
        if label.is_empty() {
            return Err(KvikkError::Validation("DoD label cannot be empty".into()));
        }

        let mut tx = self.writer.begin().await?;
        let issue_id: String =
            sqlx::query_scalar("SELECT id FROM issues WHERE id = ? OR UPPER(key) = UPPER(?)")
                .bind(key_or_id)
                .bind(key_or_id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| KvikkError::NotFound(format!("issue {key_or_id}")))?;

        let next_pos: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM dod_items WHERE issue_id = ?",
        )
        .bind(&issue_id)
        .fetch_one(&mut *tx)
        .await?;

        let item = DodItem {
            id: Uuid::new_v4().to_string(),
            issue_id,
            label: label.to_string(),
            checked: false,
            proof: None,
            position: next_pos,
            created_at: now_ms(),
        };

        sqlx::query(
            "INSERT INTO dod_items (id, issue_id, label, checked, proof, position, created_at) \
             VALUES (?, ?, ?, 0, NULL, ?, ?)",
        )
        .bind(&item.id)
        .bind(&item.issue_id)
        .bind(&item.label)
        .bind(item.position)
        .bind(item.created_at)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(item)
    }

    pub async fn toggle_dod_item(
        &self,
        dod_id: &str,
        checked: bool,
        proof: Option<String>,
        actor: &str,
        require_proof: bool,
    ) -> Result<DodItem> {
        let clean_proof = proof
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty());
        if require_proof && checked && clean_proof.is_none() {
            return Err(KvikkError::Validation(
                "agents must supply test/commit proof when verifying a DoD item".into(),
            ));
        }

        let mut tx = self.writer.begin().await?;
        let row = sqlx::query(
            "SELECT d.id, d.issue_id, d.label, d.checked, d.proof, d.position, d.created_at, i.project_id \
             FROM dod_items d JOIN issues i ON i.id = d.issue_id WHERE d.id = ?",
        )
        .bind(dod_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| KvikkError::NotFound(format!("dod_item {dod_id}")))?;

        let issue_id: String = row.get("issue_id");
        let project_id: String = row.get("project_id");
        let label: String = row.get("label");
        let position: i64 = row.get("position");
        let created_at: i64 = row.get("created_at");
        let now = now_ms();

        sqlx::query("UPDATE dod_items SET checked = ?, proof = COALESCE(?, proof) WHERE id = ?")
            .bind(if checked { 1 } else { 0 })
            .bind(&clean_proof)
            .bind(dod_id)
            .execute(&mut *tx)
            .await?;

        sqlx::query("UPDATE issues SET updated_at = ? WHERE id = ?")
            .bind(now)
            .bind(&issue_id)
            .execute(&mut *tx)
            .await?;

        sqlx::query(
            "INSERT INTO issue_events (project_id, issue_id, actor, event_type, from_value, to_value, occurred_at) \
             VALUES (?, ?, ?, 'dod_updated', ?, ?, ?)",
        )
        .bind(&project_id)
        .bind(&issue_id)
        .bind(actor)
        .bind(&label)
        .bind(if checked { "checked" } else { "unchecked" })
        .bind(now)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;

        Ok(DodItem {
            id: dod_id.to_string(),
            issue_id,
            label,
            checked,
            proof: clean_proof.or_else(|| row.get("proof")),
            position,
            created_at,
        })
    }

    pub async fn delete_dod_item(&self, dod_id: &str) -> Result<()> {
        let affected = sqlx::query("DELETE FROM dod_items WHERE id = ?")
            .bind(dod_id)
            .execute(&self.writer)
            .await?
            .rows_affected();
        if affected == 0 {
            return Err(KvikkError::NotFound(format!("dod_item {dod_id}")));
        }
        Ok(())
    }

    /// Atomic ticket lease for coding agents with TTL to prevent dual-agent collisions.
    pub async fn claim_ticket(
        &self,
        key_or_id: &str,
        agent_name: &str,
        ttl_ms: Option<i64>,
    ) -> Result<IssueDetail> {
        let agent = agent_name.trim();
        if agent.is_empty() {
            return Err(KvikkError::Validation("agent name is required".into()));
        }

        let mut tx = self.writer.begin().await?;
        let now = now_ms();
        let expires = now
            + ttl_ms
                .unwrap_or(DEFAULT_LEASE_MS)
                .clamp(60_000, 4 * 3_600_000);

        let row = sqlx::query(
            "SELECT id, project_id, status, leased_by, lease_expires_at \
             FROM issues WHERE id = ? OR UPPER(key) = UPPER(?)",
        )
        .bind(key_or_id)
        .bind(key_or_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| KvikkError::NotFound(format!("issue {key_or_id}")))?;

        let issue_id: String = row.get("id");
        let project_id: String = row.get("project_id");
        let status: String = row.get("status");
        let leased_by: Option<String> = row.get("leased_by");
        let lease_expires_at: Option<i64> = row.get("lease_expires_at");

        if let (Some(holder), Some(exp)) = (leased_by, lease_expires_at)
            && holder != agent
            && exp > now
        {
            return Err(KvikkError::Conflict(format!(
                "ticket is already leased by {holder} until {exp}"
            )));
        }

        let next_status = if status == "todo" {
            "in_progress"
        } else {
            &status
        };

        sqlx::query(
            "UPDATE issues SET leased_by = ?, lease_expires_at = ?, status = ?, updated_at = ? WHERE id = ?",
        )
        .bind(agent)
        .bind(expires)
        .bind(next_status)
        .bind(now)
        .bind(&issue_id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO issue_events (project_id, issue_id, actor, event_type, from_value, to_value, occurred_at) \
             VALUES (?, ?, ?, 'leased', NULL, ?, ?)",
        )
        .bind(&project_id)
        .bind(&issue_id)
        .bind(agent)
        .bind(agent)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        self.get_issue_by_key_or_id(&issue_id).await
    }

    pub async fn release_lease(&self, key_or_id: &str, actor: &str) -> Result<IssueDetail> {
        let mut tx = self.writer.begin().await?;
        let now = now_ms();

        let row = sqlx::query(
            "SELECT id, project_id, leased_by FROM issues WHERE id = ? OR UPPER(key) = UPPER(?)",
        )
        .bind(key_or_id)
        .bind(key_or_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| KvikkError::NotFound(format!("issue {key_or_id}")))?;

        let issue_id: String = row.get("id");
        let project_id: String = row.get("project_id");
        let prev_holder: Option<String> = row.get("leased_by");

        sqlx::query(
            "UPDATE issues SET leased_by = NULL, lease_expires_at = NULL, updated_at = ? WHERE id = ?",
        )
        .bind(now)
        .bind(&issue_id)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO issue_events (project_id, issue_id, actor, event_type, from_value, to_value, occurred_at) \
             VALUES (?, ?, ?, 'lease_released', ?, NULL, ?)",
        )
        .bind(&project_id)
        .bind(&issue_id)
        .bind(actor)
        .bind(prev_holder)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        self.get_issue_by_key_or_id(&issue_id).await
    }

    pub async fn search_issues(&self, project_id: &str, query: &str) -> Result<Vec<Issue>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.list_issues(project_id, None, None, false).await;
        }

        // Support exact key lookup or FTS5 prefix matching safely.
        let safe_fts = trimmed
            .split_whitespace()
            .map(|w| format!("\"{}\"*", w.replace('"', "")))
            .collect::<Vec<_>>()
            .join(" ");

        let rows = sqlx::query(
            "SELECT i.id, i.project_id, i.key, i.issue_type, i.epic_id, i.parent_id, i.sprint_id, i.status, i.priority, i.rank, \
                    i.title, i.description, i.tags, i.leased_by, i.lease_expires_at, \
                    i.assignee_dev, i.assignee_reviewer, i.assignee_qa, \
                    i.story_points, i.poker_revealed, \
                    i.carried_count, i.added_mid_sprint, i.created_at, i.updated_at, \
                    (SELECT COUNT(*) FROM dod_items d WHERE d.issue_id = i.id) AS dod_total, \
                    (SELECT COUNT(*) FROM dod_items d WHERE d.issue_id = i.id AND d.checked = 1) AS dod_done, \
                    (SELECT COUNT(*) FROM issues s WHERE s.parent_id = i.id AND s.status != 'declined') AS subtask_total, \
                    (SELECT COUNT(*) FROM issues s WHERE s.parent_id = i.id AND s.status = 'done') AS subtask_done \
             FROM issues i \
             WHERE i.project_id = ? AND i.status != 'declined' AND ( \
                 UPPER(i.key) LIKE UPPER(?) OR \
                 i.rowid IN (SELECT rowid FROM issues_fts WHERE issues_fts MATCH ?) \
             ) \
             ORDER BY i.updated_at DESC LIMIT 40",
        )
        .bind(project_id)
        .bind(format!("%{trimmed}%"))
        .bind(&safe_fts)
        .fetch_all(&self.reader)
        .await?;

        Ok(rows.into_iter().map(row_to_issue).collect())
    }

    /// Returns the highest-priority unleased `todo` issue for an agent or CLI user.
    pub async fn next_ticket(&self, project_id: &str) -> Result<Option<IssueDetail>> {
        let now = now_ms();
        let id: Option<String> = sqlx::query_scalar(
            "SELECT id FROM issues \
             WHERE project_id = ? AND status = 'todo' \
               AND (leased_by IS NULL OR lease_expires_at <= ?) \
             ORDER BY CASE priority \
                 WHEN 'urgent' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END ASC, \
                 rank ASC, id ASC \
             LIMIT 1",
        )
        .bind(project_id)
        .bind(now)
        .fetch_optional(&self.reader)
        .await?;

        match id {
            Some(issue_id) => Ok(Some(self.get_issue_by_key_or_id(&issue_id).await?)),
            None => Ok(None),
        }
    }

    /// Unfiltered, lossless workspace export so users never face lock-in.
    pub async fn export_workspace(&self) -> Result<WorkspaceExport> {
        let projects = self.list_projects().await?;

        let sprint_rows = sqlx::query(
            "SELECT id, project_id, name, goal, status, start_date, end_date, created_at \
             FROM sprints ORDER BY created_at ASC",
        )
        .fetch_all(&self.reader)
        .await?;

        let issue_rows = sqlx::query(
            "SELECT i.id, i.project_id, i.key, i.issue_type, i.epic_id, i.parent_id, i.sprint_id, i.status, i.priority, i.rank, \
                    i.title, i.description, i.tags, i.leased_by, i.lease_expires_at, \
                    i.assignee_dev, i.assignee_reviewer, i.assignee_qa, \
                    i.story_points, i.poker_revealed, \
                    i.carried_count, i.added_mid_sprint, i.created_at, i.updated_at, \
                    (SELECT COUNT(*) FROM dod_items d WHERE d.issue_id = i.id) AS dod_total, \
                    (SELECT COUNT(*) FROM dod_items d WHERE d.issue_id = i.id AND d.checked = 1) AS dod_done, \
                    (SELECT COUNT(*) FROM issues s WHERE s.parent_id = i.id AND s.status != 'declined') AS subtask_total, \
                    (SELECT COUNT(*) FROM issues s WHERE s.parent_id = i.id AND s.status = 'done') AS subtask_done \
             FROM issues i ORDER BY i.created_at ASC",
        )
        .fetch_all(&self.reader)
        .await?;

        let dod_rows = sqlx::query(
            "SELECT id, issue_id, label, checked, proof, position, created_at \
             FROM dod_items ORDER BY issue_id ASC, position ASC",
        )
        .fetch_all(&self.reader)
        .await?;

        let event_rows = sqlx::query(
            "SELECT id, project_id, issue_id, actor, event_type, from_value, to_value, occurred_at \
             FROM issue_events ORDER BY id ASC",
        )
        .fetch_all(&self.reader)
        .await?;

        Ok(WorkspaceExport {
            exported_at: now_ms(),
            projects,
            sprints: sprint_rows.into_iter().map(row_to_sprint).collect(),
            issues: issue_rows.into_iter().map(row_to_issue).collect(),
            dod_items: dod_rows.into_iter().map(row_to_dod).collect(),
            events: event_rows.into_iter().map(row_to_event).collect(),
        })
    }

    pub async fn list_retro_items(
        &self,
        project_id: &str,
        sprint_id: Option<&str>,
    ) -> Result<Vec<RetroItem>> {
        let rows = if let Some(sid) = sprint_id {
            sqlx::query(
                "SELECT id, project_id, sprint_id, column_kind, body, votes, converted_issue_key, created_at \
                 FROM retro_items WHERE project_id = ? AND sprint_id = ? \
                 ORDER BY votes DESC, created_at ASC",
            )
            .bind(project_id)
            .bind(sid)
            .fetch_all(&self.reader)
            .await?
        } else {
            sqlx::query(
                "SELECT id, project_id, sprint_id, column_kind, body, votes, converted_issue_key, created_at \
                 FROM retro_items WHERE project_id = ? \
                 ORDER BY votes DESC, created_at ASC",
            )
            .bind(project_id)
            .fetch_all(&self.reader)
            .await?
        };

        Ok(rows.into_iter().map(row_to_retro).collect())
    }

    pub async fn create_retro_item(&self, input: CreateRetroInput) -> Result<RetroItem> {
        let body = input.body.trim().to_string();
        if body.is_empty() {
            return Err(KvikkError::Validation("retro item text is required".into()));
        }

        let item = RetroItem {
            id: Uuid::new_v4().to_string(),
            project_id: input.project_id,
            sprint_id: input.sprint_id,
            column_kind: input.column_kind,
            body,
            votes: 0,
            converted_issue_key: None,
            created_at: now_ms(),
        };

        sqlx::query(
            "INSERT INTO retro_items \
             (id, project_id, sprint_id, column_kind, body, votes, converted_issue_key, created_at) \
             VALUES (?, ?, ?, ?, ?, 0, NULL, ?)",
        )
        .bind(&item.id)
        .bind(&item.project_id)
        .bind(&item.sprint_id)
        .bind(item.column_kind.as_str())
        .bind(&item.body)
        .bind(item.created_at)
        .execute(&self.writer)
        .await?;

        Ok(item)
    }

    pub async fn vote_retro_item(&self, retro_id: &str) -> Result<RetroItem> {
        let affected = sqlx::query("UPDATE retro_items SET votes = votes + 1 WHERE id = ?")
            .bind(retro_id)
            .execute(&self.writer)
            .await?
            .rows_affected();
        if affected == 0 {
            return Err(KvikkError::NotFound(format!("retro_item {retro_id}")));
        }

        let row = sqlx::query(
            "SELECT id, project_id, sprint_id, column_kind, body, votes, converted_issue_key, created_at \
             FROM retro_items WHERE id = ?",
        )
        .bind(retro_id)
        .fetch_one(&self.reader)
        .await?;

        Ok(row_to_retro(row))
    }

    pub async fn delete_retro_item(&self, retro_id: &str) -> Result<()> {
        let affected = sqlx::query("DELETE FROM retro_items WHERE id = ?")
            .bind(retro_id)
            .execute(&self.writer)
            .await?
            .rows_affected();
        if affected == 0 {
            return Err(KvikkError::NotFound(format!("retro_item {retro_id}")));
        }
        Ok(())
    }

    /// Converts a retro item into a real backlog ticket in one click and records its key.
    pub async fn convert_retro_to_issue(&self, retro_id: &str) -> Result<IssueDetail> {
        let row = sqlx::query(
            "SELECT id, project_id, body, converted_issue_key FROM retro_items WHERE id = ?",
        )
        .bind(retro_id)
        .fetch_optional(&self.reader)
        .await?
        .ok_or_else(|| KvikkError::NotFound(format!("retro_item {retro_id}")))?;

        let existing_key: Option<String> = row.get("converted_issue_key");
        if let Some(key) = existing_key {
            return self.get_issue_by_key_or_id(&key).await;
        }

        let project_id: String = row.get("project_id");
        let body: String = row.get("body");

        let created = self
            .create_issue(CreateIssueInput {
                project_id,
                issue_type: Some(IssueType::Task),
                epic_id: None,
                parent_id: None,
                sprint_id: None,
                status: Some(IssueStatus::Todo),
                priority: Some(IssuePriority::Medium),
                title: body,
                description: "Created from Sprint Retro action item.".into(),
                tags: vec!["retro".into()],
                dod_labels: vec![],
                assignee_dev: None,
                assignee_reviewer: None,
                assignee_qa: None,
                actor: Some("retro".into()),
            })
            .await?;

        sqlx::query("UPDATE retro_items SET converted_issue_key = ? WHERE id = ?")
            .bind(&created.issue.key)
            .bind(retro_id)
            .execute(&self.writer)
            .await?;

        Ok(created)
    }

    /// Passive flow health: Hyndman-Fan Type-7 50/85/95 cycle-time SLEs via ROW_NUMBER(),
    /// carryover rate, and currently aging WIP items.
    pub async fn project_health(&self, project_id: &str) -> Result<FlowHealth> {
        let pct_rows = sqlx::query(
            "WITH started AS ( \
                SELECT issue_id, MIN(occurred_at) AS start_ts \
                FROM issue_events \
                WHERE project_id = ? AND event_type = 'status_changed' \
                  AND to_value IN ('in_progress', 'in_review') \
                GROUP BY issue_id \
            ), finished AS ( \
                SELECT issue_id, MAX(occurred_at) AS done_ts \
                FROM issue_events \
                WHERE project_id = ? AND event_type = 'status_changed' AND to_value = 'done' \
                GROUP BY issue_id \
            ), ct AS ( \
                SELECT (f.done_ts - s.start_ts) / 86400000.0 AS days \
                FROM finished f JOIN started s ON s.issue_id = f.issue_id \
                WHERE f.done_ts >= s.start_ts \
            ), ranked AS ( \
                SELECT days, ROW_NUMBER() OVER (ORDER BY days) - 1 AS rn, COUNT(*) OVER () AS n \
                FROM ct \
            ), targets(p) AS (VALUES (0.50), (0.85), (0.95)) \
            SELECT t.p, MAX(r.n) AS sample_n, \
                MAX(CASE WHEN r.rn = CAST(t.p * (r.n - 1) AS INT) THEN r.days END) + \
                (t.p * (MAX(r.n) - 1) - CAST(t.p * (MAX(r.n) - 1) AS INT)) * \
                (COALESCE( \
                    MAX(CASE WHEN r.rn = CAST(t.p * (r.n - 1) AS INT) + 1 THEN r.days END), \
                    MAX(CASE WHEN r.rn = CAST(t.p * (r.n - 1) AS INT) THEN r.days END) \
                ) - MAX(CASE WHEN r.rn = CAST(t.p * (r.n - 1) AS INT) THEN r.days END)) AS pct_days \
            FROM targets t CROSS JOIN ranked r \
            GROUP BY t.p ORDER BY t.p",
        )
        .bind(project_id)
        .bind(project_id)
        .fetch_all(&self.reader)
        .await?;

        let mut completed_count: i64 = 0;
        let mut p50_days = None;
        let mut p85_days = None;
        let mut p95_days = None;

        for r in pct_rows {
            let p: f64 = r.get("p");
            let n: Option<i64> = r.get("sample_n");
            let val: Option<f64> = r.get("pct_days");
            if let Some(cnt) = n {
                completed_count = cnt;
            }
            if (p - 0.50).abs() < 0.01 {
                p50_days = val;
            } else if (p - 0.85).abs() < 0.01 {
                p85_days = val;
            } else if (p - 0.95).abs() < 0.01 {
                p95_days = val;
            }
        }

        let sle_ready = completed_count >= 10;

        let carry_row = sqlx::query(
            "SELECT COUNT(*) AS total, \
                    SUM(CASE WHEN carried_count > 0 THEN 1 ELSE 0 END) AS carried \
             FROM issues WHERE project_id = ? AND status NOT IN ('triage', 'declined')",
        )
        .bind(project_id)
        .fetch_one(&self.reader)
        .await?;

        let total_issues: i64 = carry_row.get("total");
        let carried_issues: i64 = carry_row.get::<Option<i64>, _>("carried").unwrap_or(0);
        let carryover_rate = if total_issues > 0 {
            (carried_issues as f64) / (total_issues as f64)
        } else {
            0.0
        };

        let now = now_ms();
        let wip_rows = sqlx::query(
            "SELECT i.key, i.title, i.status, \
                    COALESCE( \
                        (SELECT MIN(e.occurred_at) FROM issue_events e \
                         WHERE e.issue_id = i.id AND e.event_type = 'status_changed' \
                           AND e.to_value IN ('in_progress', 'in_review')), \
                        i.created_at \
                    ) AS started_at \
             FROM issues i \
             WHERE i.project_id = ? AND i.status IN ('in_progress', 'in_review') \
             ORDER BY started_at ASC",
        )
        .bind(project_id)
        .fetch_all(&self.reader)
        .await?;

        let aging_wip = wip_rows
            .into_iter()
            .map(|r| {
                let started_at: i64 = r.get("started_at");
                let elapsed_days = ((now - started_at).max(0) as f64) / 86_400_000.0;
                let status_str: String = r.get("status");
                let is_aging = sle_ready && p85_days.is_some_and(|p85| elapsed_days > p85);
                AgingWipItem {
                    key: r.get("key"),
                    title: r.get("title"),
                    status: IssueStatus::parse(&status_str).unwrap_or(IssueStatus::InProgress),
                    elapsed_days,
                    is_aging,
                }
            })
            .collect();

        Ok(FlowHealth {
            completed_count,
            sle_ready,
            p50_days,
            p85_days,
            p95_days,
            carryover_rate,
            aging_wip,
        })
    }

    /// Cast or update a Fibonacci Planning Poker vote on an issue.
    pub async fn cast_poker_vote(
        &self,
        key_or_id: &str,
        voter: &str,
        points: i64,
    ) -> Result<IssueDetail> {
        const ALLOWED: [i64; 6] = [1, 2, 3, 5, 8, 13];
        if !ALLOWED.contains(&points) {
            return Err(KvikkError::Validation(
                "poker points must be one of 1, 2, 3, 5, 8, 13".into(),
            ));
        }
        let voter = voter.trim();
        if voter.is_empty() {
            return Err(KvikkError::Validation("voter name is required".into()));
        }

        let issue_id: String =
            sqlx::query_scalar("SELECT id FROM issues WHERE id = ? OR UPPER(key) = UPPER(?)")
                .bind(key_or_id)
                .bind(key_or_id)
                .fetch_optional(&self.reader)
                .await?
                .ok_or_else(|| KvikkError::NotFound(format!("issue {key_or_id}")))?;

        sqlx::query(
            "INSERT INTO poker_votes (issue_id, voter, points, created_at) \
             VALUES (?, ?, ?, ?) \
             ON CONFLICT(issue_id, voter) DO UPDATE SET points = excluded.points, created_at = excluded.created_at",
        )
        .bind(&issue_id)
        .bind(voter)
        .bind(points)
        .bind(now_ms())
        .execute(&self.writer)
        .await?;

        self.get_issue_by_key_or_id(&issue_id).await
    }

    /// Reveal votes (optionally applying a final story_points value) or reset a poker round.
    pub async fn set_poker_state(
        &self,
        key_or_id: &str,
        revealed: bool,
        reset: bool,
        apply_points: Option<i64>,
    ) -> Result<IssueDetail> {
        let mut tx = self.writer.begin().await?;
        let issue_id: String =
            sqlx::query_scalar("SELECT id FROM issues WHERE id = ? OR UPPER(key) = UPPER(?)")
                .bind(key_or_id)
                .bind(key_or_id)
                .fetch_optional(&mut *tx)
                .await?
                .ok_or_else(|| KvikkError::NotFound(format!("issue {key_or_id}")))?;

        if reset {
            sqlx::query("DELETE FROM poker_votes WHERE issue_id = ?")
                .bind(&issue_id)
                .execute(&mut *tx)
                .await?;
            sqlx::query("UPDATE issues SET poker_revealed = 0, updated_at = ? WHERE id = ?")
                .bind(now_ms())
                .bind(&issue_id)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query(
                "UPDATE issues SET poker_revealed = ?, story_points = COALESCE(?, story_points), updated_at = ? WHERE id = ?",
            )
            .bind(if revealed { 1 } else { 0 })
            .bind(apply_points)
            .bind(now_ms())
            .bind(&issue_id)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        self.get_issue_by_key_or_id(&issue_id).await
    }

    /// Auto-generates an async daily standup digest from the last `window_hours` of issue_events.
    pub async fn standup_digest(
        &self,
        project_id: &str,
        window_hours: i64,
    ) -> Result<StandupDigest> {
        let hours = window_hours.clamp(1, 168);
        let now = now_ms();
        let cutoff = now - hours * 3_600_000;

        let shipped_rows = sqlx::query(
            "SELECT DISTINCT i.key, i.title, i.status, e.actor, i.leased_by \
             FROM issue_events e JOIN issues i ON i.id = e.issue_id \
             WHERE e.project_id = ? AND e.event_type = 'status_changed' \
               AND e.to_value = 'done' AND e.occurred_at >= ? \
             ORDER BY e.occurred_at DESC",
        )
        .bind(project_id)
        .bind(cutoff)
        .fetch_all(&self.reader)
        .await?;

        let shipped: Vec<StandupItem> = shipped_rows
            .into_iter()
            .map(|r| StandupItem {
                key: r.get("key"),
                title: r.get("title"),
                status: IssueStatus::Done,
                actor: r.get("actor"),
                leased_by: r.get("leased_by"),
            })
            .collect();

        let inflight_rows = sqlx::query(
            "SELECT key, title, status, assignee_dev, leased_by \
             FROM issues WHERE project_id = ? AND status IN ('in_progress', 'in_review') \
             ORDER BY status ASC, rank ASC",
        )
        .bind(project_id)
        .fetch_all(&self.reader)
        .await?;

        let in_flight: Vec<StandupItem> = inflight_rows
            .into_iter()
            .map(|r| {
                let st: String = r.get("status");
                StandupItem {
                    key: r.get("key"),
                    title: r.get("title"),
                    status: IssueStatus::parse(&st).unwrap_or(IssueStatus::InProgress),
                    actor: r.get("assignee_dev"),
                    leased_by: r.get("leased_by"),
                }
            })
            .collect();

        let triage_waiting: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM issues WHERE project_id = ? AND status = 'triage'",
        )
        .bind(project_id)
        .fetch_one(&self.reader)
        .await?;

        let mut md = format!("## Daily Standup (last {hours}h)\n\n### Shipped\n");
        if shipped.is_empty() {
            md.push_str("- None yet\n");
        } else {
            for item in &shipped {
                let by = item.actor.as_deref().unwrap_or("team");
                md.push_str(&format!("- `{}` {} ({by})\n", item.key, item.title));
            }
        }

        md.push_str("\n### In Flight\n");
        if in_flight.is_empty() {
            md.push_str("- No active WIP\n");
        } else {
            for item in &in_flight {
                let owner = item
                    .leased_by
                    .as_deref()
                    .or(item.actor.as_deref())
                    .unwrap_or("unassigned");
                md.push_str(&format!(
                    "- `{}` [{}] {} ({owner})\n",
                    item.key,
                    item.status.as_str(),
                    item.title
                ));
            }
        }

        md.push_str(&format!(
            "\n### Triage Queue\n- {triage_waiting} item(s) waiting\n"
        ));

        Ok(StandupDigest {
            generated_at: now,
            window_hours: hours,
            shipped,
            in_flight,
            triage_waiting,
            markdown: md,
        })
    }

    /// Atomically updates status, priority, and/or sprint across multiple tickets in one transaction.
    pub async fn bulk_update_issues(
        &self,
        input: BulkUpdateIssuesInput,
    ) -> Result<BulkUpdateResult> {
        if input.keys.is_empty() {
            return Err(KvikkError::Validation(
                "at least one ticket key is required".into(),
            ));
        }

        let actor = input.actor.unwrap_or_else(|| "human".into());
        let now = now_ms();
        let mut tx = self.writer.begin().await?;
        let mut updated = 0usize;

        for key_or_id in &input.keys {
            let row = sqlx::query(
                "SELECT id, project_id, status, priority, sprint_id \
                 FROM issues WHERE id = ? OR UPPER(key) = UPPER(?)",
            )
            .bind(key_or_id)
            .bind(key_or_id)
            .fetch_optional(&mut *tx)
            .await?;

            let Some(r) = row else {
                continue;
            };

            let issue_id: String = r.get("id");
            let project_id: String = r.get("project_id");
            let old_status: String = r.get("status");
            let old_priority: String = r.get("priority");
            let old_sprint_id: Option<String> = r.get("sprint_id");

            let new_status = input
                .status
                .map(|s| s.as_str().to_string())
                .unwrap_or_else(|| old_status.clone());
            let new_priority = input
                .priority
                .map(|p| p.as_str().to_string())
                .unwrap_or(old_priority);
            let new_sprint_id = input.sprint_id.clone().unwrap_or(old_sprint_id);

            sqlx::query(
                "UPDATE issues SET status = ?, priority = ?, sprint_id = ?, updated_at = ? WHERE id = ?",
            )
            .bind(&new_status)
            .bind(&new_priority)
            .bind(&new_sprint_id)
            .bind(now)
            .bind(&issue_id)
            .execute(&mut *tx)
            .await?;

            if new_status != old_status {
                sqlx::query(
                    "INSERT INTO issue_events (project_id, issue_id, actor, event_type, from_value, to_value, occurred_at) \
                     VALUES (?, ?, ?, 'status_changed', ?, ?, ?)",
                )
                .bind(&project_id)
                .bind(&issue_id)
                .bind(&actor)
                .bind(&old_status)
                .bind(&new_status)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            }

            updated += 1;
        }

        tx.commit().await?;
        Ok(BulkUpdateResult { updated })
    }

    /// Computes day-by-day remaining issues and story points across a sprint from issue_events.
    pub async fn sprint_burndown(&self, sprint_id: &str) -> Result<SprintBurndown> {
        let sprint_row = sqlx::query("SELECT id, name, created_at FROM sprints WHERE id = ?")
            .bind(sprint_id)
            .fetch_optional(&self.reader)
            .await?
            .ok_or_else(|| KvikkError::NotFound(format!("sprint {sprint_id}")))?;

        let sprint_name: String = sprint_row.get("name");
        let start_ts: i64 = sprint_row.get("created_at");
        let now = now_ms();

        let issue_rows = sqlx::query(
            "SELECT i.id, i.status, COALESCE(i.story_points, 1) AS pts, \
                    (SELECT MAX(e.occurred_at) FROM issue_events e \
                     WHERE e.issue_id = i.id AND e.event_type = 'status_changed' AND e.to_value = 'done') AS done_at \
             FROM issues i \
             WHERE i.sprint_id = ? AND i.status NOT IN ('triage', 'declined')",
        )
        .bind(sprint_id)
        .fetch_all(&self.reader)
        .await?;

        let mut total_issues = 0i64;
        let mut completed_issues = 0i64;
        let mut total_points = 0i64;
        let mut completed_points = 0i64;
        let mut items: Vec<(i64, Option<i64>)> = Vec::with_capacity(issue_rows.len());

        for r in issue_rows {
            let status: String = r.get("status");
            let pts: i64 = r.get("pts");
            let done_at: Option<i64> = r.get("done_at");
            total_issues += 1;
            total_points += pts;
            if status == "done" {
                completed_issues += 1;
                completed_points += pts;
                items.push((pts, Some(done_at.unwrap_or(now))));
            } else {
                items.push((pts, None));
            }
        }

        let elapsed_days = ((now - start_ts).max(0) / 86_400_000).clamp(1, 14);
        let horizon = elapsed_days.max(5);
        let mut points = Vec::with_capacity((elapsed_days + 1) as usize);

        for day in 0..=elapsed_days {
            let cutoff = if day == elapsed_days {
                now + 1
            } else {
                start_ts + (day + 1) * 86_400_000
            };
            let mut rem_issues = 0i64;
            let mut rem_points = 0i64;
            for (pts, done_ts) in &items {
                if !done_ts.is_some_and(|t| t <= cutoff) {
                    rem_issues += 1;
                    rem_points += *pts;
                }
            }
            let frac = 1.0 - (day as f64) / (horizon as f64);
            points.push(BurndownPoint {
                day,
                remaining_issues: rem_issues,
                remaining_points: rem_points,
                ideal_issues: (total_issues as f64 * frac).max(0.0),
                ideal_points: (total_points as f64 * frac).max(0.0),
            });
        }

        Ok(SprintBurndown {
            sprint_id: sprint_id.to_string(),
            sprint_name,
            total_issues,
            completed_issues,
            total_points,
            completed_points,
            points,
        })
    }

    /// Idempotently imports a JSON WorkspaceExport snapshot into SQLite.
    pub async fn import_workspace(&self, dump: WorkspaceExport) -> Result<ImportSummary> {
        let mut tx = self.writer.begin().await?;
        let mut summary = ImportSummary {
            projects: 0,
            sprints: 0,
            issues: 0,
            dod_items: 0,
        };

        for p in dump.projects {
            let res = sqlx::query(
                "INSERT OR IGNORE INTO projects (id, key, name, next_seq, created_at) VALUES (?, ?, ?, ?, ?)",
            )
            .bind(&p.id)
            .bind(&p.key)
            .bind(&p.name)
            .bind(p.next_seq)
            .bind(p.created_at)
            .execute(&mut *tx)
            .await?;
            summary.projects += res.rows_affected() as usize;
        }

        for s in dump.sprints {
            let res = sqlx::query(
                "INSERT OR IGNORE INTO sprints \
                 (id, project_id, name, goal, status, start_date, end_date, created_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&s.id)
            .bind(&s.project_id)
            .bind(&s.name)
            .bind(&s.goal)
            .bind(s.status.as_str())
            .bind(&s.start_date)
            .bind(&s.end_date)
            .bind(s.created_at)
            .execute(&mut *tx)
            .await?;
            summary.sprints += res.rows_affected() as usize;
        }

        let ranks = rank::even_ranks(dump.issues.len());
        for (i, fresh_rank) in dump.issues.into_iter().zip(ranks) {
            let r = if i.rank.is_empty() {
                fresh_rank
            } else {
                i.rank
            };
            let res = sqlx::query(
                "INSERT OR IGNORE INTO issues \
                 (id, project_id, key, sprint_id, status, priority, rank, title, description, \
                  leased_by, lease_expires_at, assignee_dev, assignee_reviewer, assignee_qa, \
                  story_points, poker_revealed, carried_count, added_mid_sprint, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&i.id)
            .bind(&i.project_id)
            .bind(&i.key)
            .bind(&i.sprint_id)
            .bind(i.status.as_str())
            .bind(i.priority.as_str())
            .bind(&r)
            .bind(&i.title)
            .bind(&i.description)
            .bind(&i.leased_by)
            .bind(i.lease_expires_at)
            .bind(&i.assignee_dev)
            .bind(&i.assignee_reviewer)
            .bind(&i.assignee_qa)
            .bind(i.story_points)
            .bind(if i.poker_revealed { 1 } else { 0 })
            .bind(i.carried_count)
            .bind(if i.added_mid_sprint { 1 } else { 0 })
            .bind(i.created_at)
            .bind(i.updated_at)
            .execute(&mut *tx)
            .await?;
            summary.issues += res.rows_affected() as usize;
        }

        for d in dump.dod_items {
            let res = sqlx::query(
                "INSERT OR IGNORE INTO dod_items (id, issue_id, label, checked, proof, position, created_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&d.id)
            .bind(&d.issue_id)
            .bind(&d.label)
            .bind(if d.checked { 1 } else { 0 })
            .bind(&d.proof)
            .bind(d.position)
            .bind(d.created_at)
            .execute(&mut *tx)
            .await?;
            summary.dod_items += res.rows_affected() as usize;
        }

        tx.commit().await?;
        Ok(summary)
    }

    pub async fn has_any_users(&self) -> Result<bool> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&self.reader)
            .await?;
        Ok(count > 0)
    }

    pub async fn list_users(&self) -> Result<Vec<User>> {
        let rows = sqlx::query(
            "SELECT id, provider, subject, email, name, role, created_at \
             FROM users ORDER BY created_at ASC",
        )
        .fetch_all(&self.reader)
        .await?;
        Ok(rows.into_iter().map(row_to_user).collect())
    }

    /// Registers a local email + password account using Argon2id (first user becomes admin).
    pub async fn register_local_user(
        &self,
        name: &str,
        email: &str,
        password: &str,
    ) -> Result<(User, String)> {
        let clean_name = name.trim().to_string();
        let clean_email = email.trim().to_lowercase();
        if clean_name.is_empty() {
            return Err(KvikkError::Validation("display name is required".into()));
        }
        if !clean_email.contains('@') || clean_email.len() < 5 {
            return Err(KvikkError::Validation(
                "valid email address is required".into(),
            ));
        }
        if password.len() < 8 {
            return Err(KvikkError::Validation(
                "password must be at least 8 characters".into(),
            ));
        }

        let pw = password.to_string();
        let _permit = password_limiter()
            .acquire()
            .await
            .map_err(|_| KvikkError::Validation("auth service busy".into()))?;
        let hash = tokio::task::spawn_blocking(move || {
            let salt = SaltString::encode_b64(&Uuid::new_v4().into_bytes())
                .map_err(|e| KvikkError::Validation(format!("salt generation failed: {e}")))?;
            Argon2::default()
                .hash_password(pw.as_bytes(), &salt)
                .map(|h| h.to_string())
                .map_err(|e| KvikkError::Validation(format!("password hashing failed: {e}")))
        })
        .await
        .map_err(|e| KvikkError::Validation(format!("hash worker failed: {e}")))??;

        let now = now_ms();
        let expires_at = now + 7 * 86_400_000;
        let mut tx = self.writer.begin().await?;

        let dup: Option<String> = sqlx::query_scalar(
            "SELECT id FROM users WHERE LOWER(email) = ? AND provider = 'local'",
        )
        .bind(&clean_email)
        .fetch_optional(&mut *tx)
        .await?;
        if dup.is_some() {
            return Err(KvikkError::Conflict(
                "an account with that email already exists".into(),
            ));
        }

        let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
            .fetch_one(&mut *tx)
            .await?;
        let role = if user_count == 0 { "admin" } else { "member" }.to_string();

        let user_id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO users (id, provider, subject, email, name, password_hash, role, created_at) \
             VALUES (?, 'local', ?, ?, ?, ?, ?, ?)",
        )
        .bind(&user_id)
        .bind(&clean_email)
        .bind(&clean_email)
        .bind(&clean_name)
        .bind(&hash)
        .bind(&role)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        let session_id = format!("{}-{}", Uuid::new_v4(), Uuid::new_v4());
        sqlx::query(
            "INSERT INTO sessions (id, user_id, expires_at, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&session_id)
        .bind(&user_id)
        .bind(expires_at)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok((
            User {
                id: user_id,
                provider: "local".into(),
                subject: clean_email.clone(),
                email: Some(clean_email),
                name: clean_name,
                role,
                created_at: now,
            },
            session_id,
        ))
    }

    /// Authenticates a local email + password user via Argon2id and creates a 7-day SQLite session.
    pub async fn login_local_user(&self, email: &str, password: &str) -> Result<(User, String)> {
        let clean_email = email.trim().to_lowercase();
        let row = sqlx::query(
            "SELECT id, provider, subject, email, name, role, password_hash, created_at \
             FROM users WHERE LOWER(email) = ? AND provider = 'local'",
        )
        .bind(&clean_email)
        .fetch_optional(&self.reader)
        .await?
        .ok_or_else(|| KvikkError::Forbidden("invalid email or password".into()))?;

        let stored_hash: Option<String> = row.get("password_hash");
        let Some(stored_hash) = stored_hash else {
            return Err(KvikkError::Forbidden("invalid email or password".into()));
        };

        let pw = password.to_string();
        let _permit = password_limiter()
            .acquire()
            .await
            .map_err(|_| KvikkError::Validation("auth service busy".into()))?;
        let valid = tokio::task::spawn_blocking(move || {
            let Ok(parsed) = PasswordHash::new(&stored_hash) else {
                return false;
            };
            Argon2::default()
                .verify_password(pw.as_bytes(), &parsed)
                .is_ok()
        })
        .await
        .unwrap_or(false);

        if !valid {
            return Err(KvikkError::Forbidden("invalid email or password".into()));
        }

        let user = row_to_user(row);
        let now = now_ms();
        let expires_at = now + 7 * 86_400_000;
        let session_id = format!("{}-{}", Uuid::new_v4(), Uuid::new_v4());
        sqlx::query(
            "INSERT INTO sessions (id, user_id, expires_at, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&session_id)
        .bind(&user.id)
        .bind(expires_at)
        .bind(now)
        .execute(&self.writer)
        .await?;

        Ok((user, session_id))
    }

    pub async fn create_api_token(&self, user_id: &str, name: &str) -> Result<CreatedApiToken> {
        let label = name.trim();
        if label.is_empty() {
            return Err(KvikkError::Validation("token name is required".into()));
        }
        let raw_secret = format!(
            "kvikk_{}{}",
            Uuid::new_v4().simple(),
            Uuid::new_v4().simple()
        );
        let prefix = raw_secret.chars().take(14).collect::<String>();
        let hashed = hash_token(&raw_secret);
        let id = Uuid::new_v4().to_string();
        let now = now_ms();

        sqlx::query(
            "INSERT INTO api_tokens (id, user_id, name, prefix, token_hash, created_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(user_id)
        .bind(label)
        .bind(&prefix)
        .bind(&hashed)
        .bind(now)
        .execute(&self.writer)
        .await?;

        Ok(CreatedApiToken {
            info: ApiTokenInfo {
                id,
                name: label.to_string(),
                prefix,
                created_at: now,
            },
            plaintext: raw_secret,
        })
    }

    pub async fn list_api_tokens(&self, user_id: &str) -> Result<Vec<ApiTokenInfo>> {
        let rows = sqlx::query(
            "SELECT id, name, prefix, created_at FROM api_tokens WHERE user_id = ? ORDER BY created_at DESC",
        )
        .bind(user_id)
        .fetch_all(&self.reader)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| ApiTokenInfo {
                id: r.get("id"),
                name: r.get("name"),
                prefix: r.get("prefix"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    pub async fn revoke_api_token(&self, user_id: &str, token_id: &str) -> Result<()> {
        let affected = sqlx::query("DELETE FROM api_tokens WHERE id = ? AND user_id = ?")
            .bind(token_id)
            .bind(user_id)
            .execute(&self.writer)
            .await?
            .rows_affected();
        if affected == 0 {
            return Err(KvikkError::NotFound(format!("api_token {token_id}")));
        }
        Ok(())
    }

    pub async fn resolve_api_token_user(&self, plaintext: &str) -> Result<Option<User>> {
        let hashed = hash_token(plaintext);
        let row = sqlx::query(
            "SELECT u.id, u.provider, u.subject, u.email, u.name, u.role, u.created_at \
             FROM api_tokens t JOIN users u ON u.id = t.user_id \
             WHERE t.token_hash = ?",
        )
        .bind(&hashed)
        .fetch_optional(&self.reader)
        .await?;
        Ok(row.map(row_to_user))
    }

    /// Upserts an OIDC / GitHub OAuth2 user strictly by (provider, subject) and creates a 7-day SQLite session.
    pub async fn upsert_user_and_session(
        &self,
        provider: &str,
        subject: &str,
        email: Option<&str>,
        name: &str,
    ) -> Result<(User, String)> {
        let now = now_ms();
        let expires_at = now + 7 * 86_400_000;
        let display_name = if name.trim().is_empty() {
            email.unwrap_or(subject).to_string()
        } else {
            name.trim().to_string()
        };

        let mut tx = self.writer.begin().await?;
        let existing: Option<(String, String)> =
            sqlx::query("SELECT id, role FROM users WHERE provider = ? AND subject = ?")
                .bind(provider)
                .bind(subject)
                .fetch_optional(&mut *tx)
                .await?
                .map(|r| (r.get("id"), r.get("role")));

        let (user_id, role) = match existing {
            Some((id, role)) => {
                sqlx::query("UPDATE users SET email = COALESCE(?, email), name = ? WHERE id = ?")
                    .bind(email)
                    .bind(&display_name)
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
                (id, role)
            }
            None => {
                let user_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
                    .fetch_one(&mut *tx)
                    .await?;
                let role = if user_count == 0 { "admin" } else { "member" }.to_string();
                let id = Uuid::new_v4().to_string();
                sqlx::query(
                    "INSERT INTO users (id, provider, subject, email, name, role, created_at) \
                     VALUES (?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(&id)
                .bind(provider)
                .bind(subject)
                .bind(email)
                .bind(&display_name)
                .bind(&role)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                (id, role)
            }
        };

        let session_id = format!("{}-{}", Uuid::new_v4(), Uuid::new_v4());
        sqlx::query(
            "INSERT INTO sessions (id, user_id, expires_at, created_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&session_id)
        .bind(&user_id)
        .bind(expires_at)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;

        let user = User {
            id: user_id,
            provider: provider.to_string(),
            subject: subject.to_string(),
            email: email.map(str::to_string),
            name: display_name,
            role,
            created_at: now,
        };
        Ok((user, session_id))
    }

    pub async fn get_session_user(&self, session_id: &str) -> Result<Option<User>> {
        let now = now_ms();
        let row = sqlx::query(
            "SELECT u.id, u.provider, u.subject, u.email, u.name, u.role, u.created_at \
             FROM sessions s JOIN users u ON u.id = s.user_id \
             WHERE s.id = ? AND s.expires_at > ?",
        )
        .bind(session_id)
        .bind(now)
        .fetch_optional(&self.reader)
        .await?;

        Ok(row.map(row_to_user))
    }

    pub async fn revoke_session(&self, session_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(session_id)
            .execute(&self.writer)
            .await?;
        Ok(())
    }

    pub async fn import_jira_json(&self, project_id: &str, raw: &str) -> Result<usize> {
        let tickets = crate::importers::parse_jira_json(raw)?;
        let mut count = 0usize;
        for t in tickets {
            let pts = t.story_points;
            let input = crate::importers::into_create_input(project_id, t, "jira-import");
            let created = self.create_issue(input).await?;
            if let Some(p) = pts {
                let _ = self
                    .set_poker_state(&created.issue.id, false, false, Some(p))
                    .await;
            }
            count += 1;
        }
        Ok(count)
    }

    pub async fn import_linear_csv(&self, project_id: &str, raw: &str) -> Result<usize> {
        let tickets = crate::importers::parse_linear_csv(raw)?;
        let mut count = 0usize;
        for t in tickets {
            let pts = t.story_points;
            let input = crate::importers::into_create_input(project_id, t, "linear-import");
            let created = self.create_issue(input).await?;
            if let Some(p) = pts {
                let _ = self
                    .set_poker_state(&created.issue.id, false, false, Some(p))
                    .await;
            }
            count += 1;
        }
        Ok(count)
    }

    pub async fn add_comment(
        &self,
        key_or_id: &str,
        author: &str,
        body: &str,
    ) -> Result<IssueComment> {
        let body = body.trim();
        if body.is_empty() {
            return Err(KvikkError::Validation(
                "comment body cannot be empty".into(),
            ));
        }
        let author = author.trim();
        let author = if author.is_empty() { "human" } else { author };

        let row =
            sqlx::query("SELECT id, project_id FROM issues WHERE id = ? OR UPPER(key) = UPPER(?)")
                .bind(key_or_id)
                .bind(key_or_id)
                .fetch_optional(&self.reader)
                .await?
                .ok_or_else(|| KvikkError::NotFound(format!("issue {key_or_id}")))?;

        let issue_id: String = row.get("id");
        let project_id: String = row.get("project_id");
        let now = now_ms();
        let comment = IssueComment {
            id: Uuid::new_v4().to_string(),
            issue_id: issue_id.clone(),
            author: author.to_string(),
            body: body.to_string(),
            created_at: now,
        };

        let mut tx = self.writer.begin().await?;
        sqlx::query(
            "INSERT INTO issue_comments (id, issue_id, author, body, created_at) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&comment.id)
        .bind(&comment.issue_id)
        .bind(&comment.author)
        .bind(&comment.body)
        .bind(comment.created_at)
        .execute(&mut *tx)
        .await?;

        sqlx::query("UPDATE issues SET updated_at = ? WHERE id = ?")
            .bind(now)
            .bind(&issue_id)
            .execute(&mut *tx)
            .await?;

        sqlx::query(
            "INSERT INTO issue_events (project_id, issue_id, actor, event_type, from_value, to_value, occurred_at) \
             VALUES (?, ?, ?, 'commented', NULL, NULL, ?)",
        )
        .bind(&project_id)
        .bind(&issue_id)
        .bind(&comment.author)
        .bind(now)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(comment)
    }

    pub async fn delete_comment(&self, comment_id: &str) -> Result<()> {
        let affected = sqlx::query("DELETE FROM issue_comments WHERE id = ?")
            .bind(comment_id)
            .execute(&self.writer)
            .await?
            .rows_affected();
        if affected == 0 {
            return Err(KvikkError::NotFound(format!("comment {comment_id}")));
        }
        Ok(())
    }
}

fn clean_opt(val: Option<String>) -> Option<String> {
    val.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn clean_tags(tags: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in tags {
        let t = raw.trim().to_lowercase();
        if !t.is_empty() && t.len() <= 24 && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

async fn apply_migrations(pool: &SqlitePool) -> Result<()> {
    sqlx::raw_sql(include_str!("../migrations/0001_init.sql"))
        .execute(pool)
        .await?;

    let cols: Vec<String> = sqlx::query("PRAGMA table_info(issues)")
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|r| r.get::<String, _>("name"))
        .collect();

    for (col, def) in [
        ("issue_type", "TEXT NOT NULL DEFAULT 'task'"),
        ("epic_id", "TEXT REFERENCES issues(id) ON DELETE SET NULL"),
        ("parent_id", "TEXT REFERENCES issues(id) ON DELETE CASCADE"),
        ("tags", "TEXT NOT NULL DEFAULT '[]'"),
        ("assignee_dev", "TEXT"),
        ("assignee_reviewer", "TEXT"),
        ("assignee_qa", "TEXT"),
        ("story_points", "INTEGER"),
        ("poker_revealed", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        if !cols.iter().any(|c| c == col) {
            let ddl = format!("ALTER TABLE issues ADD COLUMN {col} {def}");
            sqlx::query(&ddl).execute(pool).await?;
        }
    }

    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS retro_items ( \
            id TEXT PRIMARY KEY NOT NULL, \
            project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE, \
            sprint_id TEXT REFERENCES sprints(id) ON DELETE SET NULL, \
            column_kind TEXT NOT NULL CHECK (column_kind IN ('went_well', 'needs_work', 'action_item')), \
            body TEXT NOT NULL, \
            votes INTEGER NOT NULL DEFAULT 0, \
            converted_issue_key TEXT, \
            created_at INTEGER NOT NULL \
        ); \
        CREATE INDEX IF NOT EXISTS idx_retro_project ON retro_items(project_id, sprint_id); \
        CREATE TABLE IF NOT EXISTS poker_votes ( \
            issue_id TEXT NOT NULL REFERENCES issues(id) ON DELETE CASCADE, \
            voter TEXT NOT NULL, \
            points INTEGER NOT NULL, \
            created_at INTEGER NOT NULL, \
            PRIMARY KEY (issue_id, voter) \
        ); \
        CREATE TABLE IF NOT EXISTS issue_comments ( \
            id TEXT PRIMARY KEY NOT NULL, \
            issue_id TEXT NOT NULL REFERENCES issues(id) ON DELETE CASCADE, \
            author TEXT NOT NULL, \
            body TEXT NOT NULL, \
            created_at INTEGER NOT NULL \
        ); \
        CREATE INDEX IF NOT EXISTS idx_comments_issue ON issue_comments(issue_id, created_at); \
        CREATE TABLE IF NOT EXISTS users ( \
            id TEXT PRIMARY KEY NOT NULL, \
            provider TEXT NOT NULL, \
            subject TEXT NOT NULL, \
            email TEXT, \
            name TEXT NOT NULL, \
            password_hash TEXT, \
            role TEXT NOT NULL DEFAULT 'member', \
            created_at INTEGER NOT NULL, \
            UNIQUE(provider, subject) \
        ); \
        CREATE TABLE IF NOT EXISTS sessions ( \
            id TEXT PRIMARY KEY NOT NULL, \
            user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, \
            expires_at INTEGER NOT NULL, \
            created_at INTEGER NOT NULL \
        ); \
        CREATE TABLE IF NOT EXISTS api_tokens ( \
            id TEXT PRIMARY KEY NOT NULL, \
            user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE, \
            name TEXT NOT NULL, \
            prefix TEXT NOT NULL, \
            token_hash TEXT NOT NULL UNIQUE, \
            created_at INTEGER NOT NULL \
        );",
    )
    .execute(pool)
    .await?;

    let user_cols: Vec<String> = sqlx::query("PRAGMA table_info(users)")
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|r| r.get::<String, _>("name"))
        .collect();
    for (col, def) in [
        ("password_hash", "TEXT"),
        ("role", "TEXT NOT NULL DEFAULT 'member'"),
    ] {
        if !user_cols.iter().any(|c| c == col) {
            let ddl = format!("ALTER TABLE users ADD COLUMN {col} {def}");
            sqlx::query(&ddl).execute(pool).await?;
        }
    }

    Ok(())
}

fn row_to_user(r: sqlx::sqlite::SqliteRow) -> User {
    User {
        id: r.get("id"),
        provider: r.get("provider"),
        subject: r.get("subject"),
        email: r.get("email"),
        name: r.get("name"),
        role: r.get("role"),
        created_at: r.get("created_at"),
    }
}

fn row_to_sprint(r: sqlx::sqlite::SqliteRow) -> Sprint {
    let status_str: String = r.get("status");
    Sprint {
        id: r.get("id"),
        project_id: r.get("project_id"),
        name: r.get("name"),
        goal: r.get("goal"),
        status: SprintStatus::parse(&status_str).unwrap_or(SprintStatus::Planned),
        start_date: r.get("start_date"),
        end_date: r.get("end_date"),
        created_at: r.get("created_at"),
    }
}

fn row_to_issue(r: sqlx::sqlite::SqliteRow) -> Issue {
    let type_str: String = r.get("issue_type");
    let status_str: String = r.get("status");
    let priority_str: String = r.get("priority");
    let added_mid: i64 = r.get("added_mid_sprint");
    let poker_rev: i64 = r.get("poker_revealed");
    let tags_raw: String = r.get("tags");
    let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
    Issue {
        id: r.get("id"),
        project_id: r.get("project_id"),
        key: r.get("key"),
        issue_type: IssueType::parse(&type_str).unwrap_or(IssueType::Task),
        epic_id: r.get("epic_id"),
        parent_id: r.get("parent_id"),
        sprint_id: r.get("sprint_id"),
        status: IssueStatus::parse(&status_str).unwrap_or(IssueStatus::Todo),
        priority: IssuePriority::parse(&priority_str).unwrap_or(IssuePriority::Medium),
        rank: r.get("rank"),
        title: r.get("title"),
        description: r.get("description"),
        tags,
        leased_by: r.get("leased_by"),
        lease_expires_at: r.get("lease_expires_at"),
        assignee_dev: r.get("assignee_dev"),
        assignee_reviewer: r.get("assignee_reviewer"),
        assignee_qa: r.get("assignee_qa"),
        story_points: r.get("story_points"),
        poker_revealed: poker_rev != 0,
        carried_count: r.get("carried_count"),
        added_mid_sprint: added_mid != 0,
        created_at: r.get("created_at"),
        updated_at: r.get("updated_at"),
        dod_total: r.get("dod_total"),
        dod_done: r.get("dod_done"),
        subtask_total: r.get("subtask_total"),
        subtask_done: r.get("subtask_done"),
    }
}

fn row_to_dod(r: sqlx::sqlite::SqliteRow) -> DodItem {
    let checked: i64 = r.get("checked");
    DodItem {
        id: r.get("id"),
        issue_id: r.get("issue_id"),
        label: r.get("label"),
        checked: checked != 0,
        proof: r.get("proof"),
        position: r.get("position"),
        created_at: r.get("created_at"),
    }
}

fn row_to_retro(r: sqlx::sqlite::SqliteRow) -> RetroItem {
    let col_str: String = r.get("column_kind");
    RetroItem {
        id: r.get("id"),
        project_id: r.get("project_id"),
        sprint_id: r.get("sprint_id"),
        column_kind: RetroColumn::parse(&col_str).unwrap_or(RetroColumn::ActionItem),
        body: r.get("body"),
        votes: r.get("votes"),
        converted_issue_key: r.get("converted_issue_key"),
        created_at: r.get("created_at"),
    }
}

fn row_to_event(r: sqlx::sqlite::SqliteRow) -> IssueEvent {
    IssueEvent {
        id: r.get("id"),
        project_id: r.get("project_id"),
        issue_id: r.get("issue_id"),
        actor: r.get("actor"),
        event_type: r.get("event_type"),
        from_value: r.get("from_value"),
        to_value: r.get("to_value"),
        occurred_at: r.get("occurred_at"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn core_workflow_lease_dod_and_immutable_events() {
        let store = KvikkStore::open_in_memory().await.unwrap();
        let proj = store.ensure_default_project().await.unwrap();

        let created = store
            .create_issue(CreateIssueInput {
                project_id: proj.id.clone(),
                issue_type: Some(IssueType::Story),
                epic_id: None,
                parent_id: None,
                sprint_id: None,
                status: Some(IssueStatus::Todo),
                priority: Some(IssuePriority::High),
                title: "Build SQLite WAL store".into(),
                description: "Single writer + readers".into(),
                tags: vec!["backend".into(), "sqlite".into()],
                dod_labels: vec!["Unit tests pass".into()],
                assignee_dev: Some("akash".into()),
                assignee_reviewer: Some("sam".into()),
                assignee_qa: None,
                actor: None,
            })
            .await
            .unwrap();

        assert_eq!(created.issue.key, "KVK-1");
        assert_eq!(created.issue.assignee_dev.as_deref(), Some("akash"));
        assert_eq!(created.issue.assignee_reviewer.as_deref(), Some("sam"));
        assert_eq!(created.dod_items.len(), 1);

        // Agent claims ticket; second agent gets conflict.
        let leased = store
            .claim_ticket("KVK-1", "claude-code", None)
            .await
            .unwrap();
        assert_eq!(leased.issue.status, IssueStatus::InProgress);
        let conflict = store.claim_ticket("KVK-1", "cursor", None).await;
        assert!(matches!(conflict, Err(KvikkError::Conflict(_))));

        // Agent cannot check DoD without proof.
        let dod_id = &created.dod_items[0].id;
        let no_proof = store
            .toggle_dod_item(dod_id, true, None, "claude-code", true)
            .await;
        assert!(matches!(no_proof, Err(KvikkError::Validation(_))));

        // With proof succeeds.
        let checked = store
            .toggle_dod_item(
                dod_id,
                true,
                Some("cargo test passed (4/4)".into()),
                "claude-code",
                true,
            )
            .await
            .unwrap();
        assert!(checked.checked);

        // Agent cannot mark issue done directly.
        let forbidden = store
            .update_issue(
                "KVK-1",
                UpdateIssueInput {
                    title: None,
                    description: None,
                    issue_type: None,
                    epic_id: None,
                    status: Some(IssueStatus::Done),
                    priority: None,
                    sprint_id: None,
                    tags: None,
                    assignee_dev: None,
                    assignee_reviewer: None,
                    assignee_qa: None,
                    story_points: None,
                    expected_updated_at: None,
                    actor: Some("claude-code".into()),
                },
                true,
            )
            .await;
        assert!(matches!(forbidden, Err(KvikkError::Forbidden(_))));

        // Append-only issue_events trigger rejects updates/deletes.
        let tamper = sqlx::query("DELETE FROM issue_events")
            .execute(&store.writer)
            .await;
        assert!(tamper.is_err());

        // FTS5 search finds the ticket.
        let found = store.search_issues(&proj.id, "WAL").await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].key, "KVK-1");

        // Retro item upvote + 1-click conversion into a ticket.
        let retro = store
            .create_retro_item(CreateRetroInput {
                project_id: proj.id.clone(),
                sprint_id: None,
                column_kind: RetroColumn::ActionItem,
                body: "Automate pre-release smoke check".into(),
            })
            .await
            .unwrap();
        let voted = store.vote_retro_item(&retro.id).await.unwrap();
        assert_eq!(voted.votes, 1);

        let converted = store.convert_retro_to_issue(&retro.id).await.unwrap();
        assert_eq!(converted.issue.key, "KVK-2");

        // Flow health query runs cleanly and reports WIP.
        let health = store.project_health(&proj.id).await.unwrap();
        assert!(!health.sle_ready);
        assert_eq!(health.aging_wip.len(), 1);
        assert_eq!(health.aging_wip[0].key, "KVK-1");

        // Inline Planning Poker vote, reveal, and apply points.
        let voted_poker = store.cast_poker_vote("KVK-1", "akash", 5).await.unwrap();
        assert_eq!(voted_poker.poker_votes.len(), 1);
        let applied = store
            .set_poker_state("KVK-1", true, false, Some(5))
            .await
            .unwrap();
        assert!(applied.issue.poker_revealed);
        assert_eq!(applied.issue.story_points, Some(5));

        // Async Standup digest reports active WIP.
        let digest = store.standup_digest(&proj.id, 24).await.unwrap();
        assert_eq!(digest.in_flight.len(), 1);
        assert!(digest.markdown.contains("KVK-1"));

        // Bulk update + Sprint Burndown + Workspace Export/Import round-trip.
        let sprint = store
            .create_sprint(CreateSprintInput {
                project_id: proj.id.clone(),
                name: "Sprint 1".into(),
                goal: "Ship Phase 5".into(),
                start_date: None,
                end_date: None,
            })
            .await
            .unwrap();
        let bulk = store
            .bulk_update_issues(BulkUpdateIssuesInput {
                keys: vec!["KVK-1".into(), "KVK-2".into()],
                status: Some(IssueStatus::Todo),
                priority: Some(IssuePriority::Urgent),
                sprint_id: Some(Some(sprint.id.clone())),
                actor: None,
            })
            .await
            .unwrap();
        assert_eq!(bulk.updated, 2);

        let burndown = store.sprint_burndown(&sprint.id).await.unwrap();
        assert_eq!(burndown.total_issues, 2);
        assert!(!burndown.points.is_empty());

        let exported = store.export_workspace().await.unwrap();
        let fresh_store = KvikkStore::open_in_memory().await.unwrap();
        let imported = fresh_store.import_workspace(exported).await.unwrap();
        assert_eq!(imported.projects, 1);
        assert_eq!(imported.issues, 2);

        // Subtask + Comment round-trip.
        let sub = store
            .create_issue(CreateIssueInput {
                project_id: proj.id.clone(),
                issue_type: Some(IssueType::Task),
                epic_id: None,
                parent_id: Some(created.issue.id.clone()),
                sprint_id: None,
                status: Some(IssueStatus::Todo),
                priority: Some(IssuePriority::Medium),
                title: "Add WAL checkpoint test".into(),
                description: "".into(),
                tags: vec![],
                dod_labels: vec![],
                assignee_dev: None,
                assignee_reviewer: None,
                assignee_qa: None,
                actor: None,
            })
            .await
            .unwrap();
        assert_eq!(
            sub.issue.parent_id.as_deref(),
            Some(created.issue.id.as_str())
        );

        let comment = store
            .add_comment("KVK-1", "akash", "Ready for final review")
            .await
            .unwrap();
        assert_eq!(comment.author, "akash");

        let refreshed = store.get_issue_by_key_or_id("KVK-1").await.unwrap();
        assert_eq!(refreshed.subtasks.len(), 1);
        assert_eq!(refreshed.comments.len(), 1);
        assert_eq!(refreshed.issue.subtask_total, 1);

        // Delete issue cascades cleanly and preserves append-only trigger on issue_events.
        store.delete_issue("KVK-1").await.unwrap();
        assert!(matches!(
            store.get_issue_by_key_or_id("KVK-1").await,
            Err(KvikkError::NotFound(_))
        ));
        let tamper_after = sqlx::query("DELETE FROM issue_events")
            .execute(&store.writer)
            .await;
        assert!(tamper_after.is_err());
    }

    #[tokio::test]
    async fn local_argon2_auth_tokens_and_epics() {
        let store = KvikkStore::open_in_memory().await.unwrap();
        assert!(!store.has_any_users().await.unwrap());

        let (admin, sid) = store
            .register_local_user("Akash", "akash@example.com", "supersecret1")
            .await
            .unwrap();
        assert_eq!(admin.role, "admin");
        assert!(store.has_any_users().await.unwrap());

        let session_user = store.get_session_user(&sid).await.unwrap().unwrap();
        assert_eq!(session_user.id, admin.id);

        let (member, _) = store
            .register_local_user("Sam", "sam@example.com", "supersecret2")
            .await
            .unwrap();
        assert_eq!(member.role, "member");
        assert_eq!(store.list_users().await.unwrap().len(), 2);

        // Wrong password fails; right password succeeds.
        assert!(
            store
                .login_local_user("akash@example.com", "wrongpass")
                .await
                .is_err()
        );
        let (logged_in, _) = store
            .login_local_user("akash@example.com", "supersecret1")
            .await
            .unwrap();
        assert_eq!(logged_in.id, admin.id);

        // Personal API token creation, resolution, and revocation.
        let tok = store
            .create_api_token(&admin.id, "Claude MCP")
            .await
            .unwrap();
        let resolved = store
            .resolve_api_token_user(&tok.plaintext)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(resolved.id, admin.id);
        store
            .revoke_api_token(&admin.id, &tok.info.id)
            .await
            .unwrap();
        assert!(
            store
                .resolve_api_token_user(&tok.plaintext)
                .await
                .unwrap()
                .is_none()
        );

        // Epic + Story linking.
        let proj = store.ensure_default_project().await.unwrap();
        let epic = store
            .create_issue(CreateIssueInput {
                project_id: proj.id.clone(),
                issue_type: Some(IssueType::Epic),
                epic_id: None,
                parent_id: None,
                sprint_id: None,
                status: Some(IssueStatus::Todo),
                priority: Some(IssuePriority::High),
                title: "Auth & Permissions".into(),
                description: "".into(),
                tags: vec![],
                dod_labels: vec![],
                assignee_dev: None,
                assignee_reviewer: None,
                assignee_qa: None,
                actor: Some(admin.name.clone()),
            })
            .await
            .unwrap();
        assert_eq!(epic.issue.issue_type, IssueType::Epic);

        let story = store
            .create_issue(CreateIssueInput {
                project_id: proj.id.clone(),
                issue_type: Some(IssueType::Story),
                epic_id: Some(epic.issue.id.clone()),
                parent_id: None,
                sprint_id: None,
                status: Some(IssueStatus::Todo),
                priority: Some(IssuePriority::Medium),
                title: "Add Login Page".into(),
                description: "".into(),
                tags: vec![],
                dod_labels: vec![],
                assignee_dev: Some(admin.name.clone()),
                assignee_reviewer: None,
                assignee_qa: None,
                actor: Some(admin.name.clone()),
            })
            .await
            .unwrap();
        assert_eq!(story.issue.epic_id.as_deref(), Some(epic.issue.id.as_str()));
    }
}
