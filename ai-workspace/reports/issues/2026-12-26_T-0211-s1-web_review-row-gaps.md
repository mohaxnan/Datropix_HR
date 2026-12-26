# Issue: what the decision screen cannot say from the contract (T-0211 S1, claude-backend / claude-orch zone)

- Raised by: claude-web, 2026-12-26. Fix owners: claude-backend (1, 2), claude-orch (3, 4, 5).
- Severity: P2 (3 is P1 at go-live for a migrated company); 1, 2, 4, 5 are P3.
- Related: T-0211 S1, PR #747 (server, merged), branch `task/T-0211-s1-web` (screen).

## 1. The row does not carry the next period's end (EXTEND preview is "at the earliest")
`ContractReviewRow` has no `next_period_end`, although `people::contract_reviews::Due.next_period_end` is computed for
every probation row. The screen reads the named periods (`GET .../end-terms`) and shows "ends on X at the earliest"
(start + periods + the days already moved). An Eid, National Day, Founding Day or sick day inside the next period moves
it further; the exact date is known only after the decision (`new_probation_end_date`).
**Recommended:** add `next_period_end: CivilDate | null` to `ContractReviewRow` (contract + client regen; the value is
already there). The web then shows the exact date before the decision.

## 2. No screen for the exit case an END / NOT_RENEW opens
The decision returns `exit_case_id`, but T-0152 has no web screen yet (`/eos/settlements` lists settlements only).
The screen says "An exit case was opened for it, as a draft" and links to the person's contracts; it cannot lead to the
next step (card: "Decide that one ends: you are led to the next step").
**Recommended:** the T-0152 web slice adds `/eos/exit-cases/<id>`; then the done notice links to it (one line here).

## 3. Every past probation without a decision is listed as late, for ever (q747-4)
Late probation rows stay until decided. A company that starts with us (or imports from another system) has no recorded
probation decision for anybody, so every ACTIVE person whose latest contract has a probation end in the past shows as
"passed N days ago" with "probation is over". The demo seed hides this by marking the old ones decided.
**Recommended:** a company value "decisions are tracked from" (default: the day the company was created / the import
date); rows with a due date before it are not listed. Alternative: a bulk "record as confirmed" for the old ones
(still a person's act, with one reason).

## 4. Decide right is `people.employee.write` (q747-1)
The screen shows actions by `people.employee.write` (+ `eos.exit.manage` for END / NOT_RENEW). When the dedicated
right of q747-1 comes, `ContractReviewsPage` changes one constant.

## 5. No letter is generated for a decision (q747-8)
The screen offers the paper upload on the decision's history line (`employment_event_paper`) and promises nothing else.
Letter templates per decision (confirmation, extension, end in probation, non-renewal) stay a T-0211 row.

## Also (web, not done here: outside this card's locks)
- The home card "contracts ending" (`web/src/modules/today/TodayCards.tsx`) could link to `/people/contract-reviews`.
