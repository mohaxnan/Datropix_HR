# eos (layer 3, module `eos`) — T-0122

End-of-service settlements per Saudi Labour Law, as DATA-driven rules.

- **Rules** (`eos_rules`, `GET/POST /v1/eos/rules`): one effective-dated jsonb version per tenant, seeded on
  first use from `rules::default_rules()` and flagged `needs_verification`:
  - Art. 84: ½ month's wage per year for the first 5 years, 1 month per later year, partial years pro rata
    by days (`days_per_year` 365);
  - Art. 85 resignation fractions: < 2 y → 0, 2–5 y → 1/3, 5–10 y → 2/3, ≥ 10 y → full;
  - award policy per termination type: CONTRACT_END, EMPLOYER_TERMINATION, ART_81_EMPLOYEE_EXIT, RETIREMENT,
    DEATH, FORCE_MAJEURE, and since T-0152 RESIGNATION_ART_87, ART_77_UNLAWFUL, MUTUAL_AGREEMENT, CLOSURE → FULL;
    ART_80_DISMISSAL, PROBATION → NONE; RESIGNATION → RESIGNATION_TIERS (`TerminationType::default_policy`). A
    version stored before a type existed is completed with that policy when read and flagged `needs_verification`;
  - wage base = the last contract's BASIC + HOUSING (configurable `wage_components`);
  - Art. 111 leave encashment: unused ANNUAL balance on the last working day × (BASIC + HOUSING + OTHER) / 30
    (configurable `leave_wage_components`, `leave_days_per_month`).
- **Settlement** (`/v1/eos/settlements`): DRAFT (calculated: award, leave encashment, outstanding loans
  deducted) → recalculate → submit (recalculated, then approvals type `eos_settlement`, default chain OWNER)
  → the decision job: APPROVED = CONFIRMED + loans settled by EOS; rejected / cancelled → DRAFT. A DRAFT can
  be CANCELLED. End of service stays MANUAL: the system only drafts, a person confirms.
- **Document** (`GET …/{id}/document`): the data of the printable settlement (names, entity, lines); the web
  renders the PDF.

Data comes only through `people::payroll` (contract), `leave::payroll::annual_available_x100` and
`loans::settlement`.

## Exit cases (T-0152 slice 1, migration 0074)

- `exit_rules` (pure): the 13 legal reasons (who may end it, the articles, who owes notice, the settlement type),
  notice (Art. 75: 30 days from the employee, 60 from the employer, none on a fixed term; a longer contract
  notice), shortfall (Art. 76), payment deadline (Art. 88), resignation dates (Art. 79 bis), the input and
  confirmation checks and the warnings. Every open legal question (Q-E1..Q-E5) is one named constant there.
- `exit_cases` (`/v1/eos/exit-cases`, `/v1/people/employees/{id}/exit-case`; `eos.exit.read`, `eos.exit.manage`):
  create / list / get / patch / confirm / cancel; one open case per employee; confirm makes the settlement DRAFT
  with the reason's type and `exit_case_id` (or takes over the employee's open DRAFT), refuses the company's only
  owner (409 LAST_ADMIN) and an Art. 80 dismissal without the objection date; a moved last day recalculates the
  DRAFT; cancel cancels the DRAFT. History in `exit_case_events`, free texts never in history, audit or logs.
  Confirm, and the cancel of a confirmed case, publish `record.state_changed` for the settlement (`EXIT_CONFIRMED` /
  `EXIT_CANCELLED` + `cancelled`, `source_ref` = the case, `employee_id` = the leaver) in the same transaction: the tasks
  module opens the exit plan that fits the leaver and ends its open tasks on a cancel (T-0258). This crate knows no plan.
- Later slices: notice / Art. 77 lines and the payment record (S2), clearance gate (S3), access and handover on the
  last day (S4), leaver sheet (S5).

## Resignation requests (T-0257 slice 1, migration 0115)

- `resignations` (`/v1/me/resignation-requests`, `/v1/eos/resignation-requests`, `/v1/eos/resignation-settings`):
  the employee asks for himself with a proposed last working day and a reason; it is an approvals request of the
  built-in type `resignation` (module `exit`, not money). The notice figures of `exit_rules::notice` are stored and
  sent as facts: information for the approver, never a refusal. One PENDING request per employee, none while he has
  an open exit case. He withdraws until the final approval (`approvals::requests::withdraw_in`), whatever the
  type's cancel setting. The note is shown on the one request to him and to who holds `eos.exit.read`; it is never in
  a list, a fact, the audit, a log or the case history. The reason code stays on the request as well and is not a fact:
  a chain condition on `request.reason_code` is refused (`approvals::fact_catalog`), so no path tells the reason.
- **No approver is named.** `approvals::config::ensure_optional_builtin_type` writes the type switched off and
  without a chain; the company enables it and gives it a chain in its approvals settings. `resignation-settings`
  says where it stands.
- `resignation_decision` (worker job `eos.resignation.decided`): APPROVED opens one DRAFT exit case (RESIGNATION by
  the employee, notice date = request day) and ties it to the request (`resignation_requests.exit_case_id`,
  `ExitCase.resignation_request_id`); an employee who got an open case meanwhile gets none (`case_problem`
  OPEN_CASE). Idempotent: the row is locked and leaves PENDING with the case.
- Not yet: the screen, a request sent by HR for somebody else, papers, a company list of reasons, telling HR that a
  case was opened.

