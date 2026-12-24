# T-0181 — Permission matrix: who may see, prepare, approve and pay

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Access slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec 06 update) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | Owner answers 1 and 2 under "Waiting for the Owner" in the roadmap. B1 also waits for T-0171 (same crate). B1 comes before T-0145b, B2 before T-0150 |
| Reviewer | claude-security |
| Branch | task/T-0181-permission-matrix |
| Created / Started / Done | 2026-12-15 / — / — |

## Goal
On one page the Owner sees every duty against every role, and for how much of the company. Salaries, bank accounts and each payroll step are separate rights. The page warns where one person could do everything alone.

## Scope
In:
- Findings, confirmed in code at cf7bbbde:
- (a) The right to view employee files also shows salary and IBAN, and the right to edit files also changes them. The read-only starter role gets this too, and the editor does not mark it as sensitive. Giving a manager his team's files (T-0145b) would show him their salaries.
- (b) One right covers entering, calculating and sending a payroll run. Viewing, preparing and locking a run need a company-wide role, so nobody can do it for one legal entity only.
- (c) The sender of a run cannot approve it, but someone who only entered amounts can, and nothing on the roles page says who approves.
- (d) `discipline.objection.decide` is missing from the editor's metadata, so it cannot be limited to a team.
- Separate rights: see pay · change pay · change bank account · add entry · calculate · review and send · reopen · lock · record payment · hold pay.
- Reach for each: company, legal entity, unit, team, self. A run belongs to one legal entity, so whole-run duties stop there.
- Ready roles: payroll preparer, payer, accountant (reads only), branch supervisor, attendance officer.
- Matrix page: duties as rows, roles as columns, reach in the cell, approvers taken from the approval chain; prints and exports.
- Warnings: a duty nobody holds; one person who prepares and is also the only approver; a role that sees salaries.
- Nobody enters, changes or pays anything for himself: pay entry, salary, IBAN, hold, loan payout.

Out (do NOT do here):
- Weakening today's rule that the sender never approves.
- A right for one person without a role, and roles by employee group (after T-0172). Taking a right away from one person.
- Hiding single fields of the employee file beyond pay and bank account.

## Target matrix (ours)
Reach: **C** company · **E** legal entity · **U** unit and below · **T** own team · **S** himself · — no.
"today" = already so; "new" = proposed, waits for the Owner where marked (?).

### Payroll, each duty apart
| Duty | Account owner | HR manager | HR officer | Payroll preparer (ready role) | Payer (ready role) | Accountant (ready role) | Line manager | Employee |
|------|---------------|------------|------------|-------------------------------|--------------------|-------------------------|--------------|----------|
| See amounts | C | C | C (today) | E | his payment lists | E | — | S |
| Add an addition or deduction | C | C | C (new ?) | E | — | — | — | — |
| Prepare and calculate | C | C | C (new ?) | E | — | — | — | — |
| Review and send | C | C | C (new ?) | E | — | — | — | — |
| Approve, never the sender | C | C (new ?) | — | — | — | — | — | — |
| Reopen before lock, with reason | C | C | — | — | — | — | — | — |
| Lock | C | C (today) | — | — | — | — | — | — |
| Record payment and handover | C | — (?) | C (new ?) | — | E | — | — | — |
| Hold and release | C | C | — | — | — | — | — | — |
| Confirm receipt | S | S | S | S | S | S | S | S |
| Decide a loan | C, last resort | C (today) | — | — | — | — | T, first step (today) | — |
| Record loan payout | C | C (today) | — | — | E | — | — | — |
| Change salary | C | C | — (? today yes) | — | — | — | — | — |
| Change IBAN | C | C | C (today) | — | — | — | — | asks (T-0159) |

Rules on top of the table, whatever the roles say:
1. The sender does not approve (today). New: nor does anyone who entered or changed an amount in that run.
2. Nobody does any of these for himself, except confirming receipt. New for payroll.
3. A locked month is never reopened; it is corrected (payroll slice 4).
4. An IBAN changed after approval: the payer sees it, and a second person confirms it before that person is paid.
5. **Default, the Owner decides:** the HR officer prepares, the HR manager approves, the HR officer or a payer records the
   payment. With one HR person only, the account owner approves. Until he decides, today's default stays: only the
   account owner approves.

### Other areas
| Area | HR manager | HR officer | Line manager | Employee |
|------|------------|------------|--------------|----------|
| Employee files without pay | C, change | C, change | T, view (T-0145b) | S, view; asks for changes (T-0159) |
| Attendance | C, change; past days | C, change | T, view; roster view | S; asks for correction |
| Confirm the monthly sheet (T-0149) | C | C, prepares | — | — |
| Leave | C, types and balances | C, on behalf | T, view; approves | S |
| End of service, exit | C, prepares | C, view | — | — |
| Custody | C | C | T, view | S |
| Violations | C; decides objections, never as recorder | C, records | T, view; first approval | S; answers |
| Letters | C; templates, revoke | C, on behalf | S | S |
| Requests and chains | C; designs | C, view | decides what reaches him | S |
| Reports | C | C | T, without pay | — |
| Company settings | view | view | — | — |
| Roles and users | view | — | — | — |

