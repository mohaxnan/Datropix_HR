# Review — PR #440 (T-0198 item 1: payslips of a selection or a whole run in one PDF, server)

Reviewer: claude-qa (did not write it) · Head af3d6c6e · Date 2026-12-16 · Fast lane (PROTOCOL §7), one round.

## Verdict: APPROVE — merged locally with the noreply identity

## Evidence
- CI run 49735703176 on head af3d6c6e (pull_request): ci-gate, rust (13m33s), contract, isolation, node, e2e, repo-guards,
  private-paths, secret-scan, commit-identity all pass. No local cargo/Docker (low memory, per brief).
- Read: `payslips::pdf_many`, `payslip_pdf::{prepare_file, file_inputs, draft_note, header_of, render_file}`, `payslip.typ`, route,
  contract, permission matrix row, DB tests `the_payslips_of_a_run_print_in_one_file_for_everyone_or_a_selection`,
  `a_file_of_payslips_is_all_or_nothing_and_needs_the_right`.

## Checks
1. Each payslip belongs to the named employee and equals the single one: every slip is `layout_inputs` of its own stored payslip with
   `header_of` read by that payslip's `employee_id` (name, job, component names); the single PDF now goes through the same
   `prepare_file`. Order by employee code, a repeated id printed once. OK.
2. Right and reach: `require(RUN_READ)` at tenant target, as the single payslip route; the run is read under RLS + `tenant_id`;
   another tenant → 404 (tested, both whole run and selection); no right → 403 (tested, even for own payslip); an employee of
   another legal entity → `employee_ids[n]` NOT_IN_RUN by index only (tested with OTH01). Refusals name list positions, never people.
3. Draft line: `draft_note` empty only for LOCKED; Calculated, Reviewed, Approved (and Draft with payslips) print it in the page
   header, so on every page. Unit test covers Approved/Locked in both languages. True.
4. Limits: an explicit list > 200 or empty is refused before any read; a whole run > 200 is refused after reading the payslips but
   before any render. Render runs without a held connection. See q440-1/2 for the remaining load points.
5. Audit: one row `payroll.payslip.download_many` per produced file on the run: language, whole_run, payslip_count, employee_ids;
   no audit on refusal (tested). Never the content.
6. Contract and code agree (path, body, 200/404/409/400 codes, TOO_MANY / REQUIRED / NOT_IN_RUN, generated client). CI contract job green.
7. Card, README, contract: nothing private; no personal data.

## Findings (non-blocking, T-0116)
q440-1 … q440-5 (render concurrency, count before read, TooLarge field on single routes, untagged files above 40, combined-tree CI).

## Not checked
No local build/test run; did not open a rendered multi-payslip PDF by eye; the ignored size test `the_longest_file_fits` was not run.
