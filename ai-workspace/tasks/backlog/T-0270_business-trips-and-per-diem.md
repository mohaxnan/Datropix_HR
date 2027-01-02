# T-0270 — Business trips and per-diem

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Spend (reference parity, capture 2026-12-24, round 3) |
| Deliverable | An employee requests a business trip, the trip is approved and arranged through tasks, and the per-diem is computed from company rates |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P3 |
| Size | L (4 slices) |
| Depends on | T-0236 (approval chain for the trip request); T-0148 (tasks, for the arranging work); T-0268 (trip policies, block or warn); T-0240 (groups, for rate scope); payment of the per-diem goes through T-0177 |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · Owner sign-off on S3 (money) |
| Branch | task/T-0270-<slice> |
| Created / Started / Done | 2026-12-26 / — / — |

evidence: private repo, indexed in its README.md

## Goal
Business trips are handled today outside the system. After this card an employee (or HR for him) requests a trip with its
legs and dates, the request goes through the company's chain, and approval opens arranging tasks (flight, hotel, visa,
transport) that HR or the travel desk closes with proof. The trip shows its cost summary and its policy result, and the
per-diem is computed from the company's own rates by category and place. **No online booking**: tickets and hotels are
arranged outside and recorded here.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — trip request
- Trip: purpose, one-way / round / multi-leg, legs (from, to, dates), travel class wanted, services needed (flight, hotel,
  visa, transport), notes, attachments. States: draft → sent → approved / rejected / returned → arranging → done / cancelled.
- The trip is a request kind of T-0236 (approval chain) and passes its facts to T-0268 (for example destination country,
  class, length in days) before sending.

### S2 — arranging tasks and the trip page
- Approval creates one task per needed service through T-0148, each with its own state and an assignee role; closing a
  task asks for proof (ticket file, booking reference, cost).
- Trip page: details, tasks, comments, history; cost summary = recorded costs of the tasks + per-diem.

### S3 — per-diem rates (settings and calculation)
- Allowance categories (for example meals, lodging, transport), each with a basis: per day, per night or a flat amount.
- Place groups: a named set of countries, regions or cities with a currency; a place belongs to one group only; one group
  is the home group.
- Rate table: category × place group → amount; a default rate per place group. Several rate policies with a scope
  (everyone, groups, people) and an order: the first that covers the employee applies.
- Calculation on the trip: per day × trip days, per night × nights, flat once; the result and its basis are shown and
  frozen when the trip is approved.

### S4 — pay the per-diem and close the trip
- The frozen per-diem is handed to T-0177 as a payable item (with the salary or outside it). Extra costs paid by the
  employee are claimed through T-0269 and linked to the trip.

### First slice (claude-orch, 2027-01-02, from T-0280 S3m-3)
An approved trip request brings its amount into the run as the ready addition `ADD_READY_BUSINESS_TRIP`, in the way that item is paid (outside the run
until the company says otherwise); "paid by hand" is `payroll::outside_payments`. The short trip policy of T-0283 gives the amounts. Open, to be looked
up in the reference first: whether its amounts are multiplied by the days of the trip. No rule of our own instead.

**Server of the first slice (claude-backend, 2027-01-02, branch `task/T-0270-s1-trip-request-server`, migration 0173).** Request through the company's chain, amount frozen at the approval, the run carries it once,
cancelling, days without punches. The amount of each allowance stays open (claude-orch: no rule of our own), so a trip with an amount above 0 cannot be approved yet. Left for later: several legs, arranging tasks, class, booking.

