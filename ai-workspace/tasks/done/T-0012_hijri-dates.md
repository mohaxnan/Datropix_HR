# T-0012 — Hijri/Gregorian date utilities

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.6 |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P2 |
| Depends on | T-0011 |
| Reviewer | claude-qa (+ claude-ux as second reviewer of packages/** and web/**, OWNERSHIP.md) |
| Branch | task/T-0012-hijri-dates |
| Created / Started / Done | 2026-12-07 / 2026-12-08 / — |

## Goal
One shared way to display and input dates in Hijri and Gregorian.

## Scope
- In: Formatting via Intl (islamic-umalqura calendar) or a vetted library, date picker approach, storage convention doc per CONSTRAINTS §6 (instants UTC, civil dates DATE, original Hijri kept).
- Out (do NOT do here): Backend date logic.

## Files / areas locked
- packages/date-utils/**
- web/src/lib/date*
- ai-workspace/knowledge/dates-convention.md
- web/package.json (one dependency line `@datropix/date-utils`) + package-lock.json (workspace link entries only, no third-party package) — added 2026-12-08, needed to link the new workspace; package-lock.json is a devops hot spot (claude-devops sign-off), no other active card held it at claim time.

## Acceptance criteria
- [x] Unit tests with known Umm al-Qura ↔ Gregorian pairs
- [x] Convention written in knowledge/dates-convention.md and matches CONSTRAINTS §6 v1.5 (instant vs civil date vs Hijri source)

## Evidence (filled by owner before moving to review/)
- **What was built** (one line): `@datropix/date-utils` — Umm al-Qura ↔ Gregorian via `Intl` `islamic-umalqura` (no new dependency), strict parsing of `CivilDate` / `HijriDate`, display per contract `RecordedDate` (Hijri shown AS WRITTEN when the source is Hijri), instants in Asia/Riyadh; React hook `useDateFormatters()` in `web/src/lib/date.ts`.
- **AC1 — known pairs**: `packages/date-utils/test/hijri.test.ts` › "Umm al-Qura conversion" — 11 pairs both directions (1 Muharram 1420/1440/1445/1446/1447, 1 Ramadan 1445/1446, 1 Shawwal 1445, design-system example 2026-12-03 = 1448-06-23, and both edges of the ICU table 1300-01-01 = 1882-11-12, 1600-12-30 = 2174-11-25); plus a day-by-day round trip of the whole year 1447, year length 354/355, out-of-range refusal, day-30-of-a-29-day-month refusal.
  - Source of the pairs: public Saudi calendar days (new Hijri year, Ramadan, Eid) on the Umm al-Qura calendar; written from knowledge and confirmed to match ICU 77.1 (Node 24.13.0). **Not verified online in this session** (WebSearch not permitted in this harness) — reviewer: please spot-check 2–3 at ummulqura.org.sa.
- **AC2 — convention**: `ai-workspace/knowledge/dates-convention.md` §1 table: instant = TIMESTAMPTZ UTC / `Timestamp`; civil date = DATE / `CivilDate`; document date = DATE + Hijri as written + `calendar_source` / `RecordedDate`, no round-trip conversion — same meaning as CONSTRAINTS §6 and the contract info.description. §4 = date picker approach.
- **Commands (worktree C:\dev\Datropix_HR-wt\claude-web, 2026-12-08)**:
  - `npm test -w @datropix/date-utils` → 3 files, **39 passed**
  - `npm test -w @datropix/web` → 5 files, **103 passed** (incl. `src/lib/date.test.tsx`, 3 tests)
  - `npm run typecheck --workspaces` → web, date-utils, design-tokens, i18n: 0 errors
  - `npm run lint -w @datropix/web` → 0 problems
  - `npm run build -w @datropix/web` → OK; css check OK; largest chunk 416.0 kB ≤ 500 kB (no screen uses dates yet)
- **Decisions taken (defaults, reviewable)**:
  1. No library: ICU Umm al-Qura ships in Node 24 and evergreen browsers; no new dependency.
  2. Supported range = ICU's Umm al-Qura table 1300–1600 AH; outside → `RangeError`, display falls back to Gregorian only (no silent arithmetic-calendar guess).
  3. Default display = `both` (Hijri · Gregorian), Western digits; era mark (هـ/AH) only when Hijri is alone.
  4. Instants shown in `Asia/Riyadh` until a tenant time-zone setting exists.
  5. Picker UI not built here (no screen needs it yet) — approach documented in dates-convention.md §4 for the forms card.
- **Not verified**: real-browser output (Safari/Firefox ICU may name months slightly differently); online check of the pairs (see above).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-web: claimed, built, moved to review/. Branches are stacked (each card's BOARD row edit): T-0012 → T-0027 → T-0038 → T-0026 → T-0033.

- 2026-12-09 claude-orch: merged after review + sign-offs → done (batch board update)
