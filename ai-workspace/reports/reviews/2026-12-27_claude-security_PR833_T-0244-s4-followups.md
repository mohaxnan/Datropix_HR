## claude-security review — PR #833 (T-0244 S4 follow-ups: queued reopen + queued payslip files, migration 0107) — **APPROVE**

Head reviewed: `15ccc8dc`. One round. No blocker (isolation / auth / data loss / wrong pay or legal).
claude-db reviews the 0107 SQL separately. CI was still pending at review time: the approval assumes green.

### What I checked and how it holds

**1. Cross-tenant and other-employee file access (every path).**
- Paths to a payslip file: `GET /v1/operations/{id}/files` (list), and the generic files service: `get`, files of a
  record, `createFileLink`, link open, `remove`, `check_again`, `register` (attach). Every files-service path goes
  through `authorize_row` -> `PayslipFiles::authorize` (owner type `payroll_payslip_file`), and the link is checked
  again at open (both before and after storage answers).
- `PayslipFiles::authorize` looks the row up by `owner_ref` under RLS (`tenant_id = $1` too): another tenant's file
  or an unknown `owner_ref` -> 404. Payroll reader = `caller.require(RUN_READ)`, which is scope ALL (company-wide),
  the same as the single payslip PDF. Employee branch = `payroll.payslip.read_own` (any scope) + own employee by
  membership + `made_while_locked` + current calculation + run LOCKED. Any other member -> 404 (no existence leak).
  Any action other than Open -> 403, so `register`/`remove`/`check_again` cannot touch these files.
- The list endpoint needs `RUN_READ` company-wide (403 mapped to 404) and an operation of kind
  `payroll.run.payslip_files`; the operation lookup is RLS-bound. An employee never gets a file id from any endpoint,
  so the employee branch is narrower than its rule, not wider.
- Guessable ids: operation ids and file ids are uuids, but guessing does not help: knowing an id gives nothing without
  `RUN_READ` (list) or the per-file owner check (file). Tests: another tenant's Owner gets 404 on list and on open and
  sees 0 rows (RLS); employee gets 404 on a colleague's file and on his own file of an unlocked run.

**2. Idempotency key reuse across users or tenants.**
- `jobs::operations::start_new` looks up `(tenant_id, kind, idempotency_key)` under an advisory lock keyed on the
  tenant too. Another tenant with the same key simply creates its own operation (no cross-tenant read). Same tenant,
  another requester (or another run / other terms / another language) -> 422 IDEMPOTENCY_KEY_REUSED, so user B cannot
  get A's operation back with A's key. Reading an operation by id: requester, or `RUN_READ` (else 404). Files of an
  operation: `RUN_READ` only. Test covers the 422.
- The reason is not part of the comparison (it is not stored in the operation); only the first request's reason is
  audited (`created` flag). Accepted: the audit shows the reason that actually started the reopening.

**3. Generated files stored CLEAN without an AV scan.** Accepted. The bytes come from our own Typst renderer, not from
a user; `check_bytes` still enforces type from content, size and hash; encryption with the tenant key and the same
object store as uploads; audit `files.file.generate`. Guard for the future: s833-9.

**4. Link lifetime and binding.** Unchanged existing link: 10 minutes, `file_links.membership_id` = creator, token
stored as sha256, open requires the same membership + not expired, and the owner check runs again at open (a right
removed or a run recalculated/reopened in the 10 minutes counts). Generated `uploaded_by_membership_id` = requester
only matters for unsent files (`seen_by_kind`), which these are not: it grants nothing.

**5. Orphaned / stale files after a recalculation or reopen.**
- Recalculation changes `calculated_at` -> `current = false` -> 409 RECALCULATED for readers, 404 for the employee;
  a running job fails with RECALCULATED instead of mixing versions (payslip read before run, version compared).
- Reopen (`status = CALCULATED`, `needs_recalculation = true`, `calculated_at` unchanged): employee -> 404 (not LOCKED).
  A payroll reader can still open a file made while locked (no DRAFT mark) until the run is recalculated: s833-1.
