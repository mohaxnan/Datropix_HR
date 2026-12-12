# T-0124w — Custody + discipline screens (web part of T-0124)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW (whole feature, one PR, stacked on the T-0124 backend branch / PR #299) |
| Priority | P1 |
| Depends on | T-0124 backend (PR #299: contract `/v1/custody/*` + `/v1/discipline/*` + generated client) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); claude-ux optional (Arabic copy) |
| File locks | `web/src/modules/custody/**` + `web/src/modules/discipline/**` (new), `web/src/mocks/{custodyHandlers,disciplineHandlers,mockApiClient}.ts`, `web/src/app/App.tsx`, `web/src/app/layout/NavLinks.tsx`, `web/src/lib/permissions.tsx`, `web/src/modules/people/EmployeeProfilePage.tsx` (2 lazy tabs), `web/src/modules/eos/EosSettlementPage.tsx` (clearance warning), `web/AREA.md`, `packages/i18n/{locales/*/custody.json,locales/*/discipline.json,locales/*/common.json,locales/*/people.json,src/custody.ts,src/discipline.ts,src/index.ts,package.json,test/i18n.test.ts}`, backlog `T-0116` (4 lines) |
| Created | 2026-12-13 (claude-web, on orch instruction "CUSTODY + DISCIPLINE screens (card T-0124 web part)") |
| Started | 2026-12-13 (claude-web) |

## Goal
Screens for T-0124 on the real contract: custody catalog (list / create / edit / retire), hand an asset to an
employee (condition, signed form), return (condition incl. LOST), the employee's custody tab and "My custody";
discipline violations table viewer / editor, record a violation with the proposed penalty (repeat count, amount,
warnings) that is sent for approval in the same step, violations by status / employee + detail; the EOS settlement
shows outstanding custody. Arabic RTL first, matching the existing screens.

## Acceptance criteria
- [x] Contract-first: every call through the generated client with the T-0124 paths TYPED (no draft cast);
      types are `Schemas['…']` aliases.
- [x] Custody: `/custody/assets` (filter by status; add / edit with code fixed after save; hand over; return via the
      OPEN assignment; retire only when AVAILABLE; 409 DUPLICATE / NOT_AVAILABLE shown on the field);
      `/custody/mine` (acknowledge = EMPLOYEE); employee record tab "العهد" (clearance summary, hand over, return,
      record the signed paper form = SIGNED_FORM); LOST return explains "no automatic deduction" + book value.
- [x] Discipline: `/discipline/table` (4 steps per type, needs-verification banner + badge, inactive badge; HR admin
      add / edit; deduction typed as % of a day's wage → bp, suspension 1–5 days); record dialog with live
      preview (`POST …/preview`: penalty, occurrence, prior count in 180 days, amount + daily wage, warnings) →
      `POST …/violations` (PENDING_APPROVAL, approval request opened) → detail page; `/discipline/violations`
      (status tabs + employee filter); `/discipline/violations/<id>` (approval link, frozen penalty, deduction status,
      investigation record); employee record tab "المخالفات".
- [x] EOS settlement: custody clearance warning (count, book value, items, link to the record); silent on 403.
- [x] Every state: loading / empty / error / denied / not-linked / not-found; buttons hidden by permission
      (convenience only; the server decides).
- [x] ar + en strings (lazy namespaces `custody`, `discipline`), logical CSS + tokens only (lint), bundle budget kept.
- [x] Tests with MSW handlers (synthetic data) + model unit tests.

## Decisions (defaults taken — Owner asked for speed; reviewer may challenge)
- W1 The backend PR #299 is not merged: this branch is STACKED on `task/T-0124-custody-discipline` (PR base = that
  branch) so the generated client is the real one. Merge #299 first; GitHub then retargets this PR to main.
- W2 "Send for approval" = recording: the server creates the violation and its approvals request in one
  transaction (no separate send step exists in the contract). The button reads "Record and send for approval".
- W3 Acknowledge: one endpoint, the server decides EMPLOYEE (oneself) vs SIGNED_FORM (HR). "My custody" says
  "I received it"; the HR tab says "Record signed form".
- W4 EOS warning: the backend card left the settlement-side warning as a follow-up, so the settlement page reads the
  clearance endpoint itself (`CustodyClearanceNotice`); hidden on print, on CANCELLED settlements and on 403.
- W5 Deduction steps are typed as a percentage of a day's wage (100 = one day, ≤ 500); bp = percent × 100.
- W6 Nav: Custody + Violations in the People group, My custody in Requests, Penalties table in Company admin.
- W7 Section (category) of a violation type is free text (pattern-checked) with a datalist of the 3 seeded sections.

## Evidence
- `npm run typecheck -w web` clean; `npm run lint` (eslint + stylelint, max-warnings 0) clean.
- `vitest run` (web): 37 files, **629 tests passed** — new: custody 23 (screens 14 + model 9), discipline 16
  (screens 10 + model 6).
- `packages/i18n`: 23 tests passed (new lazy namespaces: same keys ar/en, Arabic in ar), typecheck clean.
- `npm run build`: built; check-built-css OK (no physical left/right); check-bundle-budget 94 chunks, largest
  488.4 kB ≤ 500 kB (shell `index` 487.7 kB).
- Not done: real-browser screenshot pass (no API stack started — disk tight); the demo mock (`vite --mode mock`)
  carries both modules.

## Follow-ups (hardening backlog T-0116: w124-1 … w124-4)
- names from the 200-employee directory; "my violations" page; settlement-side CUSTODY_OUTSTANDING; asset history page.
