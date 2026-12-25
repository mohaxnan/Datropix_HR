# T-0268 — Spend policy rules: one engine for expenses, trips and advances

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Spend (reference parity, capture 2026-12-24, round 3) |
| Deliverable | The company writes its spend rules once, as data, and every spend request is checked against them with a clear block or warning |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P3 |
| Size | L (4 slices) |
| Depends on | T-0240 (employee groups, for the scope); T-0249 (grades and units, as condition facts); first reader = T-0269 (expense claims) |
| Reviewer | claude-qa (each slice) · claude-db signs each migration |
| Branch | task/T-0268-<slice> |
| Created / Started / Done | 2026-12-26 / — / — |

evidence: private repo, indexed in its README.md

## Goal
Spend limits live today as a few fields on a request form, if at all. After this card the company writes rules such as
"meals above a set amount per day need a receipt, else warn" or "trips abroad for grade X are blocked" in one place. One
engine checks every expense claim, expense report, business trip and work cash advance against the rules that apply to
the employee, and answers with **block** (cannot send) or **warn** (can send; the approver sees the warning). The engine
is shared; each request kind only tells it which facts it offers.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — rule model and evaluator (server only)
- A policy has: name ar / en, short description, the request kind it guards, a state (draft / active / switched off),
  dates, and an action (block or warn) with a message shown to the requester.
- Scope: everybody, or chosen employees and employee groups (T-0240). Saving with an empty scope asks for confirmation.
- Conditions: rows of fact + comparison + value. Rows inside one group must all hold (AND); the policy matches when any
  group holds (OR). Comparisons: equal, not equal, greater / less (or equal), between, in list, not in list, empty,
  not empty. The comparisons offered depend on the fact's type (amount, number, date, choice, text).
- Facts come from a registry that each request kind fills (for example amount, category, days since purchase, place,
  grade). The engine never knows the request tables; a kind passes its facts and gets back the matched policies.
- Period totals as a fact: the sum or count of the employee's earlier requests in a day, week, month, quarter, year or a
  set range, optionally limited to chosen categories.
- One pure evaluation function, fully unit tested; no side effects. The result names each matched policy, its action
  and why it matched.

### S2 — settings screens
- List by request kind and state, with duplicate, switch off, switch on and delete (draft only).
- An editor that lets HR set every part of a policy and review it before saving (layout for the card spec). Warn when two rows contradict each other
  (for example amount above 500 and below 100 in one group) and when an active policy with the same scope and
  conditions already exists.

### S3 — check on submit and show the result
- A shared server call "check this request" used by every request kind before it sends; block refuses with the policy
  message; warn stores the warning on the request and shows it to each approver in the approval view (T-0236).
- The requester sees the result before sending (live check on the form).
- The policy version used is stored with the request, so a later change of the policy does not change old results.

### S4 — audit and test bench
- Every change to a policy is audited (before / after). A test bench: HR fills sample facts and sees which policies match
  and why, before switching a policy on.

## Scope
- In: the four slices; the fact registry with the facts of T-0269 first; trips (T-0270) and advances add theirs when built.
- Out (do NOT do here): the request kinds themselves (T-0269, T-0270, advances); approval chains (T-0236); per-diem
  rates (T-0270 S3); paying anything (T-0177); a general rules engine for non-spend areas.

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/spend_policy/**` (new), the spend-policy routes under `backend/bins/api/src/routes/`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/settings/**` (spend policies section), mocks and i18n files

## Acceptance criteria
- [ ] S1: table-driven tests: AND inside a group, OR across groups, each comparison per fact type, empty scope, an
      employee outside the scope never matches, period totals over a month boundary.
- [ ] S1: the evaluator takes facts only; a test proves the crate has no dependency on any request crate.
- [ ] S2: a contradictory group shows the warning; a duplicate active policy shows the warning; a draft can be deleted, an active one cannot.
- [ ] S3: a blocked request is refused by the server even when the screen check is skipped (direct API call test).
- [ ] S3: a warned request carries the warning to every approver; changing the policy later does not change that warning.
- [ ] RLS and isolation test for each new table; only holders of the spend-settings right edit policies; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en in step, phone width, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-26 claude-research (for claude-orch): card created from round 3 of the capture read (new spend areas). Nothing built or run.
