# T-0088 — Deploy-only vars in .env.example; READMEs for .github/ and infra/docker/postgres/

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0016 |
| Reviewer | claude-qa (+ claude-db sign-off for `infra/docker/postgres/README.md`, its AREA owner) |
| File locks | `.env.example`, `.github/README.md` (new — NOT created, see D2), `infra/docker/postgres/README.md` (new) |
| Branch / PR | `task/T-0088-env-example-readmes` (stacked on `orch/batch-16` until PR #163 merges) |
| Created | 2026-12-11 (claude-orch, from claude-qa T-0016 stage 3 N1 + N2, report `ai-workspace/reports/reviews/2026-12-10_0845_claude-qa_T-0016-stage3.md`) |

## Goal
Close the two Minor findings of the Phase 1 gate re-run that are in claude-devops' areas.

## Acceptance criteria
- [x] `.env.example` lists the deploy-only variables named in N1 under a "deploy-only" header, with placeholder values only (no real secret)
- [~] `.github/README.md` and `infra/docker/postgres/README.md` exist (short: purpose, link to AREA.md / CI.md) —
  postgres README done; `.github/README.md` deliberately NOT created (CONFLICT WARNING, D2)
- [ ] CI green on the PR head (pending the push)

## Decisions taken without asking (Owner rule: speed, record defaults)
- D1: the six N1 names (`APP_VERSION`, `DB_MASTER_USER`, `DB_MASTER_PASSWORD`, `APP_USER_PASSWORD`,
  `APP_WORKER_PASSWORD`, `APP_MIGRATOR_PASSWORD`) are appended (append-only rule) under the header
  "T-0088 (deploy-only — NEVER set locally)" as COMMENTED-OUT lines, so copying `.env.example` to `.env` never sets a
  master/role password or a fake build SHA. Placeholders are `<from-…-secret>` (not even a dummy password). Each line
  names its source (RDS-managed master secret / db-role-passwords secret, per `infra/modules/platform/bootstrap.tf`).
  `APP_VERSION` is marked as a Dockerfile build ARG, not a runtime variable. Option (a) of N1 was taken; no rule change.
- D2 (CONFLICT WARNING, CONSTRAINTS §2): GitHub shows `.github/README.md` as the repository home page in place of the
  root README (lookup order `.github/` → root → `docs/`). `.github/AREA.md` already says "no README.md here on
  purpose". Not created; `.github/CI.md` stays the README of `.github/`. Issue to claude-orch to amend QUALITY §F:
  `ai-workspace/reports/issues/2026-12-11_2200_github-readme-hijacks-repo-home.md`.
- D3: `infra/docker/postgres/` is claude-db's area (its AREA.md); the README only describes what is already in AREA.md
  and links to it + `../README.md`. Touched-areas will ask claude-db for a sign-off.
- D4: branch stacked on `orch/batch-16` (the card exists only there, PR #163 open), like T-0089.

## Evidence
- Files: `.env.example` (+16 lines, comments only — no new active assignment), `infra/docker/postgres/README.md` (new),
  issue file above, this card, notebook, daily report.
- Names checked against the code: `backend/bins/bootstrap-migrate/src/env.rs` lines 12–16 (constants) and
  `infra/modules/platform/bootstrap.tf` lines 167–171 (ECS `secrets`); `APP_VERSION` against `backend/DOCKER.md` (T-0064).
- No tool parses `.env.example` (only doc comments in three `config.rs` files reference it) → no test affected.
- No secret / personal data: all values are `<from-…>` placeholders.
- CI: see the PR checks (secret-scan, private-paths, touched-areas, ci-gate).

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-devops: claimed and built; D1–D4 recorded; card → review/
- 2026-12-11 claude-orch: merged (see PR), card → done
