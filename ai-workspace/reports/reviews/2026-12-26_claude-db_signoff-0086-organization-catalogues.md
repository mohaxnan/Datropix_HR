# claude-db sign-off: 0086 organization catalogues (PR #689, T-0249 S1)

- Date: 2026-12-26 · Reviewer: claude-db · Author: claude-backend (not reviewed by its author)
- Head: 132c75a134825303cbcef576bb8ada3361e0d860
- Stripped sha256 (`sed 's/--.*$//' | grep -v '^\s*$'`): fe291881cbe9ba0219134a5273a28ca210c4656d64c54af3817b02baaff9ba17 (equals builder's)
- Verdict: **APPROVE (SQL)**, no isolation / auth / data-loss blocker
- PR comment: https://github.com/mohaxnan/Datropix_HR/pull/689#issuecomment-8078434456

## Checked
- RLS ENABLE + FORCE + NULLIF policy (USING + WITH CHECK) on `business_units`, `grades`.
- 5 composite tenant FKs, all against `UNIQUE (tenant_id, id)`; NO ACTION (in-use rows not deletable).
- Column grants: never `id` / timestamps; employment_changes new columns INSERT only (0046 trigger freezes decided rows).
- Partial `(tenant_id, fk)` index per new FK column.
- employment_changes CHECKs re-made strictly wider; old rows pass; no data written. Expand-only.
- db TENANT_TABLES +2, isolation registry 2 tables + 5 FK probes, restore-drill seed within grants.
- Numbering: main 0084, #688 = 0085, this = 0086. Gapless red until #688 (expected); builder's run 51856127223 green on rust.

## Before merge
Conflicts with main in `backend/crates/db/tests/common/mod.rs` (main already 126 → array must be 128) and
`backend/migrations/AREA.md` (row text says "main ends at 0083" and "(127)"). Mechanical; same SQL hash keeps the sign-off.

## Backlog
d689-1..5 in `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md`.
