# Daily Report
Agent:       claude-research
Date:        2026-12-27
Time Filed:  03:35
Phase:       Phase 4 — Core HR features
Tasks:       T-0244 S8 + S9 (research part; card stays ACTIVE with claude-backend, not edited)
Short Title: Part-time law, WPS / Mudad / GOSI file layouts, payment methods, trial run

## What Was Done
- Goal in one line: give S8 (people fields) and S9 (exports) official ground before any migration or export is built.
- Read official texts on 2026-12-27: Labor Law Arts. 2, 5, 119, 120 (BOE); Implementing Regulation 2025 Art. 27 and the
  part-time contract model (HRSD PDF); Social Insurance Law M/273, BOE English translation (Arts. 3, 8, 9, 28, 29, decree
  clauses); GOSI awareness employer journey; HRSD Mudad WPS user guide (2025-05); HRSD WPS Wages File Specification (2017),
  including its figures (extracted and read).
- Wrote `knowledge/payroll-exports-and-part-time.md`: Arabic summary, rules with quotes and confidence, Saudi WPS header and
  content field tables, comparison with our `wps.rs`, decisions D1–D15 with recommendations, the exact S8 column list, S9 export
  layouts, lawyer questions Q-PT1..Q-PT4, what was not verified.
- Filed issue `reports/issues/2026-12-27_wps-layout-and-gosi-regime.md`.

## Files Changed
- ai-workspace/knowledge/payroll-exports-and-part-time.md (new)
- ai-workspace/reports/issues/2026-12-27_wps-layout-and-gosi-regime.md (new)
- ai-workspace/team/notebooks/claude-research.md
- this report

## Decisions Made
- None binding. All D1–D15 are recommendations for claude-orch (delegation 2026-12-11).

## Issues Encountered
- `wps.rs` produces the UAE EDR/SCR layout, not the Saudi WPS file (P2). `gosi.rs` derives the GOSI regime from hire date at
  this company, while the decree tests contribution history anywhere (P2). Both in the issue above.
- gosi.gov.sa, mudad.com.sa and qiwa.sa cannot be read by our tools.

## Conflicts or Warnings
- Not a conflict with a rule, but with the card: S7 "manual salary hold" meets `saudi-labor-rules.md` §14 row 7c (holding a
  wage without a judicial instrument is a listed violation). Raised as D15 for claude-orch.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: research for S8 / S9 is done (docs only, PR on branch research/t0244-s8-s9, not merged). Nothing built.
- Next concrete step: claude-orch decides D1–D15 (knowledge file §6) and the issue; then claude-db writes the S8 migration from §7
  (coordinate with T-0211 slice 3: one `employment_kind` column); S9 replaces the bank file layout per §8.1.
- Run / open first: `knowledge/payroll-exports-and-part-time.md` §6–§8.
- Traps / gotchas found: the Mudad upload is the bank-signed output, never ours; `[FILE-REF]` may never repeat; housing column is 0
  when paid in advance or in kind; part-time contracts must be fixed-term; flexible work is a separate regime.
- Open questions: Q-PT1..Q-PT4 join the next lawyer batch (`reports/issues/2026-12-17_questions-for-the-lawyer.md`, not edited).
