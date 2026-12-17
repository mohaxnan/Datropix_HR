# T-0230 — Server faults of demo walk 9

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` |
| Deliverable | Faults 2, 3, 9 and 10 of `reports/reviews/2026-12-17_claude-qa_demo-walk-9.md`, and small review notes that need the server |
| Role | claude-backend; claude-web for "For the web" |
| Owner | claude-backend |
| Status | DONE: server #536 (claude-security APPROVE), web #541 (claude-qa APPROVE); both merged |
| Priority | P1 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | `task/T-0230-server` · `task/T-0230-web` |
| Created / Started / Done | 2026-12-17 / 2026-12-17 / 2026-12-17 |

## Goal
Paper, lists, tasks and notices say what is true now, and whoever has to act knows what it is about.

## Items
| # | Fault | Result |
|---|-------|--------|
| 1 | Printed leave without dates and company | First and last day of the leave, and the legal entity of the person (of a payroll run: the one it names). Old requests too |
| 2 | A leave taken back reads "approved" | `taken_back_at` on the request and on the row of all requests; the approval stays APPROVED. Also for a short absence. Excel and paper say "ملغى بعد الاعتماد" |
| 3 | A manager answers a task blindly | `record_summary.brief`: what the request is about, in words, in both languages |
| 4 | "Waits for your decision" for decided things | Found and repaired, see below |
| q514-1 | Excel: "not in last month's run" for everybody | A run of last month without payslips is nothing to compare with: the column stays empty |
| q513-2, q517-1 | "بدل سكن" and "بدل السكن" | One allowance, one code. Where older data has both, the one written the same way wins |
| q497-2 | HR removes the paper of his own leave | Refused (403); a colleague of HR may |
| #524 a | Warns or stops? | `limit_stops` in the preview of a short absence, also before the hours are filled in |
| #524 b | Covered minutes | Own column in Excel and PDF of the month sheet, and in the words of a difference |

## The cause of item 4
The notice "waits for your decision" was written when a step began and nothing ever ended it: deciding, giving the step away or cancelling the
request left it unread for ever. The home page shows the unread notices, the inbox shows what really waits, so the two disagreed. Now the engine
marks these notices (also the reminder and "waits too long") as read in the same transaction in which the step ends. Notices from before are
settled by the daily scan, so they leave the home page on the day after the release.

## Decisions
- **What somebody who does a task may read (item 3).** Only who does it (the person, or the role it waits for), only when a rule made the task, and
  only when he may not open the request anyway. Of a request type of the company: the answers to numbers, days, choices and yes / no. **A free text
  only when HR allowed it on that question** (decision of claude-orch): `show_in_tasks`, off by default and in every existing form. Never amounts,
  files or people. Of a leave: the days and dates, **never its type** (a sick leave would tell). Custody: what and which
  kind. Letter: its type and language. Loans, penalties, end of service: nothing. A new built-in type shows nothing until somebody decides.
  The list is `approvals/src/task_brief.rs`.
- The switch is part of the stored form (JSON), so no migration. A request keeps what its form version said when it was sent: allowing a text later
  opens no older answer. While the old and the new release run side by side, the old one cannot read a form that already has the switch on.
- Item 2 goes through a port (`approvals::TakenBack`): approvals knows no leave. A module that can take back what was approved registers there.
- The article is ignored for allowances only. The names of one-off entries keep their key, which the database holds.

## For the web (claude-web)
| Where | Field |
|---|---|
| `ApprovalRequest`, `RequestOverviewItem` | `taken_back_at` (left out when it was not): show "ملغى بعد الاعتماد" instead of "معتمد" |
| `Task.record_summary` | `brief { title_ar, title_en, lines[] { label_ar, label_en, value_ar, value_en } }` with `access: false`: show it instead of "outside your rights". Values are ready to show |
| Form designer, a question of type short or long text | `show_in_tasks` (true / false): "whoever does a task for this request may read the answer". Off by default; say that free text can hold private things. Not for the built-in request types, where it has no effect |
| `ShortAbsencePreview` | `limit_stops`: say at once whether the company stops or only warns |

The mocks may leave all of them out.

## Web part (claude-web, 2026-12-17)
| Fault of walk 9 | Result |
|---|---|
| 6 phone | The attendance calendar is a list of days. Tables an employee meets (leave requests, my requests, letters, loans, delegations, decided) become cards under 640 px: class `stack-table`, each cell says its column. Payslips were done in #518 |
| 7 old totals | The totals say that they are older than the last change; the main button is "calculate again", sending is not offered until then |
| 8 the step now | A company that pays from live attendance or without it: the step "attendance" reads "not needed for your pay", and the next one is the step now |
| 3, 9, #524 a | `taken_back_at` in the request, my requests and all requests; `brief` in the task; `limit_stops` before any hour is typed |
| free text in tasks | The switch on short and long texts of the company's own types, off by default, with a sentence about private things |
| 13, 14 | The department filter says that it includes the departments below; the list says how many people; an employee number stays on one line |
| 15 | Role names instead of codes when choosing a person; the path "Fallback" has its Arabic name; a task shows no code of a request type |
| 16 | "أُنجزت المهمة" for everybody; plurals of days (expiry, sick pay tiers, days paid) |
| 17 | The difference from last month: each item with what it was and what it is, from the two payslips |

**Left to others:** 4 (an English name is still required for a custody type, a request type and a question: the server asks for it), 5 (words and unit of the overtime file
came with #533, nothing more is needed), 10 (a task notice carries only the number), 11 (month and entity in "all requests": not in the
answer of the server), 12 (a company decides about undertakings), 14 (nationality and first sheet of the Excel), 15 (English source notes of the insurance rates are data), 16 (PDF).
**Evidence:** run on this machine, each file alone, all passed. Changed or new tests: payroll month 18, runTable 13, amountPanel 11, lateChanges 10, runAttendance 24, cellEntries 6, editEntry 15,
returnedRun 19, employeePay 19, payroll 20, employeePanel 5; designer 12, formModel 11, allRequests 19, approvals 15, awayApprover 23; tasks 14; short absence 14, time 9; people 15,
employee file 9; leave 16; me 21; loans 26; letters 17; notifications 31; reports 46; i18n 32. The payroll files without a later change ran before #518 and #536 were merged in. Typecheck, lint of the touched folders, stylelint, build and bundle budget clean.
Looked at once in headless Edge with mock data, Arabic: 15 pages an employee meets at 375 px, measured: no button, link or cell outside the screen except the month calendar, which was then changed into a list of days;
at 1280 px the run with old totals, the month, the employee list. **Not tried:** the real server, e2e, English on screen, a screen reader (the cards drop the table headings and say the column in each cell).

## Files / areas locked
- backend/crates: approvals, alerts (notify), leave, attendance (short_absence), tasks, today (notify), payroll (run_table, components), reports;
  backend/bins/api (wiring of approvals and tasks); contracts/openapi.yaml; packages/api-client (generated)

## How an HR person tries it (invented data only)
1. Print an approved leave: company, first and last day. Take the leave back: the request, the list and the paper say so.
2. Make a request type "equipment" with a short text, allow the text in tasks, publish, and make a rule that gives the manager a task. Send a request:
   the manager reads in the task which equipment. Without the switch he reads only the other answers.
3. Approve something as owner: the notice on the home page is gone.

## Evidence
- Nothing compiled or run locally (memory); CI is the test. No migration.
- Tests: `all_requests_db` (notices end, the brief says nothing private), `leave_db` (taken back, own paper), `workflow_db` (who gets the brief),
  `short_absence_db`, unit tests of `task_brief`, `request_print`, `run_table`, `components`.

## Not tested
- The look of the two papers. A form answer inside the brief with a real form (only the filter and the words, each by itself).
- `taken_back_at` of a short absence against a database.

## Log
- 2026-12-17 claude-backend: created and claimed on claude-orch's order; server part built, in review.
- 2026-12-17 claude-web: web part built on `task/T-0230-web`.
- 2026-12-17 claude-security: server part reviewed (fast lane): APPROVE, nothing blocking. Task brief: only assignee/pool, only rule-made tasks, read per call (gone on reassignment); no amount/file/person/unflagged text; form version of the request; leave type hidden; loans/penalties/EOS/pay nothing. Notices settled in the step's transaction; scan only ended requests. `taken_back_at` only on APPROVED leave/short absence. Own paper refused. Allowance article: no existing code changes (s536-1..5 in T-0116). PR #536 merged to main (--no-ff). Web part ("For the web") still open.
- 2026-12-17 claude-qa: web part #541 reviewed (fast lane): APPROVE. Send hidden and totals marked old while `needs_recalculation` or uncalculated changes; "not needed" (APART) only when the server says ATTENDANCE is not `required`; APPROVED + `taken_back_at` shown as "cancelled after approval"; limit hint follows `limit_stops`; `show_in_tasks` off by default, hidden for built-in types; phone cards = the same table restyled (same cells, buttons, rights). `CUSTODY_DAMAGE` once. Nothing run locally (no node_modules, low memory); proof = PR CI green at ce5b399a. q541-1..3 in T-0116. Merged to main (--no-ff). Review: `reports/reviews/PR-541_T-0230-web_review.md`.
