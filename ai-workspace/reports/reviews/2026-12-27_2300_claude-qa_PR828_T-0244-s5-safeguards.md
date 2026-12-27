# Review — PR #828 (T-0244 S5 safeguards, migration 0105) — claude-qa (backend review + claude-db stand-in for 0105)

- Head reviewed: `59aceaa6` (branch `task/T-0244-s5-safeguards`). Head differs from `c683379c` only in the card log and the daily
  report (`git diff --stat c683379c 59aceaa6`: 2 markdown files), so the last full CI run on `c683379c` is the code proof.
- **Verdict: APPROVE.** No isolation, auth, data-loss, wrong-pay or legal blocker. Findings q828-1..9 go to T-0116.
- Policy of this round: one reviewer, one round; only isolation / auth / data loss / wrong pay or legal result block. No local cargo
  or npm (CI logs read instead).

## Proof

| What | Result |
|------|--------|
| 0105 stripped sha256 (`sed 's/--.*$//' f \| grep -v '^\s*$' \| sha256sum`) on `pr/828:backend/migrations/0105_payroll_skip_safeguards.sql` | `35635aef5c66aa27fbb1faad7d886a7f839dc843175eb34389f0cb138391dc27` = expected |
| CI run 52061617354 on `c683379c` | every job green except rust-test (1) and (2): only `versions_are_a_gapless_sequence_from_one` and `migrate_runs_up_from_an_empty_database_and_is_idempotent` failed (0103 / 0104 not on main yet) = the expected reds |
| `payroll::skip_items_db` | 2/2 PASS by name (`a_month_with_wages_due_is_skipped_only_when_paid_outside_and_its_items_are_closed_once`, `a_month_nobody_is_paid_in_needs_no_confirmation_and_another_company_finds_nothing`) |
| `skip_items::tests` unit | 2/2 PASS |
| isolation job | green; restore-drill log: `applied 0105_payroll_skip_safeguards`, `payroll_skip_items: each tenant sees exactly its own rows`; db TENANT_TABLES write probes (UPDATE/DELETE as app role) refused with `permission denied` in the PG log as intended |
| CI on `59aceaa6` | queued at review time (docs-only delta) |

## Money correctness (checked in code)

1. **SETTLED_OUTSIDE adds the month's share to `deducted_total`.** `discipline::payroll::settle_outside` adds
   `LEAST(amount, effective - deducted_total)`, sets `deducted_at` + `payroll_run_id = skipped run` only when the whole
   effective (objection-decided) amount is covered, exactly as `confirm_run` does. A partly settled penalty stays APPROVED and the
   next run takes only the rest. Test asserts 10 000 halalas and the skipped run.
2. **CANCELLED waives.** Penalty: `waived_at` + `waive_reason`, hold cleared; `hold_for_run` now filters `waived_at IS NULL`;
   CHECK `discipline_violations_waived` and the freeze trigger `discipline_violations_check_waived` (WHEN OLD.waived_at IS NOT NULL,
   only `updated_at` may move) keep it final. Custody: WAIVED with reason, the employee is told (`tell_decision`), as the custody screen.
3. **Custody RECOVERED only when fully covered.** `deducted_total + paid + amount >= due` → RECOVERED + closed_at / closed_by;
   otherwise status stays CHARGED (amount is the held share, never above the rest). Test: 500 SAR charge → RECOVERED; 200 SAR charge
   later taken by February.
4. **A later calculated run lets the item go and is marked.** The holder run is row-locked first (same order as a calculation),
   then the item; `settle_outside` / `waive` clear `held_amount` + `payroll_run_id`; `mark_stale` sets `needs_recalculation` on a
   CALCULATED holder. Test: February holds the 200 SAR charge, CANCELLED → February `needs_recalculation`, recalculated line gone.
5. **Never deducted and settled; never closed twice.** `deducted_total != deducted_before` → 409 NOT_WAITING (a locked run took
   some since the skip); a sent holder → 409 IN_RUN; holder changed between the unlocked read and the row lock → 409 PAYROLL_BUSY;
   `FOR UPDATE OF i` + `outcome IS NOT NULL` → 409 CLOSED_ALREADY, and the DB trigger `payroll_skip_items_check` refuses any update of a
   closed row and any change of the facts. SETTLED_OUTSIDE under an open objection → 409 OBJECTION_OPEN (only CANCELLED).
