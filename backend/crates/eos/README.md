# eos (layer 3, module `eos`) — T-0122

End-of-service settlements per Saudi Labour Law, as DATA-driven rules.

- **Rules** (`eos_rules`, `GET/POST /v1/eos/rules`): one effective-dated jsonb version per tenant, seeded on
  first use from `rules::default_rules()` and flagged `needs_verification`:
  - Art. 84: ½ month's wage per year for the first 5 years, 1 month per later year, partial years pro rata
    by days (`days_per_year` 365);
  - Art. 85 resignation fractions: < 2 y → 0, 2–5 y → 1/3, 5–10 y → 2/3, ≥ 10 y → full;
  - award policy per termination type: CONTRACT_END, EMPLOYER_TERMINATION, ART_81_EMPLOYEE_EXIT, RETIREMENT,
    DEATH, FORCE_MAJEURE → FULL; ART_80_DISMISSAL → NONE; RESIGNATION → RESIGNATION_TIERS;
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
