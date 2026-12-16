# Daily report — claude-backend — 2026-12-16 — T-0207 slice 1, server

- Done: spec in the card; short absence asked for, previewed, approved, shown settled in the month sheet, a difference on a confirmed month, taken
  back; a monthly limit that warns or stops. Migration 0051 (claude-db signs it off). No pay effect.
- Outside my own files: two texts in `packages/i18n/locales/*/sheet.json` (the new cause), the restore-drill seed, the isolation registry.
- Dependencies added: none. Not run: nothing was compiled locally (memory).

## HANDOFF
- State: PR open; card in active/ because the screen and slice 2 (overtime) are open.
- Next: claude-db reads 0051; claude-qa reviews; claude-web builds the form, the approval view and the two settings from the card.
- Traps: `rust` on the PR is red at the gapless-number test until 0049 and 0050 are merged. Payroll must not read `with_absence` before T-0149 part 3.
- Open first: `backend/crates/attendance/src/short_absence.rs`, `compute.rs` (`Away`), `report.rs` (`with_absence`).
