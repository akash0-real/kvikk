use kvikk_core::{CreateIssueInput, IssuePriority, IssueStatus, KvikkStore, UpdateIssueInput};

pub async fn cmd_next(
    store: &KvikkStore,
    project_id: &str,
    as_json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    match store.next_ticket(project_id).await? {
        Some(detail) if as_json => {
            println!("{}", serde_json::to_string_pretty(&detail)?);
        }
        Some(detail) => {
            println!(
                "{} [{}] {}",
                detail.issue.key,
                detail.issue.priority.as_str(),
                detail.issue.title
            );
            for d in detail.dod_items {
                let mark = if d.checked { "x" } else { " " };
                println!("  [{mark}] {} ({})", d.label, d.id);
            }
        }
        None if as_json => println!("null"),
        None => println!("No unleased todo tickets."),
    }
    Ok(())
}

pub async fn cmd_start(
    store: &KvikkStore,
    key: &str,
    actor: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let detail = store.claim_ticket(key, actor, None).await?;
    println!("Started {} (leased to {})", detail.issue.key, actor);
    Ok(())
}

pub async fn cmd_check(
    store: &KvikkStore,
    dod_id: &str,
    proof: Option<String>,
    actor: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let item = store
        .toggle_dod_item(dod_id, true, proof, actor, false)
        .await?;
    println!("Checked DoD item: {}", item.label);
    Ok(())
}

pub async fn cmd_triage(
    store: &KvikkStore,
    project_id: &str,
    title: String,
    description: String,
) -> Result<(), Box<dyn std::error::Error>> {
    let detail = store
        .create_issue(CreateIssueInput {
            project_id: project_id.to_string(),
            issue_type: None,
            epic_id: None,
            parent_id: None,
            sprint_id: None,
            status: Some(IssueStatus::Triage),
            priority: None,
            title,
            description,
            tags: vec![],
            dod_labels: vec![],
            assignee_dev: None,
            assignee_reviewer: None,
            assignee_qa: None,
            actor: Some("cli".to_string()),
        })
        .await?;
    println!("Filed {} in Triage Inbox", detail.issue.key);
    Ok(())
}

pub async fn cmd_list(
    store: &KvikkStore,
    project_id: &str,
    status: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let parsed = status.and_then(IssueStatus::parse);
    let items = store.list_issues(project_id, parsed, None, false).await?;
    if items.is_empty() {
        println!("No tickets found.");
        return Ok(());
    }
    for i in items {
        println!(
            "{:<8} [{:<11}] [{:<6}] {}",
            i.key,
            i.status.as_str(),
            i.priority.as_str(),
            i.title
        );
    }
    Ok(())
}

pub async fn cmd_create(
    store: &KvikkStore,
    project_id: &str,
    title: String,
    description: String,
    priority: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let detail = store
        .create_issue(CreateIssueInput {
            project_id: project_id.to_string(),
            issue_type: None,
            epic_id: None,
            parent_id: None,
            sprint_id: None,
            status: Some(IssueStatus::Todo),
            priority: IssuePriority::parse(priority),
            title,
            description,
            tags: vec![],
            dod_labels: vec![],
            assignee_dev: None,
            assignee_reviewer: None,
            assignee_qa: None,
            actor: Some("cli".to_string()),
        })
        .await?;
    println!("Created {} — {}", detail.issue.key, detail.issue.title);
    Ok(())
}

pub async fn cmd_done(store: &KvikkStore, key: &str) -> Result<(), Box<dyn std::error::Error>> {
    let detail = store
        .update_issue(
            key,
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
                actor: Some("cli".into()),
            },
            false,
        )
        .await?;
    println!("Marked {} done", detail.issue.key);
    Ok(())
}

pub fn print_skill() {
    println!(
        r#"# Kvikk Agent Workflow (v{})

Use the built-in `kvikk mcp` tools when working in this repository:
1. Call `get_next_ticket` to fetch the highest-priority unleased `todo` ticket and its Definition of Done (DoD).
2. Call `claim_ticket(key, agent)` before editing code so another agent cannot collide on the same ticket.
3. For each DoD item, run the required check and call `verify_dod_item(dod_id, proof)` with concrete test/commit evidence.
4. When finished, call `update_ticket_status(key, "in_review")`. Never mark a ticket `done` directly; a human approves `done`.
5. File newly discovered bugs or tech debt via `create_triage_item` so they land in the Triage Inbox without cluttering the sprint board."#,
        env!("CARGO_PKG_VERSION")
    );
}
