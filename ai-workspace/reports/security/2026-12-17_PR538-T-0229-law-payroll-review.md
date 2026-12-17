# PR #538 — T-0229 payroll keeps to the labor law (server) — security review

| | |
|---|---|
| Reviewer | claude-security (the one independent reviewer of this part; fast lane, one round) |
| Head | 0415195604ca34c3f4e22ade38e5e4ba12bc2a05 |
| Verdict | **APPROVE**: no blocker (wrong money, rights fault, private data leak, data loss, broken build) |
| How | Static reading only (low memory: nothing compiled, run or queried). Not merged, nothing pushed to main. |
| CI seen | On the head: changes, contract, node, e2e, isolation, restore-drill, secret-scan, private-paths, repo-guards, iac green; `rust` and `build` still pending. Not seen by me: the rust result on this head (card says run 49961154435 green at fc0cac4a with the migration numbered 0059). |
| Sources | knowledge/saudi-labor-rules.md §14, card T-0229, migration 0061, payroll `deduction_limit.rs`, `sending.rs`, `runs.rs` (calculate, review, lock), `calc.rs`, `attendance_difference.rs`, `payments.rs`, tenancy settings, leave types, routes, isolation registry |

## What I checked, with my own numbers

Wage due W = gross − pay not earned (absence, unpaid leave, unpaid sick share, minutes); half H = ⌊W/2⌋. `taken` = every
deduction line that is not "not earned" (GOSI, typed entries, days taken off, loans, penalties, corrections, settled
differences). `is_over` = taken > GOSI **and** taken > max(H, court amount).

| Case (halalas) | Result | Right? |
|---|---|---|
| W 1,000,000; GOSI 97,500; typed 402,500 | taken 500,000 = H → sent | yes |
| same, typed 402,501 | stop DEDUCTIONS_OVER_HALF, entry `can_split`/`can_move` | yes |
| same, typed split into 3 × 134,167 | sum counted, still stopped: splitting does not pass | yes |
| W 100,000 (month nearly all unpaid); GOSI 97,500 only | not stopped (insurance alone; author's decision, see below) | accepted |
| same + typed 100 | stopped; HR moves the entry → can send | yes, HR can go |
| loans 600,000 due, W 1,000,000, GOSI 97,500 | budget 402,500 − typed; rest carried ART_93 | yes |
| penalties / corrections / custody (#530) | each after the loans inside the same budget; carried | yes |
| difference −80,000 without consent | removed from the payslip, `waiting` CONSENT_MISSING, carried line, warning; not in `differences` so `held_elsewhere` does not see it and the next run takes it again (salary month locked → `passed`) | not lost, not silent |
| difference −80,000 with consent, room 50,000 | waits whole ART_93_HALF_WAGE_CAP, never split | yes |
| difference amount changes (−80,000 → −90,000) | consent key (person, month, amount, sorted ids) no longer matches → waits CONSENT_MISSING again | yes, needs a new consent |
| typed PRIOR_OVERPAYMENT without `consent_on` | stop CONSENT_MISSING; change of amount/code drops the date (`changed`) | yes |

Paths around the stop:
- **Order / adding after the sending**: every entry change on a CALCULATED run sets `needs_recalculation` under the run lock;
  review refuses it; entries of a sent run cannot change. Consent on an entry changes no pay, and `stops_of` reads it live at
  the send. A consent to a difference marks the run stale.
- **Release day**: `load` flags a CALCULATED run whose payslips have no `deduction_limit` as needing recalculation, so the send
  refuses it; a REVIEWED/APPROVED run of before has `deduction_limit` None → not stopped at the lock, locked as approved; returned
  → CALCULATED → outdated → recalculated under the new rules. Locked never changes.
- **Ending a court decision after sending**: `over_half_at_the_lock` → 409, run back to CALCULATED + stale, audited. Recording a
  decision later changes nothing (fine). One run per entity and month (UNIQUE 0020), so two runs of a month cannot split the half.
- **Court decision**: needs `payroll.run.manage`; `refuse_own` on create and end (nobody for himself); one in force (partial
  unique index, ON CONFLICT → 409); never edited or deleted (column grants + trigger); audited with date and amount/share, the
  reference kept out of the audit row and error texts. Read with `payroll.run.read` only.
- **One person cannot lock everybody out**: every stop has an HR way out — typed entry: split/move/delete or date; difference:
  waits (does not stop); ended contract: renewal or last day; over half from lines HR cannot move cannot happen, because loans,
  penalties, corrections and custody are capped and differences wait.
- **Cash**: `check_method` on new payments only (after the idempotent repeat); bank always, cash only with both exemption settings,
  cheque NOT_OFFERED; old records keep their method.
- **Sick paper**: new tenants get `paper_after_days` 0 for sick tiers; existing ones only see `paper_choice_open`, nothing switched.
- **Isolation**: both tables FORCE RLS, composite tenant FKs, both in the registry with FK probes for every FK.

## Author's decision judged
"Social insurance alone above half does not stop the run": **accepted**. GOSI is statutory, HR cannot split or move it, and a
stop would leave no way out (the very lock-out the card must avoid). Everything else is still capped at H − GOSI = 0, so nothing
else is taken. The question to the lawyer stays (R-DD-02).

## Joining with #530 and #534
- **#530 (merged in main, 0059, custody damage)**: conflicts expected in `runs.rs` pass 2 (`room` must subtract loans, penalties
  **and** `damage.taken`; keep `hold_differences` in pass 1 before any CUSTODY_DAMAGE line is pushed into `month.deductions`, or
  `typed` in `hold_differences` would count it), `payslips.rs` `CarryReason` (keep ART_91_MONTHLY_DAMAGE_CAP and CONSENT_MISSING),
  every new `PayslipFacts { .. }` literal of #530 needs `deduction_limit: None`, and `lock_once`: keep CUSTODY_DAMAGE_CHANGED and
  `over_half_at_the_lock` both, in the `changed.is_empty()` branch. The card's migration number moves past 0059/0060 (0061 ok).
- **#534 (open, T-0228 sick year + loan above a tenth needs consent)**: its loan consent must not reuse `payroll_run_entries.consent_on`
  or `payroll_difference_consents` with another meaning; leave/types.rs and `ensure_setup` both touched (keep `paper_after_days`
  bind with the sick-year change); `NOT_EARNED`/sick tiers: a sick-year change must keep SICK_LEAVE_REDUCED out of `of_the_wage`.

## Hardening backlog (T-0116), none blocks
- s538-1 The approver of a run is not told that somebody is deducted above half by a court decision; one HR user can record a decision for a colleague (audited, not four-eyes). Add a count to the approval `facts`.
- s538-2 A deduction typed as OTHER_DEDUCTION with a free name "overpaid before" escapes the consent stop; only the listed PRIOR_OVERPAYMENT is checked. A text hint or name check.
- s538-3 A positive attendance difference of an earlier month raises the wage due of this month (CORRECTION_ADDED is left out, a difference in favour is not); half is then slightly larger. Lawyer reading, same as R-DD-02.
- s538-4 `GET …/court-decisions` shows the judgment reference to every `payroll.run.read` holder, the employee's own decision included if he is payroll staff; consider hiding the reference from one's own record.
- s538-5 Consent / court decision dates have no lower bound (a 1900 date is accepted); a sanity floor.
- s538-6 Not checked by security: nothing compiled or run; the rust job on head 04151956 was pending when I reviewed.
