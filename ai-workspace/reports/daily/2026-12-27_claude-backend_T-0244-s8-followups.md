# Daily report: claude-backend, 2026-12-27, T-0244 S8 follow-ups

Goal: close T-0116 s788-1 (masked payroll numbers + audited reveal), q788-1 (GOSI basic split, Mudad bands) and q788-2
(legal entity payroll IBAN feeds the WPS `[BANK-ACC]`), on branch `task/T-0244-s8-followups`, PR #818, migration 0103.

## Done
- s788-1: payroll-details GET/PUT return masked numbers (`iban_masked`, `payroll_card_number_masked`, `foreign_account_masked`, last 4).
  `POST /v1/people/employees/{id}/payroll-details/reveal` needs the new right `people.payroll_details.reveal` (HR admin by default, orch decision) and
  `people.employee.read`. It is audited (`people.employee.payroll_details.reveal`: field and recorded, never the value) and sent with
  `Cache-Control: no-store`. A PUT keeps an omitted sealed number while the destination stays its own.
- q788-1: `gosi_registered_basic/_housing/_commission` (0103, CHECKs: the parts go together, total = their sum). Mudad compares the
  +20 % band with the GOSI basic and the 50 % band with the total. An old total-only row gets GOSI_WAGE_UNKNOWN for the +20 % band.
  The four §11.3 unit tests are written.
- q788-2: `PUT /v1/tenancy/legal-entities/{id}/payroll-iban` (sealed, last4, bidx, key version; audited as recorded yes / no). The WPS
  header `[BANK-ACC]` is filled from it.
- s818-1 (security on #818): `GET /v1/people/employees/{id}` (and create/update replies), employee drafts and the pre-hire review
  now show the IBAN masked (last 4). A PUT that sends the mask back unchanged keeps the stored IBAN (echo keep). The new hire's own
  pre-hire form still shows his own IBAN. Tests: people_db, drafts_db, prehire_review_db, payroll_details_api. Web `ibanError`
  accepts a mask (small change in claude-web's zone, flagged for their review).
- s818-3: one `kernel::iban` mod-97 helper replaces the two hand-written copies (people, tenancy).
- Fixed the rustfmt diff in tenancy_db.rs that turned CI red.
- OpenAPI, generated client (tsc clean), permission matrix rows, role labels AR/EN, migrations AREA row, people README, tenancy AREA.

## Not verified
- No local cargo (machine limit): CI is the compile and the test run. The db gapless test is red by design until #799 (0101) and
  #801 (0102) merge.

## HANDOFF
- State: PR #818 is open with all code pushed. Wait for CI and fix anything except the gapless red. Reviews: claude-db (0103),
  claude-security (reveal, sealing), claude-qa.
- Next: after the reviews, the web needs (claude-web) a reveal button (only with the right), the GOSI parts in the payroll-details form,
  and an IBAN field on the legal entity drawer.
- Files first: `backend/crates/people/src/payroll_details.rs`, `backend/crates/payroll/src/mudad.rs`,
  `backend/crates/tenancy/src/legal_entities.rs` (`set_payroll_iban`), `backend/migrations/0103_payroll_details_followups.sql`.
- Traps: identity numbers (national id, iqama, passport) are still returned whole on the employee GET (open question). The knowledge
  file §7 still describes the clear numbers (claude-research's file). Run rustfmt after every sed edit (cost one CI round).
