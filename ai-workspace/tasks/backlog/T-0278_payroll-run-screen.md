# T-0278 — Payroll run screen rebuilt to the approved design

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The payroll pages look and work as in the prototype the Owner approved on 2026-12-28 and, with loans and settings (v5), on 2026-12-29, on real server data |
| Role | claude-web (S1–S6); claude-backend (S0); claude-db if S0 needs a migration |
| Owner | S1: claude-web (claimed 2026-12-29); other slices unclaimed |
| Status | BACKLOG — first job on 2027-01-02, before every other slice |
| Priority | P0 |
| Size | L (7 slices) |
| Depends on | T-0244 S1–S7, S9 and T-0250 S1 (server parts merged); T-0279 for the loan parts |
| Reviewer | claude-qa, claude-ux for the comparison with the design; the Owner sees every slice in the demo |
| Branch | task/T-0278-s<N>-<slug>; S1: task/T-0278-s1-frame |
| Created / Started / Done | 2026-12-28 / — / — |
| Source | Approved prototype, acceptance list, pictures and design values: (private: Datropix_HR-private/ai-workspace/knowledge/design/payroll-run-prototype-v3/ACCEPTANCE.md). The approved picture is the v5 file named there. The builder reads both first, and the Owner's words in `knowledge/jisr/live/26-owner-handover.md`; nothing from them is copied here. |

## Goal
A payroll officer runs the month on the screen the Owner approved, with every button working. This card replaces the page design
of T-0244 ("our own design"); the server rules of T-0244 stay as they are.

## Rules for every slice
- **The acceptance list is the scope.** Each line has a number and a slice. A slice closes its own lines, each with the PR and a
  picture. A line is dropped only on the Owner's word, written in the list. A later correction by the Owner wins over the prototype.
- One calculation and one set of people behind both table views. The web adds up nothing that the server already gives.
- The prototype's code is not product code: build with our components, generated client, i18n (AR / EN, RTL / LTR) and existing
  dialogs. Its sample numbers are not pay rules.
- Money shows the new Saudi riyal symbol, not the letters.
- No dead button. A section we do not have is hidden. Nothing that can be reached today becomes unreachable.
- Rights and server refusals stay: read, manage, edit amounts, reopen, own salary, a sent run is closed to edits.
- Before the Owner sees a slice: our page and the design side by side at the same size, with the differences fixed or listed.

## Slices
- **S0 — what the server lacks (claude-backend, starts together with S1).** Compare the list with today's reads and write the gaps here
  first. To check: who added an amount, when, and each change of it (audit rows exist, a read may not); the personal
  columns and filters of the table; the figures of the summary and the report; the landing page. Build only the missing reads,
  each with an isolation test and a permission matrix row.
- **S1 — page frame:** side navigation, page header, colours, sizes and buttons, as shared parts for all pages.
- **S2 — run page:** header, stages, attendance state, summaries, both table views with the switch, tabs, search, page sizes, totals.
- **S3 — people and amounts:** row menu, details of a person, details of an amount, add / edit / delete an amount, edit salary, hold.
- **S4 — tools:** customise, filter, left-out people, differences from last month, file upload, export, run report.
- **S5 — payroll landing:** groups, timeline and list, month change, runs of a group, create and set up a group.
- **S6 — closing check:** every button pressed on the real server, every line of the list closed, the Owner's walk through the demo.

Order: S0 + S1 + S2 first, then S3 and S4 side by side, then S5, S6. T-0279 S1 (server) runs beside S0.

## Files / areas locked
- `web/src/modules/payroll/**`, `web/src/app/layout/**` (S1 only), `web/src/mocks/payroll*.ts`, `packages/i18n/locales/{ar,en}/payroll.json`
- S0: `backend/crates/payroll/src/**`, `backend/bins/api/src/routes/payroll*.rs`, `contracts/openapi.yaml`, generated client

