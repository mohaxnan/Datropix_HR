# T-0147 — Request designer: custom request types with form, audience, paths and follow-up

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Request type designer, request picker and dynamic form (spec `ai-workspace/specs/ux/10-request-designer.md`) |
| Role | claude-backend (part A: migration + approvals crate + contract) → claude-web (part B: screens) |
| Owner | claude-backend (part A) |
| Status | DONE — ci-gate green on 679dc2e9 (merged with PR #383) |
| Priority | P0 (Owner request 2026-12-12) |
| Depends on | T-0113 (approvals engine, merged); T-0145 for custom roles as step actors (not blocking) |
| Reviewer | claude-qa (fast lane) + claude-db (migration) + claude-ux (area sign-off of web) |
| Branch | task/T-0147-request-designer (A) · task/T-0147w-request-designer-screens (B) |
| Created / Started / Done | 2026-12-12 / 2026-12-13 / 2026-12-13 |

## Goal
HR creates company request types without a developer: own form fields (with versions), who may submit, approval
paths using form answers, timeouts, notifications after approval; employees find and fill them on any device.

## Scope
- In: spec 10 §1–§7 screens; §8.2 DB, API, answers validation, audience, limits, dry-run, templates (§8.4).
- Out: attachment field (T-0111), follow-up tasks (T-0148), multi-choice in conditions.

## Files / areas locked
- A: backend/migrations/<next number> (reserved by orch), backend/crates/approvals/**, backend/bins/api/** (approvals
  routes), contracts/openapi.yaml, packages/api-client/src/** (generated), tests/isolation registry rows
- B: web/src/modules/approvals/**, web/src/i18n/** keys `rd.*`, `requests.*`, `approvals.*`

## Acceptance criteria
- [ ] Spec 10 §10 checks 1–10 pass, with test names in Evidence
- [ ] `answers` never appear in logs, notifications or exports (test); facts stay scalar-only
- [ ] Isolation test for `approval_form_versions`; contract first; publish audited

## Part A decisions (claude-backend, 2026-12-13; D1–D8 approved by claude-orch — defaults chosen for speed)
- A-1 Migration 0034 (0033 = T-0144, already merged). Lock extended (same owner role, one-line each): db
  `tests/common` TENANT_TABLES row + seed, `people/src/directory.rs` (audience port impl), web mocks parity
  (`web/src/mocks/{approvals,leave,time}Handlers.ts`: new required contract fields only, no screen change).
- A-2 `POST request-types` without `code` = designer: code `c_` + 8 hex, lifecycle DRAFT, a fallback chain
  (ROLE hr_admin) unless the template/copy brings an unconditioned one; names unique (case-insensitive) on this path
  only. With `code` = old integration path (PUBLISHED, no form) — keeps every existing caller unchanged.
- A-3 Form versions: one draft row (`published_at IS NULL`) + immutable published rows (DB trigger). Keys `fN` and
  option codes `oN` continue after the highest ever used (all versions), so they are never reused.
- A-4 Answers: object by key; NUMBER = integer in 10^-decimals units (no floats in the contract), AMOUNT halalas,
  DATE fact = day offset from the Saudi submit day, DATE_RANGE fact = days. Hidden (show_if) answers are dropped.
  A company type with a form refuses `facts` (facts come from answers); built-ins merge module facts + answer facts.
  A built-in module submit WITHOUT answers keeps the old behaviour even after extra fields are published (module
  APIs do not carry answers yet → backlog).
- A-5 Answer visibility: requester, deciders (acted / may act now), `approvals.request.read` covering the subject.
  The subject alone (on-behalf request) sees the request but not the answers. Answers are not part of the engine
  row, so no event / notice / audit / history / job can carry them (test checks the stored rows).
- A-6 Audience = `{legal_entity_ids, org_unit_ids (with sub-units), min_service_months, role_codes, include,
  exclude}` (one AND level, D5); all empty = old behaviour (no check). Enforced on submit (self + on behalf), picker,
  dry-run; 403 `NOT_ELIGIBLE`.
- A-7 Submit limit: ONE_OPEN (IN_APPROVAL / RETURNED) or EVERY_N_DAYS (from the first submit, cancelled requests do
  not count); advisory lock per (type, subject); 409 details `request_type_code: LIMIT_REACHED` + `next_allowed_on:
  <YYYY-MM-DD>`; the picker and dry-run also return `next_allowed_on`.
- A-8 Timeouts: new `OnTimeout::AUTO_APPROVE` (explicit choice); `AUTO_SKIP` on the LAST step of a company-defined
  type escalates instead of approving. Built-in types unchanged.
- A-9 Publish check errors: NOTHING_TO_PUBLISH, NO_FIELDS (custom), NO_FALLBACK (no active unconditioned chain →
  a path could end with nobody), CONDITION_FIELD_MISSING, AUDIENCE_EMPTY; warnings FALLBACK_ONLY, INACTIVE_PERSON,
  FIELD_REMOVED. Publish = 409 on a stale `expected_draft_version`; audited `approvals.type.publish`.
- A-10 After approval: extra targets (direct manager, role members company-wide, named people) get REQUEST_APPROVED
  with type code + request id only and no employee name. Requester + subject keep their existing notices (so the
  two `notify_subject_*` flags are stored for the UI but the subject is always told, as today).
- A-11 `requester_can_cancel = false` → the requester needs `approvals.request.cancel_any`. `reference_prefix` is
  stored only (request numbers → backlog). Templates: no payroll-officer role yet → `hr_officer` stands in.
- A-12 New endpoints: DELETE type, GET available, GET/PUT/DELETE form, PUT audience, POST audience/preview, PUT
  after-approval, POST publish/check, POST publish, POST requests/dry-run (contract commit 99b6f229 first).

- A-13 (orch fold-in, 2026-12-13) PR #383 also carries the web half (branch `task/T-0147w-request-designer-web`,
  1bfde339 merged) and closes web gaps G1 (GET one type), G3 (`StepSpec.if_no_actor` ESCALATE / SKIP — last step never
  skipped), G6 (`ResubmitInput.answers`, own form version; migration 0034 now grants UPDATE (answers)), G8
  (`RequestType.publishable` + list badge); G7 / G9 formats defined in the T-0147w card. Open: G2, G4, G5, G10, G11.
- A-14 CI fixes: rustfmt; restore-drill seed row for `approval_form_versions` (infra seed, one statement).

## Evidence (filled by owner before moving to review/)
- Local (1 GB free, no Docker): `cargo test -p approvals --features openapi --lib` → 22 passed (form, audience,
  templates, condition check); `cargo check -p approvals --tests` and `cargo check -p api --tests` → clean, 0 warnings;
  contract lint + client generation (`contracts/tools generate`) → OK.
- CI only (real PostgreSQL): `crates/approvals/tests/designer_db.rs` — §10.1+§10.3
  `expense_template_routes_by_amount_and_old_requests_keep_their_version`; §10.2
  `a_draft_type_is_invisible_and_cannot_be_submitted`; §10.4 `audience_is_enforced_on_submit_on_behalf_and_in_the_picker`;
  §10.5 `a_submit_limit_refuses_with_the_next_allowed_date`; §10.6+§10.8 (+ no leak into audit / outbox / jobs /
  notifications / history) `answers_are_validated_shown_only_to_the_right_people_and_never_leak`; §10.7
  `removing_a_field_used_in_a_condition_is_blocked`; §10.9 `a_builtin_type_gets_an_extra_field_and_module_submits_are_unchanged`;
  timeouts `a_timeout_never_approves_a_custom_request_unless_the_step_says_so`; self-approval
  `nobody_approves_his_own_custom_request`; publish / delete `publish_guards_and_draft_deletion`. Isolation of
  `approval_form_versions`: db `TENANT_TABLES` row + `tests/isolation` TenantTable + 3 FK probes. Permission matrix:
  one row per new operation (11). Contract drift: CI `contract` job.
- §10.10 (390 px, keyboard, Hijri pickers) = part B (claude-web).
- Branch merged with origin/main (0033 from #377 already on main → gapless migrations).

## Log
- 2026-12-12 claude-ux: card created with spec 10 (screens, controls, copy, API gaps, decisions D1–D8 for orch).
- 2026-12-13 claude-backend: part A built (decisions A-1…A-12), card to review.
- 2026-12-13 claude-security: single independent review of PR #383 (fast lane, one round): APPROVE, no blocker;
  ci-gate green on 679dc2e9. Hardening s383-1..9 in T-0116. Merged locally to main (noreply, --no-ff). Done.
