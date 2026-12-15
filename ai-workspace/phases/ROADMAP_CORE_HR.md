# Roadmap — Core HR, in build order

> Version 1.0 — 2026-12-15, claude-research for claude-orch. Parent: `PHASE4_CORE_HR.md`. Cards: `tasks/backlog/`.
> Background per card: (private: Datropix_HR-private/ai-workspace/plans/2026-12-15_roadmap-reference-map.md).

## Rules of this roadmap
1. A slice ends in something a person holds or sees: a document, a status, a file. A calculation alone is not a slice.
2. Order = effect on daily HR work first, then what other slices need.
3. One slice at a time per area. The next one starts after the Owner has tried the last one with invented data.
4. A slice is done with screen, API, print or export, Arabic names, effect in the employee's file, permission, audit, tests.
5. Legal rules come from the official source. IDs such as R-DD-01 point to `knowledge/saudi-labor-rules.md`, which still
   needs an expert's check. Anything not there is UNVERIFIED and gets no default that costs an employee money.
6. "Line" = not carded yet. It gets a card when the slice before it is accepted.

## Step 0 — Two small faults, fixed early
| Card | Ends in | Needs | The Owner checks |
|------|---------|-------|------------------|
| T-0171 | The department head named in an approval chain really gets the request | — | Set a head, send a request: it waits for him by name |
| T-0179 | Each Saudi employee's social insurance scheme is recorded, not guessed from the hire date | T-0168, T-0169 | Change one invented employee's scheme: only his open month changes |

## 1. Payroll
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0168 (in design) | Deduction from the employee's file, signed handover sheet, previous salaries | — | Print the sheet and find every month in one file |
| 1 | T-0169 (being built) | Sick days paid by tier | — | A long sick leave changes the pay as the law notes say |
| 2 | T-0150 | Paid, returned or on hold beside every name | 1 | "Who has not been paid this month, and why?" in seconds |
| 3 | T-0170 (+ payroll keys of T-0157) | The company's own names and one Excel file of entries | 2 | Enter the month's deductions from one file |
| 4 | Line | Correction document after lock: wrong, right, difference; paid now or next month. A second run in a month, with limits counted over the month (q311-2) | 3 | Correct one locked payslip; the others do not move |
| 5 | Line | Bank file that matches the bank's own layout (b121-4) · page "why did the total change", by name · close the month · accounting entry as a balanced Excel journal. Links to accounting systems come after it | 4, bank and accountant templates | The bank accepts the file and the accountant asks nothing |

Salary paid in advance for annual leave: a line after slice 4.

## 2. Attendance (feeds payroll)
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0149 (+ attendance keys of T-0157) | A confirmed monthly sheet that payroll uses | T-0150 for the last part | Confirm, calculate: payslip equals sheet |
| 2 | Line | Overtime request and short-absence request, decided before payday | 1 | An approved request removes the exception |
| 3 | Line | Punches arrive by themselves: devices first, then phone with location | 1, device model; location needs a privacy check | A punch appears without a file |
| 4 | Line | Late and absence alerts; rules by group | T-0172 | The manager hears the same morning |

## 3. Leave (feeds attendance and payroll)
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0153 | Cancel, shorten, extend, confirm return; balance follows | T-0169 | End a leave early: the days come back with a reason |
| 2 | T-0178 | Missing statutory types and the company's own type | 1 | Create a type and request it |
| 3 | Line | Opening balances from Excel, entitlement per employee or group, half days, balance statement to print | 2, T-0172 | Print one employee's balance and how it was reached |
| 4 | Line | Certificates attached to the request | T-0111 | Open the certificate from the request |

## 4. Employee file
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0151 | Many files completed from one Excel file | T-0171 | Fill the gaps of five people in one upload |
| 2 | T-0159 | The employee's own area: data, requests, pay | 1 | The employee corrects his phone himself |
| 3 | Line | Job, unit and salary changes with a date, a reason and a printed decision; history | 1 | Raise a salary from next month |
| 4 | Line | Contract renewal and end of probation, decided before the date (probation key of T-0157) | 3 | One list of who must be decided on |
| 5 | Line | The company's own fields; document files and photos | T-0111 for files | Add a field without a programmer |

## 5. Joining and leaving
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0093 part 3 + T-0096 part B (exist) | Invite a person; he signs in | T-0151 for the email | Invite yourself on a second address |
| 2 | T-0152 (uses T-0142b, T-0148 A3, T-0154 B3) | Notice to last paper: clearance, settlement paid, login closed | T-0150 | Print the leaver sheet |
| 3 | Line | The new employee fills his own data before day one; HR accepts it | 1, T-0111 for papers | Accept a new file without typing |

