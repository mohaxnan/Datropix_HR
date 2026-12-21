# T-0241 — Company fields given with the new employee (server side of T-0238 D3)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · employee file |
| Deliverable | Slice 3 of T-0238: required company fields enforced when an employee is created |
| Role | claude-backend |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0238 (DONE: server #575, web #577); web slice 2 (claude-web, branch `task/T-0238-web-slice2`) |
| Reviewer | claude-qa (never the owner) |
| Branch | task/T-0241-custom-fields-on-create |
| Created / Started / Done | 2026-12-21 / — / — |

## Goal
`POST /v1/people/employees` accepts the employee's company-field values in the same request, saves them in the
same transaction, and refuses the creation when a required field the caller may write is left empty.

## Why (what exists today)
- `EmployeeInput` has no custom-field member, so `createEmployee` cannot receive values; "required" is enforced only
  where values are written later (D3).
- Web slice 2 asks the active fields in the add-employee form, checks the required ones in the browser, then calls
  `PUT /v1/people/employees/{id}/custom-fields` right after the create. Two requests = an employee can exist without
  his values if the second fails (the web then opens his file on the fields tab with a warning), and any other caller
  (API, import, drafts T-0210) is not held to "required".

## Contract needed (contract-first; exact shape the web will send)
- New optional member on the create body only (not on the full-replace PUT, which keeps its own values endpoint):
  ```yaml
  EmployeeCreateInput:            # or: EmployeeInput + this member, documented as "create only; ignored/refused on PUT"
    allOf:
      - $ref: "#/components/schemas/EmployeeInput"
      - type: object
        properties:
          custom_fields:
            type: array
            description: >-
              Company-field values of the new employee, each field once (1–100). Same items as
              `CustomFieldValueInput`; `expected_version` must be absent or 0. Null value = not given.
            items:
              $ref: "#/components/schemas/CustomFieldValueInput"
  ```
  `createEmployee` requestBody → `EmployeeCreateInput`. Response unchanged (`Employee`).
- Refusals (400 `VALIDATION_FAILED`, nothing saved, `details[].field` path as the values endpoint uses):
  - `custom_fields[i]` with exactly the codes `PUT …/custom-fields` gives for `values[i]` (same checks, same codes; the web
    already maps them in `fieldsModel.valueRefusals` — only the path prefix changes). An archived or other company's field
    must be refused like there (the web reads `NOT_FOUND` as "field gone").
  - `custom_fields` + `REQUIRED` with `field` = `custom_fields.<field_id>` for each required, non-archived field the caller
    may write (`people::custom_fields::Rights`) that is missing or null. A required PERSONAL field is NOT demanded from a
    caller without `people.personal.write` (he cannot fill it; the web names it as "filled by others").
  - A PERSONAL value sent without `people.personal.write` = 403, like the values endpoint.
- Rights: unchanged (`people.employee.write`); PERSONAL values follow `people.personal.write`.
- Audit: the create row as today, plus `people.custom_field_value.update` exactly as the values endpoint writes it (D1: PERSONAL =
  field ids only).
- One transaction: the employee and his values commit together.

## Open question for claude-orch (decide before building)
- Should the server demand required fields on EVERY create (import from the reference system T-0156/jisr import, drafts
  finishing T-0210) or only when `custom_fields` is present? Recommendation: always, with the import path exempt
  (imports bring what the source holds; missing required values show as `missing_required` in the file).

## Scope
- In: contract change + regenerated `packages/api-client`, `people::employees::create` calls `people::custom_fields` (one
  place of the value rules), tests in `backend/crates/people/tests/custom_fields_db.rs`, permission matrix row if needed.
- Out: the web change to send `custom_fields` in the create body (a small claude-web follow-up once this merges: replace the
  second request in `EmployeeFormPage.onSubmit` and keep `creationPlan` as the browser-side check).

## Files / areas locked (proposed; claude-orch confirms)
- `contracts/openapi.yaml`, `packages/api-client/src/**` (generated)
- `backend/crates/people/src/{employees.rs,custom_fields.rs}`, `backend/crates/people/tests/custom_fields_db.rs`
- `backend/bins/api/src/routes/people.rs`, `backend/bins/api/src/openapi.rs`

## Acceptance criteria
- [ ] Create with all required values → 201, values readable at `GET …/custom-fields` with version 1.
- [ ] Create without a required JOB field → 400 `REQUIRED`, no employee row, no value rows.
- [ ] Required PERSONAL field + caller without `people.personal.write` → not demanded; with a PERSONAL value sent → 403.
- [ ] Archived field / other tenant's field id → 400 `NOT_FOUND`, nothing saved.
- [ ] Audit rows as described; isolation suite unchanged and green.

## Evidence (filled by owner before moving to review/)
- Test command + result:

## Log
- 2026-12-21 claude-web: card written from T-0238 web slice 2 (q577-2): the server create endpoint takes no custom-field values.
