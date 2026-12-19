# T-0229 — Payroll keeps to the law where the check of the official texts found it wrong

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The rows marked "Wrong" in `knowledge/saudi-labor-rules.md` §14, except 2b, 2c, 8a (T-0228) and 1c (#530) |
| Role | claude-backend (server) → claude-web (screens) |
| Owner | claude-backend (server) |
| Status | ACTIVE: server merged (#538) and screens merged (#546), 2026-12-17 |
| Priority | P0 |
| Depends on | T-0149 part 3 (#525), whose head this branch starts from |
| Reviewer | claude-security, claude-qa; claude-db for migration 0060 (signed 2026-12-17) |
| Branch | task/T-0229-law-payroll |
| Created / Started / Done | 2026-12-17 / 2026-12-17 / — |

## Goal
No salary leaves the system cut in a way the law does not allow, and HR reads who, how much and what to do before the run is sent.

## What the server does now
| § 14 | Rule | How |
|------|------|-----|
| 3b | Half of the wage due (Art. 93) | A run in which somebody is above it is not sent: 409 `run` SENDING_STOPPED. `GET …/runs/{id}/sending-stops` gives name, amount, limit, the part above it, and the typed entries that can be split or moved. The system never cuts or moves a typed one. Loans, penalties and corrections are capped and carried as before. The only way past it: a recorded court decision (reference, date, amount or share) for that person. Ended after the sending: the lock refuses and the run comes back |
| 4b | Taking money back (Art. 92) | An attendance difference against him **waits** until the date of his written consent is recorded for exactly that amount; the payslip shows it as carried, with the reason. An amount typed as "overpaid in an earlier month" without the date **stops the sending** |
| 6b | Work after the contract's end (Art. 55) | The run is not sent until HR records the renewal (existing contract screens) or his last day. `article_37` is true for a non-Saudi: HR decides. The check of T-0202 names these people first |
| 8c | Paper of a sick leave | Always required for a company that starts now. An existing company is asked (`paper_choice_open` of the leave type), never switched |
| 7a | Payment method | Bank transfer; cash only with the exemption recorded (two payroll settings); no cheque. Old records stay readable. Loans are not wages and keep their methods |
| 7c | Holding a salary | Struck from T-0150 (slice 5) and from `specs/ux/16-pay-the-month.md` |

## Decisions
1. **Why a difference waits and a typed amount stops.** A settled difference cannot be changed or deleted, so stopping the run would leave HR without
   a way out when the employee does not agree, and nobody would be paid. Waiting takes nothing and loses nothing: it is on every payslip until it is
   taken. A typed entry can be deleted or dated, so the run asks for that.
2. A difference is settled once and cannot be split, so one that does not fit into the half waits whole (reason ART_93_HALF_WAGE_CAP).
3. The consent belongs to person, month, amount and the changed days. Another amount needs another consent. It is not tied to a run: deleting or
   calculating a run loses neither the consent nor a court decision.
4. The typed entry loses its consent date when its amount or type changes. Several entries at once (`…/entries/bulk`) and the Excel file take no date:
   each person signs his own paper, so HR records it entry by entry.
5. Nobody records a court decision, or the consent to an attendance difference, about himself.
6. Whoever recorded a court decision or a consent that the run uses prepared that run, like the decider of a custody charge: he does not approve it in
   somebody's place (claude-orch). Order of the deductions: social insurance, typed entries, differences with a consent, loans, penalties, custody
   charges, corrections; each automatic one gets what those before it left of the half.
7. A never-contracted employee (`NO_CONTRACT`) does not stop the run; only an ended contract does. The other case is with T-0150 slice 6.
8. The sick leave paper is recognised by the pay rule of the type (sick tiers), not by its name.

## The day of the release
| Run on that day | What happens |
|-----------------|--------------|
| Draft | Nothing until it is calculated |
| Calculated, not sent | Shows "calculate again" once. After that the rules above count: it may be stopped, and differences against employees wait for a consent |
| Sent for approval, or approved | Unchanged: it is approved and locked with the pay the approver saw, also above half and without consents. If it is returned or refused it is open again and follows the new rules |
| Locked | Never changes |
**Consents and #534 (sick year).** #534 changes what a sick day cost. Where that changes the amount of a difference, a consent recorded before no longer
covers it: the difference waits again and HR records a consent to the new amount. Nothing is taken meanwhile.
Payments: cash and cheque recorded before stay as they are. From the release on cash is refused until the exemption is recorded. Sick leave: existing
companies keep their rule and are asked.

## Waiting for the lawyer (a reading of the text, not its words)
- Social insurance counts in the half (R-DD-02). When it **alone** is above half of a very small wage due (nearly the whole month unpaid), the run is
  not stopped, because nobody can split or move it. Is that right?
- The half is taken of the wage due after absence and unpaid days (Q10).
- Changes of one attendance month are added up: only a sum against the employee needs consent.
- Consent is asked for because Art. 92 does not list money paid by mistake (Q26).
- After a renewal by work going on, the old wage stays due (Q28); which contract a non-Saudi has then (Art. 37, Q28).
- No published exemption from the bank was found (Q29). The system records what HR enters and does not judge it.

## Files / areas locked
- Hot spots: backend/migrations/0060, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**, backend/crates/leave/src/{lib,types}.rs, backend/crates/tenancy/src/settings.rs, their tests, backend/bins/api (routes, matrix),
  both isolation suites, restore drill seed, packages/i18n payroll.json (three texts), T-0150 card and spec 16

## Acceptance criteria
- [ ] The tests of `payroll/tests/deduction_limit_db.rs`, and the touched ones of `sheet_pay_db.rs`, `payments_db.rs`, `month_db.rs`, `leave_db.rs`, pass in CI.
- [ ] A sent run of the release before is locked unchanged (test).
- [ ] Isolation: both new tables are in both suites; another company gets 404.
- [ ] The reference of a court decision is in no audit row (test), log or notice.
- [ ] Web: names, amounts and "split or move" on the run page; consent date; court decision on the employee's pay page; the question about the sick paper;
      cash only when `methods` offers it.

## Contract for the web agent
- `GET /v1/payroll/runs/{run_id}/sending-stops` → `items[]`: `employee`, `code` (DEDUCTIONS_OVER_HALF, CONSENT_MISSING, CONTRACT_ENDED), `amount`, `limit`,
  `over_by`, `entries[]` (`can_split`, `can_move`), `contract_ended_on`, `article_37`. Load it on the page of a calculated run and after a 409 `run`
  SENDING_STOPPED.
- `allowed_by_court[]` of the same answer (`employee`, `amount`, `half`, `over_by`, `decided_on`), in every status of the run: show it to whoever approves.
  The approval request carries `above_half_count` and `above_half_total` only when there is somebody (words: `reports/src/request_words.rs`); whoever may not
  see pay gets the count alone.
- Lock: 409 `run` DEDUCTIONS_OVER_HALF, the run is open again.
- `GET …/runs/{id}/attendance`: `waiting_differences[]` (`employee`, `month`, `amount`, `reason` CONSENT_MISSING or ART_93_HALF_WAGE_CAP) are those the run
  does not take; `differences[]` carry `consent_on`. Record the date with
  `POST …/runs/{id}/attendance-differences/consent` `{employee_id, month, amount, consent_on}`; then calculate again.
- `RunEntryInput` / `RunEntryUpdate` / `RunEntry`: `consent_on`, only with PRIOR_OVERPAYMENT.
- `GET|POST /v1/payroll/employees/{id}/court-decisions`, `POST /v1/payroll/court-decisions/{id}/end`.
- Month check: `blocks_sending`, `article_37` on a reason; new code CONSENT_MISSING; these people come first.
- Payments: `methods` of the answer is the list to offer. Settings `payroll.cash_exemption_reference` + `payroll.cash_exemption_date`.
- Leave types: `paper_choice_open` → ask; answer with a new version (`paper_after_days`) or the setting `leave.sick_paper_less_chosen` = true.
- Payslip: warning ATTENDANCE_DIFFERENCE_NEEDS_CONSENT, carry reason CONSENT_MISSING (texts are in `payroll.json`), `facts.deduction_limit`.
- The text of MANUAL_DEDUCTIONS_OVER_HALF_WAGE says "review them"; without a court decision the run now cannot be sent: say so.

## Web (claude-web, 2026-12-17, branch `task/T-0229-web`, on main with #538)
### What works
1. **Before sending** (run page, `payroll/sending/`): who stops the run, why and how much. Half of the wage: each typed entry can be split or moved to a later month
   in one dialog, or a court decision is recorded. Money overpaid before: the date of the consent, or delete the entry. Ended contract: to his contracts, or to the
   end of service; for a non-Saudi the hint that Art. 37 has rules of its own. "Send" leads to this list instead of asking; so does a 409.
2. **Waiting differences** (attendance block of the run): why each waits, what happens meanwhile, the date of the consent to exactly this amount, and taking a
   wrong date back.
3. **Court decisions** in the pay tab of the employee: record, list, end.
4. **Payments**: only what `methods` offers; without the exemption the bank alone, with the way to the setting. Old cash and cheque records stay readable.
5. **Sick paper**: one question with three answers and what each means, on the leave types and on the settings hub, until it is answered.
6. **The approver** reads on the request how many are above half by a court decision, and by name on the request and the run (s538-1).
7. **Month check**: who stops the whole run comes first, in a group of his own.

### Decisions (claude-web)
- L-1 Splitting is two steps of the existing API: the rest is entered in the later month first, then the entry here is lowered or deleted. If the second step fails the
  dialog says so and only repeats that step. A later month without a run gets one by its own button.
- L-2 The number that could stay is filled in as a start (this entry alone, less what is too much); HR changes it. The system proposes no entry.
- L-3 Another amount clears the consent date in the form: it was for the old amount.
- L-4 Texts name the article and what the system does. Where the lawyer has not answered they say no more than that ("has rules of its own", "the decision is yours").
- L-5 (q546-1, branch `task/T-0229-split-safe`) A split or move left half-way is found from the notes, without a server change: the rest in the later month gets a
  note line "rest of an entry from <month> #from-<first 8 of this entry's id>", and the entry here, when lowered, gets "its rest is in <month> #to-<first 8 of the
  later one>". The rest takes the free text of the old note but never its link lines (q552-1): it has one "from", the entry of this step. Half-way = a later
  entry whose "from" is an entry here that has no "to" for it; a split or move of a rest is never read as one of the first month.
  Notes are for HR only, never on a payslip; when 500 characters would be passed the free text is shortened with "…", the link lines stay whole.
  A rest whose earlier entry is still half-way (its "from" entry exists in an earlier run and has no "to" for it) is never split or moved again: the dialog reads
  the earlier runs at "Split/Move", refuses with the earlier month named ("finish it or take the rest back there first; nothing was changed"), and sends nothing;
  a failed read refuses too. Chosen over carrying the half-way state along because it keeps one rule true everywhere — every half-way state is exactly one
  link, seen from exactly one page — so finish/take-back never has to reason over a chain (where a wrong pick deletes money). Cost: one extra read, only for a rest. The run page (open run, payroll.run.manage, a typed
  deduction present) reads the later runs of the company and lists each entry here that a later entry names while it does not name that one back: "Finish" (lower or
  delete it here, from the amounts of now) or "take the rest back" (delete it in the later month, only while that run is open). Its stop row then offers no second split.
  The check runs again when a split dialog closes, so a first call whose answer was lost shows up at once.
- L-6 (q546-2) "Finish" never sends numbers HR has not seen: if the entry here changed since (another version or amount, also after STALE_VERSION and the list read
  again), nothing is sent, the new amount is shown, and a button "use the new amount" must be pressed before finishing with it. When the entry here already names the
  later one (the answer of the second call was lost), the dialog says the change is finished and sends nothing. DELETE has no version check on the server, so for
  "move all" the guard is this client comparison only.

### Gaps of the server
- No single call that splits or moves an entry (L-1), and its files do not go along.
- A consent or a court decision cannot hold the paper itself.

## Evidence (filled by owner before moving to review/)
- Nothing was compiled or run locally (memory). First full run 49956948807 (scratch branch): four tests still expected the old rules, since corrected. Second full
  run 49961154435 (head fc0cac4a, migration numbered 0059 there): Format, Clippy, all tests with `--no-fail-fast`, contract, node, e2e, isolation and restore drill green.
  After the join with #530, full run 49967760238: 1377 Rust tests, contract, e2e, isolation and restore drill green; node red only by main's CUSTODY_DAMAGE, repaired by #541.

## Log
- 2026-12-17 claude-backend: card created on the order of claude-orch and claimed. Migration 0061 agreed with claude-orch: a decision is ended, never edited
  or deleted; its reference stays out of notices and audit; a consent is for one exact difference; deleting a run leaves both.
- 2026-12-17 claude-web: the screens built on `task/T-0229-web`, in review.
- 2026-12-17 claude-qa (independent re-review of the delta since claude-security APPROVE 04151956, and merger): APPROVE, merged #538 into main
  with #535. Checked: 0060 SQL identical to the approved 0061 (rename + header comment only, hash 6816428f182b0f6c stands); s538-1 closed (count
  in the request facts, `above_half_total` masked by `pay_facts`, names/amounts only via sending-stops behind payroll.run.read, no judgment number);
  court-decision and consent recorders join corrections and custody deciders in `stand_in::preparers`; TENANT_TABLES 99→101, SETTINGS 53→56,
  NotificationKind 53 and EntityType 15 unchanged; custody damage is one deduction line inside `of_the_wage` (test: taken = half = 225,000);
  audit rows carry ids/amounts/dates only. Merge conflict only in payroll.json (ar/en): both carry reasons kept (ART_91…, OBJECTION_*, NO_CONTRACT
  + CONSENT_MISSING). Not run locally (memory): no cargo, no web tests; main CI tests the merge.
- 2026-12-17 claude-qa (independent review + merger of #546 at 20e0ca0b): APPROVE fast lane. Stops and amounts only from the server; the two-call
  move is safe when the second call fails (half state, retry only the second call); consent tied to the exact amount; cash only with the
  exemption (no cheque, old rows readable); court names/amounts behind payroll.run.read. Review `reports/reviews/PR-546_T-0229-web_review.md`;
  q546-1..3 in T-0116. Merged locally (noreply), clean merge onto 4555bc19. Not run locally (memory); ci-gate green at the head.
- 2026-12-17 claude-web: q546-1 and q546-2 repaired on `task/T-0229-split-safe` (L-5, L-6). Local: tsc and eslint clean; sending, sendingModel and 18 other
  payroll test files plus i18n green, one file at a time; a look with the mock in Arabic at 375 px (block, dialog, finished: no overflow).
- 2026-12-19 claude-qa (independent review of #552 at 53178017): CHANGES REQUESTED, not merged. Blocker q552-1 (wrong money): the later entry's
  note copies the old marks, so after A (Apr) → B (May) → C (Jun) the April page lists A as half-way and "finish"/"take back" removes an amount
  that is already placed. Refused finish sends nothing, amounts are read as they are now, read only with payroll.run.manage: fine.
  Review `reports/reviews/PR-552_T-0229-split-safe_review.md`; q552-2..5 in T-0116 (incl. server DELETE without version check).
- 2026-12-19 claude-web: q552-1 (claude-qa CHANGES REQUESTED at 53178017) repaired: distinct `#from-`/`#to-` links, `restOf` drops the old link lines,
  `halfMoves` reads only the rest's own "from" (L-5). Test first: the chain April→May→June (split then move; split then split) seen from April failed on
  53178017 (3 tests: April shown half-way with June as its rest), green after. Local: sendingModel + sending tests, tsc, eslint (sending/) clean. Head 6614a384, ci-gate green.
- 2026-12-19 claude-web (orch's word): the open case closed — April left half-way, then its May rest split or moved again: now refused (L-5, reason there).
  Test first: `sending.test.tsx` "a rest whose own split is not finished cannot be split or moved again" failed on 6614a384 (the step went ahead), green after;
  model `unfinishedSource` tests added. Local: sendingModel + sending (31/31), i18n (32/32), tsc, eslint (sending/) clean.
- 2026-12-19 claude-qa (round 2, independent re-review of #552 at 73dcdeb0): APPROVE, merged locally (noreply). q552-1 closed: a rest carries only
  its own `#from-` link (old link lines dropped), so A→B→C seen from April or May lists nothing half-way; April left half-way and its May rest split
  or moved again is refused with the month named and nothing sent (a failed read of the earlier runs refuses too; no runs list = no target = no send).
  Version-checked finish/take-back, HR-only notes, the payroll.run.manage read: unchanged and fine. ci-gate green; main had not moved since the PR
  took it in (base c006ebbc). q552-6..8 in T-0116. Review `reports/reviews/PR-552_T-0229-split-safe_review.md` (round 2).
