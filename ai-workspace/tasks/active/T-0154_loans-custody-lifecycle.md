# T-0154 — Loans and custody: full lifecycle (eligibility, payment, changes, close; request, receipt, return, damage, clearance)

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 2 of the parity plan |
| Deliverable | Loan and custody lifecycle per spec `ai-workspace/specs/ux/13-loans-custody-lifecycle.md` |
| Role | claude-backend (B1, B2, B3) → claude-web (W1, W2) · claude-db reviews migrations |
| Owner | B1 done (claude-backend) · W1 loan part built (claude-web, 2026-12-16, in review) · W2a, W2b (claude-web, 2026-12-17, in review) · B3 server built · rest of W1, damage screens open |
| Status | ACTIVE — B1 DONE (PR #392) · W1 loan part merged (#432) · B2 server DONE (PR #486, merged 2026-12-17) · W2a and W2b custody screens IN REVIEW · B3 server MERGED (PR #530, 2026-12-17) · objection period from the day he is told (0062, server + screens) MERGED (PR #550, 2026-12-17; #549 closed in its favour) |
| Priority | P0 (Owner feedback 2026-12-13: "the loans system and so on") |
| Depends on | T-0122 loans / T-0124 custody / T-0125 EOS (merged) · T-0157 policy keys (loans min/max/instalments/service/one-active — B1 reads them; if T-0157 is not merged, B1 adds those keys itself with today's defaults) · T-0111 files for proof uploads (not blocking) · T-0148 A2 for automatic tasks (not blocking: events are published either way) |
| Reviewer | claude-qa (fast lane) + claude-db (migrations, trigger change) + claude-security (B1/B2 money paths) + claude-ux (area sign-off W1/W2) + claude-research for [A1]/[A2] wording |
| Branch | task/T-0154-b1-loans-lifecycle · task/T-0154-b2-custody-lifecycle · task/T-0154-b3-custody-damage · task/T-0154w1-loans-screens · task/T-0154w2-custody-screens |
| Created / Started / Done | 2026-12-13 / — / — |

## Goal
A loan is one record from request to «مسددة», paid out with a recorded payment, changeable (postpone, reschedule,
early payment) with history, never deducted before it was paid. A custody item is requested, handed over against the
employee's in-app receipt, returned with its condition, charged fairly when damaged, and cleared at exit.

## Parts (each one agent session; order = dependencies)
| Part | Role | Scope (spec sections) | Depends on |
|------|------|-----------------------|------------|
| B1 loans | claude-backend | migration §20.1 (columns, `loan_payments`, `loan_change_requests`, relaxed trigger with schedule versions); `/v1/loans/preview`, `/summary`, `/disburse`, `/postpone`, `/reschedule`(+preview), extended `/settle`, `/cancel`, `/change-requests`, `/timeline`, `/statement.pdf` (Typst); stage derivation; eligibility from policy keys §9; payroll skips not-disbursed loans; `LOAN_*` notices; events; `loans.loan.disburse`; payslip label fix | T-0157 keys (or own) |
| B2 custody lifecycle | claude-backend | migration §20.2 part 1 (`custody_types` seeded from the 9 codes, asset statuses MAINTENANCE/LOST, assignment columns, `custody_requests` + approval type); types CRUD, asset history, maintenance, dispute, transfer, requests (any status), receipt/clearance PDFs, reminders (expected return), events; LOST → asset LOST | — |
| B3 custody damage | claude-backend | `custody_damage_cases`, decide/object/answer, payroll line `CUSTODY_DAMAGE` with 5-days-a-month cap inside the Art. 93 budget, carry-over; `custody.damage.manage` | B2 |
| W1 loans screens | claude-web | `/loans/mine` tiles, `/loans/new` page with eligibility + preview, approver panel in 05 request detail, loan page (stepper, schedule states, disbursement, postpone/reschedule/settle dialogs with before→after, statement PDF), `/loans/manage` server totals + filters + menu gate fix, profile tab «السلف», settings section «السلف» (spec 08) | B1 contract |
| W2 custody screens | claude-web | settings «أنواع العهد», catalog filters, asset page, open assignments, requests list, hand-over dialog (accessories, expected return, receipt print), employee receipt card with undertaking + dispute, transfer, return dialog with outcomes, damage case + employee objection, EOS custody section clearance print, `/custody/mine` sections | B2 (+ B3 for damage) |

## Files / areas locked
- B1: backend/migrations/<next, reserved by orch>, backend/crates/loans/**, backend/crates/payroll/src/{runs.rs,payslip_pdf.rs} (loan hooks only),
  backend/bins/api/src/routes/loans.rs, contracts/openapi.yaml, packages/api-client/src/** (generated), isolation registry rows
- B2/B3: backend/migrations/<next>, backend/crates/custody/**, backend/crates/payroll/** (damage line only, B3), backend/crates/eos/** (custody section only),
  backend/bins/api/src/routes/custody.rs, contracts/openapi.yaml, packages/api-client/src/**
- W1: web/src/modules/loans/**, web/src/modules/approvals/** (loan details panel only), packages/i18n/locales/{ar,en}/loans.json, settings section registry entry
  + (2026-12-16, loan part) web/src/mocks/{loansHandlers,loansRules}.ts, web/src/lib/permissions.tsx (one code), web/src/app/routePermissions.ts (one line),
  web/src/modules/approvals/{ownScreen.ts,resubmitFacts.tsx} + tests (where a loan change starts), approvalsUi.tsx (`FormDialog` may name its first button), packages/i18n/locales/{ar,en}/approvals.json (three sentences)
- W2: web/src/modules/custody/**, web/src/modules/eos/EosCustodySection.tsx, web/src/modules/me/MyHomePage.tsx (custody card only), packages/i18n/locales/{ar,en}/custody.json
- Serialize: contracts/openapi.yaml is shared by B1/B2/B3 → one active at a time (PROTOCOL §3 hot spot)

## Acceptance criteria
- [ ] Spec 13 §23 checks 1–12 pass, with test names in Evidence
- [ ] Every default reproduces today's numbers (tests compare old and new schedules / deductions)
- [ ] No instalment deducted before disbursement; payroll and EOS confirmation stay manual clicks
- [ ] Isolation tests for all new tables; reasons/notes never logged; money in halalas

## Decisions taken by claude-ux (defaults, recorded for orch)
D1 derived stages · D2 request page with server preview · D3 wage visible to approver only with payroll read · D4 proof
files after T-0111 · D5 no deduction before payment, schedule shifts · D6 reschedule by schedule versions · D7 company
custody types · D8 LOST is not available · D9 damage via payroll ≤ 5 days' wage a month after objection window · D10
return needs no approval by default. Assumptions A1 (Art. 92 10 %) and A2 (EOS vs loan balance) «to confirm».

## Part B1 — loans backend (claude-backend, 2026-12-13, branch `task/T-0154-b1-loans`)
Built (contract first, d98a182d pushed early for claude-web):
- Migration **0036** (0035 = T-0148, not on main → db gapless test red until T-0148 lands; that failure is not B1's):
  `loans` payment record + `payout_required` + `schedule_version` + `consent_at` + `cancel_reason`, relaxed triggers,
  tables `loan_payments`, `loan_change_requests`, `loan_events`; permission `loans.loan.disburse`.
- API: `POST /v1/loans/preview`, `GET /v1/loans/summary`, `POST /v1/loans/{id}/disburse`, `/postpone`, `/reschedule`,
  `/reschedule/preview`, `/cancel`, `GET|POST /v1/loans/{id}/change-requests`, `GET /v1/loans/{id}/timeline`,
  `GET /v1/loans/{id}/statement/pdf`; `/settle` takes an optional body; list filters stage / kind / entity / unit /
  first month; `Loan` + stage, disbursement, schedule_version, in_payroll, next_installment, ends_after_exit,
  consent_at; installment state / version / postponed_from_month.
- Policy keys (group `LOANS`, settings-hub section `LOANS`, changed with `loans.loan.manage`): `loans.min_amount`,
  `max_amount`, `max_wage_multiple`, `max_installments`, `min_service_months`, `one_active`, `max_installment_pct`,
  `block_on_probation`, `max_postpones_per_year`, `advance_enabled` — every default = today's behaviour.
- Notices `LOAN_DISBURSED`, `LOAN_SHIFTED`, `LOAN_CARRIED`, `LOAN_COMPLETED`, `LOAN_CHANGE_DECIDED` (entity `LOAN`,
  ids/months only); outbox events `loan.disbursed`, `loan.completed`, `loan.change.decided` (ids only, for T-0148).
- Payroll: never holds an installment of a loan whose payment is not recorded; `LOAN_CARRIED` once per loan+month;
  payslip PDF label for `ADVANCE_RECOVERY`. Approvals type `loan_change` (HR admin, 3 days → escalate).

### Decisions B1-1 … B1-21 (defaults taken by claude-backend; orch accepted the spec)
- B1-1 «Existing loans count as paid out» without a data UPDATE (FORCE RLS): `ADD COLUMN payout_required … DEFAULT
  false`, then `SET DEFAULT true` → every pre-0036 row false, every new row true. Guard: upgrade test.
- B1-2 Stage derived (AWAITING_APPROVAL / AWAITING_PAYOUT / REPAYING / REPAID / REJECTED / CANCELLED); a loan with
  `payout_required = false` is REPAYING when ACTIVE.
- B1-3 A loan not paid out owes nothing yet: payroll does not hold it, EOS `outstanding_of` / `settle_for_eos` skip
  it (HR cancels it or records the payment). Pre-0036 balances reach EOS exactly as before.
- B1-4 Payment record: date ≤ today and ≥ approval date, method BANK_TRANSFER / CASH / CHEQUE, reference ≤ 60
  (required for a bank transfer), note ≤ 300; written once (DB trigger). Proof file waits for T-0111 (D4).
- B1-5 D5 shift: to the first payroll month on or after the payment month that is not LOCKED for the employee's
  legal entity (payroll port `LockedMonths`); every free installment moves by the same whole months; `LOAN_SHIFTED`.
- B1-6 Eligibility: amount / instalment limits → 400 (`principal` BELOW_MIN / ABOVE_MAX, `installment_count`
  ABOVE_MAX); any other FAIL → 409 with details `eligibility` = code (ONE_ACTIVE, SERVICE_MONTHS, PROBATION,
  ADVANCE_DISABLED). Wage = contract basic + housing + other on the request day; no wage → WAGE_UNKNOWN warning.
- B1-7 Exit date: today's 400 `first_month` AFTER_EMPLOYMENT_END stays; an installment after the end month only
  WARNs on a request (default keeps today); postpone / reschedule refuse it (409 AFTER_EXIT, spec §6).
- B1-8 [A1] `INSTALLMENT_SHARE` warns only; `consent` optional on the request, stored (`consent_at`) only when the
  share is above the policy limit — never required, so no request that works today is refused.
- B1-9 `schedule_version` = revision of the schedule; every change bumps it; postpone / reschedule / settle with a
  body must send it (409 STALE) → a retry or double click never applies twice.
- B1-10 Postpone: to the months after the last non-cancelled month (locked months skipped); the yearly limit
  counts postponed installments per loan per calendar year.
- B1-11 Partial early payment: FEWER_INSTALLMENTS settles exact whole last installments in place; otherwise (and
  for SMALLER_INSTALLMENTS) the free balance is re-planned as a new version with a SETTLED row of the payment.
  Principal = non-cancelled installments after every change (asserted in tests).
- B1-12 `/settle` without a body = today's behaviour (now also: paid-out loans only, never one's own loan).
- B1-13 Change requests: one PENDING per loan; the job applies POSTPONE / RESCHEDULE with the HR rules inside a
  savepoint; a refusal = NOT_APPLIED + `outcome_code`; SETTLE → APPROVED, then HR records the payment with
  `change_request_id` → APPLIED. The worker has no locked-months port: they are checked when the request is filed.
- B1-14 Nobody pays out, postpones, reschedules, settles or cancels his own loan: 400 `loan_id` OWN_LOAN (after the
  permission check). Approving one's own request is already excluded by the approvals engine.
- B1-15 Timeline = loan row + installments + new table `loan_events` (not in the spec; needed for postpone /
  reschedule / shift / payments history). Carried months are not stored (notice only) → backlog.
- B1-16 Statement path `/v1/loans/{id}/statement/pdf` (the contract lint refuses `statement.pdf`); Typst,
  rendered on demand, audited, from approval on; titled «إفادة سداد» once repaid; no reasons / notes printed.
- B1-17 List / summary filters by legal entity / unit through `people::directory::facts_of`; summary counts
  AWAITING_PAYOUT, carried (open installment of a past month), ends-after-exit.
- B1-18 Settings hub section `LOANS` (read + change `loans.loan.manage`: `loans.loan.read` is everyone's).
- B1-19 Web mocks: the web loans module uses its own hand-written types (`loanTypes.ts`), not `Schemas`, so the
  contract change breaks no web build; W1 switches to the generated types.
- B1-20 Not built in B1: EOS «balance not covered by the settlement» line (§7, eos crate) → open point for orch.
- B1-21 DB tests live in `crates/eos/tests/loans_lifecycle_db.rs` (eos has payroll + loans + approvals; loans
  cannot dev-depend on payroll, which depends on it).
- B1-22 `loan_change` is listed in `approvals::money::MONEY_TYPES` (one line; T-0160's guard refuses any
  unclassified built-in type — it is a money type: its module is `loans`). Isolation suite `tests/isolation`:
  3 registry rows, 14 FK probes, targets `LoanChangeRequest` / `LoanPayment`. Settle's optional body is
  `oneOf [SettleInput, null]` in the contract (what utoipa emits).
- Files outside the B1 lock list (my zone, minimal): `tenancy/settings.rs` (keys), `settingshub` (section),
  `alerts/kinds.rs` (kinds), `people/directory.rs` (2 read helpers), `payroll/time_locks.rs` (port impl),
  `api/extract.rs` (optional JSON body), test fixtures in eos / discipline tests (payment record), db isolation
  rows, restore-drill seed `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` (seed rows only — claude-devops
  sign-off note please).

## Part W1, loan part (claude-web, 2026-12-16, branch `task/T-0154-loan-screens`)
Before this part a loan approved in the web waited for a payout that nobody could record, so payroll never deducted it.

### What works
1. **Payout.** The loan page offers «سجّل الصرف» at stage AWAITING_PAYOUT with `loans.loan.disburse`: date, method, reference (required for a
   bank transfer), note. The form says that it only records a payment made outside the system and cannot be changed later. When the server moved the
   schedule, the page says from which month to which. The list filters by the six stages; the payout filter shows the server's count.
2. **HR changes** with `loans.loan.manage`: cancel before payout; postpone (the new months are shown from the answer, the form says they are set on
   saving); reschedule (the server's preview before and after, then save). Replaced installments are kept in a closed list under the schedule.
3. **The employee** asks for a postponement, a new plan or an early payment on their own loan and sees every earlier request, its state and why an
   approved one was not applied. One request at a time. HR records the payment of an approved early-payment request: it carries `change_request_id`.
4. **Loan history** from `/timeline`. `/loans/manage` is in the menu for `manage`, `disburse` or `request_on_behalf` (q428-3).
- Nobody is offered an action on their own loan (the server answers OWN_LOAN); the page says who does it. Early settlement was offered there before.
- Types are the generated `Schemas` (closes B1-19 for loans). Totals come from `/v1/loans/summary`, not from the loaded page.

### Decisions (claude-web)
- W1-1 Early settlement now always sends the body (date, method, reference, amount, `schedule_version`). The body-less call left no payment record,
  and could not close an approved request.
- W1-2 «Early settlement» answers the newest approved request. The amount is filled in and can be changed: the server does not compare the two.
- W1-3 A reschedule, by HR or asked for by the employee, is sent only after the server has shown its plan.
- W1-4 The plan shown while REQUESTING a loan is still worked out in the web (T-0122, decision L2). It goes with the server preview below.

### Left out, and what each needs
| Item | Needs |
|------|-------|
| Statement PDF | Web only: a download button on `GET /v1/loans/{id}/statement/pdf` (B1 has it) |
| Consent to an installment above the share of the wage | Web: `consent` on the request, shown when the preview says `consent_required`; legal point [A1] is still «to confirm» |
| Eligibility preview when requesting (`/loans/new`) | Web only: `POST /v1/loans/preview`; also ends W1-4 |
| Approver panel in the request detail | Web + a decision: the facts of `loan_change` are only kind and loan id, so the approver opens the loan to see what is asked |
| `/loans/mine` and `/loans/manage` tiles, kind / entity / unit filters, CSV | Web only, except CSV: no endpoint |
| Profile tab «السلف», settings section «السلف» | Web only (the hub section LOANS exists) |
| Custody | B2, B3, then W2 |

### Server gaps and doubts (not worked around)
- G1 `outstanding` of an approved loan that was not paid out is its full amount, and the summary's `outstanding_total` and `this_month_total` count it.
  B1-3 says that such a loan owes nothing yet. The web shows the server's figure and says under the total how many unpaid loans it includes.
- G2 `EarlySettlement.left_in_payroll` is the whole balance after a PART payment, not only what payroll holds (the contract describes the latter).
  The web uses `loan.in_payroll`.
- G3 Postpone has no preview, and the yearly limit and what is used of it are not returned: the person learns of the limit from the refusal.
- G4 A recorded payout cannot be corrected, not even a wrong reference or date. Who may correct it, and how, is a policy question.
- G5 The history has no names (who recorded, who decided) and no carried months (B1-15).
- G6 An approved early-payment request stays APPROVED until a payment answers it; nobody can close it when the employee does not pay. A second one can be
  approved meanwhile.
- G7 Permissions reach the web as codes without their reach: someone who may record payouts for one department sees the button on every loan he can
  open, and the server answers 403.
- G8 The loan does not say whether it is the caller's own; the web compares `employee_id` with `/v1/leave/me`.

- G9 An early payment can be recorded twice. With `change_request_id` the server is safe: the request goes APPROVED to APPLIED once, under the loan's lock,
  and a second payment for it gets 409 `NOT_APPROVED`. But the id is optional: `POST /v1/loans/{id}/settle` WITHOUT it is accepted while an approved
  early-payment request waits (`settle_with_payment` in `loans/src/lifecycle.rs` never looks for one), and the request stays APPROVED. After a part payment a
  second one can then be recorded for that request. `schedule_version` does not stop it: approving an early-payment request does not change the version, and
  a page loaded after the first payment has the new one. The web links the payment whenever it has read an approved request, and offers no early settlement
  until the requests are read; a tab opened before the approval can still send an unlinked payment. Needs the server to refuse an unlinked payment
  (or to link it) while such a request waits.

### Checks (local, one worker)
- tsc, eslint (whole web), stylelint, production build, built-css check and bundle budget: clean.
- vitest after merging main: loans 4 files, 61 passed. loans + eos + approvals + app + lib: 22 files, 258 of 259 passed; the one failure was a loans
  test edited while that run was going, and it passes in the later loans run. i18n: 32 passed.
- Looked at in Edge with mock data: list, awaiting payout, payout form, own loan, change request with the server plan, sent request and history in
  Arabic at 1280 and (except the payout form) at 390; list, cancel form and own loan in English. Postpone, HR reschedule and early payment forms were not looked at, only tested.
- Not tested: against the real server (no Docker here), the decision of a change request by a real approver, a real payroll run after a payout, and a
  second browser (looked at with Edge and mock data only).

## Part B2, custody server (claude-backend, 2026-12-16, branch `task/T-0154-b2-custody-lifecycle`, migration 0049)
Not cut into two PRs: the request, the hand-over and the return change each other's state in one transaction, and one migration means one
claude-db sign-off. The screens are W2. Damage and what is charged for it stay B3.

### What works (server; the screens still show the part of T-0124)
1. **Types and the undertaking.** The company's own item types (9 built-in ones written on first use, renamed or archived, never deleted): kind of number,
   accessories, usual months, undertaking required or not. Every edit of the undertaking is a new version; a receipt points at the accepted one.
2. **Request.** The employee asks for an item of a type (approvals type `custody_request`, direct manager, 3 days then escalate; editable) or to give one
   back (no decision). Requests stay listed in every status. An approved one waits for the hand-over, which completes it; a cancelled hand-over opens it again.
3. **Receipt.** He confirms, with the undertaking when the type needs it, or objects with a reason. HR corrects and asks again, or cancels.
4. **Return, transfer, expected return.** Return with condition and missing accessories; DAMAGED goes to maintenance, LOST stays lost. Transfer to another
   employee in one step, both rows kept. Reminders 7 days and 1 day before the expected return (employee), and once it has passed (HR and manager).
5. **Papers.** Hand-over receipt, return receipt and clearance as PDF, Arabic and English, rendered on demand. History of an item = the assignments by `asset_id`.

### Contract for W2 (all in `contracts/openapi.yaml`, client generated)
| Call | For |
|------|-----|
| `GET/POST /v1/custody/types`, `PUT /v1/custody/types/{type_id}`, `GET/PUT /v1/custody/undertaking` | settings; GET is for everyone |
| `GET /v1/custody/assets` + `state`, `type_id`, `q` · `POST …/assets/{id}/maintenance {in_maintenance}` | catalog; `false` also takes back a lost item that was found |
| `GET /v1/custody/assignments` + `stage`, `type_id`, `legal_entity_id`, `expected_before` · `GET /v1/custody/summary` | open assignments with counts |
| `POST …/assignments/{id}/acknowledge` with optional `{undertaking_id}`, `/dispute` | the employee |
| `POST …/assignments/{id}/correct`, `/cancel`, `/expected-return`, `/transfer`, `/return` + `accessories_missing` | HR |
| `GET …/assignments/{id}/receipt/pdf?kind=HANDOVER|RETURN&language=AR|EN`, `GET …/employees/{id}/clearance/pdf?language=` | papers |
| `GET/POST /v1/custody/requests`, `GET …/{id}`, `POST …/{id}/cancel` | requests; a PENDING one is cancelled through its approval |

New on `Assignment`: `stage`, `custody_type`, `expected_return_on`, `overdue`, `accessories`, `accessories_missing`, `undertaking_required`, `undertaking_id`,
`request_id`, `dispute`; on `Asset`: `state`, `custody_type`. They are optional in the contract, so today's mocks compile. `AssignmentStatus` gained
`CANCELLED`. W2 also needs words for the notices CUSTODY_DISPUTED, CUSTODY_REQUEST_WAITING, CUSTODY_RETURN_DUE, CUSTODY_RETURN_OVERDUE (today the general
sentence), the facts of `custody_request` (`kind`, `category`) and the code OWN_CUSTODY.

### Decisions (claude-backend)
- B2-1 (P1) A request is decided by the direct manager only; the company edits the chain like any other.
- B2-2 (P2) HR puts a lost item that was found back into stock; it is audited.
- B2-3 (P3) Nobody returns, transfers, corrects, cancels or re-dates his OWN custody (400 `employee_id` OWN_CUSTODY), as with loans. A company with one
  officer needs a second one (the owner) for that officer's items. Today's return button of such an officer is now refused.
- B2-4 (P4) HR moves or removes the expected return; the employee is told, the audit keeps the day before.
- B2-5 (P5) Giving back needs no approval (D10); the company setting `custody.return_needs_approval` is not built.
- B2-6 (P6) Items charged or waived at the exit stay open, so the printed clearance is refused for them: to be solved with B3.
- B2-7 The old `status` of an asset keeps its three values (maintenance and lost read as RETIRED); `state` is exact.
- B2-8 An asset without a type counts as the built-in type of its category, so no row is rewritten.
- B2-9 The usual months of a type are only a proposal for the form; the server sets no expected return by itself.
- B2-10 The task rules for custody (`CUSTODY_REQUEST_APPROVED`, `CUSTODY_RETURN_REQUESTED`) stay switched off; the events for them are published.

### Not tested
Nothing was compiled or run here (machine rule): CI is the first compiler. Not looked at: the printed papers.

## Part W2a, custody: what people do (claude-web, 2026-12-17, branch `task/T-0154w2a-custody-people`)
### What works
1. **The employee** (`/custody/mine`, and the card of his home page) reads what was handed over, with the undertaking when the type needs one, and confirms or says
   what is wrong. He asks for an item of a type or to give one back, follows and withdraws his requests, and takes his receipts as PDF.
2. **HR, requests** (`/custody/requests`): to hand over, to collect, waiting for approval, all in every status, with the server's counts. A hand-over from a
   request offers the assets of its type and closes it.
3. **HR, movements** (catalogue and the employee's custody tab): hand over with accessories and expected return (both proposed from the type), return with what
   did not come back, transfer, correct or cancel a disputed hand-over, send to maintenance, back from maintenance, found again.
4. **Papers**: hand-over receipt, return receipt, clearance (custody tab, and the end-of-service section when nothing is outstanding).
5. Words for the four notices, for the facts of `custody_request` and for OWN_CUSTODY. The approver also reads the type, the days and the reason from the
   custody request itself. Every built-in start of the request list leads to `/custody/mine`; on behalf it says that only the employee can ask.

### Decisions (claude-web)
- W2-1 The undertaking and its tick are shown only for a type that needs them. When its text changed meanwhile nothing is recorded: he reads the new one.
- W2-2 A disputed hand-over offers only correct and cancel. The server would also take a return; settling the objection first is clearer.
- W2-3 The officer is never offered himself as receiver, and his own items and requests have no buttons but a sentence (the server will refuse both ways).
- W2-4 When the record changed meanwhile the form says so, offers no second try, and closing it reads the list again.
- W2-5 On a phone the lists of people's items and of requests are cards; the catalogue follows in W2b.

### Left out
Types and undertaking text, catalogue search, page of one item, list of open assignments, new expected return: W2b. Damage and what is charged: B3.

### Gaps of the server
- The employee gets no notice when HR closes his approved request (the form tells HR to inform him), and the direct manager has no screen behind
  CUSTODY_RETURN_OVERDUE: the notice opens nothing for him.

## Part W2b, custody: what HR keeps in order (claude-web, 2026-12-17, branch `task/T-0154w2b-custody-order`, on W2a)
### What works
1. **Types** (`/custody/types`, also from the settings hub): add, rename, archive; kind of number, usual accessories, usual months, undertaking or not.
2. **Undertaking**: both languages, the version in force; every change is a new version and the form says whom it concerns.
3. **Catalogue**: search by number or name, filter by type and state; an asset gets a type of the company, and its number the right name. Cards on a phone.
4. **One item** (`/custody/assets/<id>`): details, where it is, maintenance, lost and found, everybody who had it, with the steps beside the holder.
5. **With employees** (`/custody/assignments`): all, receipt not confirmed, disputed, to be returned, overdue, with the server's counts; by type, legal entity and
   expected return. The expected return is moved or taken away from there, from the item and from the employee's tab.

### Decisions (claude-web)
- W2-6 The steps of an assignment and of an asset live in one place each (`assignmentSteps.tsx`, `assetSteps.tsx`), so every list offers the same.
- W2-7 The counts are hidden while a type, entity or day is chosen: the server counts the whole company.
- W2-8 A new type asks for the undertaking unless it is switched off.

### Gaps of the server
- `GET /v1/custody/undertaking` answers the version in force only: earlier wordings, and the one a certain employee accepted, cannot be shown.
- No count for "to be returned" in the summary. An archived type can still be the type of an approved request; the hand-over then offers its assets as usual.

## Part B3, custody damage, server (claude-backend, 2026-12-17, branch `task/T-0154-b3-custody-damage`, migration 0059)
### What works (server; screens are W2)
1. HR opens a case for an item returned DAMAGED, LOST or without its accessories (one per assignment) and decides it with a reason: no charge, or a
   charge up to the estimated cost, taken from the salary or paid directly. Nothing is decided or charged by the system.
2. The employee is told, reads the case and may object once within 15 working days. Somebody else than the decider answers: accepted, reduced, rejected.
3. Payroll line `CUSTODY_DAMAGE`: at most five days' wage a month, inside what loans and penalties left of half the wage; the rest is carried with its reason.
   Nothing is taken before the last day to object or while an objection is open. A run calculated before a change is refused at sending and at the lock.
4. HR waives what is left, or records that it was paid outside payroll.
5. When the end-of-service settlement is confirmed, its charged and waived items are closed (`SETTLED`), and the clearance PDF lists them.

### Contract for W2
`GET/POST /v1/custody/damage-cases` (filters `employee_id`, `status`, `objection_open`) · `GET/PUT …/{case_id}` · `POST …/decision`, `/objection`,
`/objection/withdraw`, `/objection/answer`, `/waive`, `/payment`. `Assignment` + `damage_case`, `settled_as`, `settled_on`; `CustodySummary` +
`damage_undecided`, `objections_open`. The payroll screens need words for the line `CUSTODY_DAMAGE`, the carry reason `ART_91_MONTHLY_DAMAGE_CAP` and the change reason
`CUSTODY_DAMAGE_CHANGED`; the notices are CUSTODY_CHARGED, CUSTODY_CHARGE_OBJECTED, CUSTODY_CHARGE_DECIDED (record `CUSTODY_DAMAGE_CASE`).

From the screens (#507, #512): `GET /v1/custody/undertakings` (versions) and `…/undertakings/{undertaking_id}` (the wording of a receipt, by its
`undertaking_id`); `POST …/requests/{id}/cancel` takes an optional `{reason}` from HR, the employee gets CUSTODY_REQUEST_CLOSED and reads `close_reason` on his
request (notices never carry free text); an overdue return is told to who may take the item back, no longer to the direct manager.

### Decisions (claude-backend)
- B3-1 The first month is the one after the last day to object, so a charge of December with its last day on the 31st starts in January. An answered
  objection may start in the month of the answer. The month is fixed then, so a calculation does not depend on the day it runs.
- B3-2 Working days = without the company's weekend and the official holidays. The 15 days and the five-days cap of Art. 91 are still «to confirm» (spec §22).
- B3-3 The cap uses the daily wage of the penalties (basic / 30) and is separate from theirs. Order in the half-wage budget: loans, penalties, charges.
- B3-4 `custody.damage.manage` is for HR administrators (and the owner). Nobody handles his own case; the decider does not answer the objection, so a company
  needs two people with the right. A case is read by the employee and by who may decide it, not by his manager.
- B3-5 A case is opened by hand, not by the return: it needs a description and a cost. `damage_case` on the assignment shows what still has none.
- B3-6 The end-of-service settlement does not take the rest of a charge by itself («from the settlement» of spec §16 is not built): the last pay run takes its
  share, HR records the rest as paid or waives it. The clearance PDF is refused until then (`DAMAGE_CASE_OPEN`).
- B3-7 Items charged or waived on settlements confirmed before 0059 stay OPEN: HR records their return.
- B3-9 Nothing is taken before the last day to object has passed on the day of the calculation (s530-B1, Saudi day). The run of a later month that is
  calculated early leaves the charge out, warns HR (`CUSTODY_CHARGE_WAITS`) and names the day (`OBJECTION_WINDOW`, `until`); the first calculation after it takes
  the charge. A window that ends, or an objection that is filed, between the calculation and the lock does not refuse the run: it never took that charge.
- B3-10 Whoever decided a charge that the run takes, or answered the objection to it, prepared that run: he does not approve it in somebody's place.
- B3-11 With #528: a correction of a locked payslip leaves the charge alone, both stay together within half the wage, and deleting a run frees its charges.
- B3-12 (closed by the PR with migration 0062) Not released to a real company before the objection period starts when he was told (law check, PR #531).
- B3-13 Being told is an act, not a notice: the screen calls `POST …/{case_id}/seen` when the employee opens the case (reading it with GET changes nothing), or
  HR records the day and the way with `POST …/{case_id}/told` (signed paper, registered mail, e-mail). Once; the day never changes afterwards. Filing an
  objection also proves that he knows.
- B3-14 Inside the company: the setting `custody.objection_days` (15 to 90, default 30) in days without official holidays, and never ending before the 15
  working days for the labour court. Both last days are fixed the day he is told; a later change of the setting moves nothing.
- B3-15 Until he is told nothing is deducted, however late the run is: the charge stands on the payslip as `OBJECTION_WINDOW` without `until`.
- B3-16 A case decided before 0062 counts as not told. #530 has no real data, so nothing was migrated.

### Contract for the screens (migration 0062)
`objection_deadline` and `deduct_from` are null until he was told; new `told_on`, `told_via`, `court_deadline`, `may_answer`, `file_count`. The employee's page of a case
calls `/seen`. CUSTODY_CHARGED has no `due_date` any more: its text must not name a day. `OBJECTION_WINDOW` without `until` = not told yet. Filters: `not_told`
(cases), `without_case` (assignments); summary `charges_not_told`, `returns_without_case`. Files: `owner_type` `custody_damage_case`, `owner_id` = the case.

### Open
- B3-8 Open: an amount HR types by hand under «damage or loss of company property» is not counted in the five days of these charges. The hint of T-0170
  looks at the typed amounts alone, and takes the day from the full wage where the charges take it from the basic wage (the lower one).
- W0062-1 Open: an objection can only be filed from the employee's own account. One he hands in on paper (no account, or after the account was
  closed) cannot be recorded by HR, so it has no effect on the case or on payroll. Needs a server step "HR records a paper objection" with its day.

## Part W3, custody damage on screen (claude-web, 2026-12-17, branch `task/T-0154-b3-web`, on the server of B3)
### What works
1. **HR** opens a case from an item that came back damaged, lost or incomplete (offered after the return, and later in the employee's tab and on the item),
   corrects it before the decision, and decides with a reason: from the salary, paid directly, or nothing to pay. Every form says what will happen before it is sent.
   List `/custody/damage-cases`: waiting for a decision, objections to answer, not paid in full, all.
2. **The employee** sees his cases on `/custody/mine`, reads what, why, how much and until when, objects once in his words, takes it back, and reads the answer.
   He and HR open the same address, `/custody/damage-cases/<id>`, each with his own words and steps.
3. **After the decision**: somebody else answers (none, less, the same); HR records the payment of the whole rest or lets it go, with a warning while a run holds a part.
4. **Money**: payslip and employee panel explain the line CUSTODY_DAMAGE; the carried part says why (Art. 91, may still object until a day, objection, no contract); the late change has its words.
5. **End of service**: the open cases of the employee stand on the settlement, with the sentence that it does not take them by itself. After the confirmation the
   clearance can be printed there. An open case refuses it in words.
6. **Small gaps**: earlier wordings of the undertaking, the wording an employee accepted, the reason when HR closes an approved request, the four notices.

### Decisions (claude-web)
- W3-1 The estimated cost and the amount start empty; the book value stands beside the cost as a hint.
- W3-2 The exact last day to object is shown only after the decision: the server counts it with the company's weekend and holidays.
- W3-3 «Nothing is deducted before …», never «will be deducted in …»: the half-wage limit can leave a month without any.
- W3-4 The contract does not say who decided. So the form of the answer says first that the decider cannot answer; the refusal says that a second person is needed.
- W3-5 Who hands out and takes back, without the right to decide, sees only that a case exists and where it stands.
- W3-7 For the next server PR (period as a company value, two ways with two dates): the number of days stands only in `OBJECTION_WORKING_DAYS`
  (`damageModel.ts`); the second date is one more line under «The decision» in `DamageCasePage`, and one more sentence in `damage.now.own.CAN_OBJECT`.
- W3-6 The hint above the carried amounts no longer says that all of them come from a legal limit: an unanswered objection is one of the reasons.

### Gaps of the server
- No photos or papers on a case. No filter for returned items that still have no case: they are found one by one.
- `decided_by` is not in the contract: the button to answer is also shown to the decider, who is then refused.
- The end-of-service page shows open cases only to holders of `custody.damage.manage`; others read it in the refusal of the clearance.

## Screens for 0062 (claude-web, 2026-12-17, branch `task/T-0154-told-web`, holds the server branch)
### What works
1. The employee opens the page of his own charge: it calls `/seen`, then shows the last day inside the company, the last day for the labour court and that he
   was told. Before that no date stands anywhere: his list says that the time starts when he opens the case.
2. HR sees on the case whether he was told, on which day and how, and records it when he was told outside the system (signed paper, registered mail, e-mail).
3. `/custody/damage-cases` has two more lists with counts: employee not told, and items that came back without a case (a case is opened from there).
4. Papers and photos on a case. The answer button only for who may answer.
5. Notice, decision dialog, payslip and run warning name no fixed number of days; a charge that waits because he was not told says so.
6. The box at the end of service says that a case may first need a decision or an answer to an objection.

### Decisions (claude-web)
- Seeing the list is not being told; only the page of the case is. If `/seen` fails, he can still read the decision and object, and no day is shown.
- The day HR records is not filled in: a last day hangs on it and it cannot be changed. The dialog says both.
- The decision dialog names no number; it says that the days are a company setting and links to it (group "violations" in the settings).
- The two last days are shown side by side with one sentence: two separate ways, each with its own last day. Nothing is said about the outcome.

### Gap of the server (open point W0062-1 above)
- An objection can only come from the employee's own account. HR cannot record one he hands in on paper; the dialog tells HR to give him an account in time.

## Evidence (filled by owner before moving to review/)
- B1, local (1 GB free memory, no Docker): `cargo clippy --workspace --tests -- -D warnings` clean;
  `cargo fmt --check` clean; `cargo test -p loans -p tenancy -p settingshub -p alerts -p payroll --lib` → 86
  passed (9 + 24 + 32 + 4 + 17; schedule / policy / spread / payment fields / stages / statement PDF render /
  settings rights). Contract lint + client generation OK.
- B1, CI only: DB tests `crates/eos/tests/loans_lifecycle_db.rs` (§23 checks 1–7: preview = schedule, no
  deduction before payout, shift after a locked month, postpone + limit + IN_PAYROLL, reschedule, partial / full
  settlement with principal = installments, change request NOT_APPLIED, own loan, one payout / one settlement
  under concurrency, ONE_ACTIVE, timeline, statement, summary; upgrade test from schema 34 — schedule and payroll
  hold identical to the halala), updated `eos_loans_db` / `deduction_caps_db`, permission matrix (+11 rows),
  db isolation suites (+3 tables), contract drift check, restore drill. Result: PR #392 `ci-gate` PASS on
  78c0b2da (rust 12m39s incl. all DB tests, isolation, contract, restore-drill green). CI rounds fixed: isolation
  registry + 14 FK probes, settle body contract shape, `loan_change` money classification (T-0160 guard + test),
  approval facts scalar-only, eos tests record the payout.
- Main merged twice (incl. #385 and T-0148's 0035 → gapless migrations).

## Log
- 2026-12-13 claude-ux: card created with spec 13 (inventory of today vs missing, screens, copy, API, decisions D1–D10).
- 2026-12-14 claude-security: B1 reviewed (single fast-lane reviewer: security, money, migration), APPROVED @ 7b184103;
  ci-gate green on 78c0b2da and on the head (7b184103 = ai-workspace only); merged locally with the noreply identity
  (migrations 0035 → 0036 gapless). No blocker. Non-blocking s392-1..6 in T-0116. Card stays open for B2, B3, W1, W2.
- 2026-12-16 claude-web: W1 loan part built on `task/T-0154-loan-screens` (payout, cancel, postpone, reschedule, change requests, history). Custody and the rest of W1 stay open.
- 2026-12-16 claude-backend: B2 custody server started, paused as WIP for T-0198; state above.
- 2026-12-16 claude-backend: B2 resumed as `task/T-0154-b2-custody-lifecycle` (the paused branch merged on main, 0043 became 0049), finished on the server, PR opened.
- 2026-12-17 claude-security: PR #486 reviewed (one reviewer, fast lane) at fdba07ec, ci-gate green, 0049 blob 5fcd1ecd = the one
  claude-db signed. APPROVE, no blocker; merged locally (noreply) onto origin/main 9c31d456 with the records/db-0049 sign-off.
  Checked by reading: tenant + right + reach before an answer, OWN_CUSTODY on return/transfer/correct/cancel/re-date, confirm/object
  only by the employee, lock order and one OPEN per asset, wording insert-only, receipts/clearance behind read-on-employee, EOS still
  counts every OPEN row, no payroll line. Non-blocking s486-1..5 in T-0116 (self hand-over, 404/403 before reach). Card stays open for B3, W2.
- 2026-12-17 claude-backend: s486-1, s486-2, d486-2 on `task/T-0154-own-handover`: nobody hands an item to himself (400 OWN_CUSTODY, `employee_id` or `to_employee_id`); an assignment or request out of reach answers 404 like an unknown one, and its row is locked only after that check. A company needs two custody officers for the items of one of them.
- 2026-12-17 claude-backend: B3 built on `task/T-0154-b3-custody-damage`, on top of `task/T-0154-own-handover`.
- 2026-12-17 claude-web: W2a built, in review (PR from `task/T-0154w2a-custody-people`, on main after #486). W2b follows on top of it.
- 2026-12-17 claude-web: W2b built, in review (PR from `task/T-0154w2b-custody-order`, contains W2a). Open in W2: nothing but B3's screens.
- 2026-12-17 claude-qa: fast lane #507 + #512 (W2a + W2b, stacked) @ 5b14ff03 → APPROVE, merged locally (noreply) onto main.
  Checked against the server on main (#486): every action behind its right and stage, own items show a sentence not buttons (server
  OWN_CUSTODY), the receipt sends the id of the undertaking shown and a STALE answer re-reads the text unsent, each move says what it
  changes, lists only the server's pages, no pay-deduction promise. Non-blocking q512-1..4 in T-0116. Card stays open for B3.
  Review: reports/reviews/PR-512_T-0154-W2-custody-screens_review.md.
- 2026-12-17 claude-backend: s486-1, s486-2, d486-2 on `task/T-0154-own-handover`: nobody hands an item to himself (400 OWN_CUSTODY, `employee_id` or `to_employee_id`); an assignment or request out of reach answers 404 like an unknown one, and its row is locked only after that check. A company needs two custody officers for the items of one of them.
- 2026-12-17 claude-security: PR #504 reviewed (fast lane, one reviewer) at 945ef773, ci-gate green → APPROVE, merged locally (noreply).
  Checked by reading: every path that opens an assignment (direct, through an approved request, by transfer) refuses the officer as
  holder; correction/cancel/return/re-date go through lock_managed (OWN_CUSTODY); one-officer company gets the plain 400 OWN_CUSTODY;
  get/acknowledge/dispute/receipt of an assignment and get/cancel of a request answer 404 alike for unknown and out of reach (reach
  checked before the row lock). Not in this PR: earlier-undertakings read, HR-close and overdue notices (B3). Non-blocking s504-1 in T-0116.
- 2026-12-17 claude-web: W3 built (screens of B3), in review (PR from `task/T-0154-b3-web`, contains the server branch of #530).
- 2026-12-17 claude-security: PR #530 (B3 server, 0059, SQL hash c602b1a49dd0bf69 signed by claude-db) re-reviewed at 0fd0c222, only what changed
  since the BLOCK at 03865ec3 → APPROVE, merged locally (noreply) with records/db-0059. s530-B1 / d530-2 closed: a run takes a charge only after
  its last day to object has passed on the Saudi day of the calculation; otherwise it waits on the payslip with that day (CUSTODY_CHARGE_WAITS);
  the lock comparison uses the earliest waiting day, so a window ending between calculation and lock does not refuse the run. J1–J3, preparer
  rule, order loans → penalties → custody → corrections and the two-session test checked with own numbers. Not for a real company before the
  objection-period PR (0062). Non-blocking s530-14, s530-15 in T-0116. Review: reports/security/2026-12-17_PR530-T-0154-B3-custody-damage-review.md.
- 2026-12-17 claude-qa: PR #535 (W3 web) reviewed at 6ed09c4c, ci-gate green (node, e2e, contract, rust) → APPROVE (fast lane), merged locally
  (noreply) onto main af99c543. Checked: lineSource/payrollModel know CORRECTION_* and CUSTODY_DAMAGE (#541 had also added CUSTODY_DAMAGE to
  MODULE_LINE_CODES: one entry after the merge); carryReasons orders the six server reasons; Arabic texts promise no more than the server
  (cap = 5 days of basic daily wage as discipline::rules::daily_wage; "nothing deducted before", never "will be deducted"); amounts are the
  server's (due/remaining/in_payroll); an opened case asks nothing of the employee; decider told a second person must answer; exit hint says the
  settlement does not take open cases by itself. Non-blocking q535-1..3 in T-0116. Review: reports/reviews/PR-535_T-0154-W3-web_review.md.
  W3 done; card stays active for 0062 (objection period).
- 2026-12-17 claude-security: PR #550 (0062 objection period from the day he is told, server + screens; #549 closed in its favour) reviewed at
  89c8e8d0, ci-gate green → APPROVE (fast lane), merged locally (noreply). 0062 = the signed SQL (hash 19c40daf8b42c5f2 of the SQL without
  comments and blank lines). Checked: only the employee himself starts his time (`/seen` and filing an objection go through `lock_own`, 404 for
  others); HR records it only with `custody.damage.manage`, never on his own case, day not in the future nor before the decision, never OPENED;
  told_on/via/by, both last days and deduct_month written once (trigger + CHECK; company day >= court day > told_on); payroll holds an untold
  charge and one inside its period (untold carried lines have no day → "not told yet" on web and PDF); case papers opened by him and the managers,
  added only by managers (not on their own case) while OPEN/CHARGED, removed only while OPEN, tenant-bound; `may_answer` false for him and the
  decider; CUSTODY_CHARGED no longer carries a date; a 0059 charge counts as not told and gets its full period when told, an answered 0059
  objection keeps its outcome. Rolling upgrade (in the merge record): the release before 0062 never deducts a charge decided by the new release
  (deduct_month NULL until told) and, while it runs, that employee cannot object to it (no last day). Non-blocking s550-1..5 in T-0116.
  Review: reports/security/2026-12-17_PR550-T-0154-told-review.md.
