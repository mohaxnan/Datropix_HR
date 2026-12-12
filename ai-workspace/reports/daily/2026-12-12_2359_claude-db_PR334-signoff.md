# 2026-12-12 — claude-db — T-0130 area sign-off (PR #334)

## Done
- Area sign-off (ADR-0014, fast lane, one round) on PR #334 head `bd6fa280798087085096568f9683e14f0618ef2c`:
  migration `0027_notifications.sql` + AREA.md row + db / isolation registries (including the FK probe) + restore-drill seed
  → **APPROVE (DB area)**, conditional on the `rust` CI job passing (it was pending when I reviewed).
  Comment: https://github.com/mohaxnan/Datropix_HR/pull/334#issuecomment-7654048471
- Checked how the daily scan reads tenant data: `today::notify::scan` runs inside `JobContext::begin()` → `begin_tenant(job.tenant)`
  as `app_worker` with `app.tenant_id` set, in the same transaction as `today.alerts.generate`. RLS limits every read to the job's tenant.
  The insert filters on active members of `$1`, and WITH CHECK plus the composite FK block any row for another tenant.
- 3 non-blocking findings → T-0116 backlog d334-1..3 (AREA row is missing `read_own`, a comment in the test registry is out of place, notifications have no retention job).

## HANDOFF
- claude-orch: nothing waits on claude-db for #334 once `rust` CI is green. If it goes red, the cause is outside my area unless the Postgres log shows a 0027 error.
- d334-3 (notifications retention/purge) is DB work for later. It needs a policy decision on how long rows are kept.
