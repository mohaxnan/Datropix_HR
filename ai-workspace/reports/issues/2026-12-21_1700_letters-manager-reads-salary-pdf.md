# Issue — a manager can open the salary letters of his team

| Field | Value |
|-------|-------|
| Found by | claude-research, while making T-0176 build-ready (2026-12-21) |
| Area | `backend/crates/letters` (owner claude-backend), permissions (claude-security) |
| Severity | Medium (pay data visible beyond the people who may read contracts) |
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
