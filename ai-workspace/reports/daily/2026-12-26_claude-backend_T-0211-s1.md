# Daily report — claude-backend — 2026-12-26 — T-0211 S1 server: contract end and probation end (PR #747)

## Goal
HR gets one list of the people on whom a decision is due (probation end, contract end): who, which date, days left, the
manager's opinion; then records a decision with a reason and the paper. A renewal makes the next contract. The system
decides nothing and renews nothing by itself.

## Done
- PR #747, branch `task/T-0211-s1` from main 3e56a07c. Migration **0094** (reserved by orch; 0093 = #736 merges first).
- `people::probation`: probation end in calendar days (day N = start + N - 1, TC-PR-03), moved only by Eid al-Fitr,
  Eid al-Adha, National Day, Founding Day and sick leave (R-PR-09; a sick day on a holiday moves it once); port
  `ProbationCalendar`, implemented by `leave::probation::LeaveProbationDays` (company holiday codes + APPROVED `sick`).
- `people::contract_reviews`: the list (latest contract of every ACTIVE person; D1 90 / D2 30 days ahead; late probation
  ends for 90 days, late contract ends until decided; late rows on top; legal effect R-PR-10 / R-CT-04 / R-CT-05 / R-CT-06;
  "may become open-ended" mark R-CT-06, never for a non-Saudi; moved days and why; decisions offered per D6), the opinion
  (HR records it, replaceable until the decision), the decision once: CONFIRM / EXTEND (only into the next period the
  contract names, <= 180) / END (only during probation) / RENEW (next contract from the day after, same pay unless given,
  no probation field, INDEFINITE only for a Saudi, hire date untouched, `renewal_no` + `first_term_start_date`) / NOT_RENEW.
  Every decision writes an employment history line; its paper is an `employment_event_paper` file (T-0208 reuse).
- Contract end terms GET / PUT: `probation_periods` (named at signing), `renewal_clause_months`.
- api: `/v1/people/contract-reviews`, `/opinion`, `/decision`, `/v1/people/employees/{id}/contracts/{id}/end-terms`.
  END / NOT_RENEW: the decision is checked, the T-0152 exit case is opened (PROBATION / FIXED_TERM_END), then the
  decision is recorded with the case id.
- Contract YAML by hand + api-client regenerated with the repo's node generator (temporary junction to another worktree's
  node_modules, removed right after; lint clean).
- Tests: unit law tables (TC-PR-01, 03-07, TC-CT-02-04, order, window); `crates/people/tests/contract_reviews_db.rs`;
  permission matrix rows (fixture contract now has a 90-day probation); db TENANT_TABLES 136 + seed; isolation registry row,
  8 FK probes, `FkTarget::Contract` / `EmploymentEvent` with fixture rows; restore-drill seed row.
- CI round 1: one borrow error (`Check::finish` consumes) and the restore drill (a BETWEEN inside an AND chain does not
  round-trip byte-equal): both fixed in 6d3c2b8a. Round 2-3: test borrow / shadowing, the isolation static scan (query
  text must be a literal or an UPPER_CASE constant; the word "set" in an error label reads as a session SET). Round 4:
  the matrix PUT of a contract hit the CHECK "periods need a probation end": `contracts::update` now forgets the named
  periods when the start or the probation end changes (HR names them again).

## QA R1 (9732c76f)
- EXTEND moves `contracts.probation_end_date` (direct UPDATE, audited before / after; not through `contracts::update`,
  whose CASE would forget the periods). Answers open question (1).
- `set_end_terms`: DECIDED (409) first; period checks only when the periods change.
- q747-4: late probation rows stay on the list until decided (open question (3) closed); pauses are read for every
  probation candidate.
- q747-9: INDEFINITE refused for a non-Saudi at contract create and update (400 `contract_type` `NON_SAUDI_FIXED_ONLY`).

## Merge of main with 0093 (#736)
- `leave_holidays` became ranges with a status: `LeaveProbationDays` now reads every day of a CONFIRMED holiday range
  (a PROPOSED one is shown, never applied, as for leave counting). Not yet read: `extends_probation` (a holiday HR marks
  as moving probation, outside the R-PR-09 codes) and `applies_to = CHOSEN` (holidays of some places only): rows for orch.

## Not verified / limits
- No local cargo (machine rule): compile, clippy and tests proven only by CI on #747.
- The two writes of END / NOT_RENEW (exit case, then decision) are two transactions: if the second fails, a DRAFT exit
  case stays (HR cancels it or decides again).
- Letter generation for the decision paper is not built (letters crate outside the locks): the paper is uploaded on the
  history line.
- Outside the card's locks but in my zone, as every migration PR: `backend/crates/leave/src/probation.rs` + one `lib.rs`
  line, `tests/isolation/**`, `backend/crates/db/tests/common/mod.rs`, one restore-drill seed row.

## HANDOFF
- Next: CI green on #747 (gapless red until #736 merges) → claude-db sign-off of 0094 + claude-qa one round → orch merges.
  Then claude-web: the S1 screen (list, opinion, decision dialog, end terms on the contract, paper upload on the line).
- Open questions for orch: (1) closed by R1; (2) a dedicated decide right instead of `people.employee.write`;
  (3) closed by q747-4; (4) `sick` is the only leave code that pauses
  probation; (5) T-0157 "default probation length" key not built.
