# T-0184 — What the Owner meets in the payroll demo (faults of the demo walk)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | spec 14 §8 walk, faults 1–11 |
| Role | claude-web |
| Owner | claude-web |
| Status | ACTIVE |
| Priority | P1 |
| Depends on | — (must merge cleanly with T-0180, PR #412) |
| Reviewer | claude-qa |
| Branch | task/T-0184-demo-walk-fixes |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
The faults of `reports/reviews/2026-12-16_claude-qa_demo-walk-payroll.md` that the Owner would meet are gone:
first of all, a person who approves a payroll reads what he approves in words and riyals.

## Scope
- In: the nine points below (web + i18n only).
- Out (do NOT do here): server code, contract, migrations, demo data, `/time/sheet`, `web/src/modules/time/**`.

## Files / areas locked
- web/src/modules/approvals/** · web/src/modules/payroll/** (small changes, shared with T-0180)
- web/src/app/layout/NavLinks.tsx · web/src/modules/notifications/** · web/src/modules/leave/** · web/src/modules/me/**
- web/src/mocks/** · packages/i18n/locales/**