Account owner: everything, at company reach. Settings and roles are changed by him alone unless he gives the right away.

### Place for the finished study
The study of other approaches is still running (private repo). When it is done, claude-research updates the
private comparison and then this table, in our own words. Nothing is copied here.
(private: Datropix_HR-private/ai-workspace/plans/2026-12-15_permission-matrix.md)

### Additions from the deep read of 2026-12-25
evidence: private repo, indexed in its README.md
- **Reach "pay group" for payroll duties (P1, part B3, after T-0250 S1).** Each of these can be held for chosen pay
  groups only: view the run sheet · change amounts · hold pay · review and send · export run reports · export
  accounting entries · view a payment batch · update a payment state · pay. Until pay groups exist the legal entity
  stays the narrowest reach.
- **Reach by chosen groups and chosen legal entities (P2).** Besides company, legal entity, unit, team and self, the
  reach of a right can be a list of employee groups (T-0240) or of legal entities. This is reach, not "a role given
  to a group", which stays out.
- **View before change (P2).** A change right cannot be held without its view right: the editor switches the view
  right on with it and refuses to remove the view right alone. Order inside one area: view → change → change without
  approval → change in bulk.
- **Baseline rights (P2).** What every employee may do with no role (his own file, payslips, requests, punches) is
  one fixed list, shown in the matrix as the column "every employee" and in "who can and why", so a person with no
  role does not read as "no rights".
- **Entry from the employee file (P2).** A tab "roles and rights" on the file: his roles, and the effective summary
  from "who can and why".

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Update spec 06: matrix page, words, warnings. Compare first with the finished study in the private plan. |
| B1 | claude-db + claude-backend | Files: rights for pay and bank account. Every role that holds the old right keeps what it can do today and is listed for the Owner to review. Read-only and team roles do not get pay. Metadata fixes. |
| B2 | claude-db + claude-backend | Payroll: split rights, reach by legal entity, own-record rule, approver rule, ready roles, warnings, matrix read. |
| W1 | claude-web | Matrix page, warnings, print and Excel · the new rights in the role editor · menus and buttons follow them. |
| B3 | claude-backend → claude-web | Added 2026-12-25, after T-0250 S1: pay-group reach for the payroll duties; reach by groups and entities; the view-before-change rule; baseline column; file tab. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- B1: backend/crates/access/**, backend/crates/people/**, read-only starter role
- B2: backend/crates/access/**, backend/crates/payroll/**, backend/crates/loans/** (own-record check exists; keep), backend/crates/approvals/** (who-approves read)
- web/src/modules/roles/**, web/src/lib/permissions.tsx, buttons in web/src/modules/{people,payroll}/**, their mocks and i18n files

## How an HR person tries it (invented data only)
1. Open the matrix: find "change bank account" and read who holds it, and for which part of the company.
2. Give a supervisor the right to view files (for his team only once T-0145b is done) and sign in as him: names and jobs are there, no salary and no IBAN.
3. Give someone "add entry" only: he adds a deduction, but cannot calculate, send or see other salaries.
4. As the HR officer prepare and send a run: the approve button is not there for you.
5. As the HR manager approve it, if the Owner chose so; else as the account owner. (Recording the payment is tried in T-0150.)
6. Leave only one HR person in the company: the page warns, and the run goes to the account owner.
7. Try to change your own IBAN in the employee screens: refused, with the reason.

## States and error cases
- Last person who can approve is removed or leaves: warning before saving; the request goes to the account owner.
- A role changed while the person is signed in: the next action follows the new rights.
- A company's own role from before the split: works as before, with a "review" mark.
- Delegated approval to the person who prepared the run: refused.

## To check at the official source
- Who may see salary and bank data, and why: privacy law, counsel confirms.
- No labour-law rule is known to us that names who must approve payroll: UNVERIFIED; separate people is our safety choice.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Role × duty × reach test matrix covers every right above, including "another company" and "outside his reach".
- [ ] Without the pay right, salary and IBAN are absent from the API answer, reports and exports, not only hidden on screen (test).
- [ ] B3 (added 2026-12-25): a preparer for pay group A cannot read or change a run of pay group B of the same legal entity (API, reports and exports; test); a change right saved without its view right is refused; a user with no role shows the baseline list.
- [ ] The default roles keep every ability they have today unless the Owner decided otherwise.
- [ ] Every change of a right is audited, with before and after.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-25 claude-research (for claude-orch): part B3 and four P2 additions (pay-group reach, reach by groups / entities, view before change, baseline, file tab) from the deep read of 2026-12-25. Docs only; nothing built or run.
