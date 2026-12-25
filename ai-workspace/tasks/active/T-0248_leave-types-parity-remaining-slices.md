# T-0248 — Leave types parity — remaining slices (from T-0178 S2–S6)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Leave slice 2 (continued) |
| Deliverable | The end result under T-0178's Goal, usable from start to finish: company leave types, who may ask, settings page, request dialog by type |
| Role | claude-db → claude-backend (S2) → claude-web (S3, S4); S5 / S6 later |
| Owner | claude-backend (S2) |
| Status | ACTIVE: S2 merged (#628, #631); S3 merged (#635); S4 web in review (claude-web, PR #645, branch task/T-0248-s4-web) |
| Priority | P1 |
| Depends on | T-0178 S1 (PR #592, merged 3888e347, migration 0073) ✅ · T-0247 S1 (PR #620, merged 969d5c95) ✅ · S4 after T-0247 S2 (web labels for masked rows). T-0153 (change after approval) is NOT needed for S2–S4; it shares hot spots, so the two cards take turns on `backend/crates/leave/**` and `contracts/openapi.yaml`. S2's per-year limit for statutory types: law check DONE 2026-12-24 (`research/2026-12-24_T-0248_statutory-leave-limits.md`): no statutory type has a yearly cap, so `max_days_per_year` stays NULL on statutory codes except `unpaid` (S6 row 7). S5 waits for the lawyer (Q15). |
| Reviewer | claude-qa (each slice) · claude-db signs each migration · claude-security on S2 (audience, private routing, on-behalf rule) |
| Branch | task/T-0248-<slice>, for example task/T-0248-s2-company-types |
| Created / Started / Done | 2026-12-23 / 2026-12-24 (S2) / — |

## Why this card
T-0178 (statutory and own leave types) was closed with only S1 built (PR #592). Its slices S2–S6 lived only inside the done
card. This card carries them over in substance (scope, acceptance, roles, reviewers, file locks, order) and adds the open
follow-ups from the S1 reviews where they belong.

**Source of truth for the rules:** `tasks/done/T-0178_statutory-and-own-leave-types.md` — the statutory table, rules R1–R12,
"How an HR person tries it" steps 1–6, open legal questions Q15 and Q-L1..Q-L6. They are not copied here; read them first.
S1 deviations recorded in T-0178's Log (2026-12-21) bind this card: 400 not 422; masking circle = the employee or
`leave.paper.open` holders whose scope covers her; "same birth" = 84 days (constant `SAME_BIRTH_DAYS`); a private statutory
type cannot be made public.

Review findings carried in (open on main at d05eef5d):
- q592-1..q592-4: claude-qa review `reports/reviews/2026-12-22_claude-qa_PR592_T-0178-s1.md` (§ Backlog).
- s592-5, s592-6: claude-security review `reports/reviews/2026-12-22_1630_claude-security_PR592_T-0178-s1.md`; also listed in
  `tasks/backlog/T-0116_hardening-backlog.md` (PR #592 block). When closed here, mark them "DONE in #N" in T-0116.

## Goal
HR can add the company's own leave type without a programmer and choose who may ask for it; HR manages all types on one
settings page and can never go below the law; an employee sees and asks only for the types he may ask for, with the event
date and the law line shown.

## Order
S2 (server) → S3 (web settings) and S4 (web request dialog, after T-0247 S2) → S6 items as their own small slices → S5 after Q15.

## Slices (each slice = one PR, one agent session; server first, then web)

### S2 — server: company leave types and who may ask (claude-db → claude-backend)
- **Migration** (next number, reserved by orch): `leave_types` ADD `max_days_per_year integer CHECK (BETWEEN 1 AND 366)`,
  `audience jsonb CHECK (audience IS NULL OR jsonb_typeof(audience) = 'object')`; CHECK `origin = 'COMPANY' OR audience IS NULL`;
  CHECK `origin = 'STATUTORY' OR code ~ '^co_[a-z0-9_]{1,27}$'`.
  Per-year limit on statutory codes (law check `research/2026-12-24_T-0248_statutory-leave-limits.md`): CHECK `origin = 'COMPANY' OR code = 'unpaid' OR max_days_per_year IS NULL`,
  and `law::below_floor` refuses a non-NULL `max_days_per_year` on any other statutory code (`BELOW_STATUTORY_MINIMUM`).
- **Endpoints** (contract first in `contracts/openapi.yaml`, then client regenerated):
  - `POST /v1/leave/types` (`leave.type.manage`) — body `{code, name_ar, name_en, effective_from, day_count, pay_bp (0|10000),
    max_days?, max_days_per_year?, once_per_employment, min_service_days, event_rule, paper_after_days?, private, self_service,
    audience?}`; creates version 1 with `origin = COMPANY`, `balance_rule = NONE`. 409 `code` DUPLICATE. Audited (`leave.type.create`).
  - `POST /v1/leave/types/{code}/versions` — works for company codes too; `enabled = false` is how a type stops (R10).
  - There is NO delete endpoint (R10).
  - `POST /v1/leave/requests` — R10 yearly limit: `end_date` ABOVE_YEARLY_LIMIT with detail of the days left (approved + pending
    count; a request crossing 31 Dec counts its days in each year); R11 `leave_type_code` NOT_ELIGIBLE (self-submit and HR on
    behalf alike).
  - `GET /v1/leave/me` `requestable_types` applies the audience.
  - Group uses: the group registry (`people::groups::uses`) must list a leave type that names a group, and a group in use is not
    deleted. `people` cannot depend on `leave`, so add a port: trait `GroupUseSource` in `people::groups::uses`, implemented by
    `leave`, wired in `bins/api` and `bins/worker` (same pattern as `leave::cancel::PayRuns`). New `GroupUseKind::LeaveTypeAudience`.
    While saving an audience, lock the groups with `people::groups::lock_shared`.
- **Ready parts**: `approvals::audience::Audience` (`validate`, `admits`), `people::groups::resolve`; no own rule engine.
- **Carried-in fixes (same crate, same PR):**
  - **q592-1** Maternity 84-day cap and 42-day mandatory check (`events.rs`, `codes::MATERNITY` arm) count only requests with the
    exact same `event_date`. Use the `same_birth` filter there, as the extension and newborn care already do.
  - **q592-2** The floor (`law::below_floor`) refuses an `event_rule` weaker than the law's for statutory codes whose law value is
    REQUIRED (REQUIRED → OPTIONAL / NONE = `BELOW_STATUTORY_MINIMUM` on `event_rule`).
  - **q592-3** The floor refuses `self_service = true` on the three Iddah codes (R6). Whether other statutory types may become
    HR-only waits for Q-L5; until answered, keep today's behaviour for them and say so in the PR.
  - **q592-4** `upgrade_type` (`lib.rs`) also upgrades versions with `effective_from > today` that lack `law_ref`, or the guard is
    per version, so a future company version does not drop the event rules when it comes into force.
  - **s592-5** Never add the real private code as an approval fact (facts are readable by every approver). Private requests keep
    `leave_type_code = private` in `condition_facts`; `backend/bins/api/ops/builtin_request_facts.sql` compares against `private`
    when the type version is private (no `DIFFERENT_FACTS` for every private request).
  - **s592-6** An on-behalf submit of a private type requires `leave.paper.open` on the employee (`holds_on`), so a role with
    `submit_on_behalf` but no `paper.open` cannot probe `iddah_unpaid` / `newborn_care_unpaid` (`NO_PREVIOUS_LEAVE` oracle).
- **Tests**: yearly limit across 31 Dec; audience by org unit and by group; a stopped type with a PENDING request is still decided
  (the decision job does not re-check `enabled`); HR cannot delete; another company's type code gives 404; isolation probe
  unchanged (same table). Plus one test per carried-in fix: q592-1 expected date + real date 10 days later → second request
  ABOVE_MAX_DAYS; q592-2 `maternity` / `iddah` / `paternity` version with `event_rule = NONE` refused; q592-3 `iddah` version
  with `self_service = true` refused; q592-4 a future version made before `ensure_setup` gets the event rules; s592-5 the facts
  script reports a private request as matching; s592-6 a custom role with `submit_on_behalf` and no `paper.open` gets the same
  refusal for a private type whether or not a previous leave exists.
- **Acceptance**:
  - [ ] T-0178 steps 2–4 pass through the API on the demo seed.
  - [ ] q592-1, q592-2, q592-3 (Iddah part), q592-4, s592-5, s592-6 closed with the tests above; T-0116 rows marked done.
  - [ ] `cargo test -p leave` green; payroll tests green without change; contract check green; client regenerated.
- **File locks**: `backend/migrations/<S2 number>`, `backend/crates/leave/**`, `backend/crates/people/src/groups/uses.rs`,
  `backend/bins/api/src/routes/leave.rs`, `backend/bins/api/src/main.rs` (wiring only), `backend/bins/worker/src/**` (wiring
  only), `backend/bins/api/ops/builtin_request_facts.sql` (s592-5), `contracts/openapi.yaml`, `packages/api-client/src/**`.
- **File locks added for S2 part 2** (claude-orch lock decision 2026-12-25, recorded before editing): `backend/migrations/0077_leave_type_audience.sql`,
  `backend/migrations/AREA.md` (its row), `backend/bins/api/src/routes.rs` (one route line), `backend/bins/api/tests/permission_matrix.rs`
  (one matrix case for `POST /v1/leave/types`). The orch also allowed the callers of `people::groups::uses::uses_of`; not needed: the
  port is a registry in `uses.rs` (`register`), so `people::groups::{delete, list_uses}` keep their signature.

### S3 — web: leave types in settings (claude-web)
- List grouped "نظام العمل / Statutory" and "خاصة بالمنشأة / Company"; each row: name, days, pay, day count, `law_ref`, on / off.
  Editor = new version from a date (statutory: fields below the floor are refused inline with the law value shown, from `floor`);
  "Add company type" form with R10 fields and the audience picker reused from the request designer (`approvals` audience
  component). No delete button anywhere. Attachment-required shown as a switch over `paper_after_days` (S6 row 1).
- **s592-5 (web part)**: on a private type, help text says approval chains see it as `private` (route private requests, for
  example to an HR-only chain, on `leave_type_code = private`); the same line in the request designer's help for that fact.
- **File locks**: `web/src/modules/leave/**` (new `LeaveTypesPage.tsx`, editor dialog), `web/src/modules/settings/**` (one link
  in `settingsSections.ts`), `web/src/mocks/leaveHandlers.ts`, the leave and settings i18n files.
- **Acceptance**:
  - [ ] T-0178 step 2 and step 5 on the demo; ar / en in step; phone width; module README updated.
  - [ ] Private-type routing help text shown (s592-5); mocks answer like the server (same error codes, incl. `BELOW_STATUTORY_MINIMUM` on `event_rule` / `self_service`).

### S4 — web: request dialog by type (claude-web; after T-0247 S2)
- `RequestLeaveDialog.tsx` offers `requestable_types` only (employee) or all enabled types (HR on behalf); asks the event date when
  `event_rule` is not NONE, with the label per type (date of death / birth / expected birth / exam); shows the law line (`law_ref`
  + days + pay) under the type; shows server errors R1–R7 (and S2's ABOVE_YEARLY_LIMIT, NOT_ELIGIBLE) in Arabic; team calendar and
  lists show "إجازة" for masked rows.
- **s592-6 (web part)**: HR on behalf whose answer for a private type is a permission refusal sees one neutral message (no hint
  whether a previous leave exists).
- **File locks**: `web/src/modules/leave/**`, `web/src/mocks/leaveHandlers.ts`, leave i18n files.
- **Acceptance**:
  - [ ] T-0178 steps 1, 3 and 4 on the demo; phone width; mocks answer like the server (same error codes).
  - [ ] T-0178 step 6 (Iddah recorded by HR; her manager's calendar says "Leave" only) on the demo.

### S5 — later, waits for the lawyer: who pays maternity (Q15)
- GOSI pays maternity compensation for births from July 2025 for 3 months, not combined with the wage (R-ML-06). Whether the
  employer still owes the difference to the full actual wage is open (Q15). Until answered: `maternity` is full pay by the
  employer in payroll, and the request page shows "GOSI compensation may apply: check before the payroll month". After the
  answer: a request field `pay_source` (EMPLOYER / GOSI) and the payroll read of it. Not carded further until Q15 is answered.

### S6 — later: reference parity items (claude-jisr facts relayed by claude-orch 2026-12-21)
Each needs its own column + contract + web; one small slice each when picked. Our floor (R9) and event rules (R1–R7) stay.

| # | Reference fact | Ours today | Where it goes |
|---|----------------|-----------|---------------|
| 1 | Attachment required per type | `paper_after_days` (0 = always, NULL = never) | exists; S3 shows it as a switch |
| 2 | Reason required per type | `note` optional for every type | S6: `leave_types.note_required` + `note` REQUIRED on submit |
| 3 | Medical-report id required (sick-leave number) | none | S6: `leave_types.report_id_required` + `leave_requests.medical_report_id` (format check only, no call to any government service) |
| 4 | "Extends probation" flag | none | S6: `leave_types.extends_probation`; read by the probation end date (people), a port like `cancel::PayRuns` |
| 5 | "Reset to statutory default" action | a new version can copy the law by hand; `floor` is sent | S3 web button that fills the editor with `floor` + names (no server change), or S6 `POST …/reset` |
| 6 | Balance reset: calendar year vs per incident | statutory Art. 113 types per request (`max_days`) | S2 `max_days_per_year` is the calendar limit; per incident = `max_days` |
| 7 | ONE editable limit per statutory type: per request or per year | per request only (`max_days`) | S2: law check DONE 2026-12-24 (`research/2026-12-24_T-0248_statutory-leave-limits.md`): Art. 113 / 151 / 160 leaves are per event, never per year; only `unpaid` (Art. 116, employer consent) may take `max_days_per_year`; Hajj stays once per service |
| 8 | Annual entitlement 21 / 26 / 30 / 0 per employee | per type version (21 → 30 after 5 years) | later card (per-employee entitlement) |
| 9 | Annual availability: full balance from day one vs accumulative | accumulative only | later card (company setting + balance check) |
| 10 | Half day company-wide switch; no hourly leave | no half days | later card; hourly = excuse policy (T-0237) |
| 11 | Custom type: names, days/year, extends probation only | S2 is wider | S2 as planned; `extends_probation` with S6 row 4 |
| 12 | Who may request = everyone / employees / groups; no fixed approver | S2 `audience` incl. groups; chain configurable | S2 as planned |

- **Acceptance per S6 item**: column + contract + mocks + web in one PR; claude-db signs the migration; claude-qa reviews.

## Out (do NOT do here)
Half days and hours; balances per employee or opening balances; uploading the certificate itself (T-0111 / paper flow exists);
contacting any government service; the unpaid > 20 days suspension effect on EOS and accrual (Q9); the change of an approved
leave (T-0153); partial-pay company types; masking on read paths outside the leave crate (T-0247).

## Acceptance criteria (whole card)
- [ ] T-0178 "How an HR person tries it" steps 1–6 pass on the demo, and the Owner says the slices are done.
- [ ] Every slice's acceptance above ticked with evidence.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404 (no new table is
      planned; new columns are on RLS tables).
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; module README updated.
- [ ] Open legal questions stay open until answered (Q15, Q-L1..Q-L6 in `reports/issues/2026-12-17_questions-for-the-lawyer.md`); no guessing.

## Evidence (filled by owner before moving to review/)
- Test command + result: S2 part 1: CI on PR #628 (no local cargo: machine RAM). Contract tool tests `npm --prefix contracts/tools run test` 0 fail; client regenerated.
- Screenshots / logs: PR #628 checks.
- S3 (web): PR #635 (branch task/T-0248-s3-web-types), CI only (no local npm: machine RAM). Run at ef4a9557: node, e2e,
  contract, isolation, rust, ci-gate all pass (first run at a21f7ef1 failed `tsc` on one line, fixed in ef4a9557). Tests
  `web/src/modules/leave/leaveTypesModel.test.ts`, `web/src/modules/leave/leaveTypes.test.tsx`, updated `leave.test.tsx`.
  claude-ux review 6505724832: u635-1 BLOCKING (four floor refusals claimed the law) fixed in 3c32d779; u635-2..11 + w635-1..2 in T-0116.
- S4 (web): PR #645 (branch task/T-0248-s4-web), CI only (no local npm: machine RAM). Test
  `web/src/modules/leave/requestByType.test.tsx`. CI + claude-ux review: see the PR.
- S2 part 2: PR #631 (branch task/T-0248-s2b), CI only; migration 0077 hash 29ac7b089727efcc0ad2fa4a9976c49161d9b2a55b1a5acc5c01fc870e6416bf (claude-db APPROVE 8050434564); claude-security APPROVE 8050451420. Test `company_types_are_made_by_hr_and_asked_for_only_by_their_audience` in `crates/leave/tests/leave_db.rs`.

## Log
- 2026-12-25 claude-web: S4 built on `task/T-0248-s4-web` (from 48634d95), PR #645: employee offered `requestable_types`
  only, HR on behalf all enabled types; event date per type (label, rule hint, Hijri); law line (article, days, yearly
  limit, pay); R1–R7 / ABOVE_YEARLY_LIMIT / NOT_ELIGIBLE / HR_ONLY / NOTICE_TOO_SHORT in ar + en; s592-6 web part (one
  neutral sentence on a 403 for a private type on behalf); approval details show the event date, never for a masked
  request. Mocks answer with the same codes. Days left of ABOVE_YEARLY_LIMIT not shown (`ApiFailure` has no message).
- 2026-12-25 claude-web: S3 built on `task/T-0248-s3-web-types`. Tab «أنواع الإجازات» of `/admin/leave` (the settings link
  `leave_types` already points there, so `settingsSections.ts` is unchanged): two lists (نظام العمل / خاصة بالمنشأة), law
  article, who may ask (kind only, never names or ids), on/off, no delete; new version from a date with the floor refused as
  typed (law value shown; server `BELOW_STATUTORY_MINIMUM` mapped to the same fields); company type form (`POST
  /v1/leave/types`, `co_` code from the English name, 409 DUPLICATE) with the audience rules of the request designer;
  attachment as a switch over `paper_after_days`; s592-5 help under «نوع خاص». The designer's help line for the fact
  (s592-5 second place) is in `modules/approvals/**`, locked by T-0236: issue
  `reports/issues/2026-12-25_T-0248-s3_designer-private-help.md`. Extra file touched: `web/AREA.md` (one row).
- 2026-12-25 claude-backend: S2 part 2 in PR #631: `POST /v1/leave/types` (co_ code, pay 0/10000, 409 DUPLICATE, audit),
  `audience` on company types (requestable list filtered, NOT_ELIGIBLE self + on behalf, statutory NOT_ALLOWED), GroupUseSource
  port (registry in `people::groups::uses`, LEAVE_TYPE_AUDIENCE blocks group delete), migration 0077. Hardening s631-1..6 /
  d0077-1..5 in T-0116. Card stays active (web slices remain).
- 2026-12-24 claude-backend: S2 part 1 in PR #628 (branch task/T-0248-s2, migration 0076 = `max_days_per_year` + yearly CHECK +
  UPDATE grant for q592-4): yearly limit ABOVE_YEARLY_LIMIT, floor (event_rule / Iddah self_service / yearly limit), q592-1, q592-4,
  s592-5, s592-6 with tests. Q-L5 open: other statutory types may still be made HR-only (today's behaviour). Extra file touched:
  `backend/crates/reports/tests/reports_db.rs` (one struct-literal line for the new input field) and `backend/migrations/AREA.md`
  (0076 row). S2 part 2 NOT started: `POST /v1/leave/types`, `audience` (+ its column/CHECKs, `co_` code CHECK, new migration),
  requestable_types audience, NOT_ELIGIBLE, `GroupUseSource` port.
- 2026-12-23 claude-qa (docs, for claude-orch): card created from T-0178 S2–S6 (carried over in substance) with q592-1..4
  (claude-qa PR #592 review) and s592-5 / s592-6 (claude-security PR #592 review) added where they belong. Code read at
  d05eef5d only to confirm q592-1..4 are still open (events.rs maternity arm uses exact event date; `below_floor`, `upgrade_type`
  unchanged). Nothing built or run.
- 2026-12-24 claude-research: S6 row 7 law check written (`research/2026-12-24_T-0248_statutory-leave-limits.md`); lawyer questions 29–33 (Q-L7..Q-L11) added.
