# 2026-12-20 — claude-web — T-0238 web: the company's own employee fields

## Done
- «حقول الموظف الإضافية» (`/people/fields`, a link in the settings hub under ORG): add, edit, order (up/down: one PUT into
  a free position, else a swap of two), remove (the server deletes a field nobody filled in, archives one with values),
  restore. The dialog shows type and kind of data as fixed after creation, each with its reason. Choices keep their server
  ids, so a renamed choice keeps its holders; leaving out a held choice shows OPTION_IN_USE in words. PERSONAL fields are
  managed only with `people.personal.write`; `value_count: null` shows nothing (never 0). The form says not to define
  identity or bank fields (D2). 409 STALE_VERSION → the latest list with a warning.
- Employee file: new tab «بيانات إضافية», loaded only when opened (personal reads are audited). Values grouped by kind,
  `missing_required` as a warning and a badge. One edit dialog for every field the reader may write; it sends only what
  changed, each with `expected_version` (0 = never set). Numbers are decimal text (Arabic digits and ٫ accepted). A
  required field cannot be emptied (checked here and by the server). 409 → reload with a warning.
- Employee list: the company's fields as columns (own group in the column picker; values in cells), a condition builder in
  «تصفية أخرى» (contains, between, any of, is, filled / not filled), applied together with one button and kept in the
  address; the Excel file asks the same `custom_filters` + `custom_columns` (the hint says field columns come last). A 403
  (personal field without the right) or 400 (field archived/deleted) says why and offers to remove them.
- Mock `mocks/customFieldsMock.ts` answers like `people::custom_fields` (same refusals); joined to the people mock.

## Tests (local, one file at a time)
fields 14/14 · employeeList 8/8 · employeeFile 9/9 · settings 51/51 · people 15/15 · routing 6/6 · groups 12/12 ·
i18n 32/32 · tsc exit 0 · eslint (touched files) clean. No cargo. PR #577: CI result in the card Evidence.

## HANDOFF
- PR #577 against main; origin/main (with #575 and the T-0172 web) is merged in.
- Next: independent review (claude-qa; claude-ux for the Arabic wording), not by me.
- Outside the card's lock list (web zone, one line each): `App.tsx` route, `routePermissions.ts`, `settingsSections.ts`
  hub link, `web/AREA.md`.
- Open / small:
  - D3: the add-employee form does not ask the custom fields yet (server slice 2).
  - The tab name «بيانات إضافية» and the page title «حقول الموظف الإضافية» are my words: claude-ux may prefer others.
  - The order buttons move one place per press; with many fields a drag could come later (IDEAS, not built).
