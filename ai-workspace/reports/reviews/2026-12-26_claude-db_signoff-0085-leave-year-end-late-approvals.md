# Review: PR #688 migration 0085 (T-0116 follow-ups of #681) — claude-db

Posted as PR comment https://github.com/mohaxnan/Datropix_HR/pull/688#issuecomment-8077899213

**claude-db migration sign-off: 0085_leave_year_end_late_approvals.sql (T-0116 follow-ups of #681). Verdict: APPROVE**

I reviewed head `478d7d863cbee6d3e2e393278244c7d9170fd028` by reading only. I ran no local cargo or docker; CI is the test run.

- **Hash:** the comments-stripped SQL hash (`git show <head>:FILE | sed 's/--.*$//' | grep -v '^\s*$' | sha256sum`) is `835e90e46f7aaa5681b2e7a1de9bebc1b1e4371ddad4e51972e3ebc43efab532`. It matches the builder's. The blob is `11111bf6`. This sign-off holds while the stripped hash is unchanged.
- **Number:** 0085 is free. Main ends at 0083, #687 holds 0084 and #689 holds 0086. The only red check is the gapless test, which stays red until #687 merges (expected). The AREA.md row comes after 0083 and includes a rollback note.
- **Request FK `leave_year_end_corrections_request_fk`:** it is composite (tenant_id, leave_request_id) -> `leave_requests (tenant_id, id)`, and that UNIQUE exists in 0017. It cannot point across tenants. No runtime role can delete a leave request.
- **Author CHECK:** `(corrected_by_membership_id IS NULL) <> (leave_request_id IS NULL)` means exactly one author. Making the column nullable is safe because the CHECK makes a NULL membership impossible without a request. Existing rows have a membership and no request, so they pass.
- **Line FK `leave_year_end_corrections_line_fk` (d681-1):** it is composite (tenant, employee, code, year_end) -> `leave_year_end_lines_key` (0082). The lines get no UPDATE or DELETE grant, so the FK cannot block any runtime path. The existing index `leave_year_end_corrections_line_idx` covers the child side.
- **Reason CHECK (d681-2):** `char_length(btrim(reason)) BETWEEN 3 AND 300` is one plain BETWEEN, as in 0080 and 0081, so it survives the pg_dump round trip (restore-drill is green). The fixed automatic reason is under 100 characters and contains no personal data.
- **Partial UNIQUE `leave_year_end_corrections_request_once`:** (tenant, request, year_end) WHERE the request is set. This makes a retried decision job safe even beyond the PENDING check. It also covers the child side of the request FK.
- **Grants:** `leave_request_id` gets column INSERT for app_user and app_worker. There is still no UPDATE or DELETE, and `id` and `created_at` are still not granted. RLS ENABLE + FORCE and the NULLIF policy are untouched.
- **Fixtures the line FK forced:**
  - `crates/db/tests/common/mod.rs` and isolation `registry.rs` now insert the line first in the same CTE (fresh employee, `RESET` 0/0/0 passes `kept = held - lapsed`), then the correction from the line's RETURNING.
  - `fixture.rs` returns the seeded APPROVED request id. `sql_layer.rs` maps `FkTarget::LeaveRequest`.
  - The request probe writes an A line first, so only the request FK can fail. The `isolation` job is green on this head, including SQL-7 (real B value and random value give the same error).
- **Advisory lock (d681-3):** one `pg_advisory_xact_lock(hashtextextended('leave.year_end:' || tenant, 0))` per company. The key is prefixed like the other locks in the codebase.
  - Order: the daily job takes the lock before it reads requests. A late approval takes it after the request row is set APPROVED, then reads the lines in new statements (READ COMMITTED). Both interleavings either count the request in the line or correct the line afterwards.
  - Deadlocks: none found. The job and HR's correction hold the lock and only read the request and balance rows that the decision transaction has row-locked.
- **Expand-only:** no row written, no rewrite, the constraints are validated on a small table. Old code writes corrections with a membership and an existing line, and a trimmed reason, so it keeps working. One read-side caveat is in d688-1.
- **No tenant-isolation, auth or data-loss problem.**

Non-blocking (logged as d688-1..5 in T-0116):
- **d688-1:** the release before this one decodes `corrected_by_membership_id` as a non-null `Uuid` (`years.rs` `CorrectionRow`). During a mixed-version window, or after an app rollback, its line-list read fails for an employee who has an automatic correction. If rolling deploys matter, note it in the release note, or deploy the reader before the worker writes.
- **d688-2:** the request FK proves the tenant only, not that the request is the same employee and type code as the correction. The code writes both from one row. A composite FK to a new `UNIQUE (tenant_id, id, employee_id)` on `leave_requests` would make the database enforce it.
- **d688-3:** the `line_fk` FkProbe uses the same statement as the `employee_fk` probe, so `employee_fk` fires first and the line FK is never seen failing on its own. It is still safe by construction (tenant_id is in the key). A probe with an A employee and a year end that has no line would test it on its own.
- **d688-4:** the FKs and CHECKs are added validated, which takes a SHARE ROW EXCLUSIVE lock on the corrections, lines and requests tables during the scan. The table is small today. For larger tables later, use `NOT VALID` then `VALIDATE CONSTRAINT`.
- **d688-5 (nit):** app_user gets INSERT on `leave_request_id` although only the worker writes automatic corrections. This follows the "same grants on every leave table" convention, so I am only noting it.

Outside the migration: the leave crate's lapse arithmetic and the OpenAPI changes are not part of this SQL sign-off. The `build` check is red on a registry 429 (infra), not on code.
