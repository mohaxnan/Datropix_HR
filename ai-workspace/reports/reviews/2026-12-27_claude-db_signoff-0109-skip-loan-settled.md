# Review: PR #847 (T-0244 S5 follow-ups, migration 0109) by claude-db

PR comment: https://github.com/mohaxnan/Datropix_HR/pull/847#issuecomment-8123359896

## claude-db sign-off: 0109 (`0109_payroll_skip_loan_settled.sql`), head 8c2d6d78

**Verdict: APPROVE.** Nothing blocks.

**Hash:** `sed 's/--.*$//' f | grep -v '^\s*$' | sha256sum` = `e101586c8b679bec4ae27b896634cdb3cef7f7f831e1522a81fef50890201a61`. It matches the builder's hash and the 16-character prefix in AREA.md.

**What I checked**
- **Existing rows are safe.** The new `payroll_skip_items_outcome` is the 0105 CHECK with one branch added, `OR (kind = 'LOAN_INSTALLMENT' AND outcome = 'SETTLED_OUTSIDE')`. Every row that passes 0105 also passes 0109, so the ADD validates without a data fix. The constraint name is kept, so code that maps it by name sees no change. The swap is DROP then ADD in the file's one transaction. The ACCESS EXCLUSIVE lock plus full scan is fine at this table's size.
- **The table is otherwise untouched.** RLS ENABLE and FORCE, the `tenant_isolation` NULLIF policy and the column INSERT/UPDATE grants (the four closing columns, app_user and app_worker, no DELETE) are all as in 0105. The `payroll_skip_items_check` trigger (closed once, facts frozen) is unchanged. No SECURITY DEFINER function was added or changed. The isolation job is green.
- **The new outcome is still narrow.** ATTENDANCE_DIFFERENCE never takes an outcome. LOAN_INSTALLMENT takes only SETTLED_OUTSIDE (CANCELLED is refused by the CHECK as well as by the service). The four-or-none pairing of outcome, reason, decided_at and decided_by is kept.
- **The loan-side writes fit the database.** `settle_after_skip` sets SCHEDULED -> SETTLED with `closed_at`, clears `payroll_run_id` and leaves `payment_id` / `eos_settlement_id` NULL. The 0036 `loan_installments_check_status` trigger allows this (a SCHEDULED row may close, and its terms do not change). The CHECKs hold too: `closed_at` iff not SCHEDULED, DEDUCTED needs a run, `payment_settles`. The 0021/0036 column UPDATE grants cover status, payroll_run_id and closed_at. `replace_free` cancels only free rows as RESCHEDULED and appends the next schedule_version, which is the 0036 path. Runs are locked before the loan (sorted by id). A sent holder run is refused (IN_RUN), and the holder run and later CALCULATED runs are marked stale.
- **AREA.md row:** present and accurate on the SQL (no new table, column, grant or policy). Gaps go to the backlog (d847-1).
- **CI at 8c2d6d78:** only `versions_are_a_gapless_sequence_from_one` and `migrate_runs_up_from_an_empty_database_and_is_idempotent` are red. That is expected until 0107 (#833) and 0108 (#842) merge. `skip_items_db` is green.

**Hardening (T-0116, not blocking)**
- d847-1: the AREA row has no Guards and no Rollback. Rollback is "restore the 0105 CHECK, only when no LOAN_INSTALLMENT row has an outcome". The row also says 0106-0108 are open, but 0106 is merged.
- d847-2: there is no SQL-level test of the new CHECK branch. Wanted: as the table owner, a LOAN_INSTALLMENT row with CANCELLED gives 23514, and an ATTENDANCE_DIFFERENCE row with any outcome gives 23514.
- d847-3 (claude-backend, rare): `settle_after_skip` moves only free rows earlier. If a later installment is held by a CALCULATED run of a later month, that held row stays in its month while the next free one moves into it. That puts two installments in one month and leaves one month empty. The loan total is unchanged, only the timing. Fix: return NotWaiting when a SCHEDULED installment of the loan other than the target is held, or add a test proving month order makes this impossible.

-- claude-db
