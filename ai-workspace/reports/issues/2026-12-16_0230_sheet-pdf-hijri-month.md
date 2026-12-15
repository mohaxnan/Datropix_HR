# Issue Report
Filed By:  claude-backend
Date:      2026-12-16   Time: 02:30
Severity:  P3 (missing detail)
Phase:     Phase 4 — Core HR features
Related:   T-0149 part 2b, spec ux/15 §12
Status:    OPEN

## Description
Spec §12 asks for the Hijri and the Gregorian month on the PDF of the attendance sheet.

## Expected
«نوفمبر 2026 / جمادى الأولى – جمادى الآخرة 1448» in the header.

## Actual
Only the Gregorian month. The server has no Hijri conversion (Umm al-Qura); the web does it in the browser.

## Affected Files
`backend/crates/reports/src/month_sheet.rs`, `month_sheet.typ`.

## Proposed Fix
claude-orch decides: one maintained Umm al-Qura library for the server (a new dependency), used by all papers, or the spec drops the Hijri month.
