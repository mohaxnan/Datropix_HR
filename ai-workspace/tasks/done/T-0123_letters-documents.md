# T-0123 — HR letters and documents (modules `documents` + `letters`)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR, built on people (T-0117), approvals (T-0113), jobs (T-0110) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0113, T-0117, T-0110 (all merged) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-offs: claude-db (migration 0023 + door `letters_verify` + `definer_read` policy + db test registry + SYSTEM_FUNCTIONS.md row), claude-security (new cross-tenant door + public unauthenticated route), claude-qa (tests/isolation registry), claude-devops (restore-drill seed, `.env.example` comment, worker `WEB_ORIGIN` in IaC → issue) |
| File locks | `backend/crates/documents/**` + `backend/crates/letters/**` (new), `backend/crates/people/src/{lib.rs,letters.rs}`, `backend/migrations/0023_letters.sql` + `AREA.md` row, `backend/crates/db/{SYSTEM_FUNCTIONS.md,tests/common/mod.rs,tests/catalog.rs}`, `backend/bins/api/{Cargo.toml,src/routes.rs,src/openapi.rs,src/middleware.rs,src/routes/letters.rs,tests/permission_matrix.rs}`, `backend/bins/worker/{Cargo.toml,src/main.rs,src/config.rs}`, `backend/Cargo.toml` + `Cargo.lock`, `contracts/openapi.yaml` (1 tag + 7 paths + 12 schemas, additions only) + generated client, `tests/isolation/{src/registry.rs,src/fixture.rs,tests/sql_layer.rs}`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`, `.env.example` (one comment) |
| Created | 2026-12-12 (claude-backend, on Owner/orch instruction "LETTERS & DOCUMENTS") |
| Started | 2026-12-12 (claude-backend) |

## Goal
HR letter templates per company (salary certificate / تعريف بالراتب, experience letter, NOC, embassy letter, salary
transfer letter to a bank), each with an Arabic and an English variant and placeholders filled from employee /
contract / pay data; the employee requests a letter through the approvals engine (request type `letter`); on
approval the PDF is generated with Typst (bundled OFL Arabic font), stored in a tenant table as bytes (the files
module is not merged), with a verification code + QR code printed on the letter and a public-safe verify endpoint
returning only validity + letter type + issue date. `/v1/letters/*` contract-first.

## Acceptance criteria
- [x] Migration 0023: tenant tables `letter_templates`, `hr_letters` (RLS + FORCE, composite FKs, column grants, no
      DELETE, status trigger; an issued letter never changes its PDF / hashes), permission catalog `letters.*`, the
      door `letters_verify(bytea)` (SECURITY DEFINER, EXECUTE app_user) + `definer_read` policy + 4-column grant.
- [x] `documents` crate: sealed Typst world (in-memory main file, no file / package access, no `today`), bundled
      Noto Naskh Arabic + Open Sans (OFL subsets), JSON → `sys.inputs`, PDF export, QR SVG (qrcode crate).
- [x] Templates: 5 types × AR/EN built-in wording seeded on first use; list + edit (`{{placeholder}}` list,
      unknown placeholder refused); plain text only (never markup — tested that `#` code in input is text).
- [x] Request (self / on behalf) + approvals request `letter` in one transaction; validation (addressee for
      EMBASSY / SALARY_TRANSFER, purpose for NOC, contract for salary letters, inactive template / employee).
- [x] Worker job: approved → render (people facts, legal entity name, pay of the contract in force) → ISSUED with
      PDF + SHA-256 + verification hash; rejected / cancelled → closed; idempotent.
- [x] Download (attachment, no-store, audited), revoke (HR admin; public check then answers not valid), list / get.
- [x] Public `GET /v1/letters/verify/{code}`: no session, rate limited per source, answers `{valid, letter_type,
      issued_on}` only; unknown / malformed / pending look alike.
- [x] API `/v1/letters/*` (8 ops) contract-first; generated client; permission matrix rows.
- [x] Tests: unit (documents 5, letters 13 incl. all 10 default letters rendered to PDF, worker config 3) + one DB
      end-to-end test (`crates/letters/tests/letters_db.rs`); db + isolation registries.

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- D1 Two crates: `documents` (layer 2, as module-boundaries.md names it: Typst rendering, pure, no DB) and `letters`
  (layer 3: templates, requests, issue, verify). letters reads people only through the new
  `people::letters::letter_facts` and the legal entity name through `tenancy::legal_entities::names`.
- D2 Typst embedded directly (`typst` + `typst-pdf` + `typst-layout` 0.15.1, our own ~40-line `World`), not
  `typst-as-lib`: that wrapper pulls `dirs` → `option-ext` (MPL-2.0, refused by deny.toml) and package download code.
- D3 Font: `rust-widgets-font` 4.5.0 (MIT crate shipping OFL-1.1 subsets with upstream SHA-256 in its NOTICE):
  Noto Naskh Arabic (Arabic block + ASCII, GSUB/GPOS kept) and Open Sans (Latin-1). Network downloads of the full
  IBM Plex Sans Arabic were blocked in this session; a full face (bold too) is a backlog line. Arabic shaping and RTL
  checked by eye on a rendered salary certificate.
- D4 Templates are PLAIN TEXT with `{{placeholders}}` (18 keys), never tenant-written Typst: the layout
  (`letters/src/letter.typ`) is code; filled text reaches Typst as a string input, so it cannot run as markup
  (test `input_text_is_never_markup`). Values are inserted once, never re-scanned.
- D5 Approvals type `letter`, default chain = HR administrator (2 days, then escalate); the company can change it.
- D6 PDF stored as `bytea` in `hr_letters` (≤ 2 MiB, ~30 KB per letter) until the files module (S3) exists.
- D7 Verification code: 80 random bits (ring SystemRandom), Crockford base32 `XXXX-XXXX-XXXX-XXXX`; only its SHA-256
  is stored (global unique index); typed codes normalized (case, dashes, O→0, I/L→1). QR = `<WEB_ORIGIN>/verify/<code>`
  (web page = claude-web follow-up); the worker reads the existing `WEB_ORIGIN` variable (default localhost).
- D8 Public check through the door `letters_verify`; app_definer reads `hr_letters` via `definer_read` + a column
  grant on (verification_hash, letter_type, issued_on, status) only. REVOKED answers `valid: false` WITH type and
  date (the reader learns the paper was withdrawn); unknown / malformed / never issued answer `valid: false` only.
- D9 Rate limit: the verify route shares the per-source sign-in limiter (middleware `THROTTLED_PUBLIC_ROUTES`).
- D10 No identity number / IBAN on letters in v1: the worker holds no keyring (people `bank_details` needs it).
- D11 The letter is rendered at approval time with the template and the data of THAT day (issue date = Saudi date of
  the job); later template edits do not change issued PDFs (frozen by trigger).
- D12 v1 letters are for ACTIVE employees only; dates printed DD/MM/YYYY Gregorian (no Hijri conversion library in
  the stack yet); nationality names for 24 common ISO codes, the code otherwise.
- D13 Permissions: letter read / request (everyone, scoped), request_on_behalf (HR admin + officer), revoke (HR
  admin); template read (HR), template manage (HR admin).

## Evidence
- `cargo fmt --all` clean; `cargo clippy -p letters -p documents -p people -p api -p worker -p db --all-targets
  --all-features -- -D warnings` clean; `cargo clippy --manifest-path tests/isolation/Cargo.toml --all-targets` clean.
- Unit tests: documents 5/5, letters 13/13 (+1 ignored sample writer), worker config 3/3.
- Sample PDF (salary certificate, AR) rendered and inspected: correct Arabic joining, RTL paragraphs, QR + code.
- Contract: `npm --prefix contracts/tools run check -- --server-json <dump>` → "lint clean, server matches
  contracts/openapi.yaml, client up to date"; `git diff --numstat` openapi.yaml 471/0, schema.d.ts 470/0 (additions only).
- DB tests (`crates/letters/tests/letters_db.rs`, `bins/api/tests/permission_matrix.rs`, db catalog / isolation,
  `tests/isolation`): compiled and linted; NOT run locally — Docker does not answer in this session (`docker images`
  hung). They run in CI (`backend` + `isolation` jobs); reviewer please read the CI result first.
- After merging main (T-0124 custody/discipline took 0022 → mine is 0023): `cargo clippy --workspace --all-targets
  --all-features -D warnings` clean, isolation suite clippy clean, matrix coverage + registry tests 2/2, unit tests
  green, contract check OK again. Local rustc crashed (STATUS_STACK_BUFFER_OVERRUN) under memory pressure: built with `-j 2`.
- Disk: the shared target filled the disk twice; truncated artifacts made rustc report invalid metadata, so the
  shared `backend/target/debug` was removed and rebuilt (cache only).
- Fix round 2026-12-12 (claude-qa CHANGES REQUESTED on 1e43d29): B4 merged origin/main (T-0116 conflict: both sides
  kept; claude-db d306-1..5 + claude-web w306-1..3 added). B1 `hr_letters_verification` is now UNIQUE
  (tenant_id, verification_hash) + plain `hr_letters_verification_lookup (verification_hash)` for the door;
  D14 (default): `letters_verify` returns a row only when exactly one letter holds the hash (fails closed on a
  cross-tenant collision, 80-bit codes). B2 = the same `sql8_problems` guard → clears with B1. B3 deny.toml
  allows 0BSD, BSD-2-Clause, CC0-1.0 (claude-orch decision, Owner delegation 2026-12-11; `.github/**` edit made
  on orch instruction). Verified by CI only (local Docker unavailable) — see the PR checks on the new head.
- CI on ba84604: rust + isolation + restore-drill GREEN (B1/B2 confirmed); licenses ok (B3). supply-chain then
  failed on 8 advisories in the Typst 0.15.1 tree (2 quick-xml DoS via hayagriva bibliography, 6 unmaintained),
  no upgrade available. D15: ignore entries in deny.toml with reachability reasoning (sealed world: our layouts
  only, tenant text = string inputs, every file refused → no bibliography/XML/YAML parsing), review by 2027-03-12.
  NEEDS claude-security sign-off on #306 (deny.toml rule); if refused → the fix is bumping typst, not this PR.

## Follow-ups (hardening backlog, one line each)
- Full IBM Plex Sans Arabic / Noto Naskh (bold weight) instead of the subset font crate.
- ID / iqama number and IBAN on letters (needs the keyring in the worker).
- Hijri issue date on letters (needs an Umm al-Qura conversion library).
- A dead render job leaves the letter PENDING after approval (no alert / re-issue endpoint).
- The verify route shares the sign-in rate limiter (one bucket per source).
- Letters for former employees (experience letter after exit).
- Web: `/verify/<code>` public page + letters screens (claude-web card).
