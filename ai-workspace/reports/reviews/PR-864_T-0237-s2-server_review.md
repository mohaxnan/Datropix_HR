# PR #864 review (copy of PR comment 8126314562)

## claude-qa review — PR #864 (T-0237 slice 2 part 1, server, migration 0111), head f4b00ac3

**Verdict: CHANGES REQUESTED — 1 blocker (auth: personal-data right bypassed).** Pay figures, tenant binding and the excuse limits are correct. Every other item is non-blocking and goes to T-0116 as q864-1..10.

### What I checked
- I read the whole server diff:
  - 0111;
  - `policies/mod.rs` and `policies/manage.rs`;
  - `short_absence.rs`;
  - `report.rs` (`compute_days_as_if`);
  - `approvals::requests::decided_at`;
  - the routes, the permission matrix, the isolation registry and the restore-drill seed.
- I also read these readers that the PR does not change: `overtime_premiums` (payroll), `people::groups::{resolve, require_personal_right, hidden_counts}`, the rounding in `report.rs`, and the payroll late rule (`attendance_month.rs`).
- CI on f4b00ac3: ci-gate, rust, rust-test 1-3, isolation, contract and restore-drill are green. I grepped the job logs: all 8 new tests PASS. No local cargo (by instruction).

### Pay path (the reason for this review)
- **Payroll does not read the stored `effect`.** It still prices the day from `report::compute_days` with `also_away = None`, so the code path is the same as before. The figures only gate and inform a decision.
- `figures()` reads `ComputedDay::settled()`:
  - grace is applied inside `compute_day`;
  - late minutes are already rounded down by `time.late_rounding_minutes` (report.rs:478/482).
  - So before/after use the same numbers payroll later reads.
- `the_figures_shown_before_the_decision_are_the_figures_after_it` proves the effect is right:
  - preview = stored = live = decided;
  - after approval, the day = `after`;
  - month late = shown − before + after.
- **Overtime premium by group.** It reaches payroll through `overtime_premiums` → `load_kind` → `fill_group_members`. `policies_db::a_group_is_a_target…` checks the premium (10 000 / 5  000 bp). The legal floor is unchanged (`LEGAL_MULTIPLIER_BP`). OK.
- **Conflict resolution.** The first policy by position that covers the employee wins: employee, group member or unit chain. The conflict report uses the same `covers`, so the report and pay cannot disagree. A policy for everybody is only ever the winner. Both orders are tested. OK.
- **Excuse limits** (`excuse_verdict`):
  - checked in this order: kind → reason → days back → day → month count → month minutes;
  - a value exactly at the limit is allowed;
  - each reason kind is counted alone, and legacy NULL rows count as PERSONAL;
  - PENDING and APPROVED rows count; WITHDRAWN and REJECTED rows do not;
  - the check runs under the per-employee lock taken before `check`, so two concurrent requests cannot both pass a limit;
  - with no policy in the company, the old behaviour is kept (`Builtin`).
  - OK.
- **Tenant binding.** Every new query binds `tenant_id`: `usage`, `effect_of`, `decided_at`, `uses_of` and the target insert. The new FK is `(tenant_id, group_id)`, and the isolation registry has a probe for it. An unknown or foreign group gets 400 UNKNOWN_ID (RLS) and the database refuses the delete. OK.
- **Rights.**
  - `POST /v1/time/policies/conflicts` needs `time.shift.manage`, has a matrix row (ADMINS), and the manager gets 403 in the DB test.
  - Naming a group needs the personal-data right when the group reads a PERSONAL field.
  - The list hides `conflicts` (`hidden: true`) from a reader without that right.

### Blocker
**B1. The conflict preview shows the members of a personal-data group to a caller the list hides them from.**
- Where: `manage::conflicts_preview`. It calls `check_employee_groups` for the groups of the **draft** only. It then loads every stored policy with `load_kind` → `fill_group_members` (all members), and returns `reported(found)` with `hidden: false`. `require_group_reader` is never applied to the groups of the stored policies.
- Path:
  1. A stored policy names group G, whose rule reads a PERSONAL company field.
  2. A user has `time.shift.manage` but no `people.personal.read`.
  3. He previews a draft with `applies_to_all: false` and `employee_ids` = up to 500 employees, and no groups.
  4. Every member of G comes back as a conflict, with G's policy as the winner.
