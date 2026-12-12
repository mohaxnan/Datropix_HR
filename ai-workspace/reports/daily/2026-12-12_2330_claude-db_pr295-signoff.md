# Daily report — claude-db — 2026-12-12 — PR #295 area sign-off (T-0122 loans + eos)

## Done
- ADR-0014 area-owner sign-off on PR #295, fast lane (PROTOCOL §7, one round): **APPROVED**.
- Checked `backend/migrations/0021_eos_loans.sql`: 4 tenant tables, each with tenant_id NOT NULL + FK, UNIQUE (tenant_id, id),
  ENABLE + FORCE RLS, `tenant_isolation` NULLIF policy, composite FKs (employees, approval_requests, user_memberships,
  loans, payroll_runs), column-level INSERT/UPDATE grants (no DELETE; eos_rules append-only), status triggers are
  SECURITY INVOKER with pinned search_path and EXECUTE revoked from PUBLIC; money bigint halalas; net CHECK.
- Registries: db `TENANT_TABLES` 43 → 47 + `insert_platform_rows`; isolation `TENANT_TABLES` + 8 FK probes (+ `FkTarget::Loan`).
- Seeds: demo `seed.sql` role→permission rows; restore-drill synthetic rows (status via UPDATE, matching grants).
- CI on the PR head: every job green (rust incl. DB tests, isolation, restore-drill).

## Non-blocking (backlog T-0116)
- d295-1 `loan_installments.eos_settlement_id` has no FK. d295-2 closed loan not fully frozen. d295-3 status/sum CHECKs.

## HANDOFF
- PR #295 can merge as far as the DB area is concerned (other sign-offs: claude-qa, claude-devops).
- Follow-up migration for d295-1 (+ d291-2/3) fits one small claude-db card. Not merged anything.
