//! Migration importers for Jira JSON (including Atlassian ADF -> Markdown)
//! and Linear CSV exports. Zero external parser bloat.

use serde_json::Value;

use crate::error::{KvikkError, Result};
use crate::models::{CreateIssueInput, IssuePriority, IssueStatus};

#[derive(Debug, Clone)]
pub struct ImportedTicket {
    pub title: String,
    pub description: String,
    pub status: IssueStatus,
    pub priority: IssuePriority,
    pub tags: Vec<String>,
    pub assignee_dev: Option<String>,
    pub story_points: Option<i64>,
}

/// Converts Atlassian Document Format (ADF) JSON or plain text into clean Markdown.
pub fn adf_to_markdown(value: &Value) -> String {
    match value {
        Value::String(s) => s.trim().to_string(),
        Value::Object(map) => {
            let node_type = map.get("type").and_then(Value::as_str).unwrap_or("");
            let content = map.get("content").and_then(Value::as_array);
            match node_type {
                "text" => map
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                "hardBreak" => "\n".to_string(),
                "heading" => {
                    let level = map
                        .get("attrs")
                        .and_then(|a| a.get("level"))
                        .and_then(Value::as_u64)
                        .unwrap_or(2)
                        .clamp(1, 6) as usize;
                    let inner = join_children(content, "");
                    format!("{} {inner}\n\n", "#".repeat(level))
                }
                "paragraph" => format!("{}\n\n", join_children(content, "")),
                "bulletList" | "orderedList" => format!("{}\n", join_children(content, "")),
                "listItem" => format!("- {}\n", join_children(content, "").trim()),
                "codeBlock" => format!("```\n{}\n```\n\n", join_children(content, "")),
                _ => join_children(content, ""),
            }
        }
        Value::Array(arr) => arr.iter().map(adf_to_markdown).collect::<Vec<_>>().join(""),
        _ => String::new(),
    }
}

fn join_children(children: Option<&Vec<Value>>, sep: &str) -> String {
    children
        .map(|arr| {
            arr.iter()
                .map(adf_to_markdown)
                .collect::<Vec<_>>()
                .join(sep)
        })
        .unwrap_or_default()
}

