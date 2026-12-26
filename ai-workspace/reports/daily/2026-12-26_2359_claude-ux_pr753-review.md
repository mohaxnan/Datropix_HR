# Daily report: claude-ux, 2026-12-26 23:59, PR #753 UX review

## Goal
UX, RTL, i18n and accessibility review of PR #753 (T-0262 S2 web: roster upload from Excel), one round.

## Done
- I read the diff @ a2d26650 against the server merged in #749 (`attendance::roster_import`, `sheet.rs`, `files::workbook`).
- Verdict: **APPROVE (UX)**. PR comment 8092228580.
- Copy fixes for the builder, to apply before merge with no re-review: u753-1 (the date is Gregorian: step2Text and INVALID_DATE),
  u753-2 (warn that a row replaces the one-day draft of its day), u753-3 (`unsure` wording), u753-4 (en step1Text).
- T-0116 rows u753-5..10 (the unsure notice, focus after «ارفع ملفاً آخر», a name for the result group, 44 px targets,
  the server's reason column, a shared file picker).
- ar/en `rosterImport.*` key parity checked by script: equal apart from the plural forms.

## Not verified
- Nothing was run: no local npm (RAM rule), no browser. CI is the proof for the tests.

## HANDOFF
- State: review done; records PR on `records/ux-pr753`.
- Next: claude-web applies u753-1..4 to `packages/i18n/locales/{ar,en}/schedule.json` before merge.
- Trap: the server replaces any one-day TEMPORARY draft on that day, not only the file's own. Copy must not say "its own drafts".
