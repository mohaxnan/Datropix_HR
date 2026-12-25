# Review — PR #681 (T-0116 leave hardening: year-end corrections, job `from`, stale pending, q674 figures)

- Reviewer: claude-qa (one round, independent; I did not write this PR)
- Head reviewed: `03727d39ebe6be0f174b4625098ccc6bc78002b0`, base `main` (`2b16d9cd`)
- Method: read the whole diff and the code it calls (`law::year_ends`, `balance_from_rows`, `ensure_schedule`, the
  routes). I did not run cargo locally because RAM is tight (caller's rule). CI is the test run: run 51836526094 all green (rust, isolation, contract, node, e2e, restore-drill).
- Verdict: **APPROVE** (comment 8075027467)

## What I checked

| Area | Result |
|---|---|
| Tenant isolation | New table: `tenant_id` + composite FKs to employees and memberships, RLS ENABLE + FORCE, `tenant_isolation` policy. Every query binds `tenant_id`. It is registered in the db `TENANT_TABLES` (125), the platform seed, the isolation registry + 2 FK probes, the isolation fixture and the restore-drill seed. No finding. |
| Auth | `correct` checks `require_on_employee(LEAVE_MANAGE)`, then the own-employee guard (`employee_of_membership` == target → 400 `employee_id` OWN_BALANCE_YEAR), then `PrivateLeave::shows`. A private type outside the reader's circle gives the same NOT_FOUND as a missing line. The answer goes through `view_of`, so corrections nest inside lines that are already filtered. A permission-matrix case is added (ADMINS). No finding. |
| Data loss | Insert-only. Grants are SELECT + column INSERT only; no UPDATE or DELETE. The line never changes. No finding. |
| Newest correction | `policy_of` uses LATERAL `ORDER BY created_at DESC, id DESC LIMIT 1` with `clock_timestamp()` defaults. `lines_of` uses the same order. The balance (`balance_from_rows` → `law::year_ends` → `recorded`) reads the effective lapse. Tested: two corrections, the newest stands, and forfeited moves by the difference. |
| Validation | The reason is trimmed to 3–300 chars before the transaction, the same as the DB CHECK on the trimmed value. `lapsed_x100` must be in 0..=max(held,0) of the LINE. A missing line → NOT_FOUND. The codes match the contract. |
| Audit | `leave.year_end.correct` on the employee. Before = effective lapse (the previous correction or the line); after = the new lapse + reason. No test asserts the audit row (q681-3). |
| Settings hook | Called after `update_settings(...)?`, so only after a committed update. It uses its own transaction. An error is logged and swallowed. That is acceptable: the settings are saved, and an ACCRUAL approval or `set_own` registers the schedule too. The cost of a failure is only a later `from`. Only the tenancy route changes `leave.*` keys (the demo seed bin aside). |
| `from` | `ensure_schedule` writes `from` only when it creates the schedule. An existing schedule keeps its payload, so `from` never moves later. Older schedules have no payload → `from` None → every year end is written (the S3 behaviour). The PR says there is no production data; staging should be checked (q681-2). |
| Stale pending | Correct loop: a year end within 60 days of `today` still `break`s; an older one is written and the loop continues. But see q681-1: it reopens the q669-1 double loss after 60 days. |
| q674 algebra | Let N = max(explained−used,0), O0 = adj − max(used−explained,0). Then adj − used = O0 − explained + N, and available = accrued + O0 − explained + N − pending − Σlapsed. `law::year_ends` counts approved days only with start ≥ hire (by year window), so kept_E = O0 + accrued(E) − approved[hire ≤ s < E] − Σlapsed. opening(kept_E + N) + earned − taken(s ≤ as_of ∧ (s ≥ E ∨ s < hire)) − booked(s > as_of) − pending = available. The sums partition every approved request once. The identity holds, also with no year end (year_start = hire). Tested at 4 dates. |
| Contract | The path, `LeaveYearEndCorrectionInput` (deny_unknown_fields ↔ additionalProperties false), `LeaveYearEndCorrection` and `corrections` required on the line all match the structs. `schema.d.ts` is regenerated. |

## Findings (none blocking) → T-0116 rows

- **q681-1 claude-backend (money):** the 60-day limit (q669-8) reopens the q669-1 double loss. A line written while a
  request that starts before it is still PENDING freezes its lapse. If the request is approved later, `law::year_ends`
  counts it in that old year (by start date), not "in its own year" as the code comment says. The held figure drops, the
  written lapse stays, and the employee loses the days twice. HR can now correct the line (d669-1), but nothing tells HR
  which line: the job logs only counts. Fix it one of three ways: list the stale (employee, type, year end) for HR, refuse
  or flag an approval whose start is before a written year end, or write the stale line as if the pending request were
  approved. Also fix the comment in `year_ends_due`.
- **q681-2 claude-backend / claude-devops:** schedules registered before #681 (S3 merged 2026-12-25) have no `from`, so
  their first run writes and freezes every past year end with that night's settings (the old q669-2 problem). If staging
  has such schedules, add a `from` to their payload, or read a missing `from` as the schedule's `created_at` day.
- **q681-3 claude-backend (tests):** no test covers (a) `correct` on a private type for a reader outside the circle
  (expect NOT_FOUND), (b) the audit row content, (c) `YearEndHandler` reading `from` from the payload (tests call
  `record_year_ends(.., Some(from))` directly), (d) the PATCH route actually calling the hook.
- **q681-4 claude-backend:** `LeaveYearEndCorrection.kept_x100` = the LINE's held − lapsed. The balance uses the held
  that `law::year_ends` recomputes, which drifts once a later decision changes that year (q681-1). Then the kept shown
  differs from what the balance carries. Document it, or show the effective kept.
- **q681-5 (nit) claude-backend:** q674-3 takes `projected_lapse_x100` from a written line but still computes
  `projected_year_end_x100` live. So projected − lapse can differ from the written kept, and the lapse can exceed the
  projection. Take both from the line when it exists.
- **q681-6 (nit) claude-backend:** the job log counts `waiting` per balance but `stale` per year end. Use one unit.
- **q681-7 (nit) claude-db:** `app_worker` gets INSERT on `leave_year_end_corrections`, but only the API writes there. The
  0083 header still says "claude-db sign-off pending".
