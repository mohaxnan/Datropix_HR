# Roadmap — Core HR, in build order

> Version 1.2 — 2026-12-16 (new order after the Owner's try; cards T-0201 to T-0215), claude-research for claude-orch. Parent: `PHASE4_CORE_HR.md`. Cards: `tasks/backlog/`.
> Background per card: (private: Datropix_HR-private/ai-workspace/plans/2026-12-15_roadmap-reference-map.md).

## Rules of this roadmap
1. A slice ends in something a person holds or sees: a document, a status, a file. A calculation alone is not a slice.
2. Order = effect on daily HR work first, then what other slices need.
3. One slice at a time per area. The next one starts after the Owner has tried the last one with invented data.
4. A slice is done with screen, API, print or export, Arabic names, effect in the employee's file, permission, audit, tests.
5. Legal rules come from the official source. IDs such as R-DD-01 point to `knowledge/saudi-labor-rules.md`, which still
   needs an expert's check. Anything not there is UNVERIFIED and gets no default that costs an employee money.
6. "Line" = no card yet. It always carries its row IDs, and is read again at each phase start (see the order below).
7. Done = a first-time user finds the function on the screen without help (QUALITY A.9). A server part alone is never "done".

## Owner answers 2026-12-15
| Subject | What he said (meaning) | What changed |
|---------|------------------------|--------------|
| Payday | Not one day for everyone. Someone may be forgotten: his pay is then carried over to him. Or everyone receives through confirmed handover steps | T-0150: several paydays in a month, a "still due" list, pay alone or carry over, three handover steps |
| Additions and deductions | He writes the name freely, adds a note, attaches a file | New small card T-0180 (free name) right after T-0168. T-0111 moves up: its first user is this file. T-0170 no longer waits for a list from him |
| Who prepares, approves, pays | HR. Our permission matrix is not good enough | New card T-0181. The default for approval is still his to decide, see the end |

## Order since 2026-12-16 (claude-orch, after the Owner's try of the demo)
**Payroll → tasks and requests → employee file → settings → the rest by daily use → permissions last.**
- Permissions last: T-0150, T-0149 part 3 and T-0200 slice 4 use today's payroll right and no longer wait for T-0181.
  The sender of a run still never approves it.
- **One exception:** T-0181 B1 (salary and bank account apart from the employee file) is done before any real data enters.
- Every card names the row IDs it closes. The rows stand in (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md).
- A line without a card has its row IDs here. At each phase start it gets a card, or "not now" with a date and who decided.
- The numbers in brackets, "(area 4)", are the old area numbers. Older cards still use them.

## Step 0 — Small faults, fixed early
| Card | Ends in | State |
|------|---------|-------|
| T-0171 | The department head named in an approval chain really gets the request | done |
| T-0179 | Each Saudi employee's social insurance scheme is recorded, not guessed from the hire date | backlog; takes a turn in the payroll queue after the started cards |

## Payroll (area 1)
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0168, T-0169, T-0180 (on main) | Deduction from the employee's file, signed handover sheet, previous salaries, sick days by tier, any name for an amount | — | Type a new name: it is on the payslip |
| 2 | T-0197, T-0198, T-0198d, T-0111 F3 (started) | The salary table is the place of work: add, deduct, overtime, work days, the same amount for many, edit, a paper, payslips of a selection | — | Do a whole month without leaving the table |
| 3 | T-0201 | Own columns, filters, download of what is shown, the parts of an amount, instalment postponed on the row | 2 | Press an amount and see what it is made of |
| 4 | T-0170 (started; + payroll keys of T-0157) | The company's names in order, one Excel file of entries, deductions that repeat | T-0180 | Enter the month's deductions from one file |
| 5 | T-0202 | Data faults by name before the month starts, and the next step of the month | 3 | Fix a missing IBAN before any calculation |
| 6 | T-0150 | Several paydays; due, handed over, received, returned, on hold or carried over beside every name | 5 for the check | Leave one person out: he stays "still due" until paid |
| 7 | T-0149 part 3 | Payroll uses the confirmed month and the accepted overtime | T-0149 part 2b, 6 (same crate) | Confirm, calculate: payslip equals sheet |
| 8 | T-0203 | Correction paper, second run, one payment outside the run, month closed | 6 | Correct one locked payslip; the others do not move |
| 9 | T-0204 | Why the total changed, the bank's own layout, a balanced accounting entry | 6, two empty templates | The bank accepts the file and the accountant asks nothing |
| 10 | T-0205 | Leave salary in advance, payslips from a date, list of raises | 8, T-0153, T-0173 | Pay a leave before it starts; the month does not pay it again |
| 11 | T-0177 (area 11) | An approved expense claim appears in the run and the payslip | 4, T-0111 for receipts | Follow one claim until "paid" |

Lines, no card: items by percentage or formula (P12) · pay groups (P31) and cost of lateness by group (P43, S11), after
T-0172 · accounts abroad (P48). Owner's decision: paying from inside the system (P30). A separate calculation for each
payday: only if the Owner needs it.

## Tasks, requests, letters, notifications (area 7)
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0199 slice 1 **with its screen** (started) | Approved request → tasks → a result → the next task for the right person | — | Set the rule himself, on the screen |
| 2 | T-0206 | All requests of the company: find, remind, decide for an absent approver, print (takes the approval reminder of T-0157) | — | Find somebody's request in ten seconds |
| 3 | T-0207 | Short absence and overtime as requests that reach the salary | T-0149 part 2b | An approved absence is not deducted |
| 4 | T-0208 | Papers on own requests, leave, loans and job changes | T-0111 F3 | Photograph a paper inside the request |
| 5 | T-0199 slices 2 to 5 (with them T-0148 A3) | More events, proof by record, refuse a task, try a rule | 1, tried | Add an employee: his joining tasks open |
| 6 | T-0209 | Employee facts in conditions, yearly dates, more actions. Its slice 1 (task figures, page of task templates from T-0148 W2) may come earlier | 1 | Read the late tasks of the month |
| 7 | T-0176 | The company's own letters | — | Write a letter and request it |
| 8 | T-0172 | Employee groups | T-0151 | A new joiner gets the right requests by himself |
| 9 | T-0173 | Notices by email without private data | T-0151, mail server | The manager gets an email and decides in the system |
| 10 | T-0143b | Violations gaps | — | The fines register opens |

Lines, no card: exit and re-entry visa request (R28) · a request that closes by itself after weeks (R31) · limits on
punch corrections: how many, how old, which reasons (A14, R22).

**Who waits for employee groups (T-0172):** role for a group, attendance and overtime rules, leave days by group, pay
groups, announcements. Until then these stay per company or per unit.

## Employee file (area 4)
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0200 slice 1 (started), then 2 | Contact, address, family, degrees, location, dated job changes; then photo, scans, and leave, attendance, loans and requests inside the file | T-0111 F3 for 2 | Move a person from the first of next month |
| 2 | T-0210 | A first page that says what is missing and what waits; a list with own columns and download | 1 | Download exactly the people he filtered |
| 3 | T-0211 | Contract end and probation end decided before the date (probation key of T-0157) | 1 | One list of who must be decided on |
| 4 | T-0151 | Many files completed from one Excel file; completeness. To add there: change many on screen (E4) | T-0171 | Fill the gaps of five people in one upload |
| 5 | T-0200 slices 3, 4, 5 | Own fields, grade, cost centre; salary change with a printed decision; cost to the company | today's payroll right | Raise a salary from next month |
| 6 | T-0159 | The employee's own area: data, requests, pay | 4 | The employee corrects his phone himself |
| 7 | T-0174, then T-0212 (area 9) | Differences with the official files: subscribers, then residence, permits, contracts | 4, T-0179, empty layouts | Upload the file and see what to fix |

Lines, no card: move many people at once (E17) · who changed a field and its old value, for all fields (E30) · take a
person back (E37) · look up a colleague (E36) · move to another legal entity with date and reason (E18) · marital status,
only with a stated purpose (E10).

## Settings
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0213 | Insurance rates, and if wanted end-of-service rules, changed on screen | — | Add a rate from next month |
| 2 | T-0093 part 3 + T-0096 part B (area 5) | A list of users; invite a person, he signs in; stop a login | T-0200 slice 1 for the email | Invite yourself on a second address |
| 3 | T-0214 | Company papers with end dates; the logo on every paper | T-0111 F3 | His logo on a payslip |
| 4 | T-0178, T-0154 B2, T-0192 | Leave types, custody types, a name for users without a file | T-0153 | Create a leave type and request it |

Lines, no card: holidays by branch or group (S14) · regions and business lines (S6) · download of the audit log (S28).

## The rest, by daily use

### Leave (area 3)
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0153 | Cancel, shorten, extend, confirm return; balance follows | T-0169 | End a leave early: the days come back with a reason |
| 2 | T-0178 | Missing statutory types and the company's own type | 1 | Create a type and request it |
| 3 | Line | Opening balances from Excel (L10), days per employee or group (L11), half days (L6), balance statement to print (L14), too many off at once (L15), cost of unused days (L17), choice of the leave year (L13), number of the medical paper (L8) | 2, T-0172 | Print one employee's balance and how it was reached |

### Attendance (area 2)
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0149 parts 2b, 4b (+ attendance keys of T-0157) | A month confirmed on screen | — | Confirm, then try to change a day |
| 2 | Line | Punches arrive by themselves from devices (A9); late and absence notices the same morning (A21); today's board for more than 200 people (A1) | 1, device model | The manager hears the same morning |
| 3 | Line | Shift table from Excel (A4), pattern for a group (A6), flexible hours (A5), shift by place (A7), undo one import (A12), all punches as a file (A23) | T-0172 for groups | Upload next month's shifts |
| 4 | Line | Punch by phone with location (A10); overtime as leave days (A19) | privacy check, law check | A punch from the phone |

### Joining and leaving (area 5)
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0152 (uses T-0142b, T-0199 slice 2, T-0154 B3) | Notice to last paper: clearance, settlement paid, login closed. To add there: a resignation sent by the employee (R27, J13) | T-0150 | Print the leaver sheet |
| 2 | Line | A settlement line added or changed by hand with a reason (J8); the new employee fills his own data before day one (J2) | 1, T-0111 for papers | Accept a new file without typing |

### Custody and loans — T-0154 (area 6)
B2 and B3 first (exit needs them), then W2. Ends in: hand over, receive back, print the receipt. Signed loan papers:
T-0208. T-0196: correct a recorded payout. Lines, no card: own loan kinds (C4), items from Excel (C10).

### Reports (area 10)
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0195 (started) | The file says the same as the screen: warnings, words, period | — | Compare one file with its screen |
| 2 | T-0175 | Own columns, saved, printed; custody report | T-0168 | Last month's report again in two clicks |
| 3 | T-0215 | The year in charts, report of requests, sent each month | 2, T-0206, T-0173 | It arrives on the first of the month |

Line, no card: one report over several areas, built by the user (X4).

## Files — T-0111 (area 8)
F0 to F2 are on main; F3 is the file beside a payroll amount. Next users: own requests, leave, loans, job changes
(T-0208), employee documents and photos (T-0200 slice 2), company papers and logo (T-0214), payment receipts (T-0150),
expense receipts (T-0177), letter stamp and signature (T-0176), custody proofs (T-0154), task results (T-0199 slice 5),
signed clearance (T-0152). Each first slice works without it and gains the file later.

## Permissions, last (area 8b)
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 0 | **T-0181 B1, before any real data** | Salary and bank account are separate rights; files can be shown without them | T-0171 | A supervisor opens his team's file: no salary |
| 1 | T-0181 B2 + W1 | Each payroll duty apart, and one page that shows who may do what | B1, T-0179, Owner's decision | Read off who approves and who pays |
| 2 | T-0145b | A manager's reach in all modules | T-0181 B1 | A branch manager sees his people only |
| 3 | Line | A right for one person until a date (Z7); roles by group (Z8) | T-0172 | The right ends by itself |

## Later — Owner scope decision (area 12)
Recruitment and hiring requests (R30) · performance reviews · workforce planning · health insurance · travel and tickets
(R29) · cash advances and supplier invoices · announcements and surveys (S24) · customer API, single sign-on, accounting
links (S30). No cards until the Owner decides. Recommendation: none before payroll row 9 and the exit path are accepted.

## T-0157 is split
Payroll keys → T-0170. Attendance keys → T-0149. Probation and "expiring soon" → T-0211. Approval reminder → T-0206.
Loan keys came with T-0154 B1. T-0157 closes when the last of these does.

## What can run at the same time
`backend/migrations/` and `contracts/openapi.yaml` have one holder at a time (PROTOCOL §3). Each card takes a short turn for
its table and contract, then works alone in its own crate and screens.

| Queue | Crates | Order inside the queue |
|-------|--------|------------------------|
| A Payroll | payroll | started cards (T-0111 F3, T-0197, T-0198, T-0198d, T-0170) → T-0179 → T-0201 → T-0202 → T-0150 → T-0149 part 3 → T-0203 → T-0204 → T-0205 → T-0177 |
| B People | people | T-0200 slice 1 → 2 → T-0210 → T-0211 → T-0151 → T-0200 slices 3, 4, 5 → T-0172; T-0159 B1 after T-0151. T-0181 B1 takes a turn before real data |
| C Attendance | attendance | T-0149 part 2b → T-0207 |
| D Leave | leave | T-0153 → T-0178 |
| E Requests and letters | approvals, letters | T-0206 → T-0208 → T-0176 |
| F Reports | reports | T-0195 → T-0175 → T-0215 |
| G Tasks, custody, exit | tasks, custody, eos | T-0199 slice 1 → T-0209 slice 1 → T-0199 slices 2 to 5 → T-0209 · T-0154 B2, B3 → T-0142b → T-0152 |
| H Settings | settings (web), tenancy | T-0213 → T-0214 |
| I Official files | compliance | T-0174 → T-0212 |

Points where queues meet:
- T-0150 changes one file set in `reports`: before or after T-0175, not together. It also adds one rule in `tasks`.
- `access` is held by T-0181; T-0145b and T-0172 never run beside it.
- `approvals/src/templates.rs` is touched by T-0153, T-0176, T-0177 and T-0207: one at a time.
- T-0208 touches `approvals`, `leave`, `loans` and `people`, one slice at a time: it asks the holder of each first.
- T-0209 slice 2 changes conditions in `approvals` and `tasks`: not beside T-0206 or a T-0199 slice.
- T-0152 touches `people`, `approvals` and `identity`: nothing else runs in queue B while its part 2 does.

## Waiting for the Owner
1. **Several paydays, one calculation?** Recommended: yes, the month is calculated and approved once, then paid on several
   dates. The earliest payday must then come after the approval. (before T-0150)
2. **Who may be paid in cash?** Recommended: bank for everyone, cash only as an exception with a reason, until the rule is
   checked at the official source. (before T-0150)
3. **An empty bank file template and an empty accountant's template.** (before T-0204; ask now)
4. **The model of the punch device.** (before the attendance line A9; ask now)
5. Empty layouts of the official files: subscribers, residence, work permits. (before T-0174 and T-0212)
6. Which mail server sends the notices? Recommended: the company's own. (before T-0173)
7. May a company change its end-of-service rules on screen? Recommended: no, they follow the law. (before T-0213 slice 2)
8. **May an HR officer change a salary?** Today yes. Recommended: no; he may change the IBAN, and a second person confirms
   it before payment. (before T-0181 B1, so before real data)
9. **Who approves payroll?** Today only the account owner, and never the sender. Recommended: the HR officer prepares and
   the HR manager approves, two different people. With only one HR person, the account owner approves. (before T-0181 B2)
10. Order of the area "Later". Recommended: nothing before payroll row 9 and the exit path are accepted.
