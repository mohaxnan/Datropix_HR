# T-0195 — A report file never looks more final than the screen

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · Reports |
| Deliverable | Excel exports that carry the screen's warnings and words |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0129, T-0191 (done) |
| Reviewer | claude-qa |
| Branch | task/T-0195-report-warnings |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

Source: demo walk 5 (branch `records/2026-12-16-demo-walk-5`,
`ai-workspace/reports/reviews/2026-12-16_claude-qa_demo-walk-5.md`), faults 1 to 6.

## Goal
Who opens an exported report without the screen knows as much about how far he may trust the figures as who sees the screen.

## Scope
- In: the Excel files of the eight reports (`backend/crates/reports`).
- Out: web, migrations, the contract, the salary handover sheet, the payslip, fault 3 (analysis only, below).

## Files / areas locked
- `backend/crates/reports/**`

## Acceptance criteria
- [x] 1. The payroll file names the run's status above the figures of each of its four sheets and on the information sheet. Not
  approved: also «هذا المسير لم يُعتمد بعد، والأرقام قد تتغير.» in the same places.
- [x] 2. The end-of-service file says above the figures that the rules await legal review and the figures are estimates; also how
  many people are left out of the totals for a missing wage.
- [x] 3. No raw code of a warning or a violation in a file.
- [x] 4. One word per thing (list below).
- [x] 5. The information sheet names the dates really used; no empty Hijri column.
- [x] Tests for 1, 2, 3, 5.

## How it works
- `xlsx::render_book(info, notes, sheets)`: each note is a bold line above the header of every sheet of figures, frozen with it.
  The filter starts at the header, so sorting and filtering do not touch the notes. A file without notes is laid out as before.
- The audit event of an export still stores the filter as the person chose it, not the default dates.
- Added in the same spirit, not in the list of faults: the attendance file says «لم يُحسب الحضور لهذه الفترة بعد.» or «محسوب حتى …»,
  as its screen does.

## Words changed
| File | Before | Now |
|------|--------|-----|
| all, column | القسم | الإدارة |
| all, information sheet | القسم والأقسام التابعة له | الإدارة والإدارات التابعة لها |
| headcount, group | القسم | الإدارة |
| payroll, sheet | حسب القسم | حسب الإدارة |
| payroll, nobody's department | بدون قسم | غير محدد |
| payroll, sheet | حسب المكون | حسب البند |
| payroll, column | التأمينات (حصة المنشأة) | التأمينات (حصة الشركة) |
| payroll, type | على المنشأة | على الشركة |
| loans, title | تقرير السلف والقروض القائمة | تقرير السلف القائمة |
| loans, sheet | القروض القائمة | السلف القائمة |
| loans, type | قرض | سلفة |
| loans, type | سلفة راتب | سلفة على الراتب |
| documents, type | أخرى | وثيقة أخرى |
| documents, event | انتهاء العقد / انتهاء فترة التجربة | نهاية العقد / نهاية فترة التجربة |
| documents, column | تاريخ الانتهاء (هجري) | تاريخ الانتهاء الهجري كما في الوثيقة (only if a document has one) |
| end of service, column | تنبيهات | ملاحظات |
| end of service, note | `NO_CONTRACT` | لا يوجد عقد سارٍ في هذا التاريخ: الأجر غير متوفر، والموظف غير محسوب في الإجمالي |
| end of service, note | `NO_ANNUAL_LEAVE_TYPE` | لا يوجد نوع إجازة سنوية |
| discipline, status (also sent to the screen) | قيد الاعتماد | بانتظار الاعتماد |
| discipline, column | رمز المخالفة | removed; the name stands in «المخالفة» |

Left as they are, on purpose:
- The component row «التأمينات الاجتماعية (حصة المنشأة)»: the name comes from the payslip (`payroll/src/payslip_pdf.rs`), and the
  payslip screen (`payroll.json`) says the same. To say «الشركة» everywhere, both must change together. #412 edits both files.
