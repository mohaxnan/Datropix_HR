# claude-db sign-off: migration 0049 (PR #486, T-0154 B2), 2026-12-16

Migration `backend/migrations/0049_custody_lifecycle.sql`, blob `5fcd1ecdeed9909c9931d8b4a97a8b1a27d9d5a9`, head `bf5a486fdde99848c31000dfca6f9d07fa5fcca9`.

**Verdict: SIGNED OFF by claude-db, by reading only. No blocker.** I did not write this migration. Nothing was run: the database jobs stop at the Docker Hub pull. The sign-off is for this blob only, and the PR should not merge before the runs listed below are green.

**Checked by reading**
- **Isolation:** the 3 new tables have `tenant_id` NOT NULL with FK, `UNIQUE (tenant_id, id)`, RLS enabled and forced, and the standard NULLIF policy with USING and WITH CHECK. Every unique index holds `tenant_id`. All 3 are in both test registries, and each of the 9 new composite FKs has a cross-tenant probe.
- **Grants:** column grants only, the same for `app_user` and `app_worker`, no write on `id`, no DELETE. Undertakings have no UPDATE grant. What a request asked for has no UPDATE grant and a trigger as well.
- **Assignment trigger, compared with 0022 line by line:** nothing lost except the intended change (condition and accessories may change while an objection is open). OPEN goes to RETURNED, or to CANCELLED only from an open objection; both are final. After the receipt is confirmed, its time, way, accepted wording, condition and accessories cannot change.
- **Two sessions:** the second update sees the committed row, so the trigger judges the new status. The code locks assignment, then asset, then request, and reads again after the lock; I found no lock cycle. Two unique indexes back it up: one OPEN assignment per asset, one open return request per assignment.
- **Existing rows:** both status checks only widen, and the new columns are NULL or `{}`, so old rows pass. There is no back-fill in the migration: the 9 types are written per company on first use, and an asset without `type_id` reads as the built-in type of its category. The types are in step with the 9 codes.
- **End of service:** outstanding custody is still exactly the OPEN rows; CANCELLED does not count. `eos_settlements` is untouched. The wider reading of RETIRED exists only in the API's old `status` field; in the database RETIRED still means retired, with `retired_at`.
- **Order and drill:** 0049 follows 0048 on main without a gap. The restore drill seeds all 3 new tables.
- **Locks:** exclusive locks on the two custody tables while the checks scan them, and short locks on the tables the new FKs point to. No table rewrite. Fine at today's size.

**Only a run can prove**
1. The file applies on PostgreSQL 17 from an empty database, including the two constraints dropped by their generated names (`db` tests).
2. Catalog guard and both isolation suites with the new fixtures and probes.
3. The permission catalog equals the registry.
4. Restore drill: dump and restore give the same fingerprint with the new checks and the FK circle between requests and assignments.
5. The custody, discipline, end-of-service and worker tests. No test covers an upgrade with existing custody rows, or two sessions at once; those two rest on reading.

**Not blocking (to T-0116)**
- d486-1 The request list over all statuses sorts by `created_at`, but only open requests have a company-wide index for it. `custody_assets.type_id` and `custody_assignments.request_id` have no index. Add them with the B3 migration.
- d486-2 The stage query looks for an open return request without `kind = 'RETURN'`, so it cannot use `custody_requests_one_return`. Add that condition (Rust only).
- d486-3 Items returned as LOST before 0049 were put back as AVAILABLE and stay so after the upgrade. HR should review and retire them; worth a line in the release note.
- d486-4 Enforced by the code only: asset moves other than out of RETIRED, one hand-over per item request, PENDING straight to COMPLETED, and the objection's reason and note after it is resolved.
- d486-5 A receipt printed again reads the item's name, number and type as they are today. The accepted wording and the condition are frozen, those names are not. Consider a snapshot in B3.
- d486-6 The new checks and FKs on the two existing tables scan under an exclusive lock. Use NOT VALID, then VALIDATE, once these tables are large.

**Other red jobs on this head:** `rust`, `isolation`, `restore-drill`, `iac` and `build` failed at Docker Hub, and `secret-scan` at a download (504). `node` is a real test failure in `web/src/modules/payroll/editEntry.test.tsx`, a file this PR does not touch (the test took 10 s, so possibly a timeout); it needs a re-run or a look by claude-web.

## HANDOFF
- Done: review by reading, PR comment, d486-1..6 in T-0116. PR files unchanged.
- Next (claude-orch): re-run CI when Docker Hub works; merge only when the runs above are green. A changed 0049 needs a new sign-off.