## 6. Custody and loans — T-0154 (exists)
B2 and B3 first (exit needs them), then W1 and W2. Ends in: hand over, receive back, print the receipt. Signed copies
wait for T-0111.

## 7. Tasks, requests, letters, notifications
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0148 A3 + W2 (exists) | Events create tasks: payroll, loans, custody, documents, joining, leaving | — | Approve a run: the payer has a task |
| 2 | T-0176 | The company's own letters | — | Write a letter and request it |
| 3 | T-0172 | Employee groups | T-0151 | A new joiner gets the right requests by himself |
| 4 | T-0173 | Notices by email without private data | T-0151, mail server | The manager gets an email and decides in the system |
| 5 | T-0143b, T-0145b (exist) | Violations gaps; a manager's reach in all modules | — | A branch manager sees his people only |
| 6 | Line | Reminder before an approval is overdue (key of T-0157); fields and attachments in own requests | T-0111 for attachments | A late approver is reminded |

**Who waits for employee groups (T-0172):** role for a group, attendance and overtime rules, leave days by group, pay
groups, announcements. Until then these stay per company or per unit.

## 8. Files — T-0111 (exists), start beside payroll slice 2
It is needed by: payment receipts (T-0150), expense receipts (T-0177), sick and other certificates, employee documents and
photos, company documents, letter stamp and signature (T-0176), loan and custody proofs (T-0154), task attachments
(T-0148), attachments in own requests, signed clearance (T-0152), later applicants' CVs. Each first slice works without it
and gains the file later.

## 9. Compliance
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0174 | Differences with the official subscriber file, by name | T-0151, T-0179, empty file layout | Upload the file and see what to fix |
| 2 | Line | The same for residence, work permit and contract files; a list of coming expiries | 1 | One page with every date at risk |

## 10. Reports
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0175 | Own columns, saved, printed; custody report | T-0168 | Last month's report again in two clicks |
| 2 | Line | Sent by itself each month | 1, T-0173 | It arrives on the first of the month |

## 11. Expenses
| # | Card | Ends in | Needs | The Owner checks |
|---|------|---------|-------|------------------|
| 1 | T-0177 | An approved claim appears in the pay run and payslip | T-0170, T-0111 for receipts | Follow one claim until "paid" |

## 12. Later — Owner scope decision
Recruitment · performance reviews · workforce planning · health insurance · travel and tickets · cash advances and
supplier invoices · announcements and surveys · customer API, single sign-on, accounting links. No cards until the Owner
decides. Recommendation: none before payroll slice 5 and the exit path are accepted.

## T-0157 is split
Payroll keys → T-0170. Attendance keys → T-0149. Probation and "expiring soon" → area 4 slice 4. Approval reminder → area 7
slice 6. Loan keys came with T-0154 B1. T-0157 closes when the last of these does.

## What can run at the same time
`backend/migrations/` and `contracts/openapi.yaml` have one holder at a time (PROTOCOL §3). Each card takes a short turn for
its table and contract, then works alone in its own crate and screens.

| Queue | Crates | Order inside the queue |
|-------|--------|------------------------|
| A Payroll | payroll | T-0168, T-0169 → T-0179 → T-0150 → T-0149 part 3 → T-0170 → T-0177 |
| B People | people | T-0171 → T-0151 → T-0172; T-0159 B1 after T-0151 |
| C Attendance | attendance | T-0149 parts 0–2 |
| D Leave | leave | T-0153 (after T-0169) → T-0178 |
| E Letters | letters | T-0176 |
| F Reports | reports | T-0168 B2 → T-0175 |
| G Tasks, custody, exit | tasks, custody, eos | T-0148 A3 → T-0154 B2, B3 → T-0142b → T-0152 |
| H Files | files | T-0111 |
| I Compliance | compliance | T-0174 |

Start now, side by side: T-0171, T-0149 (parts 0–2), T-0176, T-0111. Points where queues meet:
- T-0150 changes one file set in `reports`: before or after T-0175, not together. It also adds one rule in `tasks`:
  after T-0148 A3.
- `approvals/src/templates.rs` is touched by T-0153, T-0176 and T-0177: one at a time.
- T-0152 touches `people`, `approvals` and `identity`: nothing else runs in queue B while its part 2 does.

## Waiting for the Owner
1. Who is paid in cash today? Who prepares, approves and pays? (before T-0150)
2. Ten to fifteen names of additions and deductions (before T-0170)
3. An empty bank file template and an empty accountant's template (before payroll slice 5; ask now)
4. One payday for all, or one per category? (recommended: one)
5. Which mail server sends the notices? (before T-0173)
6. Order of area 12
