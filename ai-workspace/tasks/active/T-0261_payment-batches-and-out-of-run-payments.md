# T-0261 — Payment batches and payments outside the run

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | A run's payments grouped into batches with a status; one amount paid outside the monthly run with its own record |
| Role | claude-db → claude-backend → claude-web |
| Owner | S1 server: claude-backend; S1 web: claude-web |
| Status | ACTIVE (S1 server in review; S2 not started) |
| Priority | P1 |
| Size | M (2 slices) |
| Depends on | T-0244 S8 (payment methods), T-0150 (pay month and proof), T-0203 (after the pay month); T-0250 S1 if pay groups are live |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · claude-security on S2 (a new way to pay money) · Owner sign-off (payroll, PROTOCOL §7) |
| Branch | task/T-0261-<slice> |
| Created / Started / Done | 2026-12-24 / 2027-01-02 / — |

evidence: private repo, indexed in its README.md

## Goal
Payments of a run are per employee today. After this card they are grouped into batches the finance person can follow
and cancel, and HR can pay a single amount between runs without opening a run, with the same proof and approval.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — payment batches
- When a run is approved, its payments are grouped into batches by payment method (bank file, cash, cheque, other) and
  by the company registration the money leaves from. Each batch: count, total, state
  (prepared → sent → confirmed, or cancelled with a reason), the file it produced, who did what and when.
- Cancelling a batch returns its payments to "to pay" so a new batch can be made; a batch is cancelled
  until somebody confirmed the money, signed for it, or repays a loan paid out with it (decided by claude-orch 2027-01-02).
- As built on 2027-01-02: the word in code is "transfer"; a block = one way of payment (WAGE_FILE, DIRECT, PAYROLL_CARD,
  ABROAD, CASH; NO_WAY while the account is not complete). States of a transfer: PREPARED, PAID, CANCELLED. A run is of one
  registration, so there is no second grouping. No bank connection.
- The proof of payment of T-0150 attaches at batch level and still shows per employee.
- Added 2026-12-25 (P2): a batch page lists the payment state per employee inside the batch; the "who may pay" list
  is read from the pay right; a company bank account names its authorised persons with an authorisation state, and a
  bank batch is refused when the sender is not one of them.