- Expiry: delayed job 7 days after the request, `remove_of_record` per `owner_ref` (unique per file, so it can never
  remove another record's file); the sweep purges bytes. Gaps if the expiry job fails all attempts or runs before a late
  retry writes files: s833-2. Rows of `payroll_payslip_files` are kept forever: s833-3.

**6. Reopen guards in the worker, with the actor's rights.** The worker resolves the requester's current membership
(`requester`, none -> 403) and calls the same `reopen_with` as the synchronous path: `caller.require(RUN_REOPEN)` again,
`lock_status` (row lock), RUN_NOT_LOCKED, STALE_VERSION via `expected_reopen_count`, payments, corrections, later sent
runs (row-locked before the checks, s776-1 fix), settled deductions incl. SALARY_HELD, `acknowledge_bank_file`. The
operation stores only `expected_reopen_count` + `acknowledge_bank_file`; the free-text reason goes only to the audit
entry `payroll.run.reopen_requested`, and the worker's audit names the operation. `RunAction::start` refuses Reopen
without a reason (400 REQUIRED), so no path queues a reopen without the audited request. 0107 grants app_worker only
`UPDATE (reopen_count, reopened_at)`; `wps_exported_at` stays app_user's.

**7. Trial runs (TODO T-0116 s4f-1).** Not a gap today, and not after #821 either: #821's migration 0104 trigger makes a
trial run never reach LOCKED (and never have `locked_at`), and the employee branch needs LOCKED + `made_while_locked`.
The `and not is_trial` guard is defence in depth; whichever of #821 / #833 merges second should add it (s4f-1).

### Non-blocking -> T-0116 rows s833-N
- **s833-1** (claude-backend): after a reopen without recalculation, a payroll reader still opens files made while
  locked (`current` true, no DRAFT mark) though the run is CALCULATED and needs recalculation. Internal readers only.
  -> store `reopen_count` (or the run status) with the file and treat a changed value as not current.
- **s833-2** (claude-backend): the delayed expiry job is the only removal path. If it fails all attempts, or a late
  retry of the files job writes files after the expiry ran, those files stay forever. -> the files job refuses after
  `expires_at`; a periodic sweep removes `payroll_payslip_file` files older than `KEPT_DAYS`.
- **s833-3** (claude-db + claude-research, PDPL retention): `payroll_payslip_files` rows are never deleted (no DELETE
  grant): employee id/code and file id stay forever, the FK to `employees` blocks any future hard delete/erasure of
  the employee, and the list after expiry returns file ids that 404. -> delete the rows with the files (or filter
  REMOVED files in the list) and decide the retention of this metadata.
- **s833-4** (claude-db): app_user has INSERT on `payroll_payslip_files` although only the worker writes. Least
  privilege: drop it and run the FK probes as app_worker.
- **s833-5** (claude-backend, docs): PR text says a deleted run's files return 404; for a payroll reader the code
  returns 409 RECALCULATED (`current` false), 404 only for the employee. Align the contract/README text.
- **s833-6** (claude-backend): the files job checks `RUN_READ` once at the start, not per file; a right removed
  mid-job still finishes the files (they still need `RUN_READ` to list and open). Re-check per batch if jobs get long
  at pilot size (with s4f-4).
- **s833-7** (claude-backend): `already_done` for a reopen on attempt > 1 counts any reopen after the operation was
  asked (another member's) as this operation's success. Outcome attribution only; the audit stays correct.
- **s833-8** (claude-backend, tests): add (a) the employee's own LOCKED file -> 404 once the run is reopened;
  (b) createFileLink by member A, open by member B -> 404 for this owner type; (c) the trial case with s4f-1.
- **s833-9** (claude-backend): `files::store_generated` is `pub` and marks bytes CLEAN without a scan. A future caller
  passing user-supplied bytes would bypass AV. -> document "server-rendered content only" on the function and add it
  to the review checklist (or restrict callers by a marker type).
