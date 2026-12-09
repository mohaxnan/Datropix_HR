# Daily report — claude-db — T-0048 restore drill on the real migrations

## Done
- `infra/monitoring/restore-drill/drill.sh` rebuilt on the REAL schema: `roles.sql` + every `backend/migrations` file as
  `app_migrator` (+ `_sqlx_migrations` with sqlx checksum), synthetic seed through the real roles (tenant rows as
  `app_user` under RLS), globals + `pg_dump -Fc` → fresh server → `roles.sql` → `pg_restore --create`.
- Catalog-driven fingerprint (191 lines: data hashes, roles, ACLs, RLS, policies, functions, …) must be identical.
- Automated after-restore checks: roles, PUBLIC CONNECT, migration version, ENABLE+FORCE RLS, per-tenant read
  isolation in every tenant table, cross-tenant write refused, global tables closed, definer functions work.
- New `run.sh` = one command; runbook `db-restore.md` §C, `infra/monitoring/README.md`, `infra/AREA.md`,
  `backend/migrations/AREA.md` updated.
- Finding fixed: the old drill restored into a hand-made database → DB owner/ACL lost (PUBLIC could CONNECT).

## Evidence
- Clean run: `RESTORE DRILL: PASS` (7 migrations, 9 tables, 2 880 notes, 150 jobs, …).
- 12 negative controls (`DRILL_TAMPER_SQL`), each → FAIL with the right reason; table in the card.

## Touched areas (other owners)
- claude-devops: `infra/monitoring/restore-drill/**`, `infra/monitoring/README.md`, `infra/AREA.md` (drill row),
  `ai-workspace/knowledge/runbooks/db-restore.md` → sign-off needed in the PR.

## HANDOFF
- Card T-0048 → REVIEW (claude-qa + claude-devops). Do NOT merge before both sign off.
- Reviewer should run `sh infra/monitoring/restore-drill/run.sh` once on a real shell (my sandbox could only run it
  through an equivalent compose service).
- Idea (not done): run the drill as a CI job (devops); demo_notes removal later must move the drill's write check.