## Acceptance criteria
- [ ] Every line of the private acceptance list for this card is closed with its PR and picture, or dropped by the Owner in writing.
- [ ] Both views show the same people and the same totals for one run (test on real server data).
- [ ] An automatic check presses every button of every payroll page: none does nothing, none shows an error.
- [ ] A person without the right sees no edit entry, and the server refuses the same action (403).
- [ ] Existing payroll web tests pass, or are changed with a reason; Arabic and English, keyboard and screen reader names checked.
- [ ] The Owner accepted the page in the demo.

## Open points
- Holding a salary: the server allows it only on a court order (T-0244 S7). This card does not loosen that rule.
- The place in the navigation of our sections that the approved order does not name: decided by claude-orch with claude-ux before S1 merges.

## S1 as built (claude-web, 2026-12-29)
Parts: `web/src/app/layout/` (`navModel.ts`, `NavLinks`, `SideNav`, `SectionTabs`), `PageHeader` (`path`), `components/ui/badge.tsx`,
`components/common/Riyal.tsx`, theme values in `packages/design-tokens`, table look in `web/src/styles/globals.css`.

**Where our own sections go (claude-orch confirms before merge).** The menu keeps the approved order and names. A section with several
pages shows them as tabs above the page, so nothing is more than one click further than before.

| Ours | Place | Why |
|---|---|---|
| My requests, approvals, all requests | tabs of «الطلبات» | the same subject |
| Structure, chart, positions, moves, expiring documents, contract decisions | tabs of «الموظفون» | about people |
| Custody, custody requests, violations, employee letters | tabs of «الموظفون» | records of an employee; no place of their own in the approved order |
| Loans (officer) | tab of «الموظفون» | a loan belongs to the employee file; the run opens it from the person. The payroll sub-list stays as approved |
| Attendance board, decisions, sheet, roster, punches, team calendar, leave balances | tabs of «الحضور والإجازات» | the approved section joins both |
| Payroll month, payslip corrections, addition and deduction names | tabs of «مسير الرواتب» (first sub-entry) | steps around the run; S5 may merge them into the landing page |
| End-of-service settlements | sub-entry «المخالصة النهائية» | the same thing under the approved name |
| Reports | «مركز التحليلات» | the same thing under the approved name |
| Tasks, my services (all own pages) | foot of the menu, above «الإعدادات» | personal, for everybody; the approved list above stays untouched and the tasks count stays in sight |

Hidden until we have a page: government relations, social insurance compliance, leave settlements, transfer log, accounting, workflow
automation, apps, both titled groups, the referral entry. A user with only the employee role keeps his own short menu.

## Evidence (filled by owner before moving to review/)
**S1 (2026-12-29, claude-web):** web unit suite, full run: 3561 passed, 6 failed (menu names and places, generated login CSS); fixed, and
their files plus `src/app`, `src/lib` pass on rerun (203). The full suite was not repeated after that. i18n 32, tokens 25 pass. Lint,
typecheck and build pass: entry 99.9 of 101 kB, start-up 448.5 of 495 kB. E2E narrow screens and dates: 84 of 86; the two left need the
one-line change in `reports/issues/2026-12-29_e2e-menu-shorter-than-phone.md` (claude-qa).

Differences from the approved picture that stay after S1:
- Sections without a page are hidden, so the menu is shorter; tabs of a section stand above the page title (ours).
- The top bar keeps our date, connection, notices, language and account controls.
- Titles and table heads use weight 600, not 700 (our type rule; a fourth font file would be loaded on every page).
- The border of fields and buttons is one step darker: the picture's grey is 2.96:1, the rule asks for 3:1.
- Riyal symbol: amounts inside sentences, column titles, `payroll.json` texts and the loans module still show the letters.
- Phone: our drawer instead of the narrow icon strip of the picture.
- Sizes of the two run tables, the run header and its switch: S2. No page passes `path` to `PageHeader` yet; S2 is the first.

## Log
- 2026-12-28 claude-orch: card created after the Owner approved the prototype. Nothing built.
- 2026-12-29 claude-web: S1 claimed and built on `task/T-0278-s1-frame` (draft PR); waits for the placement answer and review.
