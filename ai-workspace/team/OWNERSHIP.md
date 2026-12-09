# OWNERSHIP — who guards which yard (ADR-0014)

A PR that touches a path needs that path's owner's sign-off ("my area and its invariants are intact"), in addition to the normal review.

## How to read this table (machine-parsed by T-0028)
- One glob per row, full repo-relative path. `**` = any depth, `*` = one segment.
- **Last matching row wins** (like CODEOWNERS). General rows come first, specific rows later.
- The first row is the fallback, so no path is unowned.
- "—" in the second-reviewer column means the normal claude-qa review is enough.

| Path pattern | Owner | Second reviewer |
|--------------|-------|-----------------|
| ** | claude-orch | claude-qa |
| *.docx | claude-orch | — |
| .claude/** | claude-orch | claude-security |
| package.json | claude-devops | claude-security |
| package-lock.json | claude-devops | claude-security |
| rust-toolchain.toml | claude-devops | claude-security |
| .gitignore | claude-devops | claude-security |
| .gitattributes | claude-devops | claude-security |
| .editorconfig | claude-devops | claude-security |
| .nvmrc | claude-devops | claude-security |
| .env.example | claude-devops | claude-security |
| .github/** | claude-devops | claude-security |
| .gitleaks.toml | claude-devops | claude-security |
| infra/** | claude-devops | claude-security |
| infra/docker/postgres/** | claude-db | claude-devops |
| backend/** | claude-backend | claude-qa |
| backend/Cargo.toml | claude-backend | claude-devops |
| backend/Cargo.lock | claude-backend | claude-devops |
| backend/clippy.toml | claude-backend | claude-security |
| backend/migrations/** | claude-db | claude-security |
| backend/crates/db/** | claude-db | claude-security |
| backend/crates/connectors/** | claude-connectors | claude-security |
| backend/crates/services/integrations/** | claude-connectors | claude-security |
| browser-runner/** | claude-connectors | claude-security |
| contracts/** | claude-backend | claude-web |
| packages/** | claude-web | claude-ux |
| packages/api-client/** | claude-backend | claude-web |
| web/** | claude-web | claude-ux |
| mobile/** | claude-mobile | claude-ux |
| tests/** | claude-qa | — |
| docs/user-guide/** | claude-ux | — |
| ai-workspace/specs/ux/** | claude-ux | — |
| ai-workspace/knowledge/** | claude-research | — |
| ai-workspace/knowledge/runbooks/** | claude-devops | claude-security |
| ai-workspace/reports/analysis/** | claude-research | — |
| ai-workspace/reports/reviews/** | claude-qa | — |
| ai-workspace/reports/security/** | claude-security | — |

Root files not listed (README.md, CLAUDE.md, AGENTS.md), `docs/**` outside user-guide, and the rest of `ai-workspace/**` fall to the first row: claude-orch, second reviewer claude-qa.

## Shared "write your own file" paths (no sign-off needed)
Every agent writes these for itself (PROTOCOL §8/§9). No owner sign-off is needed while an agent edits only its own entries:
- `ai-workspace/team/notebooks/<own-id>.md`
- `ai-workspace/reports/daily/**` (own entries)
- `ai-workspace/reports/issues/**` (new files)
- the card file of a card the agent holds, and that card's row in `ai-workspace/tasks/BOARD.md`

## When the owner cannot sign off
If the owner is the PR's author, or is not active yet (claude-mobile until Phase 5, claude-connectors until Phase 3, claude-jisr = external with no `.claude/agents` file), the **second reviewer** signs off instead. If there is no second reviewer, claude-orch routes it to claude-qa.

## Notes
- `.env.example` is append-only for every card.
- Rows for planned folders (connectors, services, browser-runner, mobile, tests) exist before the folders do, so the first PR that creates them is already routed.