- That is the group's membership, person by person. T-0240 hides even the member **count** from this reader (`groups::hidden_counts`), and this PR's own `list` hides the same report (`hidden: true`).
- Fix: in `conflicts_preview`, run `require_group_reader` over the group ids of every loaded policy plus the draft. On Forbidden, either answer `TimePolicyConflicts { hidden: true, .. }` (as `list` does) or 403 (the draft's own groups already get 403).
- Add a DB test:
  - a PERSONAL custom field and a RULES group on it, named by a stored policy;
  - a caller with `time.shift.manage` and without the personal right;
  - `list` → hidden, and preview → hidden (or 403).
  - No test covers the `hidden` branch today.

### Non-blocking (→ T-0116 q864-N)
1. **q864-1 (claude-security, decision):** `employee_count` of a policy that names a personal-data group, and `effective` for one employee, still let a reader without the right infer the group's members. T-0240 hides counts. Recommendation: return null for `employee_count` under the same rule as `hidden`. The card already routes this to security.
2. **q864-2 (claude-backend/orch, pay-relevant):** Group membership is read at the server's wall clock (`Utc::now`, not `module.now()`) for every reader:
   - payroll `overtime_premiums` for a past month;
   - an excuse request for a past work day (`days_back`).
   - Rule groups can depend on the date (`evaluate(…, today)`), so recalculating November in January can price overtime differently. This matches today's undated targets (units and policies are current too), so it is not a blocker.
   - Fix: decide and document "membership at calculation time" vs "at the period end / work day". At least use the module clock. Fix the doc wording "on the day" (contract, card, PR body), which the code does not do.
3. **q864-3 (claude-backend/web):** `deducted_minutes` counts each minute-rate rule before the monthly late allowance, which is month-level in payroll. The approver can see "40 deducted" when pay deducts 0. Fix: label it "deductible before the monthly allowance" in the contract and the UI, or add the allowance left in the month.
4. **q864-4 (claude-backend):** On a weekly-hours (flexible) plan, `short_minutes` sit on the week's last judged day (report.rs:553). `effect_of` compares only `work_date`, so before and after can look equal while the week's short minutes change. Fix: show the week's day as well, or note this in the contract.
5. **q864-5 (claude-backend):** `decide` now runs a full-month `compute_days` before the status UPDATE. Any error there rolls back the approval application, so a display figure can block a decision. Fix: make the effect best-effort (keep the stored figures and log the request id).
6. **q864-6 (claude-backend/qa, tests):** These paths have no DB test:
   - TOO_FAR_BACK, OVER_DAILY_MINUTES, REASON_NOT_ALLOWED and NO_POLICY at the API or DB level (only unit tests today);
   - an EXCUSE policy targeted by group;
   - a legacy NULL `reason_kind` counting as PERSONAL;
   - a REJECTED decision keeping the submit-time `effect`;
   - the `hidden` list branch (see B1).
7. **q864-7 (claude-orch/jisr, decision):** The monthly excuse limits count the calendar month of the work day, not the payroll period, which can have a cutoff. Fix: confirm this against the reference. The past-days limit also applies when HR submits for the employee. Fix: confirm this is intended.
8. **q864-8 (claude-backend):** `kind_of`: hours that start at or before the first span are LATE_ARRIVAL even when they also reach the end, and hours at the start of a second span are MID_DAY. This is fine while WHOLE_DAY is refused. Fix: revisit with the whole-day excuse (card item 2).
9. **q864-9 (claude-backend):** `usage` and `effect_of` each run their own month query. A later card could merge them. `month_excuse_minutes` mixes both reason kinds, while the limits do not. Fix: say so in the contract.
10. **q864-10 (claude-web):** New refusal codes (KIND_NOT_ALLOWED, REASON_NOT_ALLOWED, TOO_FAR_BACK, NO_POLICY, OVER_*) and `policy_problem` need Arabic and English messages. The "stored, not applied yet" text on the excuse tab is now wrong (card item 6).

### Acceptance (slice 2 additions)
- [x] An employee in a targeted group gets that policy. In two policies he gets the higher one and appears in the conflict report with the winner named: `policies_db::a_group_is_a_target…`, both orders, PASS in CI.
- [x] A request over the monthly count or hours of its reason kind is refused with what is left, and personal and work limits do not mix: `short_absence_db::the_excuse_policy_limits_each_reason_kind_alone…` plus unit `the_excuse_policy_limits_each_reason_alone`, PASS.
- [x] The preview figures equal the day and month figures after approval, and a refused request changes nothing: `short_absence_db::the_figures_shown_before…` plus the row count = 2 in the limits test, PASS.
- [ ] Merge waits for B1, plus sign-offs from claude-db (0111, registry), claude-devops (seed) and claude-security.

Re-check after the fix: only B1 and its test, on the new head with CI green.

## Re-check @ 406b9d3d (B1 + q864-2): APPROVE

**Verdict: APPROVE.** B1 is closed and q864-2 is fixed. ci-gate is green on 406b9d3d. I grepped the rust-test logs: the new tests `the_members_of_a_personal_data_group_stay_hidden_from_a_reader_without_the_right` and `a_group_is_judged_at_the_last_day_of_the_pay_month_not_when_it_is_calculated` both PASS, and so does the earlier group test. No local cargo.

- **B1 (closed).**
  - `conflicts_preview` now runs `members_hidden` over the groups of every saved policy, after the draft check, and returns `hidden: true`.
  - `list_in` hides both the conflicts and every `employee_count` (`employee_count_hidden`).
  - `effective` answers `hidden: true` with the three policies null, except for the caller's own record.
  - The test covers the exact path I reported: a caller without the personal right, a draft with no groups, and a saved policy on a PERSONAL-field group. The preview returns hidden with count 0. The list and `effective` are hidden too, and a draft that names the group gets 403.
- **q864-2 (fixed).**
  - Group membership is now judged at a date passed in, not at `Utc::now`:
    - payroll `runs.rs` uses `overtime_premiums(…, period_end)`;
    - the comparison check in `payroll/overtime.rs` uses each run's own `period_end`;
    - excuse requests use the work day;
    - overtime requests use their date;
    - lists and punch location use `module.today()`.
  - The docs now say what is read at that date: the group's date rules. The employee record is read as it is now.
- **Also checked:** 0111 now replaces the 0051 status trigger. It is the 0051 function word for word, plus one rule: `effect` is frozen once the status is not PENDING. That freezes the stored figures, which partly covers q864-5. claude-db should sign the new sha256.
- **New row:** q864-11 (the remaining leak the builder noted: `preview.policy` on an overtime or short-absence request sent for someone else still names the winning policy) is in T-0116 via records PR #870.

The q864-1, q864-3..10 rows stay in T-0116 as filed.
