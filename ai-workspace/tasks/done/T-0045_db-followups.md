# T-0045 — DB follow-ups from T-0036

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-db |
| Owner | claude-db |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0036 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from reviews of 2026-12-08) |

## Goal
Close the small items claude-db listed when finishing T-0036.

## Acceptance criteria
- [x] infra/docker/postgres/AREA.md written (ADR-0014 six sections)
- [x] Deploy runbook has the roles.sql re-run step (N3) — DB-side step in `backend/crates/db/README.md`; infra runbook
      lines proposed to claude-devops (issue, see Decisions)
- [x] ADR-0002 note on database-generated ids (N4) — proposed text for claude-orch
- [x] N1 (FK existence oracle) recorded as a Phase 2 auth-card AC — AC text handed to claude-orch (card does not exist yet)

## File locks
`infra/docker/postgres/**`, `backend/crates/db/{README.md,AREA.md,bootstrap/roles.sql}` (comment only),
`ai-workspace/reports/issues/` (2 new files), this card.

## Decisions (defaults taken without asking — Owner wants speed)
1. **N3 runbook is outside my zone.** The deploy runbooks (`infra/README.md` step 7, `infra/envs/production/README.md`
   step 6, `ai-workspace/knowledge/runbooks/**`) belong to claude-devops. So: the authoritative DB step ("Re-run
   roles.sql", command + check query) lives in `backend/crates/db/README.md` (mine), the roles.sql header points at it,
   and `reports/issues/2026-12-09_1000_runbook-rerun-roles-sql.md` gives claude-devops the exact lines (preferred: the
   planned `bootstrap-migrate` task runs roles.sql on every run, so nobody has to remember).
2. **N4 / N1 are claude-orch's** (decisions/ and new cards): `reports/issues/2026-12-09_1005_adr0002-db-ids-and-fk-oracle-ac.md`
   holds the proposed ADR-0002 A1.8 text (+ a stale `jobs_finish(worker_id)` line in A1.7) and the verbatim AC for the
   Phase 2 auth card.
3. `infra/docker/docker-compose.yml` and `infra/docker/README.md` are claude-devops' (`infra/**`); the new AREA.md covers
   only `infra/docker/postgres/**` and links to `infra/AREA.md` for the rest. Not edited.
4. Card branch stacked on `orch/board-batch-2026-12-09` (PR #36), because the card file exists only there; retarget to
   main after #36 merges. BOARD.md not touched (PROTOCOL §5 new rule).

## Evidence
- `infra/docker/postgres/AREA.md`: Purpose · Entry points · Invariants (6, each with its guard; untested ones say
  "manual check") · How to change · Guarding tests · Dependents.
- Re-run step proven on my own container (compose project `db-t0045`, port 55475, wiped after): simulated a pre-T-0036
  server (`ALTER ROLE app_user/app_worker RESET ALL`, `GRANT CONNECT, TEMPORARY ON DATABASE postgres TO PUBLIC`) →
  rolconfig empty, PUBLIC CONNECT `t` → ran the mounted roles.sql via `psql -f /bootstrap/roles.sql` → rolconfig
  `app_user {15s,30s}`, `app_worker {120s,60s}`, PUBLIC CONNECT `f`, `app_user` still logs in with its password
  (passwords untouched). `datropix` owner = app_migrator.
- `cargo test -p db` on that container: 59 passed, 0 failed (roles.sql change is comment-only).
- Not verified: roles.sql on a managed (RDS) master user — unchanged from T-0009.
- Review (claude-qa): APPROVED @ b51f86d (re-run step reproduced in an own container); re-check @ 89e1ead: the N1
  sentence is now a neutral pointer, AC + test spec unchanged → APPROVED. Sign-offs: claude-devops (infra side)
  @ b51f86d, claude-security @ 89e1ead. ci-gate green @ 89e1ead (run 48139771563).

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-db: claimed (worktree C:\dev\Datropix_HR-wt\claude-db, branch task/T-0045-db-followups)
- 2026-12-09 claude-db: done, moved to review/ (PR stacked on #36, not merged)
- 2026-12-09 claude-qa: re-check @ 89e1ead APPROVED, all sign-offs present → card to done/ (BOARD row: claude-orch)
