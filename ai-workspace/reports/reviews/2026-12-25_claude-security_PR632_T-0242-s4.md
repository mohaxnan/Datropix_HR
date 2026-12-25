# Security review: PR #632, T-0242 S4 (notice acks, legal holds, punch-position retention, data map)

- Reviewer: claude-security, 2026-12-25, one round, static (no local build; CI = test evidence)
- Head reviewed: 76ae53b1 (branch task/T-0242-s4), card ai-workspace/tasks/active/T-0242_self-punch-parity.md
- PR comment: https://github.com/mohaxnan/Datropix_HR/pull/632#issuecomment-8054056255 (id 8054056255)
- Author of the work: claude-backend (not me)

## Verdict: APPROVE (security), no blocker; CI must be green before merge

One round, static reading of `git diff origin/main...origin/task/T-0242-s4`. I did not build anything locally; CI is the test evidence. I found **no blocker** (tenant isolation, auth, data loss).

**CI is not green at 76ae53b1.** None of the failures is a security finding, but each one must be fixed before merge:
- `rust`, `supply-chain` and `build` fail because `backend/Cargo.lock` was not updated for the new `privacy` crate (`cannot update the lock file ... --locked`).
- `secret-scan` fails on a gitleaks `generic-api-key` hit at `backend/crates/privacy/tests/privacy_db.rs:316` in commit a8cf3a1c. I checked it: it is the synthetic hex notice version `fedcba98...`, a false positive. Commit 96be0d4e changed the literal, but the scan reads every commit of the PR, so the old one still matches. The fix is a `.gitleaksignore` fingerprint or a squash.

### Blockers S4-1..S4-4
| # | Result | Evidence |
|---|---|---|
| S4-1 hold | **pass** | `retention.rs:50` CANDIDATES skips: employees with an active hold (`held_employees`: `lifted_at IS NULL AND (until IS NULL OR until >= today)`), open case days (punch day and the day before), and PENDING `time_corrections` (same two days). Placing a hold and running a batch share one per-tenant advisory xact lock (`holds::lock_company`, taken before the read in `retention.rs:88`), so a hold placed during a run waits for the batch and every later batch sees it. Test `punch_retention_db.rs` covers manual, violation, objection, open correction and open violation against free rows, and shows that a lift lets the next run delete. |
| S4-2 ledger | **pass, with deviation (a)** | One intent per employee before the DELETE, a failed put aborts the batch, `Confirmed` only after COMMIT, `Aborted` on a definite rollback. The test compares `MemoryLedger.confirmed_record_ids()` with the deleted ids. Accepted for this PR: production wires `LogLedger` (`worker/src/main.rs:240`) and there is no bucket or restore replay yet (issue 2026-12-25_T-0242-s4-deletion-ledger-bucket). Condition s632-1 below applies. |
| S4-3 job role | **pass** | `JobContext::begin` uses `begin_tenant(job tenant)` on the worker pool (`app_worker`, not BYPASSRLS per infra). No definer function. Every statement is also filtered by `tenant_id = $1`. 0078 revokes DELETE on positions from `app_user`, and the test `the_api_role_cannot_delete_positions` checks it. The audit event holds counts only (deleted, employees, retention_days). The run test shows tenant B's positions untouched. |
| S4-4 DSR export | **pass** | `punch_export::employee_punches` filters `t.tenant_id = $1 AND t.employee_id = $2` (plus RLS), and the LEFT JOIN on positions is keyed by tenant and punch. The test covers X vs Y in tenant A and Z of tenant B read from A's context, which returns empty. |

### Other things I checked
- Holds: every route calls `caller.require(HOLD_MANAGE)` before it touches data.
- The composite FKs `(tenant_id, violation_id, employee_id)` and `(tenant_id, objection_id, employee_id)` mean a hold can only name a case of the same employee in the same company. A foreign or other-employee id gets the same 400 UNKNOWN_ID, so the FK is not an oracle.
- The lift is one guarded UPDATE, and the trigger freezes a lifted row. A hold is never deleted (no DELETE grant).
- Hold reasons are not written to audit or logs, and a test asserts it.
- Notice acks: insert-only with column grants, no UPDATE or DELETE grant, `shown_at` is capped with `LEAST(now())`, and the isolation test passes.
- Settings 30..180: `retention_days_of` clamps on read, and the lowered setting applies at run time (`d.day + retention < today`), which covers S4-5.
- The DB CHECK on `purge_after` (at most 180 days) is in place.

### Deviations
- (a) LogLedger: accepted with condition s632-1.
- (b) The DSR export is a module function only. Accepted: with no route there is no read path yet. The privacy-center route must check the right and the requester's identity (s632-6).
- (c) POST `.../lift` instead of DELETE. Accepted: the action is a state change with a reason, and the matrix covers it.
- (d) A company-wide `privacy.hold.manage` with no per-employee scope. Accepted: it is the most restrictive option (owner and HR admin only, marked sensitive in the catalog).

### Hardening for T-0116 (non-blocking)
- **s632-1 (gate)**: no real-tenant positions may be written in production (S2 go-live) until the ledger bucket and the restore-drill replay exist. Until then, the log retention of the `deletion ledger intent` events must be at least the backup retention, and log access must be restricted. Without that, a restore brings deleted coordinates back with no record of what to delete again.
- **s632-2**: `open_cases.rs:12` treats only `PENDING_APPROVAL` violations and `SUBMITTED` objections as open. An APPROVED violation whose objection window is still open (0062) does not hold that day. Add "approved and objection period not ended", or document that HR places a manual hold.
- **s632-3**: a correction or violation inserted between the CANDIDATES read and the DELETE is not locked (READ COMMITTED). The window is milliseconds at 03:40. Either repeat the open-correction and open-case guard inside the DELETE's WHERE, or take the same advisory lock in the correction and violation inserts.
- **s632-4**: `retention.rs:193` `ensure_schedule` has no caller yet. S2 must call it in the same transaction that keeps the first position, with a test. Otherwise kept positions are never purged.
- **s632-5**: `ledger.rs:58` LogLedger writes up to 2000 position ids in one log line, together with `person_id`. That is acceptable (pseudonymous ids, no coordinates), but the log sink must classify this event as PDPL-relevant (retention, access).
- **s632-6**: the privacy-center route for the DSR export must require the right, verify the requester's identity, and audit the export (no content in the audit).
- **s632-7**: anyone with `privacy.hold.manage` can lift a hold placed from a discipline case, after which the next run deletes. Consider requiring the case to be closed, or a second person, for DISCIPLINE_* holds.
- **s632-8**: add a test that a batch stops at BATCH=2000 and that `more` loops (today it is only exercised under the limit).
