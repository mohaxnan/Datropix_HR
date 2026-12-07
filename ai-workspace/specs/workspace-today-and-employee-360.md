# SPEC — Workspace: "Today" board + Employee 360

> Status: APPROVED v1.0 (Owner 2026-12-07) · Phase 3 (FIRST VALUE) · Depends on: connector-jisr (read), alerts, approvals mirror
> Owner decisions: interviews 3 and 4 (private repo)

## 1. Goal
The Owner opens the system in the morning and sees exactly what needs action today, can act from
there, and can open any employee's complete picture in one place.

## 2. Users & permissions
v1 user: OWNER. Built with scopes so HR/managers see only their scope later.

## 4. Screens

### 4.1 "Today" board (landing page)
Sections (v1, Owner-chosen), each a list of items with count badge, severity, age, source:
| Section | Items (examples) | Source |
|---------|------------------|--------|
| Sensitive changes | bank/IBAN changed · new employee · employee terminated · new loan · salary change | Jisr sync diffs |
| Pending requests & violations | Jisr requests waiting (age, current approver) · violations needing review/response | Jisr mirror |
| Overdue ClickUp tasks | HR tasks overdue or due today | ClickUp (step 8) |
| Sync health | Jisr/ClickUp connection problems | integrations |
Later: expiries (needs native identity documents, Phase 4).

Item actions (buttons): **Open employee** · **Mark reviewed** (with optional note) · **Create ClickUp
task** (prefilled) · **Execute in source system** (only for actions enabled by the connector spec). Every action
audited. Reviewed items leave the board but stay searchable.

### 4.2 Employee 360
Header: name ar/en, code, job, department, legal entity, status, manager, last synced time + refresh.
Tabs (v1 = Jisr data): Profile · Job & org · Pay (current components, recent payroll lines, net) ·
Leave (balances, requests) · Loans · Requests · Violations · Custody · Timeline (all events, both
sources). Next increments: ClickUp tab → Drive documents tab → Attendance (biometric).
Search: global search by name (ar/en), code, ID number (last 4 shown only).

## 5. Rules
- Each item shows its source and "as of" time; never shows stale data without saying so.
- Sensitive-change detection = diff between consecutive Jisr snapshots (private connector spec).
- Personal identifiers masked by default (ID/IBAN show last 4; reveal = permission + audit).
- **External payloads rule (PDPL cross-border):** anything sent to ClickUp, Drive or email carries only an opaque deep link back to us plus a non-identifying title, for example "Sensitive change to review #A7F3". It never carries names, ID numbers, IBANs, amounts or reasons. Every push goes through an egress allow-list and is written to the DisclosureLog.
- When a sync is paused or stale beyond the threshold, a banner shows on the board and on Employee 360.

## 7. Settings per company
Which sections show, thresholds (e.g. request age to flag), who receives what.

## 10. Audit
Reveal of masked data, mark reviewed, every action.

## 12. Acceptance criteria
- [ ] Board loads < 2 s for 500 employees; counts match underlying data
- [ ] Each section's detection tested with fixture diffs (IBAN change, hire, termination, new loan)
- [ ] Actions create audit entries; ClickUp task created with link back
- [ ] Masking + reveal audit works
- [ ] Test: the ClickUp task payload contains no PII field (allow-list test)
- [ ] Stale-data banner shows when sync is paused
- [ ] ar/en, RTL, all states; Owner uses it daily for 2 weeks (Phase 3 gate)
