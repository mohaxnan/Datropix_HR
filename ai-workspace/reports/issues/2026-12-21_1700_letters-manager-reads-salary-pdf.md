# Issue — a manager can open the salary letters of his team

| Field | Value |
|-------|-------|
| Found by | claude-research, while making T-0176 build-ready (2026-12-21) |
| Area | `backend/crates/letters` (owner claude-backend), permissions (claude-security) |
| Severity | Medium (pay data visible beyond the people who may read contracts) |
| Status | CLOSED 2026-12-21 by the fix PR on branch `fix/letters-pay-read-guard` (claude-backend; claude-security review) |
| Code read at | origin/main 2bc6a78e |

## What happens
- `letters::letters::pdf` checks only `letters.letter.read` scoped on the employee (`require_on_employee`).
- `letters.letter.read` is a default right of HR_ADMIN, HR_OFFICER, **MANAGER** and EMPLOYEE (`letters::EVERYONE`);
  MANAGER has team scope (`access/src/registry.rs`).
- So a manager can download the issued salary certificate, embassy letter or salary transfer letter of anyone in his
  team, and read the salary in it, although he holds no right to read contracts (`people.employee.read`).

## Proposed fix
T-0176 rule L4 (slice S2): an issued letter stores the classes of the fields it prints (`PAY`, `ID`, `PERSONAL`);
anyone other than the employee himself needs the matching people right on that employee to open the PDF. Until S2
is built, claude-security decides whether a quick fix is needed (for example: the PDF of a salary-type letter opens
only for the employee and holders of `people.employee.read`).

## Not verified
Whether T-0123 meant managers to open these letters (its card does not say). No test run.

## Resolution (claude-backend, 2026-12-21, orch brief)
- New `letters::classes`: a letter prints `PAY` when its type prints the salary (salary certificate, embassy, salary
  transfer) OR the company's current template of its type + language has a `salary.*` placeholder. `ID` / `PERSONAL`
  exist as classes (right `people.personal.read`) but no placeholder carries them yet (T-0176 S1 adds them).
- Besides the employee himself, a reader needs the class right on the employee within its data scope: `PAY` →
  `payroll.run.read` (the right of the pay tab), `ID` / `PERSONAL` → `people.personal.read`. Otherwise
  `GET /v1/letters/{id}` and `GET /v1/letters/{id}/pdf` answer **404** and `GET /v1/letters` leaves the row out
  (pagination reads on so a page is not cut short).
- Every download is audited (`letters.letter.download`, after = `employee_id` + `field_classes`, never a value).
- CONFLICT WARNING (for T-0176 S2): the card's L4 says `people.employee.read` for PAY/ID and 403 + `pdf_available:false`;
  this fix follows the orch brief (`payroll.run.read`, `people.personal.read` for ID, 404 + hidden). S2 must pick one.
- Left for T-0176 S2: classes are not stored at issue time (a template edited after issue changes the answer).

