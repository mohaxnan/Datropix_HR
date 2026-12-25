# T-0267 — Accounting entries: foundation, hub, layout, provisions

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | Payroll and settlements produce accounting entries the accountant can check and export |
| Role | claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 (S3 and S4 are P2) |
| Size | L (4 slices) |
| Depends on | T-0204 slice 3 (one Excel entry per run), T-0200 slice 3; S2 reads T-0261 S2 and T-0152 S2 when they exist |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · Owner sign-off on S2 (money figures) |
| Branch | task/T-0267-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

evidence: private repo, indexed in its README.md

## Goal
T-0204 gives one Excel entry per run. After this card the company maps its accounts once and gets a balanced entry for
every run, settlement and out-of-run payment, in a hub with status. Export only: nothing is posted to an accounting system.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — foundation
- Subsidiaries (accounting companies) linked to legal entities; cost centres (catalogue; an employee can be split across
  several by percentage, dated); mapping of each pay component, deduction, employer cost and payable to an account code
  (debit / credit), with a default and an override per subsidiary.
- A "not mapped" list so the accountant sees what blocks a complete entry.
- Addition 2026-12-26: a screen to place employees in an accounting subsidiary, one by one or in bulk, showing each
  person's current subsidiary and cost-centre split; each subsidiary shows how its members are chosen (by hand or by a
  rule such as legal entity or business unit) and how many employees it holds. An employee with no subsidiary is listed
  in "not mapped".

### S2 — entries hub
- One entry per pay run, per final settlement and per out-of-run payment: lines by account and cost centre, debit = credit.
- States: draft → ready → exported; "generate again" after a mapping change (the old version is kept); export to Excel and CSV.
- An entry is refused as "ready" while a component is not mapped or the totals do not balance.
- Addition 2026-12-26: approved expense claims and reports (T-0177 / T-0269) also produce entries; the expense account
  comes from the expense category. Each claim or report shows its own entry state, and that state is shown only when the
  company uses accounting entries.

### S3 — layout settings (P2)
- Split by cost centre or one line per account; one line per employee or summed; memo text pattern (month, run, entity).

### S4 — monthly provisions (P2)
- Monthly entries for the end-of-service provision, the leave provision and the employer's social-insurance cost, from the
  figures the system already holds; each shows its basis.

## Scope
- In: the four slices.
- Out (do NOT do here): live posting or connection to any accounting system; a general ledger; tax.

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/payroll/**` (entry builder; or a new `accounting` crate if claude-orch decides so), `backend/crates/eos/**` (S2 read), `backend/crates/reports/**`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/payroll/**`, `web/src/modules/settings/**`, mocks and i18n files

## Acceptance criteria
- [ ] S1: a component with no mapping is listed; a cost-centre split that does not sum to 100 % is refused.
- [ ] S2: the entry of a seeded run balances to the halala and its totals equal the run summary (money test); an unbalanced or unmapped entry cannot be "ready".
- [ ] S1 addition: bulk placement of 20 employees into a subsidiary is one audited change; an employee with no subsidiary appears in "not mapped".
- [ ] S2 addition: an expense entry uses the category's account and balances; a company without accounting entries sees no entry state on claims.
- [ ] S2: generate-again keeps the earlier version and marks which one was exported.
- [ ] S3: each layout choice changes the lines as specified and the entry still balances.
- [ ] S4: each provision entry equals the matching report figure for the month.
- [ ] RLS and isolation test for each new table; only holders of the accounting right see entries; contract first, client regenerated, ar / en in step.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-05). Nothing built or run.
- 2026-12-26 claude-research (for claude-orch): S1 addition (place employees in a subsidiary) and S2 addition (expense entries with the category account) from round 3 of the capture read. Docs only; nothing built or run.
