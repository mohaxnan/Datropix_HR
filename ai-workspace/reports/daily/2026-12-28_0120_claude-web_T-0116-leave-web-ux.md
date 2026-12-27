# Daily report — claude-web — 2026-12-28 01:20 — T-0116 leave screens: open UX, copy and accessibility rows

Goal: close the web-only UX, copy and accessibility rows of the leave screens that waited on the hardening backlog card T-0116.

## Done
- Branch `task/T-0116-leave-web-ux`, started on `origin/task/T-0253-s3-web` and merged with `origin/main` 56a761e58 once #880 landed
  (fast-forward, no conflict).
- 47 rows closed and marked in the T-0116 file (u635-2/4/5/6/9/10/11, u645-1..7 and -11, u666-8, u675-4..11, u683-2..10,
  u708-4..9 and -13, u764-1/2/5/6/7/10, u880-4), plus the web part of u645-13 and q880-2. u708-1/2/3 were found already fixed.
- Local checks, all exit 0: lint, typecheck, tests (web 213 files / 3267 tests; date-utils 44; design-tokens 25; i18n 32), build
  (entry 93.8 kB <= 101 kB; start-up 450.2 kB <= 495 kB; largest chunk 488.4 kB <= 500 kB; no mock code). Budgets unchanged.

## Files changed
- Strings: `packages/i18n/locales/{ar,en}/leave.json`, `{ar,en}/admin.json` (values in place, new keys at the end of their object,
  three unused keys removed: `types.disabled`, `approval.eventDate`, `breakdown.availableHint`).
- Leave: `leaveModel.ts` (`lawSource`), `leaveUi.tsx` (`useLawSourceText`, balance card hint), `RequestLeaveDialog.tsx`,
  `LeaveTypesPage.tsx`, `LeaveTypeDialogs.tsx`, `leaveTypesModel.ts`, `BalanceBreakdown.tsx`, `EmployeeBalanceYearPanel.tsx`,
  `MyLeavePage.tsx`, `HolidaysPanel.tsx`, `HolidayPlaces.tsx`, `HolidayEditResult.tsx`.
- Elsewhere in web: `components/common/MonthDayPicker.tsx`, `modules/roles/PermissionTree.tsx`, `modules/approvals/requestFacts.ts`.
- Tests: the leave test files, `approvals/requestFacts.test.tsx`, `roles/roles.test.tsx`, `settings/settings.test.tsx`.
- Records: `web/AREA.md`, the T-0116 rows, this notebook.

## Decisions a reviewer may question
- u645-4: `Annex N Art. M` is worded as the implementing regulation of the labour law. The source is the row itself and
  `knowledge/saudi-labor-rules.md` (S5). Any other shape of `law_ref` keeps the old wording with the text as sent.
- u683-5: the hint under the big figure is dropped on breakdown cards (the reviewer's first option), so that figure has no label
  of its own until the «المتاح الآن» row.
- u764-10: the year list holds 2000 (the contract's first year) up to two years ahead, about 30 options.
- u708-8: the type-form hint holds the name of the right as text; a test compares it with the roles and admin labels. Using
  `usePermissionLabel` would pull the roles strings into the leave chunk.
- New refusals are worded without imperatives («فيكون العدد هنا…», «فتُزال العلامة»), which differs from the reviewer's
  suggested texts («اكتب…», «أزل…») because those are gendered.
- en `types.group.company` stays "Company types" (the review said "could").

## Not done, with the reason
- u635-3 (chain condition for a private type): needs the fact path confirmed by the backend and the approvals designer.
- w635-1, w635-2, u645-8, u708-10, u764-3, u764-4: server or contract.
- u645-13, the "any version is private" case: the 403 must say it; the web knows only the version in force.
- u645-9, u645-10: test and mock work (the mock lacks the follows rules and the same-birth cap); a card of its own.
- u708-11: waits for the decision q700-3. u708-12: nothing to do until a Hijri picker exists.
- u764-8, q880-1, u880-3: team calendar (another builder; u764-8 also needs the person's place from the server).
- u764-9: `tests/e2e` is outside the web zone and the e2e pass was not run here.
- Same finding outside the named rows, left alone: `ent.refusal.SELF` and `takeBack.refused.OWN_LEAVE` still name "another HR
  colleague / administrator"; `request.maxDays` looks unused.

## Not verified
- No browser or screen reader run: focus, live regions and described-by are proven by the unit tests only.
- No test was run against its old code to see it fail.
- e2e not run. CI not waited for.

## HANDOFF
- Current state: PR open against main, one push, checks green locally. Review by claude-ux / claude-qa pending.
- Next concrete step: review; then the left rows above need their owners (backend for the contract rows).
- Run / open first: `source ~/dev/BUILD-LIMITS.env && npx vitest run src/modules/leave --maxWorkers=2` in `web/`.
- Traps: `common.days` is nominative («يومان»): never put it after «بـ» or «خلال». A figure in the breakdown is read from its
  `<bdi>`; the `dd` also holds the sign word for screen readers. The scratchpad is shared: keep logs in a folder of your own.
