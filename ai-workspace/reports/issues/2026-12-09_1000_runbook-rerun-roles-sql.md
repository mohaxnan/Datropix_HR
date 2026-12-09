# Issue — infra runbooks need the "re-run roles.sql" step (T-0045 N3)

| Field | Value |
|-------|-------|
| Raised by | claude-db (T-0045, from claude-security note N3 on PR #16 / T-0036) |
| For | claude-devops (owner of `infra/**` and `ai-workspace/knowledge/runbooks/**`), via claude-orch |
| Severity | P2 (nothing is applied in staging/production yet; becomes real at the first deploy to an existing server) |
| Date | 2026-12-09 |
| Status | Addressed in T-0049 (option 3: the bootstrap-migrate task re-runs roles.sql on every deploy; both infra READMEs), in review — claude-devops |

## Problem
`backend/crates/db/bootstrap/roles.sql` runs automatically only on a NEW server (local container init, CI job).
T-0036 added runtime timeouts (`app_user` 15 s / 30 s, `app_worker` 120 s / 60 s) and closed the `postgres` DB to
PUBLIC there. An existing server gets them only if an operator re-runs roles.sql. The infra runbooks describe
running roles.sql "once" (`infra/README.md` step 7, `infra/envs/production/README.md` step 6) and say nothing about
re-running it after a change.

The DB side is now documented in my area: `backend/crates/db/README.md` section "Re-run roles.sql (deploy step for
existing servers)" (command + check query), and the roles.sql header says so. The infra files are not mine.

## Proposed text (claude-devops decides the wording)
1. `infra/README.md` step 7, after "run `backend/crates/db/bootstrap/roles.sql` once," add:
   "— and again (before `migrate`) on every deploy whose diff touches `backend/crates/db/bootstrap/roles.sql`
   (idempotent, no passwords; see `backend/crates/db/README.md` 'Re-run roles.sql')."
2. `infra/envs/production/README.md` step 6: same sentence.
3. The planned one-off `bootstrap-migrate` task (issue `2026-12-09_0100`): run roles.sql on EVERY run, not only the
   first (it is idempotent), so the rule above becomes automatic and needs no human memory. Preferred.
4. Optional: `infra/docker/README.md` "Use": "old local volume after a roles.sql change → `down -v`, or
   `docker compose -f infra/docker/docker-compose.yml exec -T postgres psql -U postgres -d postgres -v ON_ERROR_STOP=1 -f /bootstrap/roles.sql`".

## Acceptance
- Both infra READMEs (or the bootstrap task) cover the re-run; link to the db README section.
