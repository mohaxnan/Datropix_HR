# T-0159 — Employee's own area: home with "needs your action", profile, change requests, documents, unified requests, pay detail, preferences

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 2 of the parity plan |
| Deliverable | Employee area per spec `ai-workspace/specs/ux/12-employee-self-service.md` |
| Role | claude-backend (B1, B2) → claude-web (W1, W2) |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 (Owner feedback 2026-12-13: "the employee's own page") |
| Depends on | T-0126 self-service home (merged) · T-0130 notifications (merged) · T-0147 request picker for «طلب جديد» (not blocking: falls back to today's submit dialog) · T-0148 for the tasks card / strip lines (not blocking: section null until it ships) · T-0154 for loans tiles and custody receipt changes (not blocking) · T-0111 for document / bank-letter files (not blocking) |
| Reviewer | claude-qa (fast lane) + claude-security (B1: own-data endpoints, masking, change-request apply) + claude-db (migration) + claude-ux (area sign-off W1/W2) |
| Branch | task/T-0159-b1-me-profile · task/T-0159-b2-me-summary-requests · task/T-0159w1-me-home-profile · task/T-0159w2-me-requests-pay-prefs |
| Created / Started / Done | 2026-12-13 / — / — |

## Goal
Everything about me in one place on a phone: what needs my action, my profile and its changes, my documents and
their expiry, all my requests with where each is stuck, my pay in detail, my preferences — own data only.

## Parts (each one agent session; order = dependencies)
| Part | Role | Scope (spec sections) | Depends on |
|------|------|-----------------------|------------|
| B1 profile + documents + changes | claude-backend | `GET /v1/me/profile` (masking, salary gate), `PATCH /v1/me/contact`, `profile_change_requests` table + approval type `profile_change` + apply-on-approval job (fixed field codes; IBAN applies from the first uncalculated run), `GET /v1/me/documents`, document type option «renewer», DOCUMENT_EXPIRING to the employee (setting), permissions §14, isolation tests | — |
| B2 summary + requests + prefs | claude-backend | `/v1/me/summary` additions (`needs_action`, tasks, loans, documents, latest notifications), `GET /v1/me/requests` (submitted-by-me ∪ about-me), leave balance breakdown, `GET/PUT /v1/me/preferences` with locked kinds, notification mutes honoured by `alerts::notify` | B1 (permissions) |
| W1 home + menu + profile + documents | claude-web | «مساحتي» menu group (one order for all) + phone bottom bar; home strip, quick actions, new cards; `/me/profile` with reveal + contact sheet + change-request form; `/me/documents` | B1 contract (+ B2 for strip/cards) |
| W2 requests + pay + notifications + account | claude-web | «طلباتي» unified list (about-me rows, current step, age, start any type), payslip page + year strip, letters verify code, notifications grouping + menu entry, `/me/account` preferences, leave breakdown sheet | B2 contract |

## Files / areas locked
- B1/B2: backend/migrations/<next, reserved by orch>, backend/crates/selfservice/**, backend/crates/people/** (me profile, change apply, documents own),
  backend/crates/alerts/** (employee document notice, mutes), backend/crates/leave/** (breakdown read only), backend/bins/api/** (me routes),
  backend/bins/worker/** (change-request decision job), contracts/openapi.yaml, packages/api-client/src/**, isolation registry rows
- W1: web/src/modules/me/**, web/src/app/layout/NavLinks.tsx (+ bottom bar), web/src/app/App.tsx (routes), packages/i18n/locales/{ar,en}/me.json
- W2: web/src/modules/approvals/MyRequestsPage.tsx, web/src/modules/me/** (payslip page, account), web/src/modules/notifications/**,
  web/src/modules/letters/** (verify code row), web/src/modules/leave/MyLeavePage.tsx (breakdown sheet)
- W1 and W2 both touch web/src/modules/me/** → W2 starts after W1 is merged (or stacked on W1)

## Acceptance criteria
- [ ] Spec 12 §16 checks 1–9 pass, with test names in Evidence
- [ ] No `/v1/me/*` endpoint accepts an employee id; cross-employee and cross-tenant reads impossible (tests)
- [ ] Change-request values never in logs or notifications; approver sees old → new
- [ ] Payroll confirmation stays manual; an IBAN change never alters a calculated or locked run

## Decisions taken by claude-ux (defaults, recorded for orch)
D1 dedicated own-data endpoints · D2 keep routes, one menu group + bottom bar · D3 masked identifiers / hidden salary,
not audited · D4 contact direct, identity / bank / names by request, job and salary not requestable · D5 expiry notice to
the employee (default on) · D6 «طلباتي» includes requests about me · D7 locked notification kinds. Details in spec §15.

## Evidence (filled by owner before moving to review/)
- Test command + result:

## Log
- 2026-12-13 claude-ux: card created with spec 12 (inventory of today's employee area vs missing, screens, copy, API, decisions D1–D7).
