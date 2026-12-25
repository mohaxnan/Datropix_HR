# T-0251 — Payroll settings the company chooses, per pay group

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | A payroll settings page: day basis, proration, wage basis per rule, which attendance deductions reach the salary, retroactive lines |
| Role | claude-research (law check, S1) → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 (S4 is P2) |
| Size | L (5 slices) |
| Depends on | T-0250 S1 (pay groups), T-0229 (legal floors in payroll), T-0203 (corrections after the month); S1 waits for the law check of the day basis |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · Owner sign-off (payroll change, PROTOCOL §7) |
| Branch | task/T-0251-<slice> |
| Created / Started / Done | 2026-12-24 / — / — |

evidence: private repo, indexed in its README.md

## Goal
Calculation choices that are fixed in code today become company settings with a company default and an optional value per
pay group. The legal floors of T-0229 stay enforced whatever the company chooses; a setting below the law is refused with
the law value shown.

## Slices (each slice = one PR; server first, then screen)

### S1 — day basis and proration
- Setting "day basis": 30 days always (today's behaviour, default) / calendar days of the month / working days of the month.
- Setting "proration for joiners, leavers and unpaid days": by the day basis above, or by calendar days.
- Law check first (claude-research, `research/`): which bases the Labor Law and its regulations allow for the daily wage;
  options the check does not clear are not offered.
- Settings are versioned by month: a change applies from the next unopened month; closed months keep their values.

### S2 — wage basis per rule, and a switch per attendance deduction
- For each deduction and addition kind (absence, late, early leave, missing punch, overtime, unpaid leave): the wage basis
  = basic / basic + chosen components / full wage. Overtime keeps its legal minimum basis.
- On / off per attendance deduction kind: late, early leave, missing punch, absence. Off = the issue stays on the
  attendance sheet but no line reaches the salary.

### S3 — retroactive raise and joining-day difference as own lines
- A raise dated in a closed month produces a "retroactive difference" line in the next run; a joining date corrected
  backwards produces a "joining difference" line. Setting: shown as separate lines or merged into the salary line.
- Builds on the corrections of T-0203; no closed month is reopened.

### S4 — exempt-from-attendance-deduction list (P2)
- One list screen in payroll settings of employees exempt from attendance deductions (the per-employee exemption with
  dates already exists), with add / end, and filters by department and work location.

### S5 — calculation rule per pay item, as data (added 2026-12-25; decision first)
- Today each earning, deduction and settlement item is worked out by code. Target: each pay item has a stored rule:
  a wage base (basic / basic + chosen components / full wage), a calculation built from a closed list of safe blocks
  (condition, and / or, minimum, maximum, other items as inputs), an explanation in Arabic and English shown on the
  payslip line and the settlement line, and a scope (company default or one pay group; the more specific wins).
- Decision first (claude-orch, short ADR): (A) the company chooses among ready rules per item; (B) the company edits
  rules in an editor. Recommended first build: A, stored in the shape B needs, so B is later a screen and not a data
  move. Either way no free text is evaluated, and no rule may give less than a legal floor of T-0229.
- Rules are versioned by month like S1: a closed month keeps the rule it was paid with.

### Addition 2026-12-26 — one settings page per pay group (screen work of S1–S2)
- Each pay group gets its own settings page with three parts: its calculation basis (the S1 / S2 values for that group,
  showing which are inherited from the company default), the people responsible for it, and its members.
- Responsible people: a short list of company-named roles for the group (for example "prepares the run", "reviews it"),
  each pointing to one employee. They are facts that approval chains and tasks may read; they are not fixed approvers.
- Members: the member list of T-0250 shown here, with each person's current group and whether he can be moved now (a move
  is refused while his month is open in another group). The move itself stays in T-0250.

## Scope
- In: the five slices; settings page under payroll settings; audit of every setting change with old and new value.
- Out (do NOT do here): pay groups themselves (T-0250); new pay components; any option below a legal floor; tax.

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/payroll/**`, the payroll routes under `backend/bins/api/src/routes/`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/payroll/**`, `web/src/modules/settings/**` (one link), mocks and i18n files
- `ai-workspace/research/` (S1 law check, one new file)

## Acceptance criteria
- [ ] With default settings every existing payroll test is green without change.
- [ ] S1: the same joiner on the 16th is paid correctly under each allowed day basis (28, 30 and 31-day months tested).
- [ ] S1: a change made while a month is open does not alter that month.
- [ ] S2: with "late" switched off, late minutes stay on the sheet and no deduction line is produced; the wage basis choice changes the line amount as specified; a basis below the legal minimum for overtime is refused.
- [ ] S3: a raise dated two closed months back gives one difference line for both months, separate or merged per the setting.
- [ ] S4: the list shows exempt employees, filters work, ending an exemption is dated and audited.
- [ ] S5: with the default rules every existing payroll test is green without change; a rule chosen for one pay group changes that group's run only; every line shows its rule text and the wage base used; a rule under a legal floor is refused; a closed month keeps its rule version.
- [ ] Addition: the group page marks inherited values; a responsible-person role with no employee is shown as a warning; an employee whose month is open shows "cannot move now".
- [ ] A value per pay group overrides the company default for that group's run only.
- [ ] Contract first, client regenerated, ar / en in step, mocks answer like the server; RLS and isolation test for any new table.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-02). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S5 (calculation rule per pay item as data, decision A / B first) added from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-26 claude-research (for claude-orch): addition (one settings page per pay group: basis, responsible people, members) from round 3 of the capture read. Docs only; nothing built or run.
