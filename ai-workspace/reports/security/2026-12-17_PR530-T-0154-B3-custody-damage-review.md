# PR #530 — T-0154 B3 custody damage (server, money path) — claude-security review

- Date: 2026-12-17. Reviewer: claude-security (single reviewer, fast lane). Head: `03865ec3f9fdcebdd2bb12162a964a11e793f84d`.
- Verdict: **BLOCK** on one item (B1: a deduction before the last day to object; an accepted objection cannot give it back).
- Method: read-only (low memory: no cargo, no Docker, no build). Read migration 0057 (lands as 0059), `custody/src/{damage,objections,payroll,exit}.rs`,
  `payroll/src/{custody_damage,runs (calc + lock),inputs}.rs`, `eos` decision/settlements diff, requests/notices/notify diffs, DB test
  `payroll/tests/custody_damage_db.rs`. Own numbers below.

## Own numbers (all checked against the code)

Basic 4 500 SAR → day 150 → Art. 91 cap 750 a month (five days of basic).
- Charge 1 200, no loans/penalties: Jan 750, carried 450 (ART_91); Feb 450 → RECOVERED, deducted 1 200, never above the charge. ✓ (`allocate`, `confirm_run`).
- Charge 1 200, half wage 2 250, loan 1 000, penalty 600: budget for custody = 2 250 − 1 000 − 600 = 650 → take 650, carried 450 over cap + 100 over budget = 1 200. ✓
- Two charges 300 + 400, cap 500, budget 350: 300 + 50 taken, 200 over cap, 150 over budget. ✓ (unit test agrees).
- Exactly once: recalculation releases and re-holds its own rows; another run only takes rows with `payroll_run_id IS NULL`; lock locks
  held rows (`lock_held`) before the freshness recalculation, so a waiver/payment either lands before (run refused CUSTODY_DAMAGE_CHANGED)
  or after (case read again; payment gets STALE). `deducted_total` never goes down (trigger). ✓
- Objection open: `file` drops the hold; hold query skips SUBMITTED; payslip shows OBJECTION_PENDING. ✓
- Decider never answers (403 DECIDER_CANNOT_ANSWER, by membership); nobody handles his own case (`refuse_own` in open/lock_managed). ✓
- Employee: `lock_own`/`get`/`list` own only; others need `custody.damage.manage` covering him (`covers`), company list needs scope ALL.
  He reads description, decision reason, charge, due, deducted, in payroll, remaining, objection answer. No free text in audit/notice/log. ✓
- Exit: only OPEN assignments of the frozen settlement are SETTLED (charged/waived); count mismatch → retry. Returned-damaged items go
  through a case, never through the settlement (no double charge). Clearance refused while a case is OPEN/CHARGED. ✓
- Small gaps: undertaking versions readable by custody readers (company text, no person); close reason + CUSTODY_REQUEST_CLOSED only when
  HR closes; overdue notice now to `custody.assignment.manage` holders covering him, not him. ✓

## B1 — BLOCKER (rights fault + wrong money): a run can deduct inside the objection window

`custody/src/payroll.rs:88-93` (`hold_for_run`) holds a charge when `deduct_month <= run month`, with no regard to the day; `deduct_month`
is the month after the deadline, but a run for that month may be calculated, approved and **locked before the deadline**. The PR's own
test does exactly that: `payroll/tests/custody_damage_db.rs:399-422` — clock 2026-12-11, deadline 2026-12-31, the January run is locked on
the 11th and deducts 750 while `may_object` is still true. The employee may then object (`objections::file` only checks status/deadline);
an ACCEPTED answer (due 0) or a REDUCED one below 750 violates `custody_damage_cases_held` (deducted > due) → 500: the objection can only be
rejected and the money is never returned.

Exact change needed (either is enough; (a) recommended):
- (a) `payroll/src/runs.rs` `lock_once`, right after `custody::payroll::lock_held` (~l. 2147): refuse the lock (409 `run`
  CUSTODY_OBJECTION_WINDOW_OPEN, nothing changed) when the run holds a case with `objection_deadline >= today (Riyadh)`. Add to
  `custody::payroll` e.g. `pub async fn window_open(tx, run_id, today) -> bool` =
  `SELECT EXISTS (SELECT 1 FROM custody_damage_cases WHERE tenant_id=$1 AND payroll_run_id=$2 AND objection_deadline >= $3)`.
