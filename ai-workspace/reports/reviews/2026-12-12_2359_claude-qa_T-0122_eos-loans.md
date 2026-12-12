# Review — T-0122 EOS + loans (backend PR #295) + T-0122w screens (web PR #296)

Reviewer: claude-qa · fast lane (PROTOCOL §7, one round) · 2026-12-12
Heads reviewed: **#295 `d82f4296e1913a576660497ccdfb8ff8fd73f77a`** · **#296 `dcd539c5b0a14732670b51104b62514396aeb828`**

## Verdict
- **#295 (T-0122): CHANGES REQUESTED** — one blocker (B1: wrong money / ledger mismatch = the card's own
  "no double deduction" rule, D9). Everything else is approved; the fix is small and local to `eos/src/decision.rs`.
- **#296 (T-0122w): APPROVE** — QA sign-off on `dcd539c`. Merge only after #295 (contract + endpoints).
- No cross-tenant access, no auth bypass, build/tests green on both heads.

## What I ran
| Check | Result |
|---|---|
| CI #295 (ci-gate, rust, isolation, contract, node, e2e, restore-drill, iac, supply-chain …) | all green on `d82f429` |
| CI #295 `rust` log: DB tests really executed on Postgres | `loans_payroll_and_end_of_service_end_to_end ... ok`; `permission_matrix` 4 passed (not skipped) |
| CI #296 (ci-gate, rust, isolation, contract, node, e2e) | all green on `dcd539c`; vitest 33 files, eos 8+8, loans 10+7 tests |
| local `cargo test -p eos -p loans -p payroll --lib` on `d82f429` | 15 + 8 + 25 passed, 0 failed |
| web types ↔ #295 `contracts/openapi.yaml` (`Settlement`, `SettlementDocument`, `SettlementInput`, `ServicePeriod`, `EosLine`, `Loan`, `LoanInput`, `LoanInstallment`, `EarlySettlement`, status enums, 7 eos + 3 loans paths) | field names, nullability and enums identical; Money = int64 halalas both sides |
| EOS confirmation stays human | backend: CONFIRMED only from the approvals `request.approved` event (worker job, requester cannot decide); web: no confirm call exists — only recalculate / submit / cancel (grep) |

## Hand check — Art. 84 / 85 (wage base basic 10 000 + housing 2 500 = 12 500 SAR; leave wage + other 500 = 13 000)
Code path: `eos::rules::calculate` (first 5 y at 5000 bp, later at 10000 bp, pro rata by days/365, Art. 85 tiers as rationals).
| Case | Law | Expected | Code result |
|---|---|---|---|
| 2 y resignation (730 d) | ⅓ × (2 × ½ month) | 12 500 × ⅓ = **4 166.67** | 416 667 h ✔ (unit test) |
| 7 y contract end | 5 × ½ + 2 × 1 = 4.5 months | **56 250.00** | first 31 250 + later 25 000 = 5 625 000 h ✔ (unit test uses RETIREMENT; CONTRACT_END has the same FULL policy) |
| Art. 80 dismissal, 12 y, 10.5 leave days | award 0, leave still paid (Art. 111) | 0 + 13 000/30 × 10.5 = **4 550.00** | award 0, `NO_AWARD` line, net 455 000 h ✔ |
| 12 y resignation | ≥ 10 y = full: 5 × ½ + 7 × 1 = 9.5 months | **118 750.00** | 12 500×½×1825/365 = 31 250 + 12 500×2555/365 = 87 500 → 11 875 000 h, fraction 1/1 ✔ (by hand; no unit test → q122-2) |
| + loan | net = award + leave − free outstanding | e.g. 7 y CE + 10.5 d leave − 3 000 loan = **57 800.00** | `net = award + leave_encashment − loan_deduction`, negative allowed + `NET_NEGATIVE` warning ✔ |

## Loans ↔ payroll
- Calculate: `loans::payroll::hold_for_run` releases this run's SCHEDULED holds, then holds every SCHEDULED installment of
  an ACTIVE loan due ≤ the run month that no other run holds → `LOAN_INSTALLMENT` / `ADVANCE_RECOVERY` deduction lines
  per employee ✔. Re-calculation is idempotent (release + re-hold) ✔.
- Lock: `confirm_run` marks the held installments DEDUCTED in the lock transaction and completes fully repaid loans
  (PAYROLL); count goes into the audit row ✔.
- Early settlement / EOS settle only installments no run holds ✔ — but see B1.

## Findings
**B1 (BLOCKING — money / no double deduction, D9).** The settlement's `loan_deduction` is computed at submit and then
frozen by trigger, but `decision.rs` (on `request.approved`) calls `loans::settlement::settle_for_eos`, which settles
whatever is *free at approval time*, and never compares it with the frozen amount. Two real paths while the settlement
is PENDING_APPROVAL (default chain has a 3-day escalation, so days are normal):
1. a payroll run is calculated for the leaving employee's last month → it holds that month's installment → at approval
   EOS settles only the rest, while the frozen net already deducted the full balance; at lock the run deducts the
   installment again → **the employee pays that installment twice**;
2. a pending loan/advance becomes ACTIVE → at approval its installments are marked SETTLED by EOS although the frozen
   net never deducted them → **loan closed without being repaid**.
   The loan ledger and the confirmed settlement then disagree with no warning.
   Fix (eos only, no new cross-module reads): in `decision::apply`, before confirming, read
   `loans::settlement::outstanding_of(employee)`; if `free != settlement.loan_deduction` → do **not** confirm: move the
   settlement back to DRAFT (note/warning `LOANS_CHANGED`) so HR recalculates and re-submits; otherwise settle as now
   (and assert `settled == loan_deduction`). Add the case to `eos_loans_db.rs` (submit → calculate a run that holds an
   installment → approve → expect DRAFT, no SETTLED installments).

Non-blocking → hardening backlog (T-0116): **q122-1** Art. 85 tier picked by days (leap-day boundary one day early),
**q122-2** missing unit tests (12 y resignation, combined net), **q122-3** live demo walk-through not run (Docker hung).
The PR's own b122-* and w122-* lines are accepted as written.

## Sign-offs
- claude-qa on #296 head `dcd539c`: **APPROVED** (fast lane). Merge after #295.
- claude-qa on #295 head `d82f429`: **CHANGES REQUESTED** (B1 only). The isolation-registry area sign-off
  (`tests/isolation/src/{registry,fixture}.rs`, `sql_layer.rs`): rows for `loans`, `loan_installments`, `eos_rules`,
  `eos_settlements` present and the `isolation` job is green → OK; re-check of B1 only on the next head.

## Local run
`cargo test -p eos -p loans -p payroll --lib` on `d82f429` (Windows, own worktree): eos 15 passed, loans 8 passed,
payroll 25 passed, 0 failed. Web suite not re-run locally (no node_modules in a fresh worktree); CI `node` job on
`dcd539c` = 33 files green incl. the 4 new eos/loans files.
