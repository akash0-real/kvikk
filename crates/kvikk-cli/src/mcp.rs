//! Built-in MCP stdio server (JSON-RPC 2.0) for coding agents.
//! shortcut: direct JSON-RPC stdio in Phase 1 to avoid heavy SDK deps and RUSTSEC-2026-0543;
//! adopt `rmcp` Streamable HTTP transport when adding remote HTTP MCP in Phase 2.

use kvikk_core::{CreateIssueInput, IssuePriority, IssueStatus, KvikkStore, UpdateIssueInput};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Deserialize)]
pub struct RpcRequest {
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

pub async fn dispatch_http(
    store: &KvikkStore,
    project_id: &str,
    read_only: bool,
    req: RpcRequest,
) -> Option<Value> {
    let id = req.id?;
    Some(handle_request(store, project_id, read_only, id, &req.method, req.params).await)
}

pub async fn run_stdio(
    store: KvikkStore,
    project_id: String,
    read_only: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let stdin = BufReader::new(tokio::io::stdin());
    let mut lines = stdin.lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req: RpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(err) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("parse error: {err}") }
                });
                write_frame(&mut stdout, &err_resp).await?;
                continue;
            }
        };

        // Notifications have no id and expect no response.
        let Some(id) = req.id else {
            continue;
        };

        let response =
            handle_request(&store, &project_id, read_only, id, &req.method, req.params).await;
        write_frame(&mut stdout, &response).await?;
    }

    Ok(())
}

async fn write_frame(
    stdout: &mut tokio::io::Stdout,
    payload: &Value,
) -> Result<(), std::io::Error> {
    let mut bytes = serde_json::to_vec(payload)?;
    bytes.push(b'\n');
    stdout.write_all(&bytes).await?;
    stdout.flush().await
}

async fn handle_request(
    store: &KvikkStore,
    project_id: &str,
    read_only: bool,
    id: Value,
    method: &str,
    params: Value,
) -> Value {
    match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "kvikk", "version": env!("CARGO_PKG_VERSION") }
            }
        }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": tool_definitions(read_only) }
        }),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(store, project_id, read_only, name, args).await {
                Ok(data) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": serde_json::to_string_pretty(&data).unwrap_or_default() }]
                    }
                }),
                Err(msg) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "isError": true,
                        "content": [{ "type": "text", "text": msg }]
                    }
                }),
            }
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("method not found: {method}") }
        }),
    }
}

fn tool_definitions(read_only: bool) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "get_next_ticket",
            "description": "Return the highest-priority unleased todo ticket with its Definition of Done checklist.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "read_ticket_with_dod",
            "description": "Read a ticket by key (e.g. KVK-1) or id including DoD checklist and recent events.",
            "inputSchema": {
                "type": "object",
                "properties": { "key": { "type": "string" } },
                "required": ["key"]
            }
        }),
        json!({
            "name": "list_triage",
            "description": "List all tickets currently waiting in the Triage Inbox.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "search_issues",
            "description": "Search issues by key, title, or description via FTS5.",
            "inputSchema": {
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }
        }),
        json!({
            "name": "query_aging_wip",
            "description": "Return project cycle-time SLE percentiles (50/85/95), carryover rate, and aging WIP tickets.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "standup_digest",
            "description": "Return an auto-generated async daily standup digest in Markdown and structured JSON.",
            "inputSchema": {
                "type": "object",
                "properties": { "hours": { "type": "integer", "default": 24 } }
            }
        }),
    ];

    if !read_only {
        tools.extend([
            json!({
                "name": "claim_ticket",
                "description": "Atomically lease a ticket (30m TTL) and move it to in_progress.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "key": { "type": "string" },
                        "agent": { "type": "string" }
                    },
                    "required": ["key", "agent"]
                }
            }),
            json!({
                "name": "verify_dod_item",
                "description": "Check off a DoD checklist item with mandatory test or commit proof.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "dod_id": { "type": "string" },
                        "proof": { "type": "string" },
                        "agent": { "type": "string" }
                    },
                    "required": ["dod_id", "proof"]
                }
            }),
            json!({
                "name": "update_ticket_status",
                "description": "Move a ticket to todo, in_progress, or in_review. Agents cannot mark tickets done directly.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "key": { "type": "string" },
                        "status": { "type": "string", "enum": ["todo", "in_progress", "in_review"] },
                        "agent": { "type": "string" }
                    },
                    "required": ["key", "status"]
                }
            }),
            json!({
                "name": "create_triage_item",
                "description": "File a newly discovered bug or follow-up into the Triage Inbox without polluting the sprint board.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "description": { "type": "string" },
                        "priority": { "type": "string", "enum": ["low", "medium", "high", "urgent"] },
                        "agent": { "type": "string" }
                    },
                    "required": ["title"]
                }
            }),
            json!({
                "name": "add_comment",
                "description": "Post a progress update, PR link, or blocker note onto a ticket.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "key": { "type": "string" },
                        "body": { "type": "string" },
                        "agent": { "type": "string" }
                    },
                    "required": ["key", "body"]
                }
            }),
        ]);
    }

    tools
}

