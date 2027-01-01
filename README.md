# Kvikk

Kvikk is an open-source, single-binary Scrum board built in Rust for humans and AI coding agents. It runs locally on SQLite WAL with zero Docker containers, zero per-seat pricing, and a built-in MCP server.

## Quickstart

Build the embedded web UI and start the server:

```bash
cd web && npm install && npm run build
cd .. && cargo run -- serve
```

Open `http://127.0.0.1:8080`. Keyboard shortcuts: `C` creates a ticket, `Cmd/Ctrl + K` or `/` searches via FTS5, `1`/`2`/`3` switches between Board, Backlog, and Triage, and `J`/`K`/`A`/`D` triages inbox items.

## CLI & Built-in MCP Server

```bash
# Run the MCP server over stdio for Claude Code, Cursor, or Codex
cargo run -- mcp
cargo run -- mcp --read-only

# Terminal workflow
cargo run -- triage "Fix WAL checkpoint race"
cargo run -- next --json
cargo run -- start KVK-1
cargo run -- skill show
cargo run -- export > backup.json
```

## Architecture

- `crates/kvikk-core`: SQLite WAL (1 dedicated writer + 8 readers, `busy_timeout=5000`, `VACUUM INTO` pre-migration backups), `O(1)` byte-slice fractional-index rank, append-only `issue_events` triggers, scoped FTS5 search, atomic agent leases with TTL, and Definition of Done (DoD) proof rules.
- `crates/kvikk-cli`: Single binary combining the Axum REST API, embedded Vite PWA (`rust-embed`), JSON-RPC 2.0 MCP stdio server, and terminal CLI.
- `web/`: React + TypeScript + TanStack Query + `@atlaskit/pragmatic-drag-and-drop` PWA using native `<dialog closedby="any">` modals and CSS `light-dark()` color schemes.

## License

GNU General Public License v3.0 or later (GPL-3.0-or-later). See [LICENSE](LICENSE).