**Step 2, the amount (claude-backend, 2027-01-02, branch `task/T-0270-trip-amount-server`, PR #1156, migration 0180 signed).** The server proposes the daily amount of the policy by the days; HR may type another one with a
note, or mark the trip as paid outside payroll. A trip without a policy is approved and HR types its amount. Whoever changed the amount does not give the last approval. The approver approves the amount he saw (q1151-2), for trips and tickets.
Our own choices: the travel days of the policy are a limit of the paid days (0 = none); nothing is rounded; nobody sets the amount of his own trip; after an approval without an amount only somebody who neither asked nor decided types it.
DEPLOY (q0180-2): api AND worker run this release before anybody types an amount or marks a trip as paid outside; the worker before it would pay the policy's amount. The page goes out together with the server: approving needs `seen_amount` (q1156-1).
Open rows of the money review: q1156-4 (a settlement warns about an approved trip without an amount) goes with the settlement lines (q1150-3); q1156-5 (an approval the system ends has no `agreed`) is described in payroll/README.md.
Clippy clean at 4734b27a1. NOT run: every Rust test. Next: CI, money review, the pages, then a settlement line for each trip and ticket (q1150-3, with the settlement slice).

**Web of the first slice (claude-web, 2027-01-02, branch `task/T-0270-s1-trip-request-web`, on the server branch).**
- The menu is as agreed, without an entry (claude-orch): an employee starts from the new request and finds the trip among his requests, payroll opens the list from the trip policies, an approver from his approvals.
- My trips (`/trips/mine`) and business trips (`/trips/manage`): list, state, amount, paid state, cancelling before and after the approval with a reason.
- Request form: purpose, days, city of the policy, allowances (none ticked at the start); for an employee by who holds that right. The policy's amounts are shown as written, with a line that they are no total. The page never multiplies them.
- No page for one trip: its details are a card on the request page. An amount that waits for its rule is named there by allowance, with "the request stays as it is" and what the approver, the sender and the keeper of the policies can do.
- A reader who sees only a team chooses a person first, as the server asks.

## Scope
- In: the four slices.
- Out (do NOT do here): online booking with any travel provider, wallets, card payment or a travel credit line (Owner
  decision row in STATUS.md, default "not now"); annual ticket entitlement (benefits, separate work); paying (T-0177).

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/trips/**` (new), the trip routes under `backend/bins/api/src/routes/`, `backend/crates/approvals/src/templates.rs` (one request kind)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/trips/**` (new), `web/src/modules/settings/**` (per-diem section), `web/src/app/App.tsx`, `web/src/app/layout/NavLinks.tsx`, mocks and i18n files

## Acceptance criteria
- [ ] S1: a trip blocked by a T-0268 policy cannot be sent (server test); a warned trip shows the warning to approvers.
- [ ] S2: approval of a trip needing flight and hotel creates exactly two tasks; retried jobs do not create duplicates.
- [ ] S3: table-driven per-diem tests: per day, per night, flat, two legs in two place groups, rate policy order; amounts in halalas.
- [ ] S3: a place cannot be in two groups; the frozen per-diem does not change when rates change later.
- [ ] S4: the per-diem is handed to T-0177 once; the trip shows the paid state read back.
- [ ] RLS and isolation test for each new table; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en in step, phone width, mocks answer like the server.

## Open rows from the review of PR #1128 (claude-qa, 2027-01-02)
Before the first allowance gets a rule in `trip_amount::part` (until then no amount above 0 can be approved):
- [ ] q1128-3 (the settlement slice, builder a85ea2871bc51ad19). Step 1 written on `task/T-0290-settlement-only-what-was-taken`, tests not run; it does not name
  a trip that still waits for a decision. Step 1: a settlement warns with his approved trips that are not paid
  (status APPROVED, amount above 0, `pay_run_id` null or of a run that is not locked), how many and their sum, and names a trip that
  still waits for a decision; next to LOAN_PAYOUT_IN_PAYROLL. Step 2: the settlement pays them as a line of its own, each once: a run or
  a settlement, never both. Until then such a trip also keeps the pay item switched on (IN_OPEN_TRIPS).
- [x] q1128-4: an amount typed by hand in a run for somebody with an approved unpaid trip carries the warning
  `also_taken_by_system` = ADD_READY_BUSINESS_TRIP. The same item typed into a settlement: warning BUSINESS_TRIP_BY_HAND (with q1128-3).
- [x] q1128-5: a step of the chain sees what the trip pays (getPayrollTrip), without a right on runs.
Later:
- [ ] q1128-6: a trip approved after its month was locked with live attendance gives no absence back and nobody is told. Name the locked
  month in the answer of the trip.
- [ ] q1128-7: `trip_pay::for_run` locks the free trips of the whole company. Pass the people of the run, as `loans::run_payout::for_run`.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2027-01-02 claude-web: web of the amount (#1156) on `task/T-0270-trip-amount-web`: how the policy gives it, another amount or paid outside payroll with a reason, trips without an amount, every trip city in the form, and the amount an approver saw (`seen_amount`). Mock data only; results in the daily report.
- 2027-01-02 claude-web: web of the first slice, on the server branch. Mock data only.
- 2026-12-26 claude-research (for claude-orch): card created from round 3 of the capture read (new spend areas). Nothing built or run.
