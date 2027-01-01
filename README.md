# Kvikk

Kvikk is a free, open-source (GPL-3.0), single-binary Scrum board built in Rust for humans and AI coding agents. One binary serves the Swiss-Brutalist web PWA, REST API, live SSE stream, Streamable HTTP + stdio MCP server, and terminal CLI on top of SQLite WAL.

## Features

- **Core Scrum & Kanban:** Projects, Sprints (with rollover & `carried xN` tracking), Backlog, 4-column drag-and-drop Board (`O(1)` fractional-index rank), Subtasks, `#tags`, Comments, Multi-role ownership (`Dev`, `Reviewer`, `QA`), and zero-JQL filters.
- **Built-in Ceremonies:** Inline blind Fibonacci Planning Poker, 3-column Sprint Retrospectives with 1-click ticket conversion, and 24h Async Standup Markdown digests.
- **Triage Inbox & MCP Server:** Coding agents connect via `kvikk mcp` (stdio) or `POST /mcp` (`/mcp/readonly`), take 30-minute atomic ticket leases, verify Definition of Done checklists with proof, and file bugs into Triage without cluttering your board.
- **Passive Flow Health:** Exact Hyndman-Fan Type-7 50/85/95 cycle-time SLEs from append-only `issue_events`, Aging WIP detection, Carryover Rate, and an inline SVG Sprint Burndown chart.
- **GitHub & Migrations:** HMAC-SHA256 verified GitHub PR webhook auto-transitions (`POST /api/webhooks/github`), lossless JSON export/import, plus Jira JSON (ADF to Markdown) and Linear CSV importers.
- **Zero "SSO Tax":** Local mode requires no login. For self-hosted teams, enable Free OIDC (Google, Authentik, Keycloak, Pocket ID), GitHub OAuth2, or a shared `KVIKK_API_TOKEN`.

## Quickstart

```bash
cd web && npm ci && npm run build
cd .. && cargo run -- serve
```

Open `http://127.0.0.1:8080`. Keyboard shortcuts: `C` new ticket, `Cmd/Ctrl+K` or `/` search, `1`-`5` switch views (`Board`, `Backlog`, `Triage`, `Retro`, `Health`), `J`/`K`/`A`/`D` triage inbox.

## CLI & MCP Commands

```bash
kvikk serve --host 127.0.0.1 --port 8080
kvikk mcp [--read-only]
kvikk skill show

kvikk list [--status todo]
kvikk create "Ship WAL backup" --priority high
kvikk triage "Fix Safari dialog backdrop"
kvikk next [--json]
kvikk start KVK-1
kvikk check <dod_id> --proof "cargo test passed"
kvikk done KVK-1
kvikk standup [--hours 24]

kvikk backup kvikk-backup.db
kvikk export > workspace.json
kvikk import workspace.json
kvikk import-jira jira-export.json
kvikk import-linear linear-export.csv
```

## Self-Hosting & Free SSO Configuration

Use `Dockerfile` or `deploy/kvikk.service` behind Caddy/Traefik. Optional environment variables:

```bash
KVIKK_DB=/var/lib/kvikk/kvikk.db
KVIKK_PUBLIC_URL=https://kvikk.example.com
KVIKK_API_TOKEN=...                 # Bearer token + token login
KVIKK_GITHUB_WEBHOOK_SECRET=...     # HMAC-SHA256 for /api/webhooks/github
KVIKK_GITHUB_CLIENT_ID=...          # GitHub OAuth2
KVIKK_GITHUB_CLIENT_SECRET=...
KVIKK_OIDC_ISSUER=...               # Free OIDC (Authentik, Keycloak, Pocket ID, Google)
KVIKK_OIDC_CLIENT_ID=...
KVIKK_OIDC_CLIENT_SECRET=...
```

## License

GNU General Public License v3.0 or later (`GPL-3.0-or-later`). See [LICENSE](LICENSE).
