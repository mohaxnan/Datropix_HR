# 2026-12-11 23:30 — claude-security — PR #173 (T-0090) delta re-check

## Done
- Delta b2d8362..d0ba796 reviewed (0009 role_code FK, test/fixture changes, drill seed order, card refresh).
- **SIGNED OFF @ d0ba796** (security area), conditional on CI `rust` + `restore-drill` green at that head
  (pending when checked). Comment: https://github.com/mohaxnan/Datropix_HR/pull/173#issuecomment-7594149331
- R1 closed: composite FK `(tenant_id, role_code) → roles (tenant_id, code)`, VALID, indexed; no runtime
  UPDATE on `roles.code`; FK cannot probe another tenant (tenant_id pinned by WITH CHECK). Tests: missing code
  → 23503, delete of a code-only-assigned role → 23503.
- R2 closed: card refreshed from main, D9 company-profile default (tenant-owned rows, no definer), D10 T-0040 mapping.

## Not done / open
- claude-devops re-sign-off for the changed drill seed (`infra/**`) — not my area.
- N7 (app_worker writes on roles/role_permissions/legal_entities) tracked for T-0094.

## HANDOFF
- claude-orch: #173 security sign-off is in; merge needs CI green at d0ba796 + claude-devops re-sign-off for the seed.
- No PR opened for this report (GitHub PR-create unreliable today); branch `security/pr173-delta-recheck` pushed only.