6. **Wage-due confirmation.** The skip calculates the month in its own transaction, counts payslips with gross > 0 and refuses with
   409 `wages_paid_outside` WAGES_DUE_CONFIRM + `wages_due_count:<n>` unless confirmed; count 0 needs nothing. Matches §13.3 ("warn
   with reason, never refuse"); the next-run note SKIPPED_WAGE_NOT_ADDED and `previous_month_skipped` cover §13.3 point 2.
7. **Attendance differences** of the skipped month: listed only, settled on the sheet (`…/move` with `settled_outside`, exists in
   `attendance::sheet`); `locked_months` now includes SKIPPED so what HR added to the skipped salary waits for the next run.
   **Loan installments**: listed only (moved by #799 design, §13.4).

## Dry calculation (preview) has no side effects

`skip_items::preview` runs `calculate_in` + `found_in` inside one tenant transaction and ends it with `tx.rollback()`. Every write of
the calculation (payslips, holds, the `LoanCarried` notice of `loans::payroll::hold_for_run`, which goes through the same tx) is rolled
back; `calculate_up_to` writes no audit row; nothing runs outside the tx. The test checks status DRAFT, 0 payslips and no held
penalty after the preview. Not asserted: audit / notification counts (q828-8). The **skip** itself is different: its calculation is
committed with the skip (q828-1).

## 0105 (claude-db stand-in)

- New tenant table `payroll_skip_items`: `tenant_id` NOT NULL FK tenants, UNIQUE (tenant_id, id), composite FKs to `payroll_runs`
  (ON DELETE CASCADE; a SKIPPED run is not deletable per 0058/0101), `employees`, `user_memberships`; RLS ENABLE + FORCE, policy
  `tenant_isolation` USING + WITH CHECK; CHECKs on kind, amount range, sign only for ATTENDANCE_DIFFERENCE, difference_ids only and
  always for ATTENDANCE_DIFFERENCE, the four closing columns all-or-none and only for PENALTY / SUSPENSION / CUSTODY_CHARGE.
- Grants: SELECT, column INSERT (facts only; no outcome columns), column UPDATE (the four closing columns), no DELETE, to app_user +
  app_worker. Trigger function invoker, fixed search_path, REVOKE PUBLIC.
- `discipline_violations`: two nullable columns, CHECK valid on existing rows (all NULL), own freeze trigger so the 0022/0024 function
  is not rewritten; UPDATE (waived_at, waive_reason) to app_user only.
- Registries: db `TENANT_TABLES` 143 → 144 + platform seed row; `tests/isolation` table + three FK probes (run, employee, decided_by);
  restore-drill seed (one PENALTY per January payslip, first closed SETTLED_OUTSIDE, fixed timestamps). AREA.md row present.
- Expand only; rollback documented. **claude-db stand-in sign-off: 0105 APPROVED at stripped sha 35635aef…91dc27.**

## Rights, audit, privacy

- Both new routes need `payroll.run.manage`; hr_officer / employee 403 and another company 404 are tested (also raw SQL from the
  other tenant sees 0 rows). `permission_matrix` lists them in MONTH_ORDER_ELSEWHERE with the reason.
- Item lookup binds `run_id` + `item_id` + tenant (no IDOR across runs).
- Audit `payroll.skip_item.close`: ids, month, kind, outcome, `run_given_up`; no amount, no reason, no name. Skip audit adds
  `wages_due_count`, `wages_paid_outside`, counts by kind; the test asserts no amount string. Reasons stay under RLS, never logged.
- No real personal data in fixtures (synthetic codes / "Synthetic reason").

## Findings (none blocks → T-0116)

- **q828-1 (Minor) claude-backend:** the skip's own calculation is committed with the skip, so `loans::payroll::hold_for_run` can
  write a `LoanCarried` notice for the skipped month, followed by `LoanShifted` from `postpone_month`: a misleading message to the
  employee. Run the skip's calculation inside a SAVEPOINT and roll back to it after `found_in` (or suppress notices in that call).
- **q828-2 (Minor) claude-backend:** a waived penalty still reads `deduction_status = SCHEDULED` in the violations API
  (`discipline/src/violations.rs` ignores `waived_at`), and `waived_at` / `waive_reason` are not exposed. Add a WAIVED / CANCELLED
  status and the fields.
- **q828-3 (Minor) claude-backend / claude-web:** nothing warns at send / lock of the next run while closable skip items are still
  open; once that run locks, the items turn NOT_WAITING and a deduction also taken outside stays doubled. Add a sending warning
  (SKIP_ITEMS_OPEN with the count) in `crate::sending` and on the run screen.
- **q828-4 (Minor) claude-orch / claude-backend:** a skip now needs a month that can be calculated; a pre-go-live or imported month
  whose calculation fails (setup, contracts) can no longer be skipped. Add a test for that case and decide the fallback (§13.2 c/d).
- **q828-5 (Minor) claude-backend:** unskip ignores closed items: after SETTLED_OUTSIDE + unskip, a recalculated month may deduct
  again within its cap, and a re-skip lists a partly settled penalty again so it can be settled outside twice. Warn or refuse unskip
  while the skip in force has closed items.
- **q828-6 (Minor) claude-backend:** a penalty fully settled outside points `payroll_run_id` at the skipped run; after unskip, check
  that deleting that run gives a clean 409 and not an FK 500 (add a test).
- **q828-7 (Info) claude-db:** the DB does not require the run of a new `payroll_skip_items` row to be SKIPPED (only the service
  `INSERT … WHERE status = 'SKIPPED'` does), and app_worker holds INSERT / UPDATE that no job uses; tighten when the next payroll
  migration is open.
- **q828-8 (Info) claude-backend:** the preview test does not assert that no audit row and no notification remain after the rolled-back
  calculation; add before/after counts.
- **q828-9 (Minor) claude-orch, Owner decision:** a loan installment already deducted outside in a paid-outside month is moved and
  taken again at the loan's end unless HR edits the loan by hand (listing only, #799 design). Offer a "settled outside" action for an
  installment.
