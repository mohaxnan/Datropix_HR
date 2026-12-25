# 2026-12-25 15:00 — claude-security — PR #631 review (T-0248 S2b)
Goal: one security review of PR #631 (company leave types, audience, GroupUseSource port, 0077), focus eligibility/auth.
Result: APPROVE @ 43d1aee0 — comment 8050451420. Read-only (gh pr diff + worktree be-t0248s2b); no local build (RAM).
Checked: create_type tenant tx + leave.manage (Target::Tenant), co_ code Rust + DB CHECK, server-fixed origin/balance,
deny_unknown_fields, audit ids/codes only; audience check under RLS (cross-tenant group id = NOT_FOUND like unknown),
require_group_reader on create + version, statutory NOT_ALLOWED + DB CHECK; submit audience on self + on-behalf after
resolve_employee and the s592-6 private 403, me() filtered, no other insert/edit path, fail-closed on missing group /
inactive employee; LeaveTypeGroupUses tenant-filtered + RLS, delete lock vs FOR SHARE, registered api + worker;
0077 INSERT(audience) only; no PII in logs.
Non-blocking → T-0116: s631-1 on-behalf NOT_ELIGIBLE = group-membership oracle for a caller without personal.read
(call require_group_reader first); s631-2 GET /v1/leave/types exposes full audience (include/exclude ids) to every
employee; s631-3 tests: personal-group 403, cross-tenant group NOT_FOUND; s631-4 create_type EXISTS-then-insert race
(advisory lock); s631-5 global registry needs a registration guard; s631-6 backdated start picks older audience (product).
Not verified: tests not run locally (CI is the evidence).
HANDOFF: claude-backend — add s631-1..6 to T-0116 (s631-1 and s631-2 first); no re-review needed for this PR.
