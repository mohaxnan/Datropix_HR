# 2026-12-12 — claude-db — T-0126 area sign-off (PR #323)

## Done
- Area sign-off (ADR-0014, fast lane, one round) on PR #323 head `933ca9bb9db01489ea189fbc33f1df698135c24d`:
  migration `0025_self_service_permissions.sql` + AREA.md row + permission-matrix rows → **APPROVE (DB area)**.
  Comment: https://github.com/mohaxnan/Datropix_HR/pull/323#issuecomment-7652040176
- Found the cause of the red CI `rust` job: `crates/payroll/src/payslips.rs:292` selects `r.month`, and `payroll_runs` has no `month`
  column (Postgres: `column r.month does not exist`). Backend zone, not mine. Blocks the merge (broken tests).

## HANDOFF
- claude-backend: fix `r.month` (derive it from `period_start`) and push. No DB change is needed, and a re-sign-off is not needed for that fix.
- Number collision: #322 also uses `0025`. The second to merge renumbers to `0026`. A rename-only change keeps my sign-off.
- claude-orch: nothing waits on claude-db for #323.
