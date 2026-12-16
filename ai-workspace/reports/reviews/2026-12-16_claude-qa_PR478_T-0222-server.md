# Review — PR #478, T-0222 server part (claude-qa, fast lane)

Head `06ef0e10`, ci-gate green. Author: claude-backend. Verdict: **APPROVE**.
Read only: no cargo, no Docker, no browser (low memory). The proof of build and tests is the CI run of the PR.

## Checked
1. **Check again only from SCAN_FAILED.** `Files::check_again` matches the locked row: `ScanFailed` goes on; `Infected` → 409 `HARMFUL`;
   `AwaitingUpload` → 409 `NOT_UPLOADED`; `Removed` → 404; `Quarantined`/`Clean` → the file as it is, nothing started.
   The UPDATE is guarded by `status = 'SCAN_FAILED'` by name, so a status value this version does not know is never moved.
   Bytes of a SCAN_FAILED file are kept (only INFECTED enqueues a sweep, `jobs.rs`), so the new scan has bytes to read.
2. **Rights, tenant and entity first.** Same order as `remove`: tenant-scoped `find` → `authorize_existing(Open)` (who may not see it gets 404)
   → module `authorize(Attach)` (rights of attaching, locked run gives the module's 409) → only then the status answer. Test: a person who may only
   open gets 403 and starts nothing.
3. **Stays closed.** It goes back to QUARANTINED; only the scan job turns it CLEAN; links need CLEAN. Test opens a link only after CLEAN.
4. **Two presses, one check.** The row is locked `FOR UPDATE` before the status is read; the second press waits and sees QUARANTINED.
   Test: two at once and a third → one scan job (`scans_asked == before + 1`).
5. **Payslip PDF.** Only the two fact rows change ("أيام الخدمة في الشهر" / "الأيام المدفوعة"); test asserts `net` and `sections` equal
   with and without the added day. Direction: `payslip.typ` sets `dir: rtl` for Arabic; the sum is wrapped in LRI…PDI (U+2066/U+2069),
   so "31 + 1" stays one left-to-right unit and the Arabic line reads "31 + 1" then "من 31". PDF renders in both languages (test).
6. **Counts.** `count_of_records` returns usable (QUARANTINED, CLEAN) and unusable (INFECTED, SCAN_FAILED) apart; `file_count` unchanged;
   `update_entry` carries both. Tests cover (3,0) → (1,2) → (2,1) → (1,2).
7. **Contract and client.** `POST /v1/files/{file_id}/check` (`checkFileAgain`) and `RunEntry.unusable_file_count` in `openapi.yaml` and
   `schema.d.ts` agree (field optional by `serde(default)`); permission matrix and the no-storage test list the new route.

## Non-blocking (T-0116, q478-1..4)
See the hardening backlog.

## Not checked
No local build or test run; the rendered PDF not looked at by eye (isolate characters assumed invisible by the shaper); no browser.