- (b) or in `hold_for_run` take a `today` and add `AND objection_deadline < $today` (the rest is shown carried as OBJECTION_PENDING); the
  freshness check then refuses a run whose window closed after its calculation — acceptable.
- Test: in `a_charge_is_taken_within_five_days_wage_a_month_and_the_rest_is_carried` the lock of January on 2026-12-11 must be refused;
  lock with a clock after 2026-12-31 to get the 750. Plus s530-1 (409 instead of 500) as the guard.

## Not blocking → T-0116 (s530-1 … s530-13)
See `ai-workspace/tasks/backlog/T-0116_hardening-backlog.md`, PR #530 block: answer below deducted = 500; cap per run not per month;
no DAMAGE_OVER_MONTHLY_CAP warning; leaver's charge not in the settlement; held by a never-locked run; payment inside the window ends the
objection right; basic vs actual wage; non-calendar cycles; recovery decode; joins with #528 (run delete must release holds — FK;
corrections must not refund CUSTODY_DAMAGE) and #525 (runs.rs/inputs.rs order loans → penalties → custody); rename 0057 → 0059.

## Not checked
Nothing compiled or run; `rust` CI was pending at review (red expected only on the gapless migration number; the scratch-branch full run
was not seen by me). Web, OpenAPI/schema.d.ts, i18n and the isolation registry rows only sampled. No live third-party system touched.

## Re-review at 0fd0c222 (2026-12-17, only what changed since 03865ec3) — **APPROVE**, merged

Read: `87da49a2` (s530-B1 fix: `custody/src/{payroll,objections}.rs`, `payroll/src/{custody_damage,inputs,runs,corrections}.rs`, payslip/PDF
lines, i18n), the merges of main (#528 0055–0058, #525/#527/#529 attendance), tests `payroll/tests/custody_damage_db.rs` (J1–J3, B1, two sessions).
ci-gate green at the head. Main had moved by #518 (web + i18n only): auto-merged, both `payroll.json` parse.

Own numbers (basic 4 500 → day 150 → cap 750; half wage 2 250; Saudi day = `approvals::saudi_date`, same clock for objection and run):
- B1 / d530-2: charged 20 Nov, last day 20 Dec. Run calculated 17 Dec: `20 Dec >= 17 Dec` → not taken, OBJECTION_WINDOW «until 20 Dec»,
  warning CUSTODY_CHARGE_WAITS. On 20 Dec he may still object (`today <= last`) and the run still waits (`last >= today`): same boundary. 21 Dec on: taken, objection refused.
- Early lock, then accepted objection: January run locked 11 Dec takes 0; objection accepted → due 0, deducted 0, NOT_CHARGED. No CHECK failure;
  if it ever were below, `answer` gives 409 BELOW_DEDUCTED instead of a failed constraint.
- Window ends between calculation (31 Dec) and lock (1 Jan): freshness compares on `min(today, earliest waiting day)` = 31 Dec → same payslip,
  lock goes through taking 0; a charge taken at calculation had `last < calc day <= min` → still taken in the comparison. February takes 750 (+450 ART_91), objected one 1 200 pending. ✓
- J1: CUSTODY_DAMAGE is in `never_calculated_again` → a correction never refunds it. J2: charge 1 200 + correction −3 000 → Jan 750 + 1 500 = 2 250 = half wage, 1 500 carried. ✓
- J3: `run_delete` calls `custody::payroll::release_run` (employee ids join `freed` → later runs marked). ✓
- Order in the budget: loans → penalties → custody (`limits` = penalty budget − penalties) → corrections (`room` minus all three). ✓
- Preparer rule: `deciders_of_run` = decider + answerer of held charges, refused as stand-in approvers (test `whoever_settled…`). ✓
- Two sessions (d530-1): waiver vs lock, both orders, case and payslip agree (750 or 0, held 0). ✓

Non-blocking: s530-14, s530-15 in T-0116. Not checked: nothing compiled or run (low memory); merge result not built — main CI is the proof.
