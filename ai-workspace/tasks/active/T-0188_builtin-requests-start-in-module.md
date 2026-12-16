# T-0188 — Built-in requests start from their module

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | approvals engine follow-up of T-0186 (also closes backlog b118-1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | IN_PROGRESS |
| Priority | P1 |
| Depends on | T-0186 (PR #420, merged) |
| Reviewer | claude-security |
| Branch | task/T-0188-builtin-create |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
`POST /v1/approvals/requests` takes company-defined types only. A built-in request starts from its module.

## Scope
- In: `approvals::requests::submit`, tests, contract text, a read-only operator query.
- Out (do NOT do here): web, migrations, other endpoints.

## Files / areas locked
- backend/crates/approvals/{README.md, src/requests.rs, tests/**} · backend/crates/people/tests/department_head_db.rs
- backend/bins/api/{README.md, ops/**, src/routes/approvals.rs (one description), tests/permission_matrix.rs}
- contracts/openapi.yaml (one description) · packages/api-client/src/** (generated)

## Who used the endpoint with a built-in type
- Web: one caller, the generic form `/requests/new/<code>` (`RequestFormPage.tsx`). The picker sends leave, attendance, letters and
  loans to their own screens, so no screen needs it. But `MODULE_SCREENS` in `NewRequestPage.tsx` has no entry for `payroll`,
  `eos` and `discipline`: the picker offers those types with a link to an empty generic form.
- Mocks: the mock `POST` takes any type; the leave mock calls `submitMockRequest` directly, as a module does.
- e2e, demo seeds, scripts: none (the demo type "Business trip" is company-defined; `api-bench.mjs` only lists and decides).
- Backend: no module (all use `submit_in`), only tests.

## Decision
- Refused in `submit` with 400 `request_type_code` STARTS_IN_MODULE, by the T-0186 rule (`facts_come_from_record`): a type with an
  owning module, or a code in the engine's lists of built-in types. After the permission and the type lookup, before anything is written.
- `submit_in` is unchanged for modules. `submit_in_with_answers` is the same for a module that passes on the answers to extra form
  fields. No module does yet (backlog b147-1), so an extra field HR adds to a built-in type has no screen that fills it in.
- The read-only check is one SQL file an operator runs by hand, `backend/bins/api/ops/builtin_request_facts.sql` (how: in its header).
  It prints ids, codes and fact names, never a value.

## Acceptance criteria
- [ ] every built-in type and every other module-owned type is refused, for oneself and on behalf, and nothing is written
- [ ] the modules' own submits and company-defined types work as before
- [ ] the check lists nothing for requests their modules wrote, and each of the eight types when a fact differs

## For the web
- `NewRequestPage.tsx`: do not offer a type with a `module` that has no screen in `MODULE_SCREENS` (payroll, eos, discipline), or
  give it its screen; never open `/requests/new/<code>` for a type with a `module`.
- `RequestFormPage.tsx`: a text for `request_type_code` STARTS_IN_MODULE. Mock: refuse types with a `module` in the `POST` handler.

## Log
- 2026-12-16 claude-backend: card created, built.
