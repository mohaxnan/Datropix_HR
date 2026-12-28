# T-0176 — HR writes the company's own letter templates

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Requests slice 1 (row 7) |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (short spec, S0) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (S1 server, area session "Reports, letters & self-service") |
| Status | ACTIVE — S1 server merged (PR #895, migration 0121); S2 server merged (PR #916, migration 0122), both 2026-12-28; S3 web in review (branch `task/T-0176-s3-web`) WITHOUT the numbering page and WITHOUT changing who may ask; S4–S5 not started |
| Priority | P1 |
| Depends on | S1–S4: nothing open (the letters module T-0123 is merged). S5 (stamp and signature images) waits for T-0111 F3 (files crate owners, in review PR #419). Shares `contracts/openapi.yaml` and the `approvals` web facts with other cards: one at a time. |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · **claude-security on S1 (template safety, field classes) and S2 (who opens a PDF)** |
| Branch | task/T-0176-<slice>, for example task/T-0176-s1-kinds-and-versions |
| Created / Started / Done | 2026-12-15 / 2026-12-28 / — |

## Goal
HR writes a new letter, for example a training letter, drops in fields like name and job, sees the finished page, and
from then on employees can request it.

## What exists today (read at origin/main 2bc6a78e, migrations up to 0069)
- `letters` crate (T-0123, migration 0023): five fixed types (`LetterType` enum: `SALARY_CERTIFICATE`, `EXPERIENCE`,
  `NOC`, `EMBASSY`, `SALARY_TRANSFER`; `hr_letters.letter_type` and `letter_templates.letter_type` have a CHECK on
  these five). One editable template per type and language (`letter_templates`, UNIQUE (tenant, type, language)),
  edited IN PLACE by `PUT /v1/letters/templates/{letter_type}/{language}`: there are no versions.
- A template is plain text with `{{placeholder}}` tokens from a fixed list (`templates::PLACEHOLDERS`: names, code,
  honorific, nationality, job title, hire date, service end, contract type, salary basic / housing / other / total,
  company name, addressee, purpose, letter date, and the `{{gender:…|…}}` switch). Unknown tokens are refused on
  save. `templates::fill` replaces tokens once; the filled text goes to the Typst layout `letter.typ` as a STRING
  input (`documents::render_pdf`, sealed world: no files, no packages, no `datetime.today()`), so tenant text is
  typeset as text and cannot run. This is the safety the card needs; keep it.
- Request (`letters::request`): the row + an approvals request of type `letter` in one transaction; facts sent to the
  approvals engine are `letter_type` and `language` only (T-0194). The default chain is one HR-admin role step, and
  the company changes it in the approvals designer, where conditions can read `request.letter_type`
  (`approvals/src/kinds.rs` `condition_facts`). Chains also support AUTO_APPROVE steps. So no approver is fixed.
- Issue (`decision.rs`, worker job `letters.letter.decided`): APPROVED → render with the template **as it is now** and
  people data as of today, store PDF + SHA-256 + verification hash, `ISSUED`, in-app notice `LETTER_READY`. The job
  writes **no audit row** for the issue. Printed reference = `HR-` + 8 hex of the letter id (no numbering).
- Dates print `DD/MM/YYYY` Gregorian only. The backend has **no Hijri conversion** (`kernel::dates` keeps a Hijri
  value as written; T-0012 put conversion in the web package `@datropix/date-utils` via `Intl` `islamic-umalqura`).
- Who may open a PDF: `letters.letter.read` scoped on the employee. That right is held by every default role,
  MANAGER with team scope: **a manager can download a salary certificate of his team today** (issue
  `reports/issues/2026-12-21_1700_letters-manager-reads-salary-pdf.md`; S2 fixes it by field classes, L4).
- Public verify (`letters_verify` door): valid, type, issue date only. Unchanged by this card.
- Web: `web/src/modules/letters/` (`LetterTemplatesPage.tsx`, `RequestLetterDialog.tsx`, `LettersPages.tsx`,
  `VerifyLetterPage.tsx`).

## Rules (all slices)
- **L1 Kinds.** A letter kind has a code: the five built-in codes as today, or a company code `co_<slug>`
  (`^co_[a-z0-9_]{1,27}$`, never collides with a future built-in). Arabic and English name, on / off, self-service on /
  off, who may ask (`audience`, the approvals `Audience`: legal entity, org unit with sub-units, months of service,
  role, employee group, include / exclude; empty = everyone), addressee / purpose asked or not, up to 5 own request
  questions (`answer_fields`: key `^[a-z][a-z0-9_]{0,30}$`, label ar / en, type TEXT ≤ 200 chars | DATE | CHOICE ≤ 20
  options, required or not), date style (L6). Never deleted: off = no new requests; a PENDING request still gets its
  decision and its PDF (test).
- **L2 Versions.** Every save of a template (kind × language) writes a new immutable version (no UPDATE / DELETE
  grant on the versions table). An issued letter records the version it was printed with; its stored PDF and
  verification code never change. The five built-ins become version 1 of their current text the first time the
  module runs after the migration (`ensure_setup`), with no change to their wording.
- **L3 Merge fields and their class.** Each placeholder has a class: `EMPLOYEE` (names, code, honorific, nationality,
  job title, org unit, hire date, service end, contract type), `PAY` (salary fields), `ID` (national ID or iqama
  number, passport number — from the employee's documents), `PERSONAL` (birth date; custom fields of category
  PERSONAL), `COMPANY`, `LETTER` (date, number, addressee, purpose), `REQUEST` (`{{request.<key>}}` answers), plus
  custom fields of category JOB as `EMPLOYEE`. The catalog is data in code, one list, served by the API (S1).
- **L4 Read rights follow the field classes** (the reader's rights, not a fixed role):
  - the employee himself may always request and open his own letter;
  - anyone else (HR on behalf, a manager with `letters.letter.read`) needs, on that employee, `people.employee.read`
    for `PAY` and `ID`, and `people.personal.read` for `PERSONAL`, in addition to the letters right. Requesting on
    behalf without them → 403 (`letter_type` FIELD_RIGHTS); listing shows the row with `pdf_available: false`;
    `GET …/pdf` → 403. The issued letter stores `field_classes` so the check does not depend on later edits;
  - approvers see the facts only (kind code, language), never values (T-0194 stays);
  - applies to the five built-ins too (salary letters carry `PAY`): this is the fix of the issue above.
    claude-security signs it.
- **L5 Missing value.** For company kinds, a placeholder with no value for this employee refuses the request
  (`422`, detail `MISSING_VALUE` with the placeholder key) and, if data changed after approval, the issue job sets
  `ISSUE_FAILED` with the key; HR fixes the data and presses "issue" again. The five built-ins keep today's "—"
  (print exactly as before).
- **L6 Dates.** Every date placeholder has three forms: `{{x}}` (the kind's date style: `COMPANY` = the company's
  `display.calendar` setting, or `GREGORIAN`, `HIJRI`, `BOTH`), `{{x.gregorian}}` (`DD/MM/YYYY`), `{{x.hijri}}`
  (`DD/MM/YYYY هـ` / `… AH`, Umm al-Qura). A Hijri value recorded as written (`calendar_source = HIJRI`) prints as
  written; otherwise it is converted on the server with **icu_calendar** (`HijriUmmAlQura`), range 1300–1600 AH, out
  of range = Gregorian only (same table and range as the web package, T-0012). Western digits (T-0012 decision 3).
- **L7 Safety.** Template text and every value stay plain text: filled once (a value that contains `{{…}}` is not
  filled again), passed to Typst as a string input, never as markup. Tests with Typst syntax in the body and in a
  request answer (`#read("/etc/passwd")`, `#import`, `$x$`, `#{1+1}`, `]`, `\`) print them literally and render fine.
- **L8 Numbering** (S2). Off by default (the reference stays `HR-xxxxxxxx`, so the five print exactly as before).
  When HR turns it on: `<prefix>-<year>-<sequence>` per company (optionally per legal entity), year Gregorian or Hijri
  or none, sequence padded 3–8 digits, assigned in the issue transaction under a row lock: no gap and no duplicate
  among issued letters; a revoked letter keeps its number.
- **L9 Audit.** Kind create / change, every template save (with `version_no`), every issue (System actor:
  `letters.letter.issue` with kind, version, number, PDF SHA-256, field classes, approval request id), every
  download (exists), revoke (exists), numbering change, signatory change (S5). No letter text or value in the audit.
- **L10 Approval, no fixed approver.** Letters of every kind go through the approvals type `letter`. The fact
  `letter_type` now carries the kind code (`co_training`), so a company routes each kind in the approvals designer
  (a condition on `request.letter_type`; an AUTO_APPROVE path for "no approval needed"). Letters adds no approver
  setting of its own. The kind editor links to the designer.
- **L11 Long text.** The body flows to more pages; pages 2+ repeat the company line and the reference (layout
  change only for page ≥ 2, so one-page letters are unchanged).

## Slices (each slice = one PR, one agent session; server first, then web)

### S0 — short spec (claude-ux), can run beside S1
- Kinds list, kind editor (names, who may ask, questions, date style, approval link), template editor with the field
  picker grouped by class (L3) and a class badge on `PAY` / `ID` / `PERSONAL` fields, preview, versions list, the
  request dialog with questions, the numbering page; Arabic and English texts. Output: `ai-workspace/specs/ux/` page.

### S1 — server: own kinds, versions, the field catalog, preview (claude-db → claude-backend)
- **Migration** (next number, reserved by orch):
  - `letter_kinds (tenant_id, code text, origin text CHECK (origin IN ('BUILTIN','COMPANY')), name_ar text CHECK
    (char_length(name_ar) BETWEEN 1 AND 120), name_en text CHECK (… 1–120), enabled boolean NOT NULL DEFAULT true,
    self_service boolean NOT NULL DEFAULT true, audience jsonb CHECK (audience IS NULL OR jsonb_typeof(audience) =
    'object'), needs_addressee boolean NOT NULL DEFAULT false, needs_purpose boolean NOT NULL DEFAULT false,
    answer_fields jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(answer_fields) = 'array' AND
    jsonb_array_length(answer_fields) <= 5), date_style text NOT NULL DEFAULT 'COMPANY' CHECK (date_style IN
    ('COMPANY','GREGORIAN','HIJRI','BOTH')), created_at, updated_at, PRIMARY KEY (tenant_id, code),
    CHECK ((origin = 'BUILTIN' AND code IN (the five)) OR (origin = 'COMPANY' AND code ~ '^co_[a-z0-9_]{1,27}$')))`.
  - `letter_template_versions (tenant_id, id, kind_code, language, version_no integer, title, body (same limits as
    0023), saved_by_membership_id, saved_at, UNIQUE (tenant_id, kind_code, language, version_no), FK (tenant_id,
    kind_code) → letter_kinds)`. Grants: SELECT, INSERT only.
  - `letter_templates`: replace the `letter_type` CHECK by an FK (tenant_id, letter_type) → `letter_kinds` (the head
    row stays the "current text"); `hr_letters`: replace the CHECK the same way; ADD `template_version_id uuid` (FK),
    `answers jsonb CHECK (answers IS NULL OR (jsonb_typeof(answers) = 'object' AND octet_length(answers::text) <=
    2048))`, `field_classes text[]`, `letter_number text CHECK (char_length(letter_number) <= 40)`, `failure_code
    text`, status CHECK adds `ISSUE_FAILED`. Grants on the new columns.
  - The FK needs the kinds rows: the migration inserts the five BUILTIN kinds for every tenant that already has
    `letter_templates` rows (names from the code defaults), so the FK holds; new tenants get them from `ensure_setup`.
    Works with the code of the release before it (old code writes only the five codes).
  - RLS + isolation rows for both new tables; permission catalog rows for any new permission (none planned in S1).
- **Code**: `LetterType` enum → a `KindCode` string type (built-in constants kept for the special rules:
  `shows_salary`, `needs_addressee`, `needs_purpose` become kind columns, seeded with today's values);
  `templates::PLACEHOLDERS` → the catalog with classes (L3) and date forms (L6); `people::letters::letter_facts`
  gains org unit name, ID / iqama and passport numbers, birth date and custom field values (the people port; read
  only); `kernel::dates::to_hijri(NaiveDate) -> Option<HijriDate>` with **icu_calendar** (one function, unit-tested
  with the same 11 pairs as `packages/date-utils/test/hijri.test.ts`, so web and server agree);
  `letter.typ`: preview watermark input and the page ≥ 2 header (L11).
- **Endpoints** (contract first, client regenerated):
  - `GET /v1/letters/kinds` (`letters.template.read`) → `{items: [{code, origin, name_ar, name_en, enabled,
    self_service, audience, needs_addressee, needs_purpose, answer_fields, date_style, field_classes, versions: {AR,
    EN}}]}`.
  - `POST /v1/letters/kinds` (`letters.template.manage`) — `{code, name_ar, name_en, self_service, audience?,
    needs_addressee, needs_purpose, answer_fields, date_style, templates: {AR: {title, body}, EN: {title, body}}}` →
    201 with version 1 of both languages. 409 `code` DUPLICATE; 422 `templates.AR.body` UNKNOWN_PLACEHOLDER (detail
    lists the tokens), `answer_fields` INVALID, `audience` (approvals `Audience::validate` codes). Audited.
  - `PATCH /v1/letters/kinds/{code}` — names (company kinds only), enabled, self_service, audience, needs_*,
    answer_fields (removing a question still used in a template → 422 `answer_fields` IN_USE), date_style. Audited.
    No DELETE route.
  - `PUT /v1/letters/templates/{code}/{language}` — the path segment becomes the kind code (built-in values
    unchanged, so today's web calls keep working); each save inserts a version; response adds `version_no`.
  - `GET /v1/letters/templates/{code}/{language}/versions` → `[{version_no, title, body, saved_by (name), saved_at}]`.
  - `GET /v1/letters/placeholders?kind={code}` → `[{key, class, description_ar, description_en, example}]`
    (the kind's `request.*` answers included).
  - `POST /v1/letters/preview` (`letters.template.manage`) — `{kind_code?, language, title, body, answer_fields?,
    date_style}` → `application/pdf` with an **invented employee** fixed in code (never a real person), watermark
    "معاينة — غير صالح / PREVIEW — not valid", no verification code and no QR. Rate-limited like other PDF routes.
- **Ready parts / libraries**: `templates::fill` / `tokens` / `unknown_placeholders`, `documents::render_pdf`,
  `approvals::audience::Audience` (`validate`, `admits`), `kernel::field_error`; **icu_calendar** 2.4.0
  (Unicode-3.0, on the cargo-deny allow-list; ICU4X, the same Umm al-Qura data family the web uses through ICU; read
  at crates.io / docs.rs 2026-12-21). No template engine is added: the existing single-pass filler is the safety
  boundary (L7), and Typst is the PDF path (CONSTRAINTS §4).
- **Tests**: the five built-ins print exactly as before (golden: layout inputs JSON per type × language for an
  invented employee, captured from main before the change, plus page count); L7 injection cases; L6 date forms and
  out-of-range; unknown token refused; IN_USE; versions immutable (UPDATE refused by grants, DB test); preview never
  contains a code; isolation rows; another company's kind code → 404; permission matrix unchanged.
- **Acceptance**: through the API on the demo, create "Training letter" with name, job, a `course` question and both
  date forms, preview it; edit the text: version 2 exists, version 1 unchanged.
- **File locks**: `backend/migrations/<S1 number>`, `backend/crates/letters/**`, `backend/crates/people/src/letters.rs`
  (read port only), `backend/crates/kernel/src/dates.rs` + `backend/crates/kernel/Cargo.toml` (`to_hijri` only),
  `backend/Cargo.toml` (one dependency), `backend/bins/api/src/routes/letters.rs`, `backend/crates/db/tests/isolation.rs`,
  `contracts/openapi.yaml`, `packages/api-client/src/**`.

### S2 — server: request by kind, issue with version, number, audit, rights (claude-db → claude-backend)
- **Migration** (next number): `letter_number_series (tenant_id, legal_entity_id uuid NULL, prefix text CHECK (prefix ~
  '^[A-Z0-9]{1,12}$'), year_basis text CHECK (year_basis IN ('GREGORIAN','HIJRI','NONE')), padding smallint CHECK
  (padding BETWEEN 3 AND 8), UNIQUE NULLS NOT DISTINCT (tenant_id, legal_entity_id))`; `letter_number_counters
  (tenant_id, series_legal_entity_id uuid NULL, year integer, next_value bigint, PRIMARY KEY …)`. RLS + isolation rows.
  Company setting `letters.numbering` (OFF | PER_COMPANY | PER_LEGAL_ENTITY, default OFF) in `tenancy::settings`.
  New permission `letters.letter.reissue` ("Issue an approved letter again after a failed issue", HR_ADMIN,
  HR_OFFICER).
- **Endpoints**:
  - `GET /v1/letters/requestable?employee_id=` → `[{code, name_ar, name_en, needs_addressee, needs_purpose,
    answer_fields, includes: ["PAY" | "ID" | "PERSONAL"]}]`: enabled kinds; for oneself also `self_service` and the
    audience (`Audience::admits`); on behalf also the audience (one rule) and the class rights of L4.
  - `POST /v1/letters` — `letter_type` is now a kind code (string; the five values unchanged), new `answers: {key:
    value}` checked against `answer_fields` (`answers.<key>` REQUIRED / TOO_LONG / NOT_AN_OPTION / INVALID_DATE);
    refusals: `letter_type` NOT_ELIGIBLE (audience / self-service), FIELD_RIGHTS (L4), MISSING_VALUE (L5),
    TEMPLATE_INACTIVE (exists). Facts to approvals unchanged in shape (`letter_type` = the code, `language`).
  - `Letter` adds `kind_name_ar`, `kind_name_en`, `template_version_no`, `letter_number`, `answers` (only for readers
    who may open the PDF), `pdf_available`, `failure_code`.
  - `GET /v1/letters/{id}/pdf` — L4 class check after the existing scope check (403 otherwise).
  - `POST /v1/letters/{id}/issue` (`letters.letter.reissue`) — only `ISSUE_FAILED`; enqueues the issue again.
  - `GET /v1/letters/numbering`, `PUT /v1/letters/numbering` (`letters.template.manage`) — `{mode, series: [{
    legal_entity_id | null, prefix, year_basis, padding}]}`; audited; the next number shown.
- **Issue job** (`decision.rs`): renders with the CURRENT version of the kind × language at approval time, stores
  `template_version_id`, `field_classes`, `letter_number` (L8), writes the issue audit row (L9) in the same
  transaction; missing value → `ISSUE_FAILED` + in-app notice to the requester and to `letters.letter.reissue`
  holders (existing alerts kinds or one new kind `LETTER_ISSUE_FAILED`, decided at build).
- **Web facts**: the approvals request page shows the kind name for a `co_` code (S4 lists the file).
- **Tests**: request → approve → issue with version 1; edit to version 2; the first letter's PDF, version and code
  unchanged (card step 5); numbering concurrent issues (two workers) give two consecutive numbers, no duplicate; L4
  matrix (employee / manager / HR officer without `people.personal.read` / HR admin × classes); a PENDING request of a
  kind turned off still issues; audit row per issue; verify page answers as before; isolation rows; 404 for another
  company's letter.
- **Acceptance**: card steps 2–5 through the API on the demo (approval through a company chain that names a role, and
  one kind routed to AUTO_APPROVE in the designer).
- **File locks**: `backend/migrations/<S2 number>`, `backend/crates/letters/**`, `backend/crates/tenancy/src/settings.rs`
  (one key), `backend/bins/api/src/routes/letters.rs`, `backend/bins/api/tests/permission_matrix.rs`,
  `backend/crates/db/tests/isolation.rs`, `contracts/openapi.yaml`, `packages/api-client/src/**`.

### S3 — web: kinds and template editor (claude-web)
- `LetterTemplatesPage.tsx` becomes the kinds list (built-in and company), on / off, versions count; kind editor
  (names, who may ask: the audience picker reused from the request designer, questions, date style, "approval path"
  link to the approvals designer with the `letter` type); template editor per language with the field picker by class,
  class badges, unknown-token errors inline, "Preview" (opens the preview PDF), versions list (read-only view).
  Numbering page under the same settings section. No delete button anywhere.
- **File locks**: `web/src/modules/letters/**`, `web/src/modules/settings/**` (one section entry), letters mocks, the
  letters and settings i18n files.
- **Acceptance**: card steps 1–2 on the demo; ar / en; phone width; loading / empty / error / permission states.

### S4 — web: request dialog and letters list (claude-web)
- `RequestLetterDialog.tsx` lists `requestable` kinds (company ones beside the five), asks the kind's questions, says
  "This letter shows your salary" when `includes` has `PAY`, shows server refusals in Arabic. Letters list shows the
  number, the version and "PDF not available to you" (L4); HR sees `ISSUE_FAILED` with the missing field and "Issue
  again". The approvals request page names `co_` kinds (`web/src/modules/approvals/requestFacts.ts`).
- **File locks**: `web/src/modules/letters/**`, `web/src/modules/approvals/requestFacts.ts` (+ its test), letters mocks,
  letters i18n files.
- **Acceptance**: card steps 3–5 on the demo; phone width; mocks answer like the server (same codes).

### S5 — server + web: stamp and signature (after T-0111 F3 is merged)
- `letter_signatories (tenant_id, id, legal_entity_id NULL, name_ar, name_en, title_ar, title_en, signature_file_id
  NULL, stamp_file_id NULL, active, …)` + RLS + isolation row; a kind × language version names its signatory.
  Images are files of the `files` crate with a `FileOwner` `letter_signatory` (only `letters.template.manage` may
  add, open or remove them; PNG / JPEG as `files::content` already allows, ≤ 1 MB).
- `documents` gains one function that passes image bytes to the layout as Typst bytes (no file system opened).
- The images are placed **only on issued letters**: the preview shows an empty dashed box, so a preview PDF can never
  pass for a stamped letter. Signatory changes are audited; issued PDFs never change.
- **File locks**: `backend/migrations/<S5 number>`, `backend/crates/letters/**`, `backend/crates/documents/src/lib.rs`
  (one function), `backend/bins/api/src/main.rs` (owner wiring), `web/src/modules/letters/**`, contract and client.

### Additions from the deep read of 2026-12-25 (P2; inside S1 and S5, no new slice)
evidence: private repo, indexed in its README.md
- **S1 — header and footer.** A template version holds a header text and a footer text beside title and body, with
  the same placeholders and the same safety rule (L7). Built-in letters keep empty ones, so they print as before.
- **S5 — letterhead image.** A letterhead image per legal entity (or per kind) is placed in the header through the
  same file path and the same right as the stamp. Images inside the body stay out.
- **S1 — field catalog check.** Before the catalog is frozen, compare it with the employee file field by field:
  an Arabic and an English form of every name-like field; the three date forms of L6 on every date; one field per
  company pay component in class `PAY`; the addressee in both languages. The builder lists what he added in the Log.

## Out (do NOT do here)
Electronic (cryptographic) signature of the PDF; documents uploaded from Word; rich text (bold, tables, images inside
the body); sending the letter by email (T-0173 never attaches files); letters about people who are not employees.

## How an HR person tries it (invented data only)
1. Create "Training letter", insert name, job and course, and preview it.
2. Publish it for one department.
3. Request it as an employee there, approve it, and open the PDF.
4. Scan the code: the verification page confirms it.
5. Change the text and issue another: the first letter is unchanged.

## States and error cases
- Field with no value for this employee: the letter is not issued, and the missing field is named (L5).
- Unknown or misspelled field: refused when saving.
- Salary field: only for those who may see salaries, and the requester is told it is included (L4).
- Text longer than a page: flows to page two with the header (L11).
- A kind turned off while a request waits: the request is decided and issued (L1).
- Two letters issued at the same second: two different numbers (L8).

## To check at the official source
- What a service certificate must and must not say at exit (article not yet in `knowledge/saudi-labor-rules.md`):
  UNVERIFIED; the fixed
  experience letter stays the default, and its built-in text is not changed here.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Template text cannot run code or read files during rendering (test, L7).
- [ ] The five existing letters print exactly as before (golden test, S1).
- [ ] Added 2026-12-25: a header or footer with Typst syntax prints literally (L7 test extended); a pay-component field needs the `PAY` rights of L4.
- [ ] The public verification page shows no more than it shows today.
- [ ] Every issued letter has an audit row with its version and number (S2).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the
      module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result (S1, local, 2026-12-28, shared target, private throwaway PostgreSQL 17.12):
  Own worktree target (`source ~/dev/BUILD-LIMITS.env`, no shared target):
  - `cargo test -p kernel -p letters` → kernel 34 passed; letters unit 29 passed (1 ignored: writes sample PDFs);
    `letters_db` 3 passed (`company_kinds_versions_and_preview`, `letters_end_to_end`,
    `salary_letters_open_only_for_the_employee_and_pay_readers`).
  - `cargo clippy -p letters -p kernel -p api --all-targets --all-features -- -D warnings` → clean.
  - `npm --prefix contracts/tools run check -- --server-json <dump of this branch>` → "Contract check OK: lint clean,
    server matches contracts/openapi.yaml, client up to date."
  - Tests by acceptance line: L7 `typst_syntax_in_text_and_answers_prints_literally`; preview without a code
    `a_preview_carries_the_watermark_and_no_verification_code`; built-in letters unchanged
    `every_default_letter_renders_in_both_languages` (exact layout input keys) + `letters_end_to_end`; L6
    `dates_print_in_three_forms_and_fall_back_to_gregorian_out_of_range` + kernel
    `to_hijri_matches_the_umm_al_qura_table_of_the_web_package`; versions immutable, IN_USE, unknown token, 404 for
    another company, rights: `company_kinds_versions_and_preview`.
  - NOT counted (run on a target shared between worktrees before claude-orch forbade it; CI must confirm):
    `cargo test -p db --test catalog --test isolation` (10 + 6 passed there). NOT run locally: the `isolation-tests`
    crate (see the PR checks).
  - CI on PR #895, head `3991e5df` (2026-12-28): `rust` (fmt + clippy), `contract`, `node`, `e2e`, `restore-drill`,
    `build`, `web build` green; `rust-test` 3 shards: 2137 tests, the ONLY two failures are the expected gap ones
    (`db migrations::tests::versions_are_a_gapless_sequence_from_one`, `db::migrate_bin
    migrate_runs_up_from_an_empty_database_and_is_idempotent`: 0114–0122 are other open PRs). `isolation` and
    `supply-chain` failed for one cause: `tests/isolation/Cargo.lock` (its own lock file, `--locked`) lacked the new
    `icu_calendar`; fixed in the next commit, their result is on the PR checks.
  - Local DB runs used untracked placeholder files for 0114–0122; on CI the gapless test is red until those merge.
- Screenshots / logs: none (server slice; the screens are S3 / S4).
- S2 (PR #916, 2026-12-28), first local compile and test run (own worktree target, own throwaway PostgreSQL 17), all green:
  - `cargo test -p letters --locked` → unit 36 passed (1 ignored: writes sample PDFs); `letters_db` 4 passed, including
    `requests_by_kind_are_issued_with_version_number_and_rights` (its first run).
  - `cargo test -p db --locked --test catalog --test isolation` → 10 + 6 passed.
  - `cargo test -p api --locked --test permission_matrix --test money_types` → 9 + 1 passed. First run: 1 failed, the
    "issue again" case used a letter that had not failed (409, the matrix accepts 2xx only); the fixture now has an
    `ISSUE_FAILED` letter.
  - `cargo test --manifest-path tests/isolation/Cargo.toml --locked` → all passed, the static SQL scan too.
  - `cargo clippy -p letters -p approvals -p db -p api --all-targets --all-features --locked -- -D warnings` → clean;
    `cargo fmt --all --check` → clean.
  - `npm --prefix contracts/tools run check -- --server-json <dump of this branch>` → OK.
  - Web: `npm run typecheck -w @datropix/web` → 0 errors (was 5); eslint on the letters files clean; vitest `letters`
    28 passed; `packages/i18n` 32 passed.
  - NOT run locally: e2e, restore-drill, supply-chain, the other crates, the whole web suite, the web build (CI).
  Earlier evidence, before the local run:
  - Local, no Rust build: `cargo fmt --all`; `npm --prefix contracts/tools run check` → "lint clean … client up to date"
    (against the contract itself; the server side of the check is the CI `contract` job);
    `npm --workspace web run typecheck` → 5 errors, all in the web's letters files (issue
    `reports/issues/2026-12-28_letters-s2-web-lines.md`).
  - CI on head `7869bad8` (first compile): `supply-chain`, `node`, `restore-drill`, `web build`, guard jobs green;
    `isolation`: 4 of 5 targets green including the new tables and FK probes (`sql7` …), red only on the static SQL scan
    (two `sqlx::query(letter_select!(..))` calls; now UPPER_CASE constants); `contract`: red on 27 differences, all the S2
    routes and schemas not yet in the yaml (now written; the yaml equals the server shape the job printed); `bench`: red
    because the runner could not pull the Postgres image (`toomanyrequests: Data limit exceeded`), not this change.
  - Tests written for the acceptance lines: `requests_by_kind_are_issued_with_version_number_and_rights` (version 1 /
    edit / version 2 and the first letter unchanged; numbering consecutive with two workers; missing value at request and
    at issue, issue again; rights by stored classes; kind off / self-service / audience; built-in kind rules; one audit
    row per issue without values), unit tests in `answers`, `numbering`, `classes`, `letters`; permission matrix +4 cases;
    isolation registry +2 tables +3 FK probes; restore-drill seed.
- S3 web (2026-12-28, local, node 24): on 595d1ab69: whole web suite, unsharded → 223 files, 3525 tests passed;
  `packages/i18n` 32 passed; type check, lint (0 warnings) and web build green (start-up 451.3 of 495 kB).
  - New tests: `kinds.test.tsx` (screens) and `kindsModel.test.ts`. Checked that they fail without the change by breaking six
    lines one at a time (gender switch, pay right, audience sent, preview tab left open, hidden language tab, on / off): each
    was caught.
  - Looked at in Chromium on the mocks, ar + en, 1280 and 390 px (list, editor, picker, versions, new letter with errors): no
    sideways scroll, no console errors; the preview tab receives the PDF. A few texts were reworded after that look.
  - NOT run: against the real server (the mock PDF is a stub, so the look of a real preview is unseen), e2e suite, CI.

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-21 claude-research: made build-ready (orch brief). Code read at origin/main 2bc6a78e (letters, documents,
  approvals audience / conditions / kinds, people letters facts and permissions, files owner port, kernel dates,
  migration 0023). Found: managers can open salary letters of their team (issue filed; fixed by L4 in S2); issue is
  not audited (L9). Stamp / signature moved in as S5 after T-0111 F3. icu_calendar read at crates.io / docs.rs
  2026-12-21. Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): P2 additions inside S1 / S5 (header and footer, letterhead image, catalog check) from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-28 claude-backend: S1 server built (branch `task/T-0176-s1-kinds-and-versions`, migration 0121 (first 0123) given by
  claude-orch). Chosen first among T-0176 / T-0175 / T-0215 / T-0159 because own letter kinds stand highest of the four
  in the parity gap map (row 9 of the build order; reports are row 12) and the card was build-ready.
  **Built:** `letter_kinds` + `letter_template_versions` (insert-only), the five built-in kinds and version 1 of their
  wording written on first use, company kinds (create, change, never delete), a new version on every save (also on a
  built-in save), the versions list, the field catalog with classes and the three date forms, Hijri on the server
  (`kernel::dates::to_hijri`, icu_calendar 2.4.0, the 11 pairs of the web package), header and footer, the preview PDF
  for an invented employee with a watermark and no code, page 2+ header in the layout.
  **Deviations from the S1 text above (kept additive on purpose; S2 picks up 1, 2 and 7):**
  1. `letter_templates` and `hr_letters` are NOT altered (no FK swap, no new `hr_letters` columns). Reason: the four
     guard suites and the release before this one insert the built-in rows without a kind row, and S1 uses none of the
     new `hr_letters` columns. They belong to S2's migration, where a request by kind first needs them.
  2. `LetterType` stays an enum on the letter request / issue path and in the contract, so today's web keeps compiling.
     New routes carry the kind code as a string: `PUT /v1/letters/kinds/{code}/templates/{language}` and
     `GET …/versions` (not `/v1/letters/templates/{code}/…`). A built-in wording is still saved through the old PUT,
     which now also writes a version; the new PUT answers 409 `code` BUILTIN for it.
  3. `people::letters::letter_facts` is unchanged (the people crate is locked by the employee-file session), so the
     catalog has NO field of class `ID` or `PERSONAL` yet, no org unit, no custom fields and no pay-component fields.
     The classes exist in the catalog type; the fields come with the people port change (needs claude-orch).
  4. A version carries `saved_by_membership_id`, not a name (no people port returns member names to letters).
  5. The preview is not rate-limited: no PDF route has a limiter today (only the public verify route).
  6. Audience role codes are shape-checked only (`Audience::validate`); role existence is not checked.
  7. L5 (missing value) and L4 on company kinds apply at request / issue time: S2.
  8. `versions` and `templates` use the keys `ar` / `en`, not `AR` / `EN`: the contract lint allows only snake_case
     field names (ADR-0005 rule 8).
  Catalog check (fields added beside today's list): `employee.job_title_ar` / `_en`, `company.name_ar` / `_en`,
  `letter.reference`, and `.gregorian` / `.hijri` on `employee.hire_date`, `employee.service_end`, `letter.date`.
- 2026-12-28 claude-backend: S2 server built (branch `task/T-0176-s2-request-by-kind` on top of the S1 branch, migration 0122 (first 0124)
  given by claude-orch, draft PR #916).
  **Built:** a request names a kind code and carries the answers to the kind's questions; `GET /v1/letters/requestable`;
  the issue job prints the current wording version and stores version, classes and the company number on the letter, with
  an audit row per issue (System actor); a company kind with a field without a value refuses the request and, after
  approval, becomes `ISSUE_FAILED` until HR issues it again (`POST /v1/letters/{id}/issue`, new right
  `letters.letter.reissue`); numbering (`GET` / `PUT /v1/letters/numbering`); read rights follow the classes stored at
  issue time; the PDF routes are limited to 30 a minute per member; a kind's audience refuses unknown roles; built-in
  kinds refuse a change of questions and date style, and their on / off, self-service and audience are enforced (q895-1).
  **Deviations from the S2 text above:**
  1. `hr_letters.letter_type` is checked by shape (the five codes or `co_…`), not by a foreign key to `letter_kinds`: the
     release before this one and companies that never opened letters have no kind rows. The tie to the kind is the
     wording version the issued letter records (FK). `letter_templates` is untouched (it holds the built-in letters only).
  2. No company setting `letters.numbering` in `tenancy`: the mode is what the active series say (none = OFF, the
     company's only = PER_COMPANY, any legal entity's = PER_LEGAL_ENTITY). A series left out of a save is switched off,
     never deleted; counters hang on the series (`series_id`, year) and are never reset; a prefix is unique per company.
  3. L4 keeps what main already does since the manager fix (`classes.rs`): a letter the reader may not open is NOT FOUND
     (404) and left out of lists, instead of a listed row with `pdf_available: false` and a 403 on the PDF. So
     `pdf_available` only says "issued". The pay right stays `payroll.run.read` (as on main), not `people.employee.read`.
     On behalf without the right: 403 `letter_type` FIELD_RIGHTS, as written.
  4. No notice for a failed issue (a new alerts kind touches the alerts crate, e-mail texts and the web): T-0116 b895-5.
  5. A missing value is reported as `values.<field key>` MISSING_VALUE (one row per field); an unknown kind is
     `letter_type` UNKNOWN; a kind switched off is `KIND_OFF` (NOT_ELIGIBLE is for self-service and audience).
  6. `answers` may be 8192 bytes, not 2048: five Arabic answers of 200 characters do not fit 2048.
  7. `approvals::audience::subject_admitted` became public (one line) so letters uses the same audience rule.
  8. `LetterType` (the enum) stays on the built-in template routes and on the public check; a company kind's letter
     answers the public check with validity and date and no type, so the public page shows nothing new.
  9. "Issue again" answers 202 with the letter still ISSUE_FAILED: the job runs in the worker.
  10. The web needs a few lines for the new status and fields before its type check passes: see the issue
      `reports/issues/2026-12-28_letters-s2-web-lines.md` (claude-web).
- 2026-12-28 claude-backend (second session): S2 compiled and tested locally for the first time (see Evidence). Changed: the
  five web type errors and the ar / en text of `ISSUE_FAILED` (web files opened by claude-orch for this), the matrix
  fixture. No product code of S2 or S1 changed; 0121 and 0122 unchanged. claude-orch accepted: 422 BUILTIN for
  names, questions and date style on built-in kinds, with `enabled` and audience open. New backlog row: T-0116 b916-1.
- 2026-12-28 claude-backend: fixes after the review of #916 at 556a8bd05 (claude-orch), 0122 unchanged:
  q916-2, a built-in letter prints the text of the version it records, so the stored classes always describe the printed
  text; q916-1, a used number ends in `ISSUE_FAILED` `NUMBER_TAKEN:<number>`, the counter moves past the used numbers and
  the letter can be issued again; q916-3, "issue again" answers 404 to a caller who may not open the letter. Tests:
  `a_built_in_letter_prints_the_version_its_classes_come_from`, `a_used_number_fails_the_issue_and_does_not_block_the_series`,
  `issue_again_is_refused_for_a_letter_the_caller_may_not_open`. Not touched: `revoke` returns the letter in the same way.
  Local results: `cargo test -p letters --locked` → 36 unit + 7 DB passed; the three new tests fail on the code of
  556a8bd05; `cargo test -p api --locked --test permission_matrix` → 9 passed; fmt clean. NOT run after these fixes (disk
  under 25 GB, then the stop of claude-orch): clippy and the contract check against the server (contract texts changed,
  client regenerated). Run both with the merge of main, before the push. Nothing of this is pushed yet.
- 2026-12-28 claude-backend: merged the #921 head (0115-0120, main 05fbf9fe2) into #895 and #895 into #916 for claude-orch.
  Conflicts were additions on both sides in AREA.md, T-0116, the notebook and `contracts/openapi.yaml` (schemas); no code file
  was edited by hand. 0121 and 0122 unchanged. Merge order: #921, then #895, then #916.
  Local results on the merged code, all green, for #895 (`fe1e23df`) and #916 (`c8cbaa1e`, before this records commit):
  `letters` + `kernel`; `db` lib (gapless), `catalog`, `isolation`, `migrate_bin`; `api` `permission_matrix`, `money_types`;
  the `tests/isolation` crate; clippy `-D warnings` on letters, kernel, approvals, db, api; the contract check; web type check;
  on #916 also the 28 web letters tests. This closes the two checks left open after the q916 fixes. NOT run locally: e2e,
  restore-drill, supply-chain, web build, the other crates and web tests.
- 2026-12-28 claude-web: S3 web built (branch `task/T-0176-s3-web` from main 595d1ab69).
  **Built:** `/admin/letter-templates` lists the kinds (built-in and company) with on / off, who may ask, protected data
  printed and the number of versions per language; the kind form (names, code, self-service, addressee / purpose, up to 5
  questions, date style, link to the approval path of the `letter` type in a new tab); a new company letter is created with
  both wordings; the text editor per language with the fields by class, class badges, the three date forms, unknown fields
  named while typing and on save, the preview PDF in a new tab, and the versions to read. No delete anywhere. Without
  `letters.template.manage` only the list and the versions.
  Also fixed: a built-in text with `{{gender:…|…}}` was refused by the web as an unknown field.
  **Left out, needs others:**
  1. Numbering page: waits for q916-6 (server). No entry for it is shown.
  2. Changing WHO MAY ASK (step 2 of "How to try it" cannot pass yet): the audience picker of the request designer
     (`approvals/designer/AudienceTab.tsx`) loads, counts and saves on a request type itself, so it cannot be used for a
     letter kind without a change there. The kind form shows the present rule in words and never sends `audience`, so a rule
     set through the API stays. Needed: a picker with `value` / `onChange` taken out of `AudienceTab` (approvals area).
  **Notes on the contract:** no route says which field classes the reader may use; the web applies the rights of
  `letters::classes` (PAY → `payroll.run.read`, ID / PERSONAL → `people.personal.read`) to what it OFFERS; a field already
  in the text is accepted, as on the server. A version carries a membership id without a name, so another person's save
  reads "another user". Built-in letters: old PUT, their own field list, no header / footer / date forms.
  **S4 needs:** the request dialog on `GET /v1/letters/requestable` (today it lists the five only, so a company letter
  cannot be requested on screen yet, and a letter switched off is refused with the general "value is not correct");
  texts for `KIND_OFF`, `NOT_ELIGIBLE`, `FIELD_RIGHTS`, `MISSING_VALUE`, `answers.<key>`; letter names from
  `kind_name_ar` / `kind_name_en` in the lists and `co_` kinds in `requestFacts.ts`. The mock has kinds, questions, versions and
  KIND_OFF; `requestable`, `issue` and `answers` checks are still to be mocked.
