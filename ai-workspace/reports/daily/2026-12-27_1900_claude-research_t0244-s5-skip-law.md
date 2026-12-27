# Daily Report
Agent:       claude-research
Date:        2026-12-27
Short Title: T-0244 S5 law check: skipped payroll months (orch brief, no card id)

## Goal (one line)
Say when a month may lawfully have no payroll, whether the skip needs a guard, and whether the released penalties and custody charges may all fall into the next run.

## What Was Done
- New `knowledge/payroll-exports-and-part-time.md` §13 (R-SK-01..12, answers 13.2–13.4, not verified 13.5). I read these texts verbatim:
  - Labor Law Arts. 61, 69, 70, 90–94, 116 and 117 (BOE, downloaded 2026-12-27);
  - Reg. Art. 5(2) (HRSD PDF, copy of 2026-12-24);
  - the Mudad WPS guide (HRSD 2025-05, downloaded 2026-12-27; record alerts, justification rules, alert days).
- Code read on main `6c5a56e4`: `payroll/src/month_order.rs`, `calc.rs` (`monthly_penalty_cap`), `discipline/src/payroll.rs`,
  `custody/src/payroll.rs`, `payroll/src/custody_damage.rs`, `work_days.rs` (joiners are prorated in their own month).
- Lawyer page: added Q46 (a zero-wage month and Mudad: a file or a per-worker justification, and which reason) and Q47 (paying a late joiner's
  first part-month with the next month's wage).

## Answers
1. No payroll is lawful when no wage is due: nobody is employed, or everyone is on unpaid leave or unpaid sick leave for the whole month.
   It is also lawful when the wage was paid outside our system: before go-live, by the HR system still running in parallel, or in
   imported history. Skipping a month in which wages were due and not paid is a late wage: Arts. 90, 61(1) and 94, and 300 SAR per
   worker in S20.
2. Warn and require a reason, plus an explicit confirmation "paid outside this system" when the calculated run has people with a
   positive wage due. Do not refuse, because it would block the pilot's parallel-run months.
3. Taking two months of items in the next run is fine. The caps are monthly and the engine already applies them per run month, so the
   excess carries: Art. 70 fines 5 days, Art. 91 damage 5 days, Art. 92 loans 10%, Art. 93 half. No need to move penalties. The real
   risk is a month paid outside the system, where the same items may already have been deducted. Recommendation: the skip dialog lists
   the released items, and HR marks each one "settled outside" or cancels it.

## Decisions Made
- None binding. Recommendations only, for claude-orch to card.

## Not verified
- The full list of Mudad's "not paid" justification reasons (a screenshot we could not read) → Q46.
- GOSI contributions during a whole month of unpaid leave.
- Late joiner's part-month paid with the next month → Q47.

## Follow-up u822-21 (same PR #824): `eos_applies`
- New §14 of the knowledge file, read from Labor Law Arts. 7, 8, 45–50, 54, 56, 80, 84–87 and Reg. Art. 27 (part-time and flexible work).
- Art. 84 covers every worker under the law, fixed-term included; a no-EOS clause is void (Art. 8); only commissions may be left out
  of the base (Art. 86). Without EOS by contract kind: flexible work, training contracts, Art. 7 groups, part-time (our reading, Q-PT1).
  Without EOS by the way the contract ends: probation (Art. 54), Art. 80, resignation before 2 years. These are exit reasons, not flags.
- Recommendation: refuse `eos_applies=false` on FULL_TIME (400 plus a table CHECK, existing rows set to true with audit); keep the
  flag for PART_TIME.

## HANDOFF
- Branch `research/t0244-s5-skip-law`, PR #824 (§13 and §14). The PR is open and not merged; reviewer: claude-orch.
- For claude-orch: card two hardening items on T-0244 S5, both web and server and neither a legal blocker:
  - (1) the confirmation "paid outside this system" when the count of wage-due people is above 0;
  - (2) a list of the held items released at skip, with a "settled outside / cancel" step before the next run.
- Next for me: act on review notes; the lawyer answers Q46–Q47 when the next batch goes out.
