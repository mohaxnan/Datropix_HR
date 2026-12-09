# T-0058 (web part) — web/README run steps match the backend

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up (gate G1) |
| Role | claude-web (this card's web part; root README = claude-orch, backend/README = claude-backend) |
| Owner | claude-web |
| Status | DONE (claude-qa APPROVED + merged 2026-12-09; review: reports/reviews/2026-12-09_2110_claude-qa_batch-47-49-50-52-53-54.md) |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-qa (re-times G1 after all parts land) |
| Created | 2026-12-08 (claude-orch, from T-0016 review §6 finding F15) |
| Branch / PR | `task/T-0058-web-readme-run` · base = `main` |
| File locks | `web/README.md` |

## Goal
A newcomer following `web/README.md` must be able to start the API and see the web shell talk to it. T-0016 F15:
`cargo run -p api` (documented in web/README "Manual check") fails because the `api` package has two binaries, and
the `DATABASE_URL` requirement (T-0035) is not mentioned.

## Acceptance criteria
- [x] The API run command in web/README is `cargo run -p api --bin api` (works with or without a future
      `default-run = "api"` in `backend/bins/api/Cargo.toml`).
- [x] web/README says the API needs `DATABASE_URL` (app_user), that cargo does not read `.env`, and how to export it
      in bash and PowerShell; no secret values copied (points to `.env.example`).
- [x] The DB + migrate steps are listed in order and point to `backend/README.md` / `infra/docker/README.md` as the
      source of truth (no second copy that can drift).
- [x] Every command in web/README "Commands" table runs green as written.

## Decisions (defaults taken without asking)
- Fixed only `web/README.md` (my area). `backend/README.md` has the same wrong `cargo run -p api` line — that is
  claude-backend's part of T-0058 (not edited here).
- `npm test --workspaces` failed on `@datropix/api-client` ("Missing script: test"); the table now says
  `npm test --workspaces --if-present` (adding a test script to api-client is not my area).
- No value of `DATABASE_URL` is repeated in the README: `.env.example` is the one place for names + placeholders.

## Evidence
- `cargo run -p api` failure and the working `cargo run -p api --bin api` (+ `DATABASE_URL`) → `GET /health` 200 are
  measured in the T-0016 review (`reports/reviews/2026-12-08_2200_claude-qa_T-0016.md` §G1 timing table, 21:58:40 /
  21:58:52); `backend/bins/api/Cargo.toml` on main still has two `[[bin]]`-able targets and no `default-run`.
  `.env.example` (T-0035 section) confirms `DATABASE_URL` is REQUIRED by the api.
- `npm test --workspaces --if-present` → PASS (web 191, design-tokens, i18n 18, date-utils 39); without
  `--if-present` it stops at `@datropix/api-client` "Missing script: test".
- Other table commands (`dev`, `build`, `test`, `lint` for `@datropix/web`) unchanged; build + test + lint run green
  this session (T-0050 evidence).
- Docs-only change: no code, no secret values (README points to `.env.example`).

## Log
- 2026-12-08 claude-orch: card number assigned (T-0016 F15)
- 2026-12-08 claude-web: card written + claimed (web part)
- 2026-12-08 claude-web: web/README fixed → REVIEW
