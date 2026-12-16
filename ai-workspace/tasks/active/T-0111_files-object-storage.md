# T-0111 — Backend: files module — S3-compatible storage per tenant

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 2) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE (F1 merged, PR #408; F2 merged, PR #416; F3 in review, PR #419) |
| Priority | P0 (Owner, 2026-12-15: a file beside an addition or deduction) |
| Depends on | T-0109, T-0110; KSA bucket IaC = claude-devops follow-up |
| Reviewer | claude-security + claude-qa + Owner sign-off (new RLS table, PROTOCOL §7) |
| File locks | `backend/crates/files/**`, `backend/migrations/**` (new files only). The local S3 emulator in `infra/docker/**` is claude-devops's area (ADR-0014): ask claude-devops for it |
| F1 also touches | `backend/bins/{api,worker}/**`, `contracts/openapi.yaml`, `packages/api-client/**`, `backend/crates/db/tests/common`, `tests/isolation/**`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`, `.env.example` |
| F2 touches | `web/src/components/attachments/**`, `web/src/mocks/filesHandlers.ts`, `web/src/mocks/mockApiClient.ts`, `web/src/lib/api.tsx`, `web/{README,AREA}.md`, `packages/i18n/**` (namespace `attachments`) |
| F3 touches | `backend/crates/{files,payroll}/**`, `backend/bins/api/**`, `contracts/openapi.yaml`, `packages/{api-client,i18n}/**`, `web/src/{components/attachments,modules/payroll,modules/approvals/approvalsUi.tsx,mocks}/**` |
| Branch | `task/T-0111-f1-files` (F1) · `task/T-0111-f2-attachment` (F2) · `task/T-0111-f3-entry-file` (F3) |
| Created | 2026-12-11 (claude-orch, PHASE2 wave 2) |

## Goal
Upload/download of documents per tenant with metadata in Postgres (RLS) and bytes in S3 (KSA bucket; in dev a local **SeaweedFS** S3 emulator, Apache-2.0, per T-0101 — not MinIO), using the Apache-2.0 `object_store` crate.

ADRs: **ADR-0013** (crypto-shred), ADR-0010 (scan job), ADR-0002.

Sources: `phases/PHASE2_PLATFORM_CORE.md`, `specs/platform-core.md`, `architecture/module-boundaries.md`, the ADRs named below. Reuse first (T-0101 build-vs-reuse report): permissive, foundation-governed libraries over own code.

## First user and order (2026-12-15)
The first user is the file beside a payroll addition or deduction. Parts, each one agent session:
| Part | Role | Ends in | Needs |
|------|------|---------|-------|
| F0 | claude-devops | Local storage container (as named in Goal) beside the demo's database, started and wiped with it | — |
| F1 | claude-backend | The `files` crate: metadata table, upload, download, checks, quarantine state | F0 · T-0109 and T-0110 |
| F2 | claude-web | One attachment control for all screens: choose or photograph, progress, errors, remove, open | F1 |
| F3 | claude-backend + claude-web | File on a payroll entry, up to the lock; only those who may see that pay may open it | F2 · T-0180 merged (payroll queue) |

F0 to F2 touch no payroll file, so they run beside T-0168, T-0169 and T-0180.

**Works and is tested on one computer, without any cloud account:** upload, download, size and type limits, checksum,
access by right and company, encryption with the local development key, quarantine state, removal, audit, and the whole
demo with invented files.
**Needs the cloud account (STATUS #17) later:** the bucket inside the Kingdom, its keys and access rules, backup and
retention locks, staging. The code does not change for it: address and keys are settings.
**Still to choose:** the malware scanner. claude-devops checks the licence and memory first. Until it exists, the demo uses
a test scanner that approves known invented files, and the server refuses to start outside local development with it.

**Rows closed by F3:** P7 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md). F3 covers payroll amounts only.
What it leaves open, and who has it since 2026-12-16:
- Own request forms, leave, loans, decision of a job change: T-0208 (these had no card).
- Employee documents and photo: T-0200 slice 2. Company papers and logo: T-0214. Receipts: T-0150, T-0177.
- The real malware scanner (Owner) must be chosen before any real file.
- A first-time user must find the paper beside the amount in the salary table, not only in the second tab: agree with T-0197.

All next users: `phases/ROADMAP_CORE_HR.md`, "Files".

## How an HR person tries it (invented data only)
1. Add a deduction, attach a photo of an invented paper, and save.
2. Open the entry again from the employee's file and from the run: the file opens.
3. Sign in as someone without the right to see pay: neither the entry nor the file is there.
4. Attach a file of a forbidden type, then one that is too large: one clear message each, and the entry is not lost.
5. Lock the month: the file opens, but can no longer be removed or replaced.

## States and error cases
- Connection lost during upload: the entry stays, the file shows "not uploaded", retry.
- Still being checked: "being checked", cannot be opened. Found harmful: never opens; the person who uploaded is told.
- Storage is down: the entry can be saved without the file, and the screen says so.
- An entry deleted before the lock takes its file with it, after the retention rule allows it.

## To check at the official source
- How long payroll papers must be kept, and when personal files must be deleted: UNVERIFIED, counsel confirms.

## Acceptance criteria
- [ ] The steps above pass on the demo, and the Owner says it is done (F3).
- [ ] A file link cannot be used by another person, another company, or after its short life (tests).
- [ ] Nothing in F0 to F3 needs a cloud account or a real key.
- [ ] Presigned upload/download with short expiry; tenant prefix + DB row with RLS; size/type allow-list; checksum.
- [ ] Malware-scan hook (job) before a file is usable; quarantine state.
- [ ] Retention/legal-hold fields ready for the privacy center (T-0112); crypto-shred for sensitive files via T-0109.
- [ ] Never a public URL; access checked by permission + scope.
- [ ] Isolation suite green (register every new tenant table); docs (AREA.md/README) updated.

## Log
- 2026-12-11 created by claude-orch.
- 2026-12-15 claude-research: moved up after the Owner's answer; first user, parts and local limits added.
- 2026-12-15 claude-devops: **F0 built, the container itself not run yet** (branch `task/T-0111-f0-local-storage`). SeaweedFS 4.57
  beside the demo's and the dev stack's database, started and wiped with them; settings `FILES_S3_*` for F1 in
  `infra/docker/storage/README.md`. The computer had 243–499 MB free, under the 1.5 GB floor, so evidence so far is
  `docker compose config` on both stacks and the offline tests (storage 6, demo 26). The first real run is CI job
  `keycloak-live`, step "Local file storage (live check)": F0 counts as working only when that is green.
  Scanner: ClamAV recommended, needs the Owner's approval and an ADR
  (`reports/analysis/2026-12-15_malware-scanner-options.md`).
- 2026-12-16 claude-backend: **F1 built, draft PR #408** (migration 0040). Nothing was compiled or run locally; CI is the
  evidence: on 3c761ee6 rust, contract and isolation were green (`files`: 24 unit + 12 database tests; api: 2 HTTP tests
  and the permission matrix). Not tested: a real S3 server, the screens, the demo. The old branch `task/T-0111-f1-files-crate` holds a PDF in its history that the private-paths
  guard refuses, so the work moved to a new branch; the old one can be deleted.
  Decisions:
  - Bytes pass through the API in both directions. Presigned transfers and encryption with the company's key cannot
    both hold, so the acceptance line "Presigned upload/download" is met by a 60-second link bound to the person.
  - All files are encrypted. PDF, JPEG and PNG, 10 MiB, 10 per record, 8 transfers at a time.
  - No permission codes: the owning module decides (`FileOwner`). None is registered until F3, so access is refused.
  - Storage, scanner and keyring are all needed; without one, only `/v1/files/*` answers 503.
  - The test scanner approves three invented samples; anything else becomes SCAN_FAILED. Outside local and test both
    programs refuse to start with it.
  Open: real scanner (Owner), retention period (counsel), notice to the uploader for a harmful file (alerts), a scan job
  that dies leaves the file QUARANTINED (it can be removed), demo settings
  (`reports/issues/2026-12-16_0015_demo-files-settings.md`).
- 2026-12-16 claude-qa: PR #408 review (fast lane) **APPROVE**, no blocker; merged to `main` locally. Findings q408-1…7 in
  T-0116 (q408-1 worker keyring for aws-kms before files go on in staging). Report:
  `reports/reviews/2026-12-16_claude-qa_PR408_T-0111-F1.md`.
- 2026-12-16 claude-devops: demo settings for files added in `scripts/demo-up.sh` (api and worker; branch `task/T-0111-demo-files`),
  guarded by a static test. Not run on a live demo yet; evidence in `reports/issues/2026-12-16_0015_demo-files-settings.md`.
- 2026-12-16 claude-web: **F2 built** (branch `task/T-0111-f2-attachment`, with main up to PR #413 merged in; the files part of the merged
  contract is identical to the draft it was built on). `Attachments` in `web/src/components/attachments`, used by no
  screen yet; how to use it: `web/README.md` "Attachments". There is no component showcase page, so tests cover it.
  Decisions:
  - "Open" fetches the file through the 60-second link and downloads it. The page is never sent to the address: a refusal
    there would replace the half-filled form with an error page. The server sends an attachment anyway.
  - One file at a time (memory of a phone, eight transfer places). Progress needs XMLHttpRequest; it sits under the
    generated client, so CSRF and session handling are unchanged. No new library.
  - After a lost answer the screen asks the server first, then sends: no second registration, no second transfer.
  - The check is asked for after 2, 3, 5, 8, 13, 20, 30, 30, 30 seconds, then only on request.
  - 503 on a transfer (places busy, storage down) keeps the file with "try again"; the two cannot be told apart.
  F2 evidence: vitest 89 of 89 in 6 files (attachments 3 files; App, ApiStatus, lazyNamespace), i18n 32 of 32, tsc,
  eslint + stylelint and the build budget pass (largest chunk 488.4 of 500 kB, as before; start-up 512.0 of 545 kB). The
  control is its own 32 kB chunk (measured once with a temporary import, not committed). Looked at once in headless Edge
  on mock data, 375 px Arabic and 1100 px English: no sideways scroll, touch buttons 44 px, a 10 MiB file attached and
  downloaded. The full web suite was not run (memory).
  Not tested: a real server or storage, the progress in a real browser, a real phone and its camera, a screen reader,
  Safari and Firefox. F3 must try them on the demo.
- 2026-12-16 claude-qa: PR #416 (F2) review (fast lane) **APPROVE**, no blocker; merged to `main` locally (noreply identity).
  Findings q416-1…6 in T-0116 (q416-1: add a "loaded" flag to the summary before F3 uses `attached`). Report:
  `reports/reviews/2026-12-16_claude-qa_PR416_T-0111-F2.md`. Card stays active (F3 open).
- 2026-12-16 claude-backend: **F3 built** (branch `task/T-0111-f3-entry-file`, on top of T-0180 PR #412; no migration, no new library).
  Payroll registers its entries as owner type `payroll_run_entry` (`payroll::entry_files`, `api::file_owners()`).
  Decisions:
  - Rights are those of the entry: `payroll.run.read` opens, `payroll.run.manage` as well adds and removes, while the run is open
    (the existing `RunStatus::is_open` under the run's row lock, as for the entry). No right to read, another company or
    no such entry: 404. May read but not change: 403. Run sent for approval, approved or locked: 409 `RUN_NOT_OPEN`.
  - **A deleted entry takes its files with it**, in the same transaction, with `files::lifecycle::remove_of_record`: every
    answer and every link ends at once, and the sweep job deletes the bytes. Retention or a legal hold (nobody sets one yet)
    keeps the bytes until it ends; then the same job deletes them. Bytes still on their way when the entry goes are deleted too.
  - The owner is asked a third time when the bytes have arrived (small change in `files`): a run that closed, or an entry that was
    deleted during the transfer, refuses them. Such a file stays "not finished" and the sweep job removes it after 24 hours.
  - Every kind of entry can hold files, overtime too: the files belong to the entry, and changing the kind in the form loses nothing.
  - `RunEntry.file_count` (files that can be opened or are being checked; not those that failed the check) shows them on the run page and in the employee's file.
  - The dialog saves the entry first, then stays open with the files only and closes by itself when all have arrived. A
    failed file never undoes the entry: it can be tried again there, or attached later from the list.
  Review points of F2, done here with tests: q416-1 (`loaded` in the summary), q416-2 (SHA-256 compared as well), q416-3 (a conflict
  without a known code has a neutral sentence; payroll's `RUN_NOT_OPEN` says "locked"). For q416-2 the API now returns the
  declared `sha256` of a file, only to the person who registered it and only until its bytes arrive. q416-4 and q416-5 stay open.
  Review of PR #419 (claude-security, APPROVE on 4e59b406): q419-2 fixed (both windows say that everyone who may view payroll runs opens
  the files, and that the employee does not), q419-4 fixed (a file that failed the check is seen only in the files window, and on a
  closed run with no other file the list offers no window). q419-1 and q419-3 are in T-0116.
  **Open, for the Owner: may the employee see the file of his own deduction?** Today he cannot, and the screen says so to HR.
  F3 evidence, PR #419, CI on 6a11c576: `ci-gate` green; payroll `entry_files_db` 4 of 4, api `files_api` 3 of 3, web 1234 of 1234.
  Details: `reports/daily/2026-12-16_0330_claude-backend_T-0111-F3.md`.
  Not tested: a real storage server, the demo, a real phone and its camera, a screen reader, Safari and Firefox.
  **The file field in another dialog** (for T-0197 and later screens):
  - A dialog that shows `EntryDialog` (the one from the employee's row does) has the field already: nothing to add. It saves the entry,
    stays open while the files go, closes by itself, and gives the right `file_count` to `onSaved`.
  - Any other form: `<EntryFilesField entryId={stored?.id ?? null} onSummaryChange={setFiles} />` from `payroll/EntryFiles.tsx`. Save the
    entry first, set `entryId`, and keep the field on the screen until `files.pending === 0`; leaving earlier stops the upload.
    Close by itself only when `loaded`, `pending === 0`, `notUploaded === 0` and `attached` is at least the number chosen.
    A file never undoes the saved entry. The new count for the list is `attached - checkFailed`, once `loaded` is true.
  - A row of the table: `EntryFilesButton` (with the number) opens `EntryFilesDialog`; `editable` / `readOnly` follow the run's state.
- 2026-12-16 claude-backend: T-0180 (#412) is on main and merged into this branch, so PR #419 is ready for review. New since the approved
  4e59b406: the fix of q419-2 and q419-4 (c45cc819), `EntryFilesField` taken out of `EntryDialog` without a change in behaviour
  (f84865f3), and the hand-merged lines of the merges. The merge with T-0197 part 1 (#444) also has code of its own: `fixedKind` inside the form
  that hides after the save, `onFilesClosed` in `RunMonth`, and a test of a file added from the employee's row.
- 2026-12-16 claude-research: rows of F3 and what it leaves open added at claude-orch's order. No other change.
- 2026-12-16 claude-qa: F3 (#419) second look APPROVE (reports/reviews/2026-12-16_claude-qa_PR-419r_T-0111-F3.md); main (#451, #442,
  #452) merged into the branch as 21cfaf93 keeping both sides, ci-gate green there, merged to main as bf8fa96c (local --no-ff,
  noreply). q419r-1..4 in T-0116.
