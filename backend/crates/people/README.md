# people — core HR (layer 2, T-0117)

Employees, org units (tree), positions, identity documents, contracts and the employment history of
ONE tenant. Tables: migration `0016_people_core.sql`. API: `/v1/people/*` (`bins/api/src/routes/people.rs`,
contract block in `contracts/openapi.yaml`).

## Rules
- Every service opens the caller's tenant transaction and checks `people.employee.read` or
  `people.employee.write` FIRST (access crate); every mutation writes an audit event in the same transaction.
- National ID, iqama, passport, IBAN and document numbers are stored only as ciphertext + blind index
  (`secrets::Keyring`, ADR-0013). The row id is part of the encryption binding, so inserts write the row
  first and the sealed columns next, in the same transaction. Audit values and history never contain
  them (only `identity_fields_changed` / `number_changed`).
- Search by a 10-digit number matches national ID / iqama exactly (blind index); names and codes by ILIKE.
- Employees and contracts are never deleted (deactivate = `INACTIVE` + `end_date` + TERMINATION event).
  Org units / positions / documents are deleted only when unused (409 `IN_USE`).
- Probation at most 180 days (Labor Law Art. 53). Money = integer halalas. Hijri dates kept as written.
- `demo::seed_tenant` = SYNTHETIC local demo data only (40 employees), used by `scripts/demo-up.sh`
  through the api's `demo-seed-people` bin (refuses unless `APP_ENV=local`).

## Tests
`tests/people_db.rs` (real PostgreSQL + test keyring): lifecycle, encryption at rest, search, history,
contracts, documents expiry, cross-tenant 404, permissions, demo seed + paging.
The api's `tests/permission_matrix.rs` covers every `/v1/people/*` operation × default role.
