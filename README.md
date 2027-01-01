# Kvikk

**Kvikk** is a fast, open-source, single-binary Scrum tool built in Rust for humans and AI coding agents—no per-seat pricing, no 13-container Docker sprawl, no enterprise bloat.

## Core Ideas
- **Single binary (`kvikk serve`) + embedded PWA:** Runs locally on SQLite WAL or self-hosted for small teams.
- **Built-in MCP server (`kvikk mcp`):** Coding agents pull specs, lease tickets, verify Definition of Done (DoD) items with proof, and file bugs into a dedicated **Triage Inbox** without trashing your sprint board.
- **Opinionated & fast:** Keyboard-first navigation, `O(1)` fractional-index board ordering, native DoD checklists, and append-only `issue_events`.

## Status
Early bootstrap — CI, Release Please, and Dependabot are wired up; core Rust + Web scaffolding is next.

## License
Licensed under the [Apache License 2.0](LICENSE).
