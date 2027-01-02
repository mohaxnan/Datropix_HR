# loans (layer 3, module `loans`) — T-0122

Loans and salary advances of employees.

- **Request** (`POST /v1/loans`): the loan, its monthly installment schedule (equal installments, the last
  one takes the rounding remainder) and its approvals request (type `loan`, default chain direct manager →
  HR admin) in ONE transaction. Self: `loans.loan.request`; for another employee in scope:
  `loans.loan.request_on_behalf`.
- **Decision** (worker job `loans.loan.decided`): approved → ACTIVE; rejected / cancelled → closed, schedule
  CANCELLED.
- **Payroll** (`loans::payroll`, called by the payroll crate): a calculated run HOLDS the due SCHEDULED
  installments (due month ≤ the run's month) and adds `LOAN_INSTALLMENT` / `ADVANCE_RECOVERY` deduction
  lines; locking the run marks them DEDUCTED; a loan with nothing left is COMPLETED (PAYROLL).
  A skipped payroll month (T-0244 S5) calls `loans::postpone_month`: each PENDING / ACTIVE loan of the month's
  people with a free SCHEDULED installment due IN that month moves that one to a month added at the end (the others keep
  month and amount); per loan a new schedule version, a MONTH_SKIPPED event and a LOAN_CARRIED notice. No postpone limit or
  consent check applies. A trial run holds no installment.
- **One month** (T-0279 S1, `month_changes` + pure `month_plan`, `loans.loan.manage`, never one's own loan, no yearly limit):
  skip (`POST …/skipped-months`: the month reads 0, its amount comes after the last month), undo (`…/{skip_id}/undo`), another
  amount (`…/change-amount`, the last installment takes the difference). `loan_skipped_months` (0124) keeps the skipped months;
  a postponement writes one too (`counted`: its undo gives the yearly count back). Only changed rows are written again. The runs
  that pay the employee are locked first (`PayrollMonths::hold_runs`, NOWAIT → 409 PAYROLL_BUSY): a calculated one lets the
  installment go and asks for a new calculation, a sent one refuses (IN_PAYROLL / MONTH_CLOSED).
  `can_undo` is the undo's own answer for this reader (`fill_undo`: the same rules on unlocked runs). The SETTLED row an early payment
  writes beside a new plan (`LoanInstallment::early_payment`) is money, no installment of its month.
- **New plans and closed months** (T-0116 l951-1, pure in `month_plan`): reschedule, part payment, postponement and the shift at the
  payout never put an installment into a month whose run was sent, approved, locked or skipped, nor into one without a run before such
  a run. A reschedule does not start there (LOCKED_MONTH); later closed months are passed over. What a sent run left for later (Art. 93)
  stays until that run is locked or comes back.
- **Early settlement** (`POST /v1/loans/{id}/settle`, `loans.loan.manage`): settles every SCHEDULED
  installment no payroll run holds (held ones stay with their run).
  While an approved early-payment request of the loan waits, only a payment naming it (`change_request_id`) is
  taken; a request approved after the payment was recorded ends NOT_APPLIED `PAID_MEANWHILE` (T-0193).
  An approved request nobody paid ends without a payment (T-0196): HR closes it with a reason
  (`…/change-requests/{id}/close`, NOT_APPLIED `NOT_PAID`, notice) or the employee withdraws it (`…/withdraw`, `WITHDRAWN`).
- **Correcting the payout** (`POST /v1/loans/{id}/disbursement/corrections`, `loans.loan.disburse`): date, method or reference, with a
  reason. `loans.disbursed_*` keeps the first entry; a correction is a row of `loan_disbursement_corrections` and the last one is
  what `load` / `list` show. Read `Loan.disbursement`, not the columns, to show the record. Amount and schedule never move (T-0196).
- **In the employee's file** (T-0279 S3): guarantors (`loans.guarantor_names`, plain text) and description (`loans.note`) are sent with the
  request and never change, in the database too. `POST …/additions` adds a row of `loan_additions` (who, when; insert-only). An early payment is
  a row of `loan_payments`; `GET …/settlements` shows it with its notes and the count of its files (owner type `loan_settlement`, owner id = the
  payment; HR adds them also when the payment closed the loan). RESCHEDULED and SETTLED_EARLY keep what a month took before and after
  (`Event::monthly_before`). Personal data: neither text goes into a log, an audit row or the facts of the approval.
- **The payout in the request** (T-0279 S3, `run_payout::start_of`): way, due date (by hand) and files (`unsent` first, `paper::take`) come with
  the request; the first two only from who may change them later, never for oneself. `LoanPreview.payout` says who may and which ways. No
  payment date there: a payment is recorded after the approval. Its files have the owner type `loan_request_file`: an invoice is no consent,
  only a clean `loan_paper` is (q1030-6).
- **Sent twice, stored once** (T-0279, `repeat`, migration 0144): a request and an early payment take an optional `idempotency_key`, one UUID per
  opened form. The same key, content and person: the stored loan or payment as it is now, nothing written. Otherwise 409 KEY_REUSED. Rights are
  checked first. `schedule_version` is no content: a form that read the new plan is still the same payment.
- **Forgiven** (T-0279 S4, `forgive`, migration 0145, `POST …/forgive`): what is left is no longer owed and was never paid. Own right
  `loans.loan.forgive` (no ready role, only the company owner), never one's own loan, always a reason, always the whole rest. A calculated run lets its
  installment go; one that was sent, approved or locked, or whose bank file went out, keeps and deducts it. Installment FORGIVEN, `Loan.forgiven`
  beside `repaid`; a loan closed with any forgiven part is stage and `completed_via` FORGIVEN, whatever closed the last of it
  (`complete_if_done`), so its PDF is a statement and the notice is LOAN_FORGIVEN, not LOAN_COMPLETED. Nothing forgives by itself; no undo.
- **Types** (T-0279 S4, `types`, table `loan_types`): the company's own, each following one `LoanKind` for good. Every rule in the
  code asks for the kind, never for the name or the id. Every loan has its type (`loan_type_id`, NOT NULL); a loan written without
  one gets the ready type of its kind from a trigger. A new loan starts with the default
  payout way of its type; a later change of the type changes no loan.
- **Paid out with the payroll run** (T-0279 S5, `run_payout`, migration 0132): `loans.payout_way` IN_RUN. `payout_run_id` is the one run
  whose payslip carries the loan, so it is on one payslip at most. Each calculation asks `for_run` and says at its end with `hold`
  which loans it really carries; the others are free for the next run. A sent run only keeps what it had. Delete and month skip call
  `release`. The loan is paid when the payment of that salary is recorded (`paid`, called by `payroll::payments`) and runs from the first
  open month after the run; the payment taken back (`unpaid`) makes it wait on the same payslip, refused once something was repaid.
  By hand (`disburse`) and a correction are refused for it. Who leaves gets none, from the decided exit (also an approved resignation or contract end that HR has not confirmed) or the sent settlement on
  (`run_payout::leaves`, `payroll::Leavers`): the settlement waits while an unpaid payslip carries
  a loan, and turns the waiting ones to OUTSIDE.
- **Per legal entity** (T-0280 S4c, `entity_policy`, migration 0137): an entity can state its own largest loan (1 to 25 wages), wage basis
  and "one active loan" (`loan_entity_policies`), and for each type its own switch and payout ways (`loan_type_entities`). What it
  states wins, the rest follows the company; no row = the company. A request reads the entity the employee is in at that moment. A loan
  that was asked for keeps its amount, schedule and payout way when the policy changes or he moves; the ways it can still be changed
  to are those of his entity now. Every other rule of the policy is the company's. `loans.loan.manage` given for one entity reaches that
  entity only. The list of types for a request is asked with the employee, never with an entity: a grant that reaches only a team
  reads the entities of its people, no other (`types::list`).
- **Cap** (`loans.max_wage_multiple`): times the full contract wage, or the basic wage when `loans.wage_basis` says so. The consent
  limit always counts the full wage.
- **Before the payout** nothing is outstanding: the amount is `awaiting_payout_amount` / `awaiting_payout_total`.
- **Change requests** (`loan_change`): the approval facts say what is asked (months, amounts, new plan), never the
  reason; the record keeps the same facts in `payload.facts`.
- **Signed paper** (T-0208, `paper`, owner type `loan_paper`): the employee and HR (request on behalf, pay out, manage) open and add
  it while the loan is PENDING or ACTIVE; only `loans.loan.manage` removes one, never on one's own loan. Who merely sees the loan
  (`loans.loan.read`, a manager) sees `file_count`. A closed loan keeps its papers. The payout does not wait for the paper.
- **End of service** (`loans::settlement`, called by the eos crate): outstanding balance, settled when the
  settlement is confirmed (COMPLETED via EOS).

Money in halalas (i64). Notes are free text under RLS, never logged or audited.
