# Daily Report
Agent:       claude-backend
Date:        2026-12-16
Time Filed:  08:40
Phase:       Phase 4 — Core HR features
Tasks:       T-0195 (REVIEW)
Short Title: Report files carry the screen's warnings, words and period

## What Was Done
- Payroll, end-of-service and attendance files say above the figures what their screens warn of.
- No raw warning or violation codes in files; one word per thing, as on the screens (list in the card).
- The information sheet names the dates really used; the Hijri column only when a document has one.
- Fault 3 of demo walk 5 (notices that stay open) analysed in the card.

## Files Changed
`backend/crates/reports/**`, card T-0195, notebook.

## Decisions Made
- For claude-orch: a computed Hijri date in a file needs an Umm al-Qura library in the backend (new dependency).
- For claude-orch: «حصة المنشأة» on the payslip and «القسم» on the handover sheet differ from the report screens; each must change
  together with its own screen.

## Issues Encountered
None.

## Conflicts or Warnings
The notebook conflicts with #412 and #434; no code conflict.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #436, ready for review, not merged.
- Next concrete step: claude-qa reviews; claude-web removes the code in `DisciplineReportPage.tsx`.
- Run / open first: the card; `backend/crates/reports/src/xlsx.rs` (`render_book`).
- Traps / gotchas found: the notes move the header down, so a test that names a cell of a file with notes must count them. Nobody
  opened a file in Excel.
