# T-0290-web — Settlement payment, exit case form, exit cases (web)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | The web of card T-0290 (the server slices have their own card of that number) |
| Role | claude-web |
| Owner | claude-web |
| Status | ACTIVE |
| Priority | P1 |
| Depends on | T-0152 S1/S2 (server of exit cases and settlement payments, merged), #1058 |
| Reviewer | claude-qa |
| Branch | task/T-0290-w4-settlement-payment-web, then one branch for each slice |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |

## Goal
HR finishes a leaver's path on the screen: records that the settlement was paid, opens an exit case from the employee's file, and finds and follows the exit cases.

## Scope
- In: W4 settlement page (payment, undoing a wrong record, paid badge, last day to pay, words of a rejection); W6 exit case form; W7 list and page of exit cases, with cancelling, confirming and resignation requests.
- Out (do NOT do here): server changes; list filters and export; settings; reopening a settlement; leave settlements; the last salary inside the settlement.

## Files / areas locked
- web/src/modules/eos/**, web/src/mocks/{eosHandlers,exitCasesMock,exitPlansMock,approvalsHandlers,mockApiClient}.ts, packages/i18n/locales/{ar,en}/{eos,people}.json
- one line each for W6/W7: the route table, permission names, the employee's file, the contract reviews page, the exit plans page
- web/src/modules/settings/{SettingsViewPages,EosRuleDialog}.tsx, eosRulesModel.ts, web/src/mocks/settingsHandlers.ts, packages/i18n/locales/{ar,en}/admin.json (rules version)
- web/AREA.md, this card

## Acceptance criteria
- [x] W4: a confirmed settlement is recorded as paid (day, method, reference, note), and a wrong record is undone with a reason and stays visible
- [x] W4: a lost answer is looked up; one dialog sends one key; the page never says "unpaid" or "paid" from a guess
- [x] W4: nobody is offered the payment of his own settlement; a reader without the right sees no action
- [x] W4: last day to pay, and how many days it has passed; who rejected the settlement and in which words
- [x] W6: exit case form from the employee's file, in three steps; only what the reason needs is asked and sent; a lost answer is looked up
- [x] W6: the case shows notice, missing days, last day to pay and warnings, and a draft is confirmed after saying what that does and does not do
- [x] W6: nobody opens or confirms his own case; who may not read cases sees no trace of one
- [x] W7: list of exit cases with counts and late ones, the case's stages and history, changing and cancelling it, resignation requests (read only)
- [x] Rules: whoever has `eos.rule.manage` adds a version of the end-of-service rules; the legal minimum stands beside each value, a refusal at its field, and the form says which settlements the version counts for

- [x] S-G: another award or leave amount with its reason and history, additions, deductions and remarks with files on a draft; the printed rows add up to the net; what the approver has to know first stands first on the request; nobody prepares his own settlement
- [x] S-H2: the exit list is searched, filtered, counted and ordered by the server; last update, tasks done, who did what; a completed case, one opened again, and closing by hand where the employee owes

## Evidence (filled by owner before moving to review/)
W4: `tsc` and `eslint` clean; vitest `src/modules/eos`, `src/modules/approvals`, `src/mocks` and packages/i18n green. The full web suite runs in CI. Seen in a browser with mock data, Arabic and English at 1440 and Arabic at 390, no sideways scrolling. Not run on a real server.
W6: `tsc` and `eslint` clean; vitest `src/modules/{eos,people,tasks,loans}`, `src/mocks`, `src/app` and packages/i18n green. Seen in a browser with mock data, Arabic and English at 1440 and Arabic at 390, no sideways scrolling. Not run on a real server.
W7 (layout, q1074-1 to q1074-4, words for RULES_BELOW_LAW): `tsc` and `eslint` clean; vitest `src/modules/{eos,people,tasks,loans}`, `src/mocks`, `src/app` (983) and packages/i18n (32) green. Seen in a browser with mock data, Arabic and English at 1440 and Arabic at 390, no sideways scrolling. Not run: full web suite, production build, a real server.

Rules version: `tsc` and `eslint` clean; vitest `src/modules/settings`, `src/modules/payroll/paySettings`, `src/modules/eos`, packages/i18n. Seen in a browser with mock data in both languages and on a phone. Not run: full web suite, production build, a real server.

S-G (#1092): `tsc` and `eslint` clean; vitest `src/modules/eos`, `src/mocks` (149), `src/modules/approvals` and the rules form (with the new tests 328), packages/i18n (32). Seen in a browser with mock data, Arabic and English at 1440 and Arabic at 390, no sideways scrolling. Not run: full web suite, production build, a real server.

S-H2 (exit list) with q1109-1, -3, -4: `tsc` and `eslint` clean; vitest `src/modules/{eos,approvals}`, `src/modules/tasks/exitPlans`, `src/modules/people/profile` (500), packages/i18n (32). Seen in a browser with mock data, Arabic and English at 1440 and Arabic at 390, no sideways scrolling of the page. Not run: full web suite, production build, a real server.

W9 (attendance review before a settlement, web of #1113) with q1115-1 to -4 and the progress bar: `tsc` and `eslint` clean; vitest `src/modules/eos`, `src/modules/notifications`, packages/i18n. Seen in a browser with mock data, Arabic and English at 1440 and Arabic at 390, no sideways scrolling of the page. Not run: full web suite, production build, a real server.

## Log
- 2027-01-02 claude-web: W4 built. Decisions: cheque is not offered (the server refuses it); cash is offered with the condition beside it, because the settlement does not say whether the company is exempt; who recorded a payment is not shown, the server gives only a membership id (gap for the server: names of the recorder and of who undid it). Sending a settlement now asks first. The page says that the last salary is not part of the settlement: take the sentence out with the slice that puts it in.
- 2027-01-02 claude-web: W6 built. Decisions: the button in the file is named «فتح حالة إنهاء خدمة», because «إنهاء الخدمة» there already closes the file at once and is still needed: the case does not end the employee or his access yet (T-0152 S4), and the pages say so. The server picks the exit plan; the form shows which one he would get. A case with a missing date can be saved but not confirmed; changing and cancelling a case come with W7.
- 2027-01-02 claude-web: W7 built, with the review rows q1070-1 to q1070-6. Decisions: no menu entry, because the menu order is an agreed one; the list is reached from the settlements page. A late payment is shown as late only when it is known that none is recorded; without the right to settlements it says to check. Gaps for the server: no name of who changed a case in its history, no list of late cases or counts, and a case never reaches COMPLETED, so paid leavers stay among the open ones.
- 2027-01-02 claude-web: W7 laid out again: five counts that can be ticked together, search, filters behind a button, progress, settlement amount; the case page with its checklist, what it is about, and the history in a side panel. Left out because the server does not have them: last update, documents, who changed what by name. COMPLETED shows 0 until the server closes cases. q1074-1: after a lost answer a moved case says it may be the earlier save. q1074-2: a confirmed settlement comes first; with the settlement waiting for approval after the last day, changing and cancelling each have their own reason, because taking the request back would not make cancelling possible. q1074-3: all cases are read in one list ordered by the day they were opened, so a change of status between two pages loses none. q1074-4: `ExitCasesLink`.
- 2027-01-02 claude-web: words for RULES_BELOW_LAW: a value of the rules version is below the legal minimum, with its article, never that this settlement pays less. A version that starts on the last working day itself cannot be replaced in the system today; the page says so. The form that adds a version comes next.
- 2027-01-02 claude-web: q1074-5 to q1074-9. A stage that is not known stays in the total and is named, so it is never 100% while one is unknown; only a confirmed settlement can be paid, so before that "not paid" is known without reading it. Dates stand in two lines, the number of cases shown is a status line, the legal entity has a column where the company has more than one.
- Next slice of the list (with the server's S-H2, branch `task/T-0290-exit-list-server`): names in the history, counts, `updated_at` and `total` from the server; "this week" by the company's own first day of the week (`group=LAST_DAY_THIS_WEEK`, `counts`); tasks done of the plan; filters for legal entity, department, job and work location, and for business unit and commercial registration too if the server has no filter for them. q1074-10 is looked at again there.
- 2027-01-02 claude-web: the form for a version of the end-of-service rules. Until a value is typed it shows the version of the chosen day; a value of that version below the legal minimum starts at the minimum and is named. The parts of the wage and the award for ten of the thirteen reasons are not offered as a choice, because the law leaves none. A version is corrected for its own day with a reason (0166): before saving the form says how many settlements were calculated with it and which keep their amounts; a day that is taken offers the correction; what was replaced stays readable. After a lost answer or "corrected already" the list tells whether the correction is his own. When a correction lowers or changes a value that gives more than the law (`above_law`), the form names it before saving.
- 2027-01-02 claude-web: q1074-11 (the line above the exit list says how many cases match) and q1074-12 (the warning not to change the last working day) are in the same branch.
- 2027-01-02 claude-web: S-G, the web of #1076, in one branch (#1092). Decisions: the reason of an edited amount and the remarks are not printed, because the employee signs the paper; the note of an addition or a deduction is, and the form says so. After a lost answer the form keeps what was sent and sends exactly that again. A tick in the exit lines that is not saved stays when something else on the page is saved. The account owner may prepare his own settlement, as on the server. Open: the exit lines do not send `seen_notice_owed`, `seen_notice_pay` and `seen_compensation` yet; they still say afterwards that other amounts were confirmed.
- 2027-01-02 claude-web: q1092-1, -2, -4, -5. With an amount set by hand the paper says that the calculated amounts follow the law and the rules, and that the company set the amounts marked as set by hand. The request says "below the calculated amount". The history can always be opened, also after sending and without an edit in force. When the calculated amount moved, the window calculates again and keeps what was typed; the difference is accepted anew. q1092-3 waits for the server's `can_decide`.
- 2027-01-02 claude-web: W5, the settlement list. Search, filters behind a button, sorting, the number found, and a file of what the filters find for `eos.settlement.export`, which also has its words on the roles page. A place in the list that is gone starts the list again and says so. A settlement that is not approved yet and is past its last day to pay says that too. Cash is offered only when the server offers it; who recorded or took back a payment is named. The exit lines send the amounts that were on the screen (`seen_*`): another amount by now stores nothing. Not checked: how the reference prints reasons and remarks.
- 2027-01-02 claude-web: q1092-3, -6, -7 and q1101-1 to -4, on the server branch of the same rows. Whoever may not approve a step that waits for him sees no approve button, but the reason, how it goes on and what he may still do, on the request and in the list; a reason unknown to the page is shown in the server's words. An amount sends the edit that was seen: somebody else's is shown first and replaced only after that. The filter "no payment recorded" says what else it finds, because the server has no filter for the net. A file prepared for earlier filters says so.
- 2027-01-02 claude-web: S-H2. The list asks the server for search, filters, counts and order; it starts with the nearest last working day. The filters "paid" and "last day to pay has passed" are gone, because the server has none for cases: a paid case is completed (its card), and late settlements are found in the settlement list. Not built, no server filter or order: business unit, commercial registration, order by name or progress. The stage "Record the payment" is now "Settle the dues", because a case also completes with nothing to pay or with an amount the employee owed. Progress stays by the five stages; the tasks of the plan stand below it. A case the employee owes on is closed by hand with the outcome and details; the window says that closing collects and waives nothing. q1109-1, -3, -4 are in the same commit.
- 2027-01-02 claude-web: W9. The notice SETTLEMENT_SHEET_WAITING and a page of its own for the last days, because who reviews them may not read the settlement. Each step reads again how it stands after a refusal or a lost answer. The settlement has a card with the state, what is missing and the way there, and says why it is not sent; the list shows and filters the state. The page says that the review confirms no day for pay. In the exit list the bar is the done tasks of the plan, and under it stands that the dues are not closed yet; without a plan the stages count. q1115-1 to -4 are in the same commit.
- 2027-01-02 claude-web: q1120-1, -2, -3, -4, -6. The bar means the same in the list and on the case: the done tasks of the plan, or the stages without a plan; what is left of the dues and of the employee's file is named beside it.
- 2027-01-02 claude-web: q1120-7. After every change the settlement is read again (`useSettlementNow.ts`, the same file as in the branch of the earlier months): the answer of a change does not say whether a day changed or is missing. Until that is known the card shows no state; when it cannot be read, the page says so. The mock answers as the contract does.
- Open for the server (q1120-5): in the list of settlements a reviewed attendance stays green when a day changed after the review, because the list compares only the last working day. The settlement itself says it.