async fn call_tool(
    store: &KvikkStore,
    project_id: &str,
    read_only: bool,
    name: &str,
    args: Value,
) -> Result<Value, String> {
    match name {
        "get_next_ticket" => {
            let next = store
                .next_ticket(project_id)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({ "ticket": next }))
        }
        "read_ticket_with_dod" => {
            let key = args
                .get("key")
                .and_then(Value::as_str)
                .ok_or("missing key")?;
            let detail = store
                .get_issue_by_key_or_id(key)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(detail).unwrap_or_default())
        }
        "list_triage" => {
            let items = store
                .list_issues(project_id, Some(IssueStatus::Triage), None, false)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({ "items": items }))
        }
        "search_issues" => {
            let q = args.get("query").and_then(Value::as_str).unwrap_or("");
            let items = store
                .search_issues(project_id, q)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({ "items": items }))
        }
        "query_aging_wip" => {
            let health = store
                .project_health(project_id)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(health).unwrap_or_default())
        }
        "standup_digest" => {
            let hours = args.get("hours").and_then(Value::as_i64).unwrap_or(24);
            let digest = store
                .standup_digest(project_id, hours)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(digest).unwrap_or_default())
        }
        "claim_ticket"
        | "verify_dod_item"
        | "update_ticket_status"
        | "create_triage_item"
        | "add_comment"
            if read_only =>
        {
            Err("MCP server is running in --read-only mode".into())
        }
        "claim_ticket" => {
            let key = args
                .get("key")
                .and_then(Value::as_str)
                .ok_or("missing key")?;
            let agent = args
                .get("agent")
                .and_then(Value::as_str)
                .unwrap_or("mcp-agent");
            let detail = store
                .claim_ticket(key, agent, None)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(detail).unwrap_or_default())
        }
        "verify_dod_item" => {
            let dod_id = args
                .get("dod_id")
                .and_then(Value::as_str)
                .ok_or("missing dod_id")?;
            let proof = args
                .get("proof")
                .and_then(Value::as_str)
                .map(str::to_string);
            let agent = args
                .get("agent")
                .and_then(Value::as_str)
                .unwrap_or("mcp-agent");
            let item = store
                .toggle_dod_item(dod_id, true, proof, agent, true)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(item).unwrap_or_default())
        }
        "update_ticket_status" => {
            let key = args
                .get("key")
                .and_then(Value::as_str)
                .ok_or("missing key")?;
            let status_str = args
                .get("status")
                .and_then(Value::as_str)
                .ok_or("missing status")?;
            let status = IssueStatus::parse(status_str)
                .ok_or_else(|| format!("invalid status: {status_str}"))?;
            let agent = args
                .get("agent")
                .and_then(Value::as_str)
                .unwrap_or("mcp-agent");
            let detail = store
                .update_issue(
                    key,
                    UpdateIssueInput {
                        title: None,
                        description: None,
                        issue_type: None,
                        epic_id: None,
                        status: Some(status),
                        priority: None,
                        sprint_id: None,
                        tags: None,
                        assignee_dev: None,
                        assignee_reviewer: None,
                        assignee_qa: None,
                        story_points: None,
                        expected_updated_at: None,
                        actor: Some(agent.to_string()),
                    },
                    true,
                )
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(detail).unwrap_or_default())
        }
        "create_triage_item" => {
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .ok_or("missing title")?;
            let description = args
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("");
            let priority = args
                .get("priority")
                .and_then(Value::as_str)
                .and_then(IssuePriority::parse);
            let agent = args
                .get("agent")
                .and_then(Value::as_str)
                .unwrap_or("mcp-agent");
            let detail = store
                .create_issue(CreateIssueInput {
                    project_id: project_id.to_string(),
                    issue_type: None,
                    epic_id: None,
                    parent_id: None,
                    sprint_id: None,
                    status: Some(IssueStatus::Triage),
                    priority,
                    title: title.to_string(),
                    description: description.to_string(),
                    tags: vec![],
                    dod_labels: vec![],
                    assignee_dev: None,
                    assignee_reviewer: None,
                    assignee_qa: None,
                    actor: Some(agent.to_string()),
                })
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(detail).unwrap_or_default())
        }
        "add_comment" => {
            let key = args
                .get("key")
                .and_then(Value::as_str)
                .ok_or("missing key")?;
            let body = args
                .get("body")
                .and_then(Value::as_str)
                .ok_or("missing body")?;
            let agent = args
                .get("agent")
                .and_then(Value::as_str)
                .unwrap_or("mcp-agent");
            let comment = store
                .add_comment(key, agent, body)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(comment).unwrap_or_default())
        }
        _ => Err(format!("unknown tool: {name}")),
    }
}
