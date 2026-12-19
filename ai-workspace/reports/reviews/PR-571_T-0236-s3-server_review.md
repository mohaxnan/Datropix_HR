# Review — PR #571 (T-0236 slice 3 server: MAIN_DEPARTMENT_HEAD + BRANCH_MANAGER, migration 0067, q569-1)

Reviewer: claude-qa (did not write it). Head aff7155d. Lane: FAST (PROTOCOL §7). Date 2026-12-20.

## Verdict: APPROVE — merged locally (noreply, --no-ff) onto f6465808

## Checked (reading; nothing run locally — low memory, no cargo/Docker; build proof = ci-gate green at aff7155d)
1. Requester / party never the approver: every head kind goes through `OrgDirectory::head(.., excluded)`; each SQL row in
   `heads::CANDIDATES` filters `membership_id <> ALL($3)` and `approver_for` keeps only heads with an active user. OK.
2. No manager → `None` → the step's `if_no_actor` (fallback to HR admin, or skip when set and not last); `skip_reason` accepts
   the new kinds' `no_actor`. No silent approval path. OK.
3. Money types: head kinds only change who is asked; AUTO_* money guard untouched; payroll `NO_INPUT_ACTIONS` lists the
   new audit action. OK.
4. Cross-company manager: composite FK `(tenant_id, head_employee_id) → employees(tenant_id, id)` in 0067; code reads the
   employee inside the tenant tx (NOT_FOUND); isolation registry has the FK probe; all lookups bind tenant $1. OK.
5. Rights + audit: `set_head` begins with `EMPLOYEE_WRITE` — the same as create/update of a location; audited as
   `people.work_location.set_head` (ids only) when the version changes. Row locked FOR UPDATE, 409 STALE_VERSION. OK.
6. Chain update `?expected_version=`: checked after `FOR UPDATE` and `TYPE_MANAGE`; 409 STALE_VERSION. OK.
7. Migration 0067: additive, idempotent, gapless after 0066 on main; RLS already on the table (0046); column-level UPDATE grant.

## Non-blocking (T-0116): q571-1..3