### S2 — a payment outside the monthly run
- HR records one amount for one employee (kind from the company's addition kinds, reason, date), outside any run. It has
  its own record, goes through an approval chain the company sets (no fixed approver), is paid through a batch like S1,
  and appears as a line on a payslip for that date.
- The next monthly run does not pay it again; yearly totals and the legal deduction limits of T-0229 count it.
- Asks for a fresh second factor when the company requires one for paying.
- Added 2026-12-25: every addition kind says where it may be paid: inside the monthly run, outside it, or either with
  a default; and each kind can be switched on or off per pay group (T-0250). The out-of-run form offers only the kinds
  allowed outside; the run's manual entries offer only the kinds allowed inside.

## Scope
- In: the two slices.
- Out (do NOT do here): bank connections or automatic sending (files only); accounting entries (T-0267); loan payout
  (T-0154); settlement payment (T-0152 S2), which may reuse the batch of S1.

## Files / areas locked
- `backend/migrations/` (new migration per slice; number reserved by claude-orch)
- `backend/crates/payroll/**`, the payroll routes under `backend/bins/api/src/routes/`
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/payroll/**`, mocks and i18n files

## Acceptance criteria
- [ ] S1: a run with bank and cash employees gives two batches whose totals equal the run's net total; every payment is in exactly one live batch.
- [ ] S1: cancel needs a reason, frees the payments, and is audited; one with a confirmed or signed receipt refuses cancel.
- [ ] S2: an out-of-run payment is approved, batched, paid, shown on a payslip, and not paid again by the next run (money test).
- [ ] S2: a kind marked "inside the run only" is not offered and is refused by the server outside a run; a kind switched off for a pay group is refused for its members.
- [ ] S2: a reader without the pay right cannot create or see it; another company's ids give 404.
- [ ] Existing payroll tests green without change; RLS and isolation test for each new table; every state change audited.
- [ ] Contract first, client regenerated, ar / en in step, mocks answer like the server.

## Evidence (filled by owner before moving to review/)
- S1 server (2027-01-02): `cargo clippy --workspace --all-targets --all-features -D warnings` clean on the joined batch (3ba196780). No test has run; they run in CI.
- Test command + result: pending. Tests written: `crates/payroll/tests/payment_transfers` (8, with the sum of the blocks against the net of the
  run, with and without carried, earlier and negative salaries), `crates/eos/tests/loan_payout` (a repaid loan refuses the cancel), unit tests of
  `transfers.rs`, `payment_blocks.rs`, `payments.rs`, the isolation registry (2 tables, 8 foreign keys) and 6 cases of the permission matrix.
- Settlement against a locked month: a settlement takes only months without a payslip in a sent, approved or locked run, and the database refuses to
  lock a run whose days a settlement claimed (0176). So a salary in a block is never in a settlement. 0176 is not in the base of this branch: the test
  across both belongs to the joined branch, after S-F1 is in it. Its cases:
  1. Somebody left on the 20th and his month is open; his settlement claims the days of it and is approved. Calculate the run: he has no payslip. Lock it: he is in no
     block and in no part of the totals, and the blocks add up to the net of the run.
  2. The run with his payslip is sent for approval first, then the settlement is calculated: it does not take that month. After the lock he is in his block with
     his whole net.
  3. The same with the run approved, and with it locked; and with his salary prepared, paid, and its transfer cancelled: the settlement takes the month in none of them.
  4. The settlement claims the days while the run with his payslip is open: locking is refused, and nothing is in a block. After a new calculation the lock works, as case 1.
  5. Case 4, and then the settlement is cancelled and its days are free: the next calculation pays him, and he is in his block once.
  6. His unpaid January is carried to February, and the settlement takes February: it does not take January. Sending February closes the carry, and January is due in the
     `rest` of his block of the January run again, with its whole net. (The carry itself: `eos/tests/last_salary_db.rs`, `an_unpaid_salary_before_it_stays_with_its_run`.)
  7. A locked run without transfers is reopened after case 2 or 3 (transfer cancelled), he loses his payslip, and the settlement takes the month: paid by the settlement only. His cancelled transfer
     still opens, with his name and amount, although his payslip is gone.
  8. Both at the same moment: locking the run against the settlement claiming the days. One of them is refused; never both.
  In each case: net of his payslips in live transfers + what the settlement pays for the same days = his pay for those days, once.
  Written on the third batch (2027-01-02): `eos/tests/last_salary_blocks` and, for case 6, the January block in `eos/tests/last_salary_db.rs`. Not run yet.
- Screenshots / logs:

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-04). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S2 gained "where paid" per addition kind and the per-pay-group switch; S1 gained the authorised persons of a bank account (P2), from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-28 claude-backend (decided by claude-orch): S2 also covers slice 3 of T-0203 (one payment outside the run); it is built
  once, here. Read that slice before writing the spec of S2. Migration numbers: ask claude-orch.
- 2027-01-02 claude-backend: S1 server written on `task/T-0261-s1-payment-blocks-server` (migration 0177 given by claude-orch). The Excel of a
  block with masked account and identity columns is on the same branch. Not in S1: fees, the authorised persons of a bank account.
- 2027-01-02 claude-backend: reviews of #1153. 0177 signed and the money path approved (claude-security); repaired q1153-1 (who is in the bank file does not mark it
  paid), -2 (whom the file leaves out leaves the transfer), -3 (cancelling after the file asks), -4 (every run of the file is marked as exported), -5 and -6 (tests and
  texts of the pay-group roles). Open, for a later migration: q0177-1 a payslip of a run that is not locked is accepted into a transfer; q0177-2 a PAID transfer with a
  person without a payment (people who left as CANCELLED while it lives are used since q1153-2: they are who the file left out, so a check must allow them);
  q0177-3 a day of payment written while a PREPARED one is cancelled. The code produces none of the three.
- 2027-01-02 claude-backend: the search of the log (`q`: number, pay group, reference) is a PR of its own on top of #1153; not compiled, CI does it. Waiting for a decision of
  claude-orch: bank, masked account and identity number of each person in the blocks and in a transfer, a notice for wrong check digits of an IBAN, and the history of a
  transfer with its changed days (readable from the audit rows, no migration). Facts: no end date of an insurance registration and no list of banks a file can carry is
  stored; the IBAN of an employee is checked on entry for its shape only, not for its check digits.
- 2027-01-02 claude-backend: in the same PR as the search: q1153-8 (the bank file of a transfer made again pays the same people or is refused, until his data is repaired
  or the transfer is cancelled knowingly) and q1153-7 (the audit row of the file names the transfer). No migration.
- 2027-01-02 claude-backend: q1171-1 in #1171 with migration 0187 (given by claude-orch): the bank file of a transfer made again keeps the value date and the kind of
  money of the file made last; another one asks for `acknowledge_bank_file`. Still open: a file of the whole run has no such memory.
- 2027-01-02 claude-backend: #1171 money path approved and 0187 signed (claude-security). Rows: q0187-1 (deploy: make no bank file while both releases run, the old one
  does not store the day) and q1171-2 (web: BANK_FILE_EXPORTED is a question that names `file_value_date`; the acknowledgement is never sent by default).
- 2027-01-02 claude-web: S1 web written on `task/T-0261-payment-blocks-web`: the payment page by way of payment, prepared and paid transfers, their log
  and the page of one. NOT YET COMPARED with pictures of the reference: every guess about the layout is in `web/src/modules/payroll/payments/transfers/blockLayout.ts`
  and its comment. Checked with the mock only. Not in S1 web: an entry of the log in the menu (T-0281), account and identity columns on a transfer.
