# T-0178 — Missing statutory leave types, and the company's own

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Leave slice 2 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-research (rules, DONE 2026-12-21) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (S1) |
| Status | DONE — S1 server = PR #592 merged as 3888e347 (migration 0073; claude-db sign-off, claude-qa + claude-security APPROVE). S2–S6 NOT built: they stay described here and need a follow-up card from claude-orch |
| Priority | P1 |
| Depends on | S1–S4: nothing open (T-0172 groups merged). T-0153 (change after approval) is NOT needed for S1–S4; it shares hot spots, so the two cards take turns on `backend/crates/leave/**` and `contracts/openapi.yaml`. S5 waits for the lawyer (Q15). |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · claude-security on S2 (audience) and S1 (private types) |
| Branch | task/T-0178-<slice>, for example task/T-0178-s1-statutory-types |
| Created / Started / Done | 2026-12-15 / 2026-12-21 / 2026-12-22 (S1) |

## Goal
HR can grant maternity, Iddah (widow's), brother-or-sister bereavement and the other missing statutory leaves
with the right days and pay, and can add the company's own leave type without a programmer. An employee sees
only the types he may ask for.

## What exists today (read at origin/main 9a99a689, migrations up to 0069)
- `leave_types` (0017, + `paper_after_days` 0050): per-company rows, versioned by `effective_from`, columns
  `balance_rule` ACCRUAL / SICK_TIERS / NONE, `day_count` CALENDAR / WORKING, `pay_bp`, `pay_tiers`,
  `min_days`, `max_days` (per request), `once_per_employment`, `min_service_days`, `gender`, `enabled`.
- `law::default_types()` seeds 8 codes on first use (`ensure_setup`): annual (21 → 30 after 5 years, WORKING),
  sick (30 / 60 / 30 tiers, sick year from the first sick day, T-0228), marriage 5, bereavement 5,
  paternity 3 (MALE), hajj 10–15 once after 730 days, exam, unpaid (pay 0).
- `POST /v1/leave/types/{code}/versions` makes a new version of an EXISTING code only (unknown code = 404);
  it accepts any values, so a company can lower a statutory type today. There is no way to add a type.
- Requests (`requests::submit`) check: version in force on the start date and enabled, employment dates,
  gender, `min_service_days`, min/max days, once per employment, overlap, paper. No event date, no yearly
  limit, no audience. Payroll reads only `pay_bp = 0` (unpaid) and sick tiers (`leave::payroll`).
- Every leave request is visible with its type code to whoever may read the employee's leave (team calendar).

## Rules (source: `knowledge/saudi-labor-rules.md` §3–§4; law text S1, regulation S5, GOSI S10/S12; read 2026-12-07)

The full statutory set after this card. "New" rows are added by S1. Days are calendar days unless the row says
otherwise. A company may make any row more generous (S1 floor), never less.

| Code | Name (ar / en) | Days, pay | Who, when | Event date | Rule IDs · article | State |
|------|----------------|-----------|-----------|------------|--------------------|-------|
| `annual` | إجازة سنوية / Annual leave | 21 a year, 30 after 5 continuous years; full pay; WORKING days by default | everyone | — | R-AL-01..12 · Arts. 109–111 | exists (no change) |
| `sick` | إجازة مرضية / Sick leave | 30 full, 60 at 75 %, 30 unpaid, in a sick year from the first sick day | proof always by default (R-SL-03) | — | R-SL-01..08 · Art. 117 | exists (no change) |
| `marriage` | إجازة زواج / Marriage leave | 5, full pay | everyone | optional (marriage date) | R-OL-01 · Art. 113 | exists; event date added |
| `bereavement` | إجازة وفاة / Bereavement leave | 5, full pay: spouse, ascendant or descendant | everyone | **required** (date of death) | R-OL-02 · Art. 113 | exists; event date added |
| `bereavement_sibling` | إجازة وفاة أخ أو أخت / Bereavement leave (brother or sister) | 3, full pay | everyone | **required** | R-OL-02 · Art. 113 (2025) | **new** |
| `paternity` | إجازة مولود / Paternity leave | 3, full pay, inside the 7 days from the birth | MALE | **required** (birth date); last day ≤ birth + 6 | R-PL-01 · Art. 113 | exists; window added |
| `maternity` | إجازة وضع / Maternity leave | 84 (12 weeks), full pay | FEMALE | **required** (expected birth date, later the real one) | R-ML-01 · Art. 151(1) | **new** |
| `maternity_unpaid` | تمديد إجازة الوضع بدون أجر / Maternity extension (unpaid) | unpaid; up to 30 + the late-birth top-up | FEMALE, after a `maternity` of the same event | **required** (same birth date) | R-ML-02 · Art. 151(1) | **new** |
| `newborn_care` | إجازة رعاية مولود مريض أو ذي إعاقة / Care of a sick or disabled newborn | 30 (one month), full pay, right after maternity | FEMALE; proof always | **required** (birth date) | R-ML-03 · Art. 151(2) | **new**, private |
| `newborn_care_unpaid` | تمديد رعاية المولود بدون أجر / Newborn care extension (unpaid) | 30, unpaid, right after `newborn_care` | FEMALE | **required** | R-ML-03 · Art. 151(2) | **new**, private |
| `iddah` | إجازة عدة / Iddah leave (4 months and 10 days) | 130 by default (Q-L4), full pay, from the date of death | FEMALE; HR records it | **required** (date of death); start = that date | R-OL-04 · Art. 160 | **new**, private |
| `iddah_short` | إجازة عدة (15 يومًا) / Iddah leave (15 days) | 15, full pay, from the date of death | FEMALE; HR records it | **required**; start = that date | R-OL-04 · Art. 160 | **new**, private |
| `iddah_unpaid` | تمديد العدة بدون أجر / Iddah extension (unpaid) | unpaid, until the birth (pregnant worker) | FEMALE; HR records it; after an `iddah` | **required** (date of death) | R-OL-04 · Art. 160 | **new**, private |
| `hajj` | إجازة حج / Hajj leave | 10–15 including the Eid al-Adha holiday, full pay, once | 2 continuous years of service | — | R-OL-05 · Art. 114 | exists (no change) |
| `exam` | إجازة امتحان / Exam leave | the real exam days, full pay | company approved the study, year not repeated; asked ≥ 15 days before | optional (exam date) | R-OL-06 · Art. 115 | exists; 15-day notice added |
| `exam_unpaid` | إجازة امتحان بدون أجر / Exam leave (unpaid) | the real exam days, unpaid | repeated year, or study not approved and no annual balance | optional | R-OL-06 · Art. 115 | **new** |
| `dialysis` | إجازة غسيل كلوي / Kidney dialysis day | each dialysis day, full pay; medical report | everyone; proof always | — | R-SL-07 · Annex 1 Art. 42 | **new**, private |
| `unpaid` | إجازة بدون راتب / Unpaid leave | by agreement, unpaid; > 20 days suspends the contract | everyone | — | R-UL-01..04 · Art. 116, Reg. Art. 25 | exists (suspension effect: not here, Q9) |

Rules the server enforces (S1 unless said):
- **R1 Event date.** A type marked "required" refuses a request without `event_date` (`event_date` REQUIRED). The
  start may not be before the event date (`start_date` BEFORE_EVENT). Iddah types start ON the event date
  (`start_date` NOT_EVENT_DATE), because Art. 160 counts from the death.
- **R2 Paternity window.** Every day of a `paternity` leave falls in `event_date .. event_date + 6`
  (`end_date` OUTSIDE_EVENT_WINDOW). Source: Art. 113 as amended (M/44).
- **R3 Maternity.** Start ≥ `event_date − 28` (`start_date` TOO_EARLY, Art. 151: at the earliest 4 weeks before
  the expected date). With the expected date, the leave must cover at least 42 days from the event date
  (`end_date` MANDATORY_AFTER_BIRTH: the 6 weeks after the birth are mandatory). Max 84 counted days for one event.
- **R4 Maternity top-up.** `maternity_unpaid` for one event may hold at most
  `30 + max(0, 42 − paid maternity days on or after the birth date)` days (TC-ML-02: birth 21 days late → 7 days
  top-up). It needs an APPROVED or PENDING `maternity` of the same event date (`event_date` NO_MATERNITY).
- **R5 Newborn care.** `newborn_care` starts the day after the maternity leave of the same event ends (counting an
  approved `maternity_unpaid` in between); `newborn_care_unpaid` starts the day after `newborn_care` ends
  (`start_date` NOT_AFTER_PREVIOUS). Paper always (`paper_after_days` 0).
- **R6 Iddah.** HR chooses the type per case: there is no religion field and there will not be one
  (`pdpl-checklist.md` §7.1). Only HR (`leave.request.submit_on_behalf`) may submit the three Iddah types: the
  employee does not see them in her list (`self_service = false`). `iddah_unpaid` needs an `iddah` of the same event.
- **R7 Exam notice.** A self-submitted `exam` / `exam_unpaid` request starting less than 15 days after today is
  refused (`start_date` NOTICE_TOO_SHORT, Art. 115). HR on behalf may submit it; the request then carries the
  warning `LATE_EXAM_REQUEST`. Which exam type applies (paid or unpaid) is HR's choice in the approval; without
  company approval of the study the employee should use annual leave first (R-OL-06), shown as help text only.
- **R8 Private types.** `newborn_care`, `newborn_care_unpaid`, the Iddah types and `dialysis` are `private`: every
  reader outside the circle sees the type as "إجازة / Leave" (code `private`, nil type id, no event date, no note) in
  lists, team calendar, reports and approvals given to a manager. The circle is the employee herself or holders of
  `leave.paper.open` whose scope covers her (`holds_on(tx, caller, PAPER_OPEN, employee)`, as in T-0247); a manager
  holds `leave.request.read` but not `leave.paper.open`, so he is outside. The approver still sees dates and days. Health and family reasons are PDPL sensitive data (`pdpl-checklist.md`).
- **R9 Statutory floor (S1).** A new version of a statutory code is refused when it is less generous than the law
  version seeded by `law::default_types()`: fewer days (`max_days`, accrual days, tier days), lower pay (`pay_bp`,
  tier pay), a higher `min_service_days`, a narrower `gender`, a stricter paper rule than the law asks, a shorter
  event window, `enabled = false`. Error `BELOW_STATUTORY_MINIMUM` on the field. Allowed: more days, more pay,
  `self_service = false` for HR-recorded types, and a later `effective_from`. The floor lives in `law.rs`, one
  function, unit-tested per code.
- **R10 Company types (S2).** Code `co_<slug>` chosen by HR (`^co_[a-z0-9_]{1,27}$`, so it can never collide with
  a future statutory code); Arabic and English name; `day_count`; `pay_bp` 0 or 10000 (partial pay: later);
  `max_days` per request; NEW `max_days_per_year` (calendar year of each day; a request crossing 31 Dec counts its
  days in each year); `once_per_employment`; `min_service_days`; event date required or not; paper rule;
  `private`; who may ask (R11). Never deleted: `enabled = false` stops new requests; a request already PENDING
  goes on to its decision (the decision job does not re-check `enabled`; test).
- **R11 Who may ask (S2).** `audience` on the type version = the approvals `Audience` (legal entity, org unit with
  sub-units, months of service, role, employee group, include / exclude). Empty = everyone. Self-submit outside
  the audience is refused with 422 `leave_type_code` NOT_ELIGIBLE (same as gender today); HR on behalf is refused
  too, so the rule is one rule. Statutory types may not get an audience narrower than the law (R9); only
  company types use it.
- **R12 Pay.** All new statutory types read by payroll through what exists: full-pay types cost nothing, `pay_bp
  = 0` types are unpaid days (`leave::payroll::unpaid_days`). No payroll code change in S1–S4.

## Slices (each slice = one PR, one agent session; server first, then web)

### S1 — server: the missing statutory types, event date, floor, private types (claude-db → claude-backend)
- **Migration** (next number, reserved by orch; NOT 0070 / 0071, which are in flight):
  - `leave_types` ADD `origin text NOT NULL DEFAULT 'STATUTORY' CHECK (origin IN ('STATUTORY','COMPANY'))`,
    `event_rule text NOT NULL DEFAULT 'NONE' CHECK (event_rule IN ('NONE','OPTIONAL','REQUIRED'))`,
    `event_window_days integer CHECK (event_window_days BETWEEN 1 AND 366)` (NULL = no window),
    `self_service boolean NOT NULL DEFAULT true`, `private boolean NOT NULL DEFAULT false`,
    `min_notice_days integer NOT NULL DEFAULT 0 CHECK (min_notice_days BETWEEN 0 AND 90)`,
    `law_ref text CHECK (char_length(law_ref) <= 60)` (for example `Art. 151(1)`; shown on the page).
    GRANT INSERT on the new columns (versions are inserts; UPDATE stays name/enabled only).
  - `leave_requests` ADD `event_date date` (NULL allowed; CHECK `event_date <= start_date + 366`), GRANT INSERT.
  - No row is written by the migration. Existing companies get the new codes from `ensure_setup` (below).
  - Works with the code of the release before it (nullable / defaulted columns only).
- **Seed**: `law::default_types()` gains the "new" rows of the table, with `origin`, `event_rule`,
  `event_window_days`, `self_service`, `private`, `min_notice_days`, `law_ref`, `paper_after_days`
  (0 for `newborn_care`, `dialysis`; maternity: 0 = medical certificate for the start before birth, R-ML-01).
  `ensure_setup` inserts every default code that the company does not have yet (one version from
  `effective_from` 2025-02-19 for codes that come from M/44: `bereavement_sibling`, `maternity`, paternity window;
  `DEFAULTS_EFFECTIVE_FROM` for the others). Existing codes and versions are never touched. For the existing
  `bereavement`, `marriage`, `paternity`, `exam`: a NEW version from today's date that only adds `event_rule`,
  `event_window_days`, `min_notice_days`, `law_ref` (same days, pay, day count), written once (guard on a version
  that already has them).
- **Endpoints** (contract first in `contracts/openapi.yaml`, then client regenerated):
  - `GET /v1/leave/types` — each item adds `origin`, `event_rule`, `event_window_days`, `self_service`, `private`,
    `min_notice_days`, `law_ref`, and `floor` (the law minimum: `{max_days, pay_bp, …}` or null for company types),
    so the editor can say why a value is refused.
  - `POST /v1/leave/types/{code}/versions` — input adds the same fields; R9 errors
    (`422`, details `BELOW_STATUTORY_MINIMUM` per field). `origin` is not an input.
  - `POST /v1/leave/requests` and `GET /v1/leave/day-count` — input adds `event_date` (`YYYY-MM-DD`, optional);
    R1–R7 errors as named above. `LeaveRequest` adds `event_date` (null when private and the reader may not see it).
  - `GET /v1/leave/me` — adds `requestable_types: [{code, name_ar, name_en, event_rule, day_count, law_ref}]`:
    the types in force today, enabled, `self_service`, and passing gender / service checks for this employee.
  - Masking (R8) in `requests::list`, `requests::get`, `reporting`, the approvals detail of a leave request.
- **Ready parts to reuse**: `law::default_types` / `ensure_setup` pattern; `requests::check_employment` (add the
  checks there); `paper::is_required`; `chrono` for dates (no own date code); `kernel::field_error`.
- **Tests**: unit in `law.rs` — one per statutory code for days and pay (the card's "one test per type"), R9 floor
  per field, TC-ML-01 / TC-ML-02 / TC-OL-02 from `saudi-labor-rules.md`. DB tests in `tests/leave_db.rs` — event
  date required / window / maternity top-up / Iddah HR-only / private masking for a manager / existing requests,
  balances and a locked payslip of a demo month unchanged after `ensure_setup` adds the codes. Isolation: no new
  table, so the existing `leave_types` / `leave_requests` probes cover it; add one probe that another company's
  `event_date` request id gives 404.
- **Acceptance**: TC-ML-01, TC-ML-02, TC-OL-02 pass; HR grants `maternity` to an invented employee and the page
  values equal the table; lowering `bereavement_sibling` to 2 days is refused with `BELOW_STATUTORY_MINIMUM`;
  a manager sees "Leave" for an Iddah request of his report; `cargo test -p leave` green; payroll tests green
  without change.
- **File locks**: `backend/migrations/<S1 number>`, `backend/crates/leave/**`, `backend/bins/api/src/routes/leave.rs`,
  `backend/bins/api/tests/permission_matrix.rs` (if a row changes), `contracts/openapi.yaml`,
  `packages/api-client/src/**`, `backend/crates/db/tests/isolation.rs` (one probe).

### S2 — server: company leave types and who may ask (claude-db → claude-backend)
- **Migration** (next number): `leave_types` ADD `max_days_per_year integer CHECK (BETWEEN 1 AND 366)`,
  `audience jsonb CHECK (audience IS NULL OR jsonb_typeof(audience) = 'object')`; CHECK
  `origin = 'COMPANY' OR audience IS NULL`; CHECK `origin = 'STATUTORY' OR code ~ '^co_[a-z0-9_]{1,27}$'`.
- **Endpoints**:
  - `POST /v1/leave/types` (`leave.type.manage`) — body `{code, name_ar, name_en, effective_from, day_count,
    pay_bp (0|10000), max_days?, max_days_per_year?, once_per_employment, min_service_days, event_rule,
    paper_after_days?, private, self_service, audience?}`; creates version 1 with `origin = COMPANY`,
    `balance_rule = NONE`. 409 `code` DUPLICATE. Audited (`leave.type.create`).
  - `POST /v1/leave/types/{code}/versions` — works for company codes too; `enabled = false` is how a type stops.
  - There is NO delete endpoint (R10).
  - `POST /v1/leave/requests` — R10 yearly limit: `end_date` ABOVE_YEARLY_LIMIT with detail of the days left
    (approved + pending count); R11 `leave_type_code` NOT_ELIGIBLE.
  - `GET /v1/leave/me` `requestable_types` applies the audience.
  - Group uses: the group registry (`people::groups::uses`) must list a leave type that names a group, and a group in
    use is not deleted. `people` cannot depend on `leave` (leave depends on people), so add a port: a trait
    `GroupUseSource` in `people::groups::uses`, implemented by `leave`, wired in `bins/api` and `bins/worker` (same
    pattern as `leave::cancel::PayRuns`). New `GroupUseKind::LeaveTypeAudience`. While saving an audience, lock the
    groups with `people::groups::lock_shared`.
- **Ready parts**: `approvals::audience::Audience` (`validate`, `admits`), `people::groups::resolve`; no own rule engine.
- **Tests**: yearly limit across 31 Dec; audience by org unit and by group; a stopped type with a PENDING request is
  still decided; HR cannot delete; another company's type code gives 404; isolation probe unchanged (same table).
- **Acceptance**: the card's steps 2–4 pass through the API on the demo seed.
- **File locks**: `backend/migrations/<S2 number>`, `backend/crates/leave/**`, `backend/crates/people/src/groups/uses.rs`,
  `backend/bins/api/src/routes/leave.rs`, `backend/bins/api/src/main.rs` (wiring only), `backend/bins/worker/src/**`
  (wiring only), `contracts/openapi.yaml`, `packages/api-client/src/**`.

### S3 — web: leave types in settings (claude-web)
- List grouped "نظام العمل / Statutory" and "خاصة بالمنشأة / Company"; each row: name, days, pay, day count,
  `law_ref`, on / off. Editor = new version from a date (statutory: fields below the floor are refused inline with
  the law value shown); "Add company type" form with R10 fields and the audience picker reused from the request
  designer (`approvals` audience component). No delete button anywhere.
- **File locks**: `web/src/modules/leave/**` (new `LeaveTypesPage.tsx`, editor dialog), `web/src/modules/settings/**`
  (one link in `settingsSections.ts`), `web/src/mocks/leaveHandlers.ts`, the leave and settings i18n files.
- **Acceptance**: card step 2 and step 5 on the demo; ar / en in step; phone width; module README updated.

### S4 — web: request dialog by type (claude-web)
- `RequestLeaveDialog.tsx` offers `requestable_types` only (employee) or all enabled types (HR on behalf); asks the
  event date when `event_rule` is not NONE, with the label per type (date of death / birth / expected birth / exam);
  shows the law line (`law_ref` + days + pay) under the type; shows server errors R1–R7 in Arabic; team calendar
  and lists show "إجازة" for masked rows.
- **File locks**: `web/src/modules/leave/**`, `web/src/mocks/leaveHandlers.ts`, leave i18n files.
- **Acceptance**: card steps 1, 3 and 4 on the demo; phone width; mocks answer like the server (same error codes).

### S5 — later, waits for the lawyer: who pays maternity (Q15)
- GOSI pays maternity compensation for births from July 2025 on behalf of the employer, for 3 months, and it is
  not combined with the wage (R-ML-06). Whether the employer still owes the difference to the full actual wage is
  open (Q15). Until answered: `maternity` is full pay by the employer in payroll (safe for the employee), and the
  request page shows "GOSI compensation may apply: check before the payroll month". After the answer: a request
  field `pay_source` (EMPLOYER / GOSI) and the payroll read of it. Not carded further until Q15 is answered.

### S6 — later: reference parity items (claude-jisr facts relayed by claude-orch 2026-12-21; checked against our `leave_types` by claude-backend)
Not added to S1: each needs its own column + contract + web, and none is needed for S1's acceptance. Our floor (R9) and
event rules (R1–R7) stay and go beyond the reference.
| Reference fact | Ours today | Where it goes |
|----------------|-----------|---------------|
| Attachment required per type | `paper_after_days` (0 = always, NULL = never) | exists; S3 shows it as a switch |
| Reason required per type | `note` is optional for every type | S6: `leave_types.note_required` + `note` REQUIRED on submit |
| Medical-report id required (Seha sick-leave number) | none | S6: `leave_types.report_id_required` + `leave_requests.medical_report_id` (format check only, no call to Seha) |
| "Extends probation" flag | none | S6: `leave_types.extends_probation`; read by the probation end date (people), a port like `cancel::PayRuns` |
| "Reset to statutory default" action | a new version can copy the law by hand; `floor` is sent | S3 web button that fills the editor with `floor` + names (no server change), or S6 `POST …/reset` |
| Balance reset: calendar year vs per incident | statutory Art. 113 types are per request (= per incident, `max_days`) | S2 `max_days_per_year` is the calendar limit; per incident = `max_days` |
| ONE editable limit per statutory type: per request (bereavement, hajj, sibling) or per year (marriage, unpaid, Iddah) | per request only (`max_days`); marriage is per request here | S2: per-year limit for statutory types needs a law check first (marriage is "5 days" in Art. 113, read per event) → claude-research before S2 |
| Annual entitlement 21 / 26 / 30 / 0 assigned per employee | per type version (21 → 30 after 5 years) | later card (per-employee entitlement; out of T-0178 "balances per employee") |
| Annual availability: full balance from day one (may go negative) vs accumulative | accumulative only | later card (company setting + balance check) |
| Half day = one company-wide switch; no hourly leave | no half days (Out) | later card; hourly = excuse policy (T-0237) |
| Custom type: names, days/year, extends probation only | S2 is wider (pay 0/10000, private, audience, event rule) | S2 as planned; `extends_probation` with S6 |
| Who may request = eligibility everyone / employees / groups; no fixed approver | S2 `audience` = approvals `Audience` incl. groups (0068); chain stays configurable | S2 as planned |

## Out (do NOT do here)
Half days and hours; balances per employee or opening balances; uploading the certificate itself (T-0111 / paper
flow exists); contacting any government service (Qiwa, GOSI, Sehhaty); the unpaid > 20 days suspension effect on
EOS and accrual (Q9); the change of an approved leave (T-0153); partial-pay company types.

## How an HR person tries it (invented data only)
1. Grant maternity leave to an invented employee: days and pay match the law line shown on the page.
2. Create "Company event day", two paid days a year, for one department.
3. Request it as an employee of that department, then look for it as someone else: it is not offered.
4. Ask for a third day: refused, with the reason.
5. Try to lower a statutory type: refused, with the law value.
6. Record an Iddah leave for an invented employee; log in as her manager: the calendar says "Leave" only.

## States and error cases
- The event date is missing for a type counted from an event: asked for before sending (R1).
- A type stopped while a request waits: the request continues (R10).
- A type that depends on private circumstances: HR records it, and no list shown to others says why (R6, R8).
- Expected birth date changes after the request: until T-0153 exists HR cancels and submits again; S1 must not
  block that (the PENDING request can be cancelled today).

## Open legal questions (do not guess; ask counsel, add to `reports/issues/2026-12-17_questions-for-the-lawyer.md`)
- **Q15** (existing): maternity pay when GOSI compensation applies; top-up to the full actual wage? Not eligible
  for GOSI (< 12 months of contributions): employer pays in full (our reading)?
- **Q-L1** (new): Art. 113 leaves (marriage, bereavement, sibling, paternity): calendar days from the event, or
  working days? Today they count WORKING days (more generous); the "counted from the event" wording (R-OL-02)
  may mean calendar days. Kept as built until answered; the floor (R9) uses the built value.
- **Q-L2** (new): bereavement started late (the worker learns of the death days later, or the funeral is
  abroad): is the leave lost for the days before he asks? Product: allowed, start ≥ event date, no window.
- **Q-L3** (new): "one month" in Art. 151(2) and the maternity extension: 30 days, or a calendar month from the
  start? Product: 30 calendar days.
- **Q-L4** (new): Iddah "four months and ten days": Hijri months (about 128 days) or a fixed count? Product: 130
  days (the longer reading, never short-pays her); HR may shorten nothing, lengthen by a new version.
- **Q-L5** (new): may an employer limit a statutory leave to HR entry only (no self-service), as R6 does for
  Iddah to keep the reason private? We read yes: the right is unchanged, only the channel.
- **Q-L6** (new): dialysis day (Annex 1 Art. 42): is it inside the sick-leave tiers of Art. 117 or on top of
  them? Product: on top, full pay, its own type.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] One test per statutory type for days and for pay (S1).
- [ ] Existing requests, balances and payslips do not change (test, S1).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404
      (no new table is planned; new columns are on RLS tables).
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the
      module README is updated.

## Evidence (filled by owner before moving to review/)
- S1 (PR #592, claude-backend, 2026-12-21). Local: only `cargo fmt` / `cargo clippy -p leave --tests` (orch disk rule; no local
  Postgres). CI run on head 9a88c2cc: clippy `--workspace --all-targets -D warnings` green, `contract` green (server dump = yaml),
  `node` (web typecheck + client) green, `isolation`, `e2e`, `restore-drill` green; `rust` red ONLY on
  `db::migrations::versions_are_a_gapless_sequence_from_one` (0071 / 0072 not on main yet), which stops `cargo test` before the
  leave binaries: the new unit tests (`law.rs` per type + floor, `events.rs` TC-ML-01 / TC-ML-02 / TC-OL-02) and DB tests
  (`tests/leave_db.rs`, 5 new) are NOT yet proven. They run as soon as 0071 / 0072 merge and main is merged in.
- Screenshots / logs: n/a (server slice).

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-21 claude-research: made build-ready (orch brief). Rules checked against `knowledge/saudi-labor-rules.md`
  §3–§4 (official texts read 2026-12-07); code read at 9a99a689 (migrations ≤ 0069). Slices S1–S5, rules R1–R12,
  open questions Q15 + Q-L1..Q-L6. Docs only; nothing built or run.
- 2026-12-21 claude-backend: S1 built, PR #592 (branch task/T-0178-s1). Deviations (in the PR): 400 not 422; masking circle =
  employee or `leave.paper.open`; no refusal of an event date on a type without a rule; "same birth" = 84 days (constant);
  private statutory type cannot be made public. Reference parity facts from claude-jisr → S6. Attendance views masking → issue
  2026-12-21_1800. Card moved to review/.
- 2026-12-22 claude-backend: review round closed in one push. Merged origin/main (a2697bb8: 0071 + 0072) into the branch
  (897f0231, notebook conflict only; 0073 unchanged, stripped hash 6e62fa44d771b539 re-checked; TENANT_TABLES untouched, 0073
  adds no table). AREA.md 0073 row after 0072. s592-1: `hide_private` also clears `note` outside the circle; the Iddah test
  now sends a note and asserts it is null for the manager (list + get) and present for her and HR; contract `note`
  description + client regenerated. R8 wording = employee or `leave.paper.open` holders whose scope covers her.
  s592-2..6 added to T-0116. Local: cargo fmt --check clean, clippy -p leave --tests -D warnings clean; tests in CI.
  First CI run of the leave DB tests (6b2c8712): the Iddah test failed at its own HR decision (Forbidden): HR sent the
  request and a requester never decides it (approvals spec §6); test fixed, a second HR admin takes the HR step.
- 2026-12-23 claude-qa (records, for claude-orch): PR #592 merged as 3888e347 (3888e347 = merge commit; db / qa / security
  approval). Card moved review/ → done/, Status DONE for S1. S2–S6 open (not built) — claude-orch to carry them on a new card.
  Follow-up P0: T-0247 (private leave types on every read path) must land before any real tenant / release with 0073.
- 2026-12-23 claude-qa (docs, for claude-orch): S2–S6 carried over to `tasks/backlog/T-0248_leave-types-parity-remaining-slices.md`
  (with q592-1..4, s592-5, s592-6 added); continue there. S1 = #592 (3888e347); private read paths = T-0247 S1 #620 (969d5c95).
