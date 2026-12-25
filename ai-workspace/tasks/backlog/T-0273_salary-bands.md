# T-0273 — Salary bands

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Compensation (reference parity, capture 2026-12-24, round 3) |
| Deliverable | The company defines job families, bands and levels with salary ranges, places each employee on a level, and sees who is below, inside or above his range |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P3 |
| Size | L (4 slices) |
| Depends on | T-0249 S1 (grades: a band level may link to a grade); T-0200 (employee file, salary history) |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · claude-security on S3 (salary visibility) |
| Branch | task/T-0273-<slice> |
| Created / Started / Done | 2026-12-26 / — / — |

evidence: private repo, indexed in its README.md

## Goal
Salaries are set one by one today with no reference range. After this card the company keeps its own pay structure:
job families → bands → levels, each level with a minimum, midpoint and maximum. Each employee sits on a level, and HR
sees at a glance who is paid below, inside or above the range and how far from the midpoint. **No market data**: the
ranges are the company's own (outside benchmarking is an Owner decision row in STATUS.md, default "not now").

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — structure
- Job families (ar / en name), bands inside a family, levels inside a band; each level holds minimum, midpoint and
  maximum in halalas, dated (a new range is a new version; history kept).
- Entry by midpoint + percent below + percent above, or by the three amounts; both stored as amounts; minimum ≤ midpoint
  ≤ maximum is enforced. Optional link of a level to a grade (T-0249).

### S2 — placing employees
- The employee file holds a band level (dated, like the other job fields). Bulk placement from a list.
- Four ways to start: build by hand; from a template the product ships (empty ranges); import from a spreadsheet with a
  row-by-row error report; propose from today's payroll (groups current salaries by job and grade and suggests ranges
  for HR to edit; nothing is saved without confirmation).

### S3 — in-range view
- Dashboard: count and list of employees below / inside / above range, by family, band, department; position in range
  (salary ÷ midpoint, as a percent) per employee and averages.
- Salary amounts are shown only to readers with the salary right; others see the counts only.

### S4 — use in changes (P3, later)
- When HR changes a salary or a level, the form shows the range and warns when the new salary falls outside it
  (warning only; never blocks).

## Scope
- In: the four slices.
- Out (do NOT do here): market data or any outside benchmark; merit or raise cycles; job evaluation scoring; changing
  pay rules or payroll calculation.

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/compensation/**` (new), its routes under `backend/bins/api/src/routes/`, `backend/crates/people/**` (S2: the level field on the file)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/compensation/**` (new), `web/src/modules/people/**` (S2 field), `web/src/app/App.tsx`, `web/src/app/layout/NavLinks.tsx`, mocks and i18n files

## Acceptance criteria
- [ ] S1: minimum > midpoint or midpoint > maximum is refused; midpoint + percent entry gives the expected amounts to the halala (table test).
- [ ] S1: a new range version keeps the old one and its dates.
- [ ] S2: the import refuses bad rows with row numbers and saves none of a failed file; "propose from payroll" saves nothing until confirmed.
- [ ] S3: below / inside / above counts of a seeded company match the documented rule; a reader without the salary right gets counts and no amounts (test).
- [ ] RLS and isolation test for each new table; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en in step, phone width, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-26 claude-research (for claude-orch): card created from round 3 of the capture read. Nothing built or run.