/// Parses Jira Cloud/Server `/rest/api/3/search/jql` JSON (`{ "issues": [...] }`) or a bare array.
pub fn parse_jira_json(raw: &str) -> Result<Vec<ImportedTicket>> {
    let root: Value = serde_json::from_str(raw)
        .map_err(|e| KvikkError::Validation(format!("invalid Jira JSON: {e}")))?;

    let issues = root
        .get("issues")
        .and_then(Value::as_array)
        .or_else(|| root.as_array())
        .ok_or_else(|| KvikkError::Validation("expected Jira JSON with `issues` array".into()))?;

    let mut out = Vec::with_capacity(issues.len());
    for item in issues {
        let fields = item.get("fields").unwrap_or(item);
        let summary = fields
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if summary.is_empty() {
            continue;
        }

        let orig_key = item.get("key").and_then(Value::as_str).unwrap_or("");
        let mut desc = fields
            .get("description")
            .map(adf_to_markdown)
            .unwrap_or_default()
            .trim()
            .to_string();
        if !orig_key.is_empty() {
            if !desc.is_empty() {
                desc.push_str("\n\n");
            }
            desc.push_str(&format!("Imported from Jira `{orig_key}`."));
        }

        let status_name = fields
            .get("status")
            .and_then(|s| s.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("todo");
        let priority_name = fields
            .get("priority")
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("medium");

        let mut tags: Vec<String> = fields
            .get("labels")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if !tags.iter().any(|t| t.eq_ignore_ascii_case("jira")) {
            tags.push("jira".into());
        }

        let assignee_dev = fields
            .get("assignee")
            .and_then(|a| a.get("displayName").or_else(|| a.get("name")))
            .and_then(Value::as_str)
            .map(str::to_string);

        out.push(ImportedTicket {
            title: summary.to_string(),
            description: desc,
            status: map_status(status_name),
            priority: map_priority(priority_name),
            tags,
            assignee_dev,
            story_points: None,
        });
    }

    Ok(out)
}

/// Parses a standard Linear CSV export (RFC-4180 compliant).
/// Notes `history_incomplete` in the description since Linear CSV omits state-transition history.
pub fn parse_linear_csv(raw: &str) -> Result<Vec<ImportedTicket>> {
    let rows = parse_csv_rows(raw);
    let Some(header) = rows.first() else {
        return Ok(Vec::new());
    };

    let col = |name: &str| {
        header
            .iter()
            .position(|h| h.trim().eq_ignore_ascii_case(name))
    };

    let title_idx = col("Title")
        .ok_or_else(|| KvikkError::Validation("Linear CSV missing `Title` column".into()))?;
    let id_idx = col("ID");
    let desc_idx = col("Description");
    let status_idx = col("Status");
    let prio_idx = col("Priority");
    let labels_idx = col("Labels");
    let assignee_idx = col("Assignee");
    let estimate_idx = col("Estimate");

    let mut out = Vec::new();
    for row in rows.iter().skip(1) {
        let title = row.get(title_idx).map(|s| s.trim()).unwrap_or("");
        if title.is_empty() {
            continue;
        }
        let orig_id = id_idx
            .and_then(|i| row.get(i))
            .map(|s| s.trim())
            .unwrap_or("");
        let mut desc = desc_idx
            .and_then(|i| row.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if !desc.is_empty() {
            desc.push_str("\n\n");
        }
        if !orig_id.is_empty() {
            desc.push_str(&format!(
                "Imported from Linear `{orig_id}` (CSV import: transition history incomplete)."
            ));
        } else {
            desc.push_str("Imported from Linear CSV (transition history incomplete).");
        }

        let status = status_idx
            .and_then(|i| row.get(i))
            .map(|s| map_status(s))
            .unwrap_or(IssueStatus::Todo);
        let priority = prio_idx
            .and_then(|i| row.get(i))
            .map(|s| map_priority(s))
            .unwrap_or(IssuePriority::Medium);

        let mut tags: Vec<String> = labels_idx
            .and_then(|i| row.get(i))
            .map(|s| {
                s.split(',')
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if !tags.iter().any(|t| t.eq_ignore_ascii_case("linear")) {
            tags.push("linear".into());
        }

        let assignee_dev = assignee_idx
            .and_then(|i| row.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let story_points = estimate_idx
            .and_then(|i| row.get(i))
            .and_then(|s| s.trim().parse::<i64>().ok())
            .filter(|&n| n > 0);

        out.push(ImportedTicket {
            title: title.to_string(),
            description: desc,
            status,
            priority,
            tags,
            assignee_dev,
            story_points,
        });
    }

    Ok(out)
}

pub fn into_create_input(
    project_id: &str,
    ticket: ImportedTicket,
    actor: &str,
) -> CreateIssueInput {
    CreateIssueInput {
        project_id: project_id.to_string(),
        issue_type: None,
        epic_id: None,
        parent_id: None,
        sprint_id: None,
        status: Some(ticket.status),
        priority: Some(ticket.priority),
        title: ticket.title,
        description: ticket.description,
        tags: ticket.tags,
        dod_labels: vec![],
        assignee_dev: ticket.assignee_dev,
        assignee_reviewer: None,
        assignee_qa: None,
        actor: Some(actor.to_string()),
    }
}

fn map_status(raw: &str) -> IssueStatus {
    let s = raw.trim().to_lowercase();
    if s.contains("triage") {
        IssueStatus::Triage
    } else if s.contains("done") || s.contains("closed") || s.contains("resolved") {
        IssueStatus::Done
    } else if s.contains("review") || s.contains("qa") {
        IssueStatus::InReview
    } else if s.contains("progress") || s.contains("doing") || s.contains("started") {
        IssueStatus::InProgress
    } else if s.contains("cancel") || s.contains("declin") || s.contains("wont") {
        IssueStatus::Declined
    } else {
        IssueStatus::Todo
    }
}

fn map_priority(raw: &str) -> IssuePriority {
    let p = raw.trim().to_lowercase();
    if p.contains("urgent")
        || p.contains("highest")
        || p.contains("blocker")
        || p.contains("critical")
    {
        IssuePriority::Urgent
    } else if p.contains("high") {
        IssuePriority::High
    } else if p.contains("low") || p.contains("lowest") {
        IssuePriority::Low
    } else {
        IssuePriority::Medium
    }
}

fn parse_csv_rows(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                _ => field.push(c),
            }
        }
    }

    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jira_adf_json_to_markdown() {
        let raw = r#"{
            "issues": [{
                "key": "ENG-42",
                "fields": {
                    "summary": "Migrate search index",
                    "description": {
                        "type": "doc",
                        "content": [{
                            "type": "paragraph",
                            "content": [{ "type": "text", "text": "Switch to FTS5 triggers" }]
                        }]
                    },
                    "status": { "name": "In Review" },
                    "priority": { "name": "Highest" },
                    "labels": ["search"],
                    "assignee": { "displayName": "Akash" }
                }
            }]
        }"#;
        let parsed = parse_jira_json(raw).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].status, IssueStatus::InReview);
        assert_eq!(parsed[0].priority, IssuePriority::Urgent);
        assert!(parsed[0].description.contains("Switch to FTS5 triggers"));
        assert!(parsed[0].description.contains("ENG-42"));
    }

    #[test]
    fn parses_linear_csv_with_quotes() {
        let csv = "ID,Title,Description,Status,Priority,Labels,Assignee,Estimate\n\
                   LIN-9,\"Fix, comma handling\",\"Line 1\nLine 2\",In Progress,High,\"backend, bug\",Akash,5\n";
        let parsed = parse_linear_csv(csv).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].title, "Fix, comma handling");
        assert_eq!(parsed[0].status, IssueStatus::InProgress);
        assert_eq!(parsed[0].priority, IssuePriority::High);
        assert_eq!(parsed[0].story_points, Some(5));
        assert!(parsed[0].tags.contains(&"backend".to_string()));
    }
}
