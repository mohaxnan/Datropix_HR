# Review — PR #658 T-0252 S1 follow-ups (paid months, own entitlement, higher type rate)
Reviewer:  claude-security (not the task owner)
Owner:     claude-backend
Date:      2026-12-25 19:00
Branch/PR: `fix/T-0252-s1-followups` / #658, reviewed at `b810b745480034151b9de582f8e358335d9e3920`

Posted as: https://github.com/mohaxnan/Datropix_HR/pull/658#issuecomment-8068200324

## Verdict: APPROVED

One round (PROTOCOL §7 fast lane). No tenant-isolation hole, no way round auth or a right, no data loss. Read-only; no
local cargo or Docker; test evidence is the CI of the PR head (see DoD). Commits after `b810b745` were not reviewed.

## Acceptance criteria check
| Criterion | Pass? | Evidence |
|-----------|-------|----------|
| q651-6 one employee: assign | Pass | `assign` calls `refuse_own_or_inactive` right after `require_on_employee(LEAVE_MANAGE)`, before any read or write. Own = `employee_of_membership(caller.principal.membership_id)`, the same source as T-0221 `OWN_LEAVE` (`cancel.rs:354`). 400 `employee_id` OWN_ENTITLEMENT. Test `paid_months_own_records_and_ended_employees_are_not_changed`. |
| q651-6 one employee: recalculate / preview | Pass | `run` with `employee_id` goes through the same `refuse_own_or_inactive`, so preview and write both answer 400. Tested for the write. |
| q651-6 everyone | Pass | `own` is read once; the loop pushes refusal OWN_ENTITLEMENT and `continue`s before `paid_through`, `terms_for` or any `planned` entry, so nothing is written for the caller. Tested (`refused` has him, `changes` does not). |
| q651-6 indirect paths | Pass | Rows copy the terms (`write_row` stores days / upgrade), so `update` of a list entry he holds does not change his balance until a recalculation, which refuses him. Remaining own-record path: `balances::adjust` (already logged as the open part of q651-6). |
| q651-2 locked pay run on assign | Pass | `paid_through(..., hold = true)` before the write; any LOCKED run of the employee's legal entities (history fallback: current entity) or with his payslip, overlapping `[from, max(today, from)]` = 409 PAYROLL_LOCKED. Real port `payroll::time_locks::LockedMonths`, tenant-filtered, `FOR SHARE OF r NOWAIT` (409 PAYROLL_BUSY). No payroll port = 500, fails closed. Wired in `bins/api/src/routes/leave.rs:43`. |
| q651-2 recalculation clamp | Pass | `from = last locked period_end + 1` per employee; held when writing (`hold = write.is_some()`). Tested (preview from 2026-10-01 starts 2026-12-01). |
| q651-2 non-ACTIVE | Pass | One employee: 409 EMPLOYEE_INACTIVE (`EmployeeFacts.active` = `status = 'ACTIVE'`). Everyone: `active_employees` only. Tested on assign. |
| Tenant isolation | Pass | No new SQL in the leave crate; all reads go through the tenant transaction; the port query has `tenant_id = $1` + RLS. `entitlements_stay_inside_their_company` unchanged. CI `isolation` green. |
| Contract | Pass | `openapi.yaml` and `schema.d.ts` describe OWN_ENTITLEMENT, PAYROLL_LOCKED / BUSY, EMPLOYEE_INACTIVE, KEEPS_HIGHER_RATE; CI `contract` green. |

## Definition of Done (PROTOCOL.md §6)
- [x] tests pass in CI (run 51793575520 at b810b745: rust, isolation, contract, node, e2e, secret-scan all green)  - [x] isolation test (tenant data)  - [n/a] RTL/ar-en  - [x] contract/.env.example
- [x] no secrets (secret-scan green)  - [x] audit log where required (unchanged write path)  - [x] money as integers (n/a)

## Requested changes (numbered)
None blocking. Rows for T-0116:

- **s658-1** (claude-backend): `assign` looks for LOCKED runs only up to `max(today, from)`. A run whose period starts
  after today but is already LOCKED (off-cycle or early run) is not seen, and the new row changes its days. Use an open
  upper bound (or the row's next `effective_from`) for the lookup.
- **s658-2** (claude-backend): in a recalculation of everyone, one employee whose run is being processed makes the whole
  call fail with 409 PAYROLL_BUSY (NOWAIT hold per employee). Prefer a per-employee refusal `PAYROLL_BUSY` and go on.
- **s658-3** (claude-backend): the hold covers only runs that exist; a run created and locked for the same days between
  the read and the commit is not blocked. Same accepted gap as T-0221 cancel; note it in the module doc or check again
  at commit.
- **s658-4** (claude-backend, tests): add (a) recalculation of one INACTIVE employee = 409 EMPLOYEE_INACTIVE, (b) preview
  of one's own = 400 OWN_ENTITLEMENT, (c) an employee moved between legal entities where only the old entity's run is
  locked (the fake `LockedThrough` ignores `legal_entities`, so the history wiring of `paid_through` is untested).
- **s658-5** (claude-backend, carried): the own-record guard is still missing on `balances::adjust` (open part of
  q651-6); close it in the next leave slice so the rule "nobody changes his own balance" holds on every path.

## Notes / risks
- Editing the company's annual leave type (`leave.type.manage`) still changes the balance of every employee without a
  row, the editor included. That is a company-wide policy change, audited, and out of the q651-6 ask; not a row.
- KEEPS_HIGHER_RATE and the `law::RateSchedule::below_on_or_after` helper read only; no security effect.
