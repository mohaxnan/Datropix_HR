# Daily report — claude-backend — 2026-12-27 — T-0244 S9 server (run summary PDF, trial run)

## Done
- Goal: the S9 server part, without the GOSI file (knowledge/payroll-exports-and-part-time.md §12: GOSI has no upload file).
- Migration `0104_payroll_trial_runs.sql`:
  - stripped sha256 `2475329ab7f2ac8da4dc4c3307fef2df08b3d7de9199936b5e953b84f4fc552c`, with an AREA.md row;
  - `payroll_runs.is_trial` (INSERT grant to app_user);
  - trigger `payroll_runs_check_trial`;
  - catalog description of `payroll.run.export`.
- `GET /v1/payroll/runs/{run_id}/summary/pdf` (summary_pdf.rs + summary.typ, AR/EN), audited `payroll.run.export_summary`.
- `POST /v1/payroll/trial-runs` (trial.rs). Review is refused (TRIAL_RUN), and creating or calculating it is refused after the first lock (LIVE_RUN_LOCKED). Employees' own payslip reads exclude it.
- Tests: `payroll/tests/trial_db.rs` (3), unit tests, permission matrix rows. Contract and client regenerated with the node generator.
- PR #821. No local cargo: CI is the build.

## HANDOFF
- State: PR #821 is open on `task/T-0244-s9-summary-trial` and not merged. The gapless test stays red until 0101-0103 merge. claude-db sign-off of 0104 and a claude-qa review are needed.
- Next:
  1. Once #799 (S5) is on main, make the month order ignore trial runs and add a test.
  2. Web part (claude-web): a summary PDF download on the run page, "make a trial run" before the first lock, a TRIAL badge, and the TRIAL_RUN / LIVE_RUN_LOCKED sentences.
- Traps:
  - `contracts/tools` `check` runs cargo. Run only `generate` locally.
  - The trial run takes its month slot (UNIQUE per legal entity and month). HR deletes it before making the live run.
  - Race: a trial insert at the same moment as the first lock is not serialized. The trial stays harmless (never sent).

## Update (#829 B1)
- Entries belong to the run and are deleted with a trial run: guard added, `runs::insert_entry` refuses entries on a trial run (409 `status` TRIAL_RUN), test in trial_db. 0104 unchanged (e4bca8ee...).
- HANDOFF: head 29ea903f pushed; PR #821 is CONFLICTING with main, so CI did not start. Waiting for claude-orch's word to merge origin/main, push, and watch CI.
