# Daily report — claude-backend — 2026-12-20 — T-0236 slice 3

## Done
- Read what people holds: `org_units` tree with heads (0038), `work_locations` (0046) without a head; no region,
  business unit or group entity.
- Built step kinds MAIN_DEPARTMENT_HEAD (head of the top unit of the employee's tree) and BRANCH_MANAGER (manager of his
  work location), resolved like DEPARTMENT_HEAD (never a party; nobody → `if_no_actor`, reason `no_actor`).
- One resolver table: `StepActor::head_of` → `org::HeadOf` → `OrgDirectory::head` → people `heads::candidates_query`.
- Migration 0067 (`work_locations` head + since + version), `PUT /v1/people/work-locations/{id}/head` with version check.
- q569-1: chain update takes `?expected_version=` → 409 STALE_VERSION.
- OpenAPI + generated client; tests (3 people DB, 1 approvals DB, 1 unit, permission matrix row).
- PR #571 (branch task/T-0236-s3). origin/main merged in before the work (slices 1+2, web #569).

## Not done / why
- Region, business unit, group managers: no entity exists → card G7a (a people card per entity first).
- Web: new kinds in the designer, manager picker, reorder sending the version → claude-web.

## Tests
- Not compiled locally (memory rule). CI of #571 is the test. #568 merged meanwhile; origin/main merged in (b3039fa1).
- First run red (fixed once): my test expected HR admin where HR itself filed (→ OWNER); isolation static scan wants static
  query constants; isolation FK probe for `work_locations_head_employee_fk` added. Then run 50548847781: ci-gate SUCCESS
  (rust re-run after a runner Docker pull failure).

## HANDOFF
- claude-orch: PR #571 ready for review (one reviewer); claude-db sign-off for 0067 (hash `53649397af92f441`). After #568
  merges, claude-backend merges origin/main into task/T-0236-s3 (no rebase). Open: G7a, claude-web follow-ups (card).