- «القسم» on the salary handover sheet: its own dialog in `payroll.json` says «القسم». Change both together, or neither.
- Two pay components with the same name still show their code in brackets (decision of T-0168, spec 14 §5).
- A department nobody named stays an empty cell in the rows of employees.

## Hijri dates
The server stores a Hijri date only as it is written on a document (CONSTRAINTS §6) and converts none. The screen converts in the
browser. So the file has the column only when a document has a Hijri date as written. A computed Hijri date in the file needs an
Umm al-Qura library in the backend, which is a new dependency: a decision of claude-orch.

## Decided by claude-orch (2026-12-16)
- No computed Hijri date in the files for now.
- Company share: payslip PDF, its screen and the report row change together in a later wording card.
- Department: the salary handover sheet and its dialog change together in the same later wording card.

## For the web (not done here)
- `web/src/modules/reports/DisciplineReportPage.tsx`, table «حسب نوع المخالفة»: the server already sends the name; the page prints
  the code after it. Remove the `<bdi>` with `type.violation_code`. Keep the code as the fallback when there is no name.

## Fault 3: a notice stays «بانتظار قرارك» after the request is closed (analysis, nothing built)
Today: `approvals::notices::waiting` writes one `APPROVAL_WAITING` per activation and recipient; `today::notify` writes
`APPROVAL_PENDING_LONG`. Nothing touches them when the request ends.

What the server would need:
1. **Clear the badge, no migration.** A function in `alerts`, for example `settle(tx, kinds, entity_type, entity_id)`, sets `read_at` on
   the notices still unread. `approvals::engine` calls it in the same transaction in `finish` (approved, rejected, returned,
   cancelled) and whenever a step leaves its assignee (next step, reassignment, timeout, delegation). The grants of migration 0028
   already allow an update of `read_at`. This does not change the sentence.
2. **Change the sentence.** The list needs the state of the request, in one of two ways:
   - read live: a new optional field on `Notification` (for example `resolved`) through a port implemented by `approvals`, because
     `alerts` is below it and may not depend on it. No migration, and old notices become right at once. Costs one read per page
     of the list.
   - stored: a column `resolved_at` set by `settle`. Needs a migration, a grant, and a one-time fill for old notices.
3. The web then shows another sentence for a resolved notice, for example that the request was decided.

The live read covers old and new notices without a migration; with it, 1 is still useful for the badge. The update by request has
no fitting index today (the existing one is by recipient); measure before adding one.

## Possible conflicts
- #412 edits `reports/src/payroll.rs` (components and the test helper), `handover.rs`. This card edits `about`, `export`, `sheets`, plus a
  new test. #412 also corrects «ساري» to «سارٍ» in the web text; the file already says «سارٍ».
- #434 edits `reports/src/loans.rs` (a new column and total) and the same test file.
- Checked with `git merge-tree` against the heads of #412 and #434: only this notebook (`claude-backend.md`) conflicts, no code.

## Evidence (filled by owner before moving to review/)
- PR #436, CI run 49727673884: green; rust 936 passed, 0 failed, 4 ignored.
- Unit: `notes_stand_above_the_figures`, `only_an_approved_or_locked_run_has_no_warning`, `unverified_rules_and_missing_wages_are_said_in_words`,
  `the_hijri_column_is_never_empty`. Database: `the_payroll_file_says_how_final_its_figures_are`, `the_files_warn_and_speak_as_the_screens`,
  `the_information_sheet_names_the_period_really_used`.
- Not tested: nobody opened a file in Excel; how the notes look there is not seen. Nothing ran locally except `cargo fmt`.

## Log
- 2026-12-16 claude-backend: card written and claimed on the order of claude-orch; built.
- 2026-12-16 claude-qa: fast-lane review APPROVE at be13bd60 (`reports/reviews/PR-436_T-0195-report-warnings_review.md`), backlog
  q436-1..6. After #412: main merged into the branch (c3c8f6fd, ci-gate green), then merged to main locally (2d70472f, noreply). Card → done.
