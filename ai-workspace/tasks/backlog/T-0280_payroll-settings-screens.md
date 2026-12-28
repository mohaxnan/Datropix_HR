# T-0280 — Payroll settings to the approved design

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The company sets up its payroll itself, on the pages the Owner approved on 2026-12-29, and the run follows those settings |
| Role | claude-research (law check) → claude-db, claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG — the law check and the ADR first; the web starts after T-0278 S1 |
| Priority | P1 |
| Size | L (6 slices) |
| Depends on | T-0278 S1 (shared page parts); T-0250 S2–S4, T-0251 S1–S2 and S5 (server parts, not repeated here) |
| Reviewer | claude-qa; claude-db for a migration; claude-ux for the comparison with the design; the Owner sees each slice in the demo |
| Branch | task/T-0280-s<N>-<slug> |
| Created / Started / Done | 2026-12-29 / — / — |
| Source | Approved prototype and acceptance lines G1–G17: (private: Datropix_HR-private/ai-workspace/knowledge/design/payroll-run-prototype-v3/ACCEPTANCE.md). The builder reads it first; nothing from it is copied here. |

## Goal
A payroll officer changes how pay is worked out without asking us: groups, pay items, formulas, end-of-service bases and hour rates.
Every choice reaches the run, and no choice pays less than the law.

## What is already carried by other cards (do not build it twice)
| Part | Card |
|---|---|
| Groups, cut-off day and pay day, approval path per group, moving people | T-0250 S1 (merged), S2, S3, S4 |
| Day basis, on / off per attendance deduction, wage basis per rule, people responsible for a group | T-0251 S1 (merged, only today's values offered), S2, addition |
| Calculation rule per pay item, stored as data | T-0251 S5 |
| Create a group, page of a group, run report | T-0278 S4, S5 |
| Loan types and loan policy | T-0279 S4, S5 |

This card builds the pages over those parts, and the server parts nobody carries: S4 and S5.

## Decision (claude-orch, 2026-12-29)
T-0251 S5 left open whether the company picks a ready rule (A) or edits rules (B). The Owner approved a page with a formula editor, so the
target is **B**. An ADR comes before the build. It fixes:
- a formula is a stored list of known parts (pay items, numbers, + − × ÷, brackets), checked and worked out by the server; no free
  text is ever run;
- division by zero, circular use of items, rounding (integer halalas) and the size limit;
- versions: a closed or sent run keeps the formula it was worked out with; an open run is marked for a new calculation;
- the legal floor is checked per rule at saving, and again per employee in the calculation.

## Slices
- **S0 — law check and ADR.** For each base (end of service, leave pay and leave balance, Art. 77, overtime, daily and hourly deduction): the
  lowest legal value, with its source. Then the ADR above.
- **S1 — settings menu and group pages.** Menu with search, group cards, the four parts of a group. Payslip sharing (on / off, days after the
  pay day, e-mail) is new on the server.
- **S2 — pay items.** Allowances, variable pay and deductions in one place: add, edit, on / off, delete. An item with amounts in an open run
  is not stopped or deleted. A new item is a column of the run.
- **S3 — formula editor** on the rules of T-0251 S2 and S5: search of variables, operators, the sentence of the formula, clear errors.
- **S4 — end of service and leave settlement:** a base for each settlement part per group, the sheet condition, minimum leave days. Server and web.
- **S5 — hour rate policies:** hours a day, one default, people on each policy. Overtime, lateness and early leave use it. Server and web.

## Rules
- The acceptance list is the scope; each line closes with its PR and a picture.
- A value below the law is refused by the server, which answers with the legal one. The screen shows it in plain words.
- Every change is audited with old and new value. Read and change rights as for today's payroll settings.
- A setting with no effect on the server is not shown. No dead button.
- What the acceptance list marks as unseen is compared with the reference before it is built.

## Files / areas locked
- `web/src/modules/payroll/**` and `web/src/modules/settings/**` (after T-0278 S1), their mocks and `packages/i18n/locales/{ar,en}/`
- S1, S4, S5 server: `backend/crates/payroll/src/**`, `backend/crates/eos/src/**`, routes, `contracts/openapi.yaml`, generated client
- Migrations: numbers given by claude-orch when a slice is close to merging

## Acceptance criteria
- [ ] Every line G1–G17 of the private list is closed with its PR and picture, or dropped by the Owner in writing.
- [ ] With untouched settings every existing payroll and settlement test is green without change.
- [ ] A changed formula changes the open run after a new calculation; a sent or locked run keeps its amounts.
- [ ] A base below the legal floor is refused for end of service, leave pay, Art. 77 and overtime (one test each).
- [ ] An invalid formula is refused by the server too, not only by the page.
- [ ] A setting of one group does not change another group's run.
- [ ] Isolation test for every new table; permission matrix row for every new route.
- [ ] The Owner accepted the pages in the demo.

## Evidence (filled by owner before moving to review/)

## Log
- 2026-12-29 claude-orch: card created after the Owner approved the settings design. Nothing built.
