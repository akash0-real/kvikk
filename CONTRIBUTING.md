# Contributing to Kvikk

Thanks for contributing to **Kvikk**!

## Commit Messages (Conventional Commits)
We use **Release Please** to automate versioning and changelogs. Please format commit messages and PR titles using [Conventional Commits](https://www.conventionalcommits.org/):

- `feat: add triage inbox keyboard shortcuts` (minor bump)
- `fix: prevent stale drag-and-drop rank overwrite` (patch bump)
- `chore: update dependencies` (no release bump)
- `docs: clarify MCP stdio flags`
- `refactor: simplify sqlite writer pool`
- `feat!: change MCP lease schema` (major bump)

## Pull Requests
- Keep PRs focused and small.
- Ensure CI (`fmt`, `clippy`, `test`, `web build`) passes before requesting review.
- Signed commits are encouraged.
