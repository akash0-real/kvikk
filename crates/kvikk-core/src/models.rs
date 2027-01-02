use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueType {
    Story,
    Bug,
    #[default]
    Task,
    Epic,
}

impl IssueType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Story => "story",
            Self::Bug => "bug",
            Self::Task => "task",
            Self::Epic => "epic",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "story" => Some(Self::Story),
            "bug" => Some(Self::Bug),
            "task" => Some(Self::Task),
            "epic" => Some(Self::Epic),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueStatus {
    Triage,
    Todo,
    InProgress,
    InReview,
    Done,
    Declined,
}

impl IssueStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Triage => "triage",
            Self::Todo => "todo",
            Self::InProgress => "in_progress",
            Self::InReview => "in_review",
            Self::Done => "done",
            Self::Declined => "declined",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "triage" => Some(Self::Triage),
            "todo" => Some(Self::Todo),
            "in_progress" => Some(Self::InProgress),
            "in_review" => Some(Self::InReview),
            "done" => Some(Self::Done),
            "declined" => Some(Self::Declined),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssuePriority {
    Low,
    Medium,
    High,
    Urgent,
}

impl IssuePriority {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Urgent => "urgent",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "urgent" => Some(Self::Urgent),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SprintStatus {
    Planned,
    Active,
    Completed,
}

impl SprintStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Planned => "planned",
            Self::Active => "active",
            Self::Completed => "completed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "planned" => Some(Self::Planned),
            "active" => Some(Self::Active),
            "completed" => Some(Self::Completed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub key: String,
    pub name: String,
    pub next_seq: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sprint {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub goal: String,
    pub status: SprintStatus,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DodItem {
    pub id: String,
    pub issue_id: String,
    pub label: String,
    pub checked: bool,
    pub proof: Option<String>,
    pub position: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Issue {
    pub id: String,
    pub project_id: String,
    pub key: String,
    #[serde(default)]
    pub issue_type: IssueType,
    pub epic_id: Option<String>,
    pub parent_id: Option<String>,
    pub sprint_id: Option<String>,
    pub status: IssueStatus,
    pub priority: IssuePriority,
    #[serde(default, skip_serializing)]
    pub rank: Vec<u8>,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub leased_by: Option<String>,
    pub lease_expires_at: Option<i64>,
    pub assignee_dev: Option<String>,
    pub assignee_reviewer: Option<String>,
    pub assignee_qa: Option<String>,
    pub story_points: Option<i64>,
    pub poker_revealed: bool,
    pub carried_count: i64,
    pub added_mid_sprint: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub dod_total: i64,
    pub dod_done: i64,
    #[serde(default)]
    pub subtask_total: i64,
    #[serde(default)]
    pub subtask_done: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueComment {
    pub id: String,
    pub issue_id: String,
    pub author: String,
    pub body: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PokerVote {
    pub issue_id: String,
    pub voter: String,
    pub points: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueDetail {
    pub issue: Issue,
    pub dod_items: Vec<DodItem>,
    pub subtasks: Vec<Issue>,
    pub comments: Vec<IssueComment>,
    pub poker_votes: Vec<PokerVote>,
    pub events: Vec<IssueEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssueEvent {
    pub id: i64,
    pub project_id: String,
    pub issue_id: String,
    pub actor: String,
    pub event_type: String,
    pub from_value: Option<String>,
    pub to_value: Option<String>,
    pub occurred_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateProjectInput {
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateProjectInput {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateSprintInput {
    pub project_id: String,
    pub name: String,
    #[serde(default)]
    pub goal: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateSprintInput {
    pub name: Option<String>,
    pub goal: Option<String>,
    pub start_date: Option<Option<String>>,
    pub end_date: Option<Option<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateIssueInput {
    pub project_id: String,
    pub issue_type: Option<IssueType>,
    pub epic_id: Option<String>,
    pub parent_id: Option<String>,
    pub sprint_id: Option<String>,
    pub status: Option<IssueStatus>,
    pub priority: Option<IssuePriority>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub dod_labels: Vec<String>,
    pub assignee_dev: Option<String>,
    pub assignee_reviewer: Option<String>,
    pub assignee_qa: Option<String>,
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateIssueInput {
    pub title: Option<String>,
    pub description: Option<String>,
    pub issue_type: Option<IssueType>,
    pub epic_id: Option<Option<String>>,
    pub status: Option<IssueStatus>,
    pub priority: Option<IssuePriority>,
    pub sprint_id: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
    pub assignee_dev: Option<Option<String>>,
    pub assignee_reviewer: Option<Option<String>>,
    pub assignee_qa: Option<Option<String>>,
    pub story_points: Option<Option<i64>>,
    pub expected_updated_at: Option<i64>,
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MoveIssueInput {
    pub status: IssueStatus,
    pub sprint_id: Option<Option<String>>,
    pub before_issue_id: Option<String>,
    pub after_issue_id: Option<String>,
    pub expected_updated_at: Option<i64>,
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceExport {
    pub exported_at: i64,
    pub projects: Vec<Project>,
    pub sprints: Vec<Sprint>,
    pub issues: Vec<Issue>,
    pub dod_items: Vec<DodItem>,
    #[serde(default)]
    pub events: Vec<IssueEvent>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BulkUpdateIssuesInput {
    pub keys: Vec<String>,
    pub status: Option<IssueStatus>,
    pub priority: Option<IssuePriority>,
    pub sprint_id: Option<Option<String>>,
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BulkUpdateResult {
    pub updated: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct BurndownPoint {
    pub day: i64,
    pub remaining_issues: i64,
    pub remaining_points: i64,
    pub ideal_issues: f64,
    pub ideal_points: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SprintBurndown {
    pub sprint_id: String,
    pub sprint_name: String,
    pub total_issues: i64,
    pub completed_issues: i64,
    pub total_points: i64,
    pub completed_points: i64,
    pub points: Vec<BurndownPoint>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportSummary {
    pub projects: usize,
    pub sprints: usize,
    pub issues: usize,
    pub dod_items: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub provider: String,
    pub subject: String,
    pub email: Option<String>,
    pub name: String,
    pub role: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApiTokenInfo {
    pub id: String,
    pub name: String,
    pub prefix: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreatedApiToken {
    pub info: ApiTokenInfo,
    pub plaintext: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetroColumn {
    WentWell,
    NeedsWork,
    ActionItem,
}

impl RetroColumn {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::WentWell => "went_well",
            Self::NeedsWork => "needs_work",
            Self::ActionItem => "action_item",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "went_well" => Some(Self::WentWell),
            "needs_work" => Some(Self::NeedsWork),
            "action_item" => Some(Self::ActionItem),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetroItem {
    pub id: String,
    pub project_id: String,
    pub sprint_id: Option<String>,
    pub column_kind: RetroColumn,
    pub body: String,
    pub votes: i64,
    pub converted_issue_key: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateRetroInput {
    pub project_id: String,
    pub sprint_id: Option<String>,
    pub column_kind: RetroColumn,
    pub body: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgingWipItem {
    pub key: String,
    pub title: String,
    pub status: IssueStatus,
    pub elapsed_days: f64,
    pub is_aging: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FlowHealth {
    pub completed_count: i64,
    pub sle_ready: bool,
    pub p50_days: Option<f64>,
    pub p85_days: Option<f64>,
    pub p95_days: Option<f64>,
    pub carryover_rate: f64,
    pub aging_wip: Vec<AgingWipItem>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StandupItem {
    pub key: String,
    pub title: String,
    pub status: IssueStatus,
    pub actor: Option<String>,
    pub leased_by: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StandupDigest {
    pub generated_at: i64,
    pub window_hours: i64,
    pub shipped: Vec<StandupItem>,
    pub in_flight: Vec<StandupItem>,
    pub triage_waiting: i64,
    pub markdown: String,
}
