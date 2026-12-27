# T-0211 — Contract end and probation end: decided before the date

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Employee file |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | E20, E21 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-research (law check) → claude-ux (short spec) → claude-backend → claude-web |
| Owner | claude-backend (S1 server) |
| Status | S1 in progress: server in review (PR #747), screen next (claude-web) |
| Priority | P1 |
| Depends on | T-0200 slice 1. Ending opens an exit case only when T-0152 exists. Takes the probation key of T-0157 |
| Reviewer | claude-qa |
| Branch | task/T-0211-s1 (S1 server) |
| Created / Started / Done | 2026-12-16 / 2026-12-26 / — |

## Goal
HR has one list of people on whom a decision is due, decides for each (renew, confirm, extend, end), prints the paper, and nobody passes a date unnoticed.

## What exists today (code read at ea3cb9e2, nothing run)
- Contract and probation end dates are stored; alerts say a date is near, and the home page reads contracts that end (`/v1/today/contracts`).
- No decision can be recorded; renewing means adding a new contract by hand.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | One list: who, which date, days left, manager's opinion. Decision with reason and paper; renewal makes the next contract | claude-backend → claude-web |
| 2 | Company values: days before the date, who is asked first; the manager is asked by a task | claude-backend → claude-web |
| 3 | Other contract kinds (part time, supplied by another company, seasonal), after the law check | claude-research → claude-backend → claude-web |
| 4 | Added 2026-12-25 — contract history on the file: one row per contract with its period; a renewal reminder the company sets per contract (for example 60 or 90 days before the end); the recorded term "renews by itself" (it changes what the list asks: confirm or decide; the system still renews nothing alone); a mark "may become open-ended" as the law check says; the document template it was made from and its file | claude-backend → claude-web |

Out (do NOT do here):
- Renewal without a person deciding.
- Talking to the official contract platform.

## Missing in cards that are being built (their card files are on open branches)
- **T-0200**: names both as "missing, waits" and has no slice for them.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/people/**, backend/crates/letters/** (two papers), web/src/modules/people/**, web/src/modules/home/** (one card), mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Open the list: three invented people with a date in the next 60 days.
2. Confirm one after probation and print the paper.
3. Renew one for a year with the same pay.
4. Decide that one ends: you are led to the next step.

## States and error cases
- Date passed without a decision: the person stays on top, marked late; the system decides nothing.
- Sick days or holidays move the end of probation: the list shows the moved date and why.
- Extension beyond the legal limit: refused, with the rule.

## To check at the official source
- Probation: R-PR-01 to R-PR-06. When a fixed contract becomes open-ended, notice of no renewal, part-time and supplied workers: UNVERIFIED, check first.

## Law check done (2026-12-26, claude-research)
Rules with articles and official sources: `knowledge/saudi-labor-rules.md` §7, block "Contract end and probation end".
Read them before building; S1 can start.
- Probation: R-PR-01 to R-PR-06 (unchanged), R-PR-08 (no extension beyond the periods named at signing, total ≤ 180),
  R-PR-09 (closed list of days that move the end; calendar days), R-PR-10 (after the end date the probation exit is gone),
  R-PR-11 (ending in probation: no notice, through the platform), R-PR-12 (no new probation at renewal).
- Fixed term: R-CT-04 (Saudi, no clause, work goes on → open-ended at once), R-CT-05 (non-Saudi never open-ended),
  R-CT-06 (renewal clause: three renewals or four years), R-CT-07 (no legal notice; only the contract's N days when it
  has the renewal option), R-CT-08 (renewal continues the service), R-CT-09 (renewal documented on the platform),
  R-CT-10 (service certificate, documents, settlement at every end).
- Paper per decision and defaults D1 to D6 (product recommendations, not law) are in the same block.
- Tests: TC-PR-04 to TC-PR-07, TC-CT-02 to TC-CT-04.
- UNVERIFIED (lawyer questions 28, 32, 33, 34 in §13): later amendment lengthening probation; length of a non-Saudi
  renewal without a clause; whether renewals by a new contract count toward Art. 55(2); the exact day of conversion; an
  extra one-year holiday inside probation. Build the safe side: refuse, or mark and let HR decide.
- Lawyer page `reports/issues/2026-12-17_questions-for-the-lawyer.md` (added 2026-12-27): item 40 = R-PR-08 later amendment
  (§13 Q32), item 41 = renewals by a new contract and Art. 55(2) (§13 Q33), item 42 = day of conversion to open-ended (§13 Q34),
  item 43 = does a confirmation before the probation end waive the probation exit (ux771-6, §13 Q35). All open.
- Slice 3 (part time, supplied, seasonal) is not covered by this check.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The end of probation is calculated as R-PR-01 and R-PR-03 say, with table tests and sources.
- [ ] Slice 4 (added 2026-12-25): a renewal adds a row and keeps the old one unchanged; the reminder fires on the day set on that contract; a contract marked "renews by itself" still needs a person's confirmation before a new row exists.
- [ ] No date in the window is missing from the list (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- S1 server (claude-backend, PR #747, branch task/T-0211-s1, migration 0094): no local cargo (machine rule); compile,
  clippy and tests proven by CI on #747 only. Tests: `crates/people/src/probation.rs` + `contract_reviews.rs` unit
  (TC-PR-01, 03, 04, 05, 06, 07; TC-CT-02, 03, 04; order; window), `crates/people/tests/contract_reviews_db.rs`
  (order with late on top, window, moved days, opinion, CONFIRM / EXTEND / END / RENEW / NOT_RENEW, renewal continues the
  service, non-Saudi renewal fixed only, another company 404), `bins/api/tests/permission_matrix.rs` (5 operations),
  isolation registry row + 8 FK probes, db TENANT_TABLES 136. CI on b56bfc79: every job green except the two
  version-list tests (`versions_are_a_gapless_sequence_from_one`, `migrate_runs_up_from_an_empty_database_and_is_idempotent`:
  0093 missing until #736 merges) and ci-gate, which follows them.
- Screenshots / logs: none (server slice; the screen is claude-web's S1 part).
- S1 screen (claude-web, PR #771, branch task/T-0211-s1-web from 2fd351b5): `/people/contract-reviews` (list, filters,
  decide dialog, opinion dialog, decision paper), end terms on the contract tab, ContractDialog non-Saudi fixed only.
  Tests `web/src/modules/people/reviews/reviewsModel.test.ts` (TC-PR-05, TC-PR-06, R-CT-05, refusal mapping, end terms) +
  `contractReviews.test.tsx` (order with late on top, legal effects, moved days, Arabic, rights, CONFIRM / EXTEND / END /
  RENEW / late NOT_RENEW / ALREADY_DECIDED / opinion / end terms). No local npm (machine rule): typecheck, lint, tests in
  CI on #771 only. Gaps for orch: issue `reports/issues/2026-12-26_T-0211-s1-web_review-row-gaps.md`.

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): slice 4 (contract history rows, reminder per contract) added from the deep read of 2026-12-25. evidence: private repo, indexed in its README.md. Docs only; nothing built or run.
- 2026-12-26 claude-research (orch brief): law check for S1 done; section "Law check done" above. Docs only; nothing built or run.
- 2026-12-26 claude-backend: S1 server built (PR #747). One list `GET /v1/people/contract-reviews`, opinion, decision
  (CONFIRM / EXTEND into a named period / END during probation / RENEW making the next contract / NOT_RENEW), contract
  end terms (probation periods named at signing, renewal clause). END / NOT_RENEW open the T-0152 exit case first.
  Paper = the decision's employment history line (`employment_event_paper` file); letter templates for it left as a row.
  Migration 0094. Status stays "S1 in progress" until the screen (claude-web) is done.
- 2026-12-26 claude-backend: QA R1 on #747 fixed (9732c76f): EXTEND now moves the contract's own `probation_end_date`
  in the same transaction (direct UPDATE, audited `people.contract.update` before / after; the named periods stay);
  `set_end_terms` answers 409 DECIDED before any period check. q747-4 closed: a late probation row stays until decided
  (no 90-day drop). q747-9 closed: `contracts::create` / `update` refuse INDEFINITE for a non-Saudi (400
  `contract_type` `NON_SAUDI_FIXED_ONLY`). Tests: extend test asserts the new date, periods {90,60}, one audit row; new
  `a_non_saudi_contract_is_never_open_ended`. Merge of main after #736 pending.
- 2026-12-26 claude-web: S1 screen built (PR #771). The list of decisions due, the decide flow with the exact legal
  meaning of each decision and every server refusal in ar + en, the opinion, the paper on the history line, end terms on
  each contract. Actions by `people.employee.write` (+ `eos.exit.manage` for END / NOT_RENEW). Nothing run locally.
- 2026-12-27 claude-backend: hardening ux771-1 (branch hardening/t0211-not-renew-cap, no migration). The server now caps a
  NOT_RENEW last working day at the contract end while that date has not passed (400 `last_working_day` `LAST_DAY_AFTER_END`,
  R-CT-04/06); after the end, no cap. `ContractDecision.early_end` (Always sent): NOT_RENEW day before the end (Art. 77).
  OpenAPI + client regenerated; web refusal mapping + mock aligned (one line each). Test in `contract_reviews_db.rs`.
