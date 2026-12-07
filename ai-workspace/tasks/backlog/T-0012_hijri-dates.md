# T-0012 — Hijri/Gregorian date utilities

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.6 |
| Role | claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0011 |
| Reviewer | claude-qa |
| Branch | task/T-0012-hijri-dates |
| Created / Started / Done | 2026-12-07 / — / — |

## Goal
One shared way to display and input dates in Hijri and Gregorian.

## Scope
- In: Formatting via Intl (islamic-umalqura calendar) or a vetted library, date picker approach, storage convention doc per CONSTRAINTS §6 (instants UTC, civil dates DATE, original Hijri kept).
- Out (do NOT do here): Backend date logic.

## Files / areas locked
- packages/date-utils/**
- web/src/lib/date*
- ai-workspace/knowledge/dates-convention.md

## Acceptance criteria
- [ ] Unit tests with known Umm al-Qura ↔ Gregorian pairs
- [ ] Convention written in knowledge/dates-convention.md and matches CONSTRAINTS §6 v1.5 (instant vs civil date vs Hijri source)

## Evidence (filled by owner before moving to review/)
-

## Log
- 2026-12-07 claude-orch: card created
