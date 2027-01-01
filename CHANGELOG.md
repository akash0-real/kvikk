# Changelog

## [0.1.1](https://github.com/akash0-real/kvikk/compare/kvikk-v0.1.0...kvikk-v0.1.1) (2027-01-01)


### Features

* **cli:** add /api/issues/bulk, /api/sprints/{id}/burndown, /api/import, and kvikk import CLI ([ada4f50](https://github.com/akash0-real/kvikk/commit/ada4f50de696d06e53e89d033a9063dd6cea244a))
* **cli:** add Free OIDC + GitHub OAuth2 SSO and import-jira / import-linear commands ([6d4b6c9](https://github.com/akash0-real/kvikk/commit/6d4b6c9614fad3cf1d6e9fa3fb480ef9a6aab92d))
* **cli:** add live SSE (/api/events), HTTP MCP (/mcp), systemd unit, and Dockerfile ([d8035bd](https://github.com/akash0-real/kvikk/commit/d8035bd1a63859f96f324eb10031175d1c55e8af))
* **cli:** add optional token auth, comments API, MCP add_comment, and CLI backup/list/create/done ([dbccfd6](https://github.com/akash0-real/kvikk/commit/dbccfd6728ec61715f5edc8e9fea47d2405ab58f))
* **cli:** add Poker/Standup REST routes, kvikk standup CLI, and MCP standup_digest ([115399f](https://github.com/akash0-real/kvikk/commit/115399f387824f6796b4c7a20f2b72f973b65540))
* **cli:** add Retro/Health endpoints, GitHub PR webhook auto-transitions, and MCP query_aging_wip ([9fbec8b](https://github.com/akash0-real/kvikk/commit/9fbec8be6bb5e4a24495f9c44805c651be91b08f))
* **cli:** add single-binary Axum server, MCP stdio host, and CLI commands ([9791903](https://github.com/akash0-real/kvikk/commit/97919033f5d2bb18974321b9b446b4942a058cf5))
* **core:** add atomic bulk updates, sprint burndown math, and workspace JSON import ([07a002d](https://github.com/akash0-real/kvikk/commit/07a002d93af735bc38c26e84921f3b2f1340dbe4))
* **core:** add inline Planning Poker voting and 24h async Standup digest ([a472d89](https://github.com/akash0-real/kvikk/commit/a472d890720d30689d6c1262712dd510920d1df0))
* **core:** add multi-role ownership (dev, reviewer, qa) and schema migration ([1ed0bc8](https://github.com/akash0-real/kvikk/commit/1ed0bc8f4c8e94a82ea0ae5d80f2d23888339e23))
* **core:** add Sprint Retro items, 1-click ticket conversion, and Type-7 cycle-time SLEs ([e8a1576](https://github.com/akash0-real/kvikk/commit/e8a157640d27c68762d7be85e15e40f09019cc76))
* **core:** add SQLite WAL store, fractional rank, DoD, leases, and immutable events ([3580fca](https://github.com/akash0-real/kvikk/commit/3580fcadb25267e46968e0c008e076ec6b8e7916))
* **core:** add subtasks, tags, and ticket comments with migrations and tests ([e7d35be](https://github.com/akash0-real/kvikk/commit/e7d35be0560bb58b5ab7b4575a4530fb99b303ff))
* **core:** add users/sessions tables and Jira ADF JSON + Linear CSV importers ([451ef90](https://github.com/akash0-real/kvikk/commit/451ef90331e146ca63fcf2428d7ffdb58e3992ad))
* Kvikk v1.0 (Free OIDC + GitHub OAuth2 SSO, Jira/Linear Importers, Release Binary CI) ([10b0038](https://github.com/akash0-real/kvikk/commit/10b0038c84d87fbd3c9bc5c573cf988224f5e9ba))
* Phase 1 MVP (single-binary Rust server, MCP stdio, CLI, and React PWA) ([b0dd02d](https://github.com/akash0-real/kvikk/commit/b0dd02d49cd4567536ac145b01f6f9ab21ceae03))
* Phase 2 (GPL-3.0 license, multi-role ownership, live SSE, HTTP MCP, self-host ops) ([c62069d](https://github.com/akash0-real/kvikk/commit/c62069d518928b4af11c252114690b5bec7d755d))
* Phase 3 (Sprint Retrospectives, Cycle-Time SLE Flow Health, GitHub PR Webhooks) ([3ba5b98](https://github.com/akash0-real/kvikk/commit/3ba5b983a2e28486b273e82ff6ae4cfe58fc9bd3))
* Phase 4 (Inline Planning Poker + Async Standup Auto-Digest) ([cb3ecc0](https://github.com/akash0-real/kvikk/commit/cb3ecc03fd2aa4e879eb3a6e948e357ac375698b))
* Phase 5 (Bulk Ticket Ops, Brutalist SVG Sprint Burndown, Workspace JSON Import) ([4e61e5a](https://github.com/akash0-real/kvikk/commit/4e61e5a65eb1d8dcfbcb94096dedd46038ba7d91))
* Phase 6 (Subtasks, Tags, Comments, Filters, Optional Team Auth, CLI Power-Ups, Labeler Fix) ([526d84b](https://github.com/akash0-real/kvikk/commit/526d84b1b777c276a456032fca1b1085bd03f2f5))
* **web:** add inline Fibonacci Planning Poker and Standup Digest modal ([43d7891](https://github.com/akash0-real/kvikk/commit/43d7891eb68ab1a6c390c9ccc71c6612a6870fcd))
* **web:** add multi-select bulk bar, brutalist SVG sprint burndown, and JSON import ([44cd4fb](https://github.com/akash0-real/kvikk/commit/44cd4fbabe5b9ef965a8b2334776636424d69274))
* **web:** add React PWA board, triage inbox, DoD checklist, and native dialogs ([5e0eae4](https://github.com/akash0-real/kvikk/commit/5e0eae402f50142cee7ffeeb72ade1ef1ddc86a8))
* **web:** add subtasks, tags, comments, board/backlog filter strip, and token login gate ([0ab66af](https://github.com/akash0-real/kvikk/commit/0ab66af9b3e07548cf2d7bb17b69b320a692d97d))
* **web:** add Swiss-brutalist Retro and Flow Health tabs (shortcuts 4 and 5) ([678e583](https://github.com/akash0-real/kvikk/commit/678e5837eb3ff3fe47072c67cc6f40584e3611f2))
* **web:** redesign UI in professional Swiss-brutalism and add DESIGN.md ([86105cb](https://github.com/akash0-real/kvikk/commit/86105cb528b0616299af711b79dde05f1f32337c))
* **web:** wire GitHub OAuth2 and OIDC SSO login buttons and signed-in user identity ([15642e6](https://github.com/akash0-real/kvikk/commit/15642e6073b403fa6e95675c41e501f5fe8e0ba5))
* **web:** wire live SSE sync, multi-role ownership, project creation, and JSON export ([2dd4f8a](https://github.com/akash0-real/kvikk/commit/2dd4f8aa10f208f920aee1e40e1d4078d9f1e7ad))


### Bug Fixes

* **ci:** switch PR labeler from pull_request_target to pull_request ([443c5de](https://github.com/akash0-real/kvikk/commit/443c5de3e2e590b2d055718a5de2223374aaa2f2))
* **core:** remove redundant into_iter in zip for Rust 1.101 clippy ([a19beb8](https://github.com/akash0-real/kvikk/commit/a19beb8efb7ef9f9674e69cfcbbd6c38ebbefe10))
* **security:** drop sqlx default features to remove rsa (RUSTSEC-2023-0071) ([c4e3607](https://github.com/akash0-real/kvikk/commit/c4e360718704fa2b0d1939dd363470bb1fb3aee1))
