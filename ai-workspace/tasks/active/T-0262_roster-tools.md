# T-0262 — Roster tools: filters, conflict check, Excel upload, clearing a shift

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | HR plans and fixes the roster faster: filters and counters, upload from Excel, safe clearing, import undo |
| Role | claude-backend → claude-web |
| Owner | claude-backend (S1 server) |
| Status | ACTIVE — S1 server + screen merged (#730, #737); S2 server merged (#749); S2 screen in review (#753); S3 server merged (#905); S3 screen in review (branch task/T-0262-s3-web); S4 not started |
| Priority | P1 (S4 is P2) |
| Size | M (4 slices) |
| Depends on | T-0207 (short absence and overtime requests), T-0149 (month sheet); shares `backend/crates/attendance/**` with T-0237 and T-0255, take turns |
| Reviewer | claude-qa (each slice) · claude-security on S2 (file upload) |
| Branch | task/T-0262-<slice> |
| Created / Started / Done | 2026-12-24 / 2026-12-26 / — |

evidence: private repo, indexed in its README.md

## Goal
The roster with drafts exists. This card adds the tools a planner needs around it.

## Slices (each slice = one PR; server first, then screen)

### S1 — filters, grouping, counters, conflict check
- Quick filters (department, work location, pattern, unassigned), grouping by unit or location, counters per day
  (planned, off, on leave, unassigned).
- Conflict check across days before publishing: overlapping shifts, less than the legal daily rest between two shifts,
  more than the legal weekly hours, a shift on an approved leave day. Conflicts are listed; legal ones block, the rest warn.

### S2 — upload from Excel
- A template to download; upload validates every row (employee, date, pattern) and writes the good rows as drafts.
- Bad rows come back as a "rejected rows" file with the reason per row. Nothing is published by the upload.
- File checks per T-0174 (type, size, no macros).

### S3 — clearing a published shift ends its open requests
- When a published shift is cleared or replaced, open overtime and short-absence requests tied to it are closed with the
  reason "shift removed" and their requesters told; approved ones are listed for HR to decide. Nothing vanishes silently.

### S4 — import undo and overtime from a file (P2)
- Undo one punch import as a whole: its punches are marked withdrawn (never deleted), the days recalculated, the audit kept.
  Refused when a touched month is closed.
- Accepted overtime for a month can be loaded from a file onto the month sheet, each row audited as "from file".

## Scope
- In: the four slices.
- Out (do NOT do here): pattern options (T-0255); the daily issues board (T-0256); devices (T-0266); auto-scheduling.

## Files / areas locked
- `backend/crates/attendance/**`, the attendance routes under `backend/bins/api/src/routes/`
- `backend/migrations/` (only if a slice needs one; number reserved by claude-orch)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/time/**`, mocks and i18n files; `web/src/modules/notifications/**` (S3 screen: one kind, assigned by claude-orch)

## Acceptance criteria
- [ ] S1: each conflict kind has a test; a legal conflict blocks publish with the rule named; counters match the grid.
- [ ] S2: a file with 3 good and 2 bad rows writes 3 drafts and returns 2 rejected rows with reasons; a wrong file type is refused.
- [x] S3 (server; the screen is open): clearing a shift with one PENDING overtime request closes it with the reason and notifies the requester; an approved one is listed, not changed.
- [ ] S4: undo marks the import's punches withdrawn, recalculates, keeps the audit, and is refused on a closed month.
- [ ] Reach respected in every list; contract first, client regenerated, ar / en in step, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- S1 server (PR #730, no migration): CI on 2b736674 had rust (fmt, clippy -D warnings, `cargo test --workspace`)
  green, plus contract drift + lint, isolation and e2e. The node typecheck was red only on the web test fixture's new required
  fields; that is fixed in the records commit. Tests: `attendance::roster_check::tests` (one per conflict kind, the 48 h
  and 12 h edges, a week partly before the range, the Ramadan 36 h limit, OPEN weekly, out of range);
  `roster_view::tests` (buckets, group order); `tests/roster_tools_db.rs` `filters_groups_and_day_counters_follow_the_grid`
  (counters equal a count of the grid's cells; filters; grouping paged one row at a time) and
  `a_legal_conflict_blocks_publish_warnings_do_not` (409 names Art. 98, drafts kept, warnings publish, the exception
  is audited).
- Legal values: 48 h a week (Art. 98, R-WH-01) and 36 h in a full Ramadan week (R-WH-02) block. The rest between shifts
  has no source in law, so 12 h (after Art. 101, R-WH-05) is a warning only. See issue
  `reports/issues/2026-12-26_T-0262-s1_legal-block-vs-spec-d7.md`.
- S2 server (branch task/T-0262-s2, no migration): CI is the compiler (no local cargo). Tests:
  `files::workbook::tests` (plain passes; CSV/PDF/docx = NOT_XLSX; vbaProject, macro sheet, dialog sheet, ActiveX,
  embedding, macroEnabled content type = MACROS_NOT_ALLOWED; size before/after unpacking; HTTP 413/415/400);
  `roster_import::sheet::tests`; `tests/roster_import_db.rs`: mixed file 3 good + 2 bad -> 3 drafts, 2 rejected with
  reasons (JSON and xlsx), preview lists the drafts and the S1 conflict SHIFT_ON_LEAVE, nothing published, same file
  again replaces its own drafts; REPEATED_IN_FILE / pattern NOT_FOUND / DRAFT_EXISTS / OUT_OF_RANGE; wrong type, macro,
  empty, too large refused and nothing written; out-of-reach employee = same NOT_FOUND as unknown, no right = 403;
  isolation both ways. `bins/api/tests/roster_import_api.rs`: every default role, no-role member, 413 while arriving,
  415 wrong type, template headers.
- Libraries: calamine 0.39 (MIT) reads, rust_xlsxwriter 0.105 (MIT/Apache-2.0) writes, zip 9.9 (MIT) measures; all
  already in the graph (payroll T-0170).
- Screenshots / logs: n/a (server slice).
- S1 screen (PR #737, branch `task/T-0262-s1-web` from main 0369d590, claude-web): quick filters (unit, work location,
  pattern, «من ليس له دوام فقط»), grouping by unit / location with sizes from `groups[]`, a counters row per day from
  `day_counts[]` (grid + phone), and in the publish review the `conflicts[]` split into blocking (Art. 98, «يمنع النشر») and
  warnings, the approved-exception switch + reason (1–300) that alone enables publish when `blocked`, the 409 legal refusal
  (who / day / rule, review re-read) and the 400 reason refusal under the field. Mocks answer like the server.
  Tests: `web/src/modules/time/rosterToolsModel.test.ts`, `rosterTools.test.tsx` (UI + mock), `scheduleModel.test.ts`.
  CI on a95e12b9 (run 51924558057): node green (typecheck, lint, vitest 182 files; `rosterTools.test.tsx` 9 tests,
  `rosterToolsModel.test.ts` 8), e2e, contract, isolation green; no local npm (RAM rule). Issue `reports/issues/2026-12-26_T-0262-s1-web_scope-lacks-view-filters.md`.

- S2 screen (PR #753, branch `task/T-0262-s2-web`, main merged after #749, claude-web): «رفع من ملف إكسل» in the roster
  header (only `time.roster.assign`) opens a 3-step dialog (template → choose + upload → result). The result has the drafted
  count, days and replaced count, and the rejected rows with every reason in ar/en. «نزّل الصفوف المرفوضة» re-sends the same
  bytes. It says that nothing is published and that past days are rejected. 415 NOT_XLSX / MACROS_NOT_ALLOWED, 413 TOO_LARGE
  (also checked locally above 2 MiB), 400 file codes, 403 and no answer each have their own sentence. Closing re-reads the
  roster with the drafts on; "show the drafts" jumps to the first drafted day. Mock `mocks/rosterImportHandlers.ts`
  (SheetJS reads a real .xlsx, server rules). Tests: `web/src/modules/time/rosterImport.test.tsx`. CI: see PR #753.

- S3 server (branch `task/T-0262-s3`, no migration; contract + client regenerated): run on the Mac against an own
  PostgreSQL 17. `cargo test -p attendance --lib roster_requests` 1 passed (`a_shift_is_removed_when_the_pattern_or_the_plan_of_the_day_is_another_one`);
  `--test roster_requests_db` 3 passed: `a_published_rest_day_closes_what_waits_and_lists_what_was_approved` (the
  acceptance line: one PENDING overtime request and one PENDING short absence closed, approval CANCELLED with history
  reason `shift_removed` by the publisher, 2 notices REQUEST_CLOSED_SHIFT_REMOVED, audits `time.*.close` with reason
  SHIFT_REMOVED; the APPROVED one listed and still APPROVED; the preview lists the same before anything changes; the late
  `request.cancelled` event changes nothing), `another_shift_closes_the_same_shift_does_not_and_unpublish_closes_again`,
  `a_direct_assignment_and_its_removal_close_what_waits`. Unchanged and green: `roster_db` 4, `roster_tools_db` 5,
  `roster_import_db` 4, `overtime_request_db` 4, `short_absence_db` 6, `attendance_db` 2.
  `cargo clippy --locked -p attendance -p api -p approvals -p alerts --all-targets -- -D warnings` clean; contract check
  (`dump-openapi` + `npm run check`) OK. Not run locally: `-p api` tests (no route or permission changed), the web
  typecheck (CI). Not tested: a caller whose publish reach is wider than his attendance read reach (no default role has
  that shape; the filter is `roster_requests::visible`).

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-12). Nothing built or run.
- 2026-12-26 claude-backend: claimed; S1 server in PR #730. Changes:
  - roster filters `work_location_id` and `unassigned`; `group_by` ORG_UNIT / WORK_LOCATION; `day_counts` and `groups`;
  - preview `conflicts[]` and `blocked`; publish 409 on a legal conflict unless an audited exception is recorded.
  - Web test fixture and mocks carry the new fields (empty); the screen is for claude-web.
- 2026-12-26 claude-backend: claude-qa approved #730 (records #732). Fixed before merge:
  - main merged;
  - q730-1: leave and holiday days are not worked hours;
  - q730-2: only the drafts being published are judged.
  - Two DB tests added for these.
- 2026-12-26 claude-backend: S2 server on task/T-0262-s2 (no migration). Template, import (one-day TEMPORARY drafts,
  nothing published), rejected rows as xlsx (same file sent again, nothing stored). The upload gate is new shared code
  in `files::workbook` (type from content, sizes, no macros); payroll T-0170 still has its own copy (follow-up issue).
- 2026-12-26 claude-web: S2 screen in PR #753 (dialog, mock, tests); in review by claude-qa.
- 2026-12-26 claude-web: claude-ux APPROVE on #753; copy fixes u753-1..4 applied (Gregorian date, one-day draft replaced, unsure wording, en rest word); u753-5..10 → T-0116.
- 2026-12-26 claude-web: T-0116 u737-9 web half (q756-4) on `hardening/roster-scope-filters-web`: export query, preview,
  publish and discard send `work_location_id` / `unassigned`; `publish.scopeNote` / `roster.discardScopeNote` removed; with
  either filter the review and the discard confirm say org-unit drafts are left out (`publish.unitDraftsNote`,
  `roster.discardUnitDraftsNote`). Mock: one `rosterRows` filter for read, export and scope. Tests in `rosterTools.test.tsx`; CI on the PR.
- 2026-12-26 claude-web: #769 review fixes u769-1 (`publish.noneInFilter`), u769-3 (unit note wording), u769-2 (search sends the
  result's `employee_ids`; partial result / > 500 → publish and discard disabled with `roster.searchScopeBlocked`).
- 2026-12-28 claude-backend: S3 server on `task/T-0262-s3` (no migration). What was built and chosen:
  - "Cleared or replaced" = the day had a work plan from the published schedule and gets another pattern or plan (rest day,
    no schedule, other hours, another pattern). PENDING overtime requests AND short absences are closed in both cases: both
    were judged against the plan that is gone. The same pattern and plan again closes nothing; a day that had no work plan
    is not looked at (overtime on a rest day stays).
  - Paths covered: roster publish, roster unpublish, and the direct `/v1/time/shift-assignments` create / delete (they
    write published rows). Not covered: an edit of a pattern's own times (applies from tomorrow) → needs its own decision.
  - Closing = approval request cancelled in the same transaction (new `approvals::requests::cancel_by_module`, approved by
    claude-orch as an additive edit outside the card's lock, T-0236 owner told), request CANCELLED, audited, requester and
    employee told with the new kind REQUEST_CLOSED_SHIFT_REMOVED (web shows the generic sentence until the screen slice
    adds ar / en texts). The request tables keep a reason only on WITHDRAWN rows (CHECK), so the reason stands on the
    approval history row (`reason` = `shift_removed`), in the audit and in the notice: no migration.
  - APPROVED ones are never changed: `affected_requests` (request_id, kind, status, employee_id, work_date,
    approval_request_id) in the publish preview, the publish answer and the unpublish answer, plus `closed_requests`
    (count). The list holds only employees the caller's `time.attendance.read` covers. The direct assignment routes have
    no list in their answer (201 with the assignment / 204): theirs is in their audit entry only.
  - Left for the screen slice (claude-web): show `affected_requests` in the publish review and after publish / unpublish;
    ar / en text of the new notice kind. No read endpoint for "approved requests on a day without a shift" was built.
- 2026-12-28 claude-web: S3 screen on `task/T-0262-s3-web` (from main cb65d20c6, #905 merged).
  - Publish review: the waiting requests that publishing closes and the approved ones that stay, each line with the
    person, day, kind and a link (new tab) to that employee's list of the kind. After publish and after "return to
    draft": how many were closed (`closed_requests`, all of them) and how many approved ones wait for HR.
  - A reader without `time.attendance.read` gets an empty list from the server: the review says that requests may close
    unseen. A narrower attendance reach than the publish reach cannot be seen in the preview (it has no total).
  - ar / en sentence of REQUEST_CLOSED_SHIFT_REMOVED. Status CANCELLED of the two kinds now reads "cancelled before a
    decision" (was "withdrawn"): the roster can close a request too.
  - Tests: `rosterTools.test.tsx`, `notifications.test.tsx`; local `src/modules/time src/modules/notifications` 482 passed.
  - Open: the request page's history shows only "request cancelled"; the reason `shift_removed` has no sentence there
    (`web/src/modules/approvals/**` is outside this card's lock).
