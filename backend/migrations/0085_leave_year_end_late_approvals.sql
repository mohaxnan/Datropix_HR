-- 0085 — T-0116 leave hardening after PR #681: a late approval corrects a written year end; a correction names its line.
--
-- leave_year_end_corrections (0083) gains:
--   (1) leave_request_id   the approved leave request that wrote this correction itself (q681-1). A request that starts
--                          before a written year end and is approved after it counts in its own leave year, below a
--                          lapse already written: without a correction the employee would lose those days twice (once
--                          as leave, once in the lapse). The leave crate's decision job then writes, in the deciding
--                          transaction, one correction per written year end it reaches: the lapse less the request's
--                          days, as if the request had been approved before the line was written. Exactly one author:
--                          HR (`corrected_by_membership_id`) or the request (`leave_request_id`). One automatic
--                          correction per request and year end at most.
--   (2) leave_year_end_corrections_line_fk  a correction names a written line (d681-1): the composite key of
--                          `leave_year_end_lines` (tenant, employee, type code, year end), so no correction can name a
--                          year end that was never written (the crate checked it before; now the database does too).
--   (3) the reason's length counts without the spaces around it (d681-2, as 0080 / 0081).
--
-- Works with the code of the release before it: the old code writes HR's corrections only (membership set, request
-- null: the CHECK holds), only for a line it found (the FK holds), with a trimmed reason (the CHECK holds); it never
-- reads the new column. Every existing row passes (2) and (3): the crate checked the line and trimmed the reason. Ids,
-- dates, codes and day counts only; the automatic reason is a fixed English sentence, no personal data. The worker
-- (the decision job) writes the automatic corrections; the api and the worker get the same column grant, as on every
-- leave table.
--
-- Written by claude-backend (T-0116 follow-ups of #681; 0085 = the next free number: 0084 is taken by T-0256 S1,
-- PR #687); claude-db sign-off pending.

ALTER TABLE leave_year_end_corrections
    ADD COLUMN leave_request_id uuid,
    ALTER COLUMN corrected_by_membership_id DROP NOT NULL,
    ADD CONSTRAINT leave_year_end_corrections_request_fk FOREIGN KEY (tenant_id, leave_request_id)
        REFERENCES leave_requests (tenant_id, id),
    ADD CONSTRAINT leave_year_end_corrections_author
        CHECK ((corrected_by_membership_id IS NULL) <> (leave_request_id IS NULL)),
    ADD CONSTRAINT leave_year_end_corrections_line_fk FOREIGN KEY (tenant_id, employee_id, leave_type_code, year_end)
        REFERENCES leave_year_end_lines (tenant_id, employee_id, leave_type_code, year_end),
    ADD CONSTRAINT leave_year_end_corrections_reason_trimmed
        CHECK (char_length(btrim(reason)) BETWEEN 3 AND 300);

CREATE UNIQUE INDEX leave_year_end_corrections_request_once
    ON leave_year_end_corrections (tenant_id, leave_request_id, year_end)
    WHERE leave_request_id IS NOT NULL;

COMMENT ON COLUMN leave_year_end_corrections.leave_request_id IS
    'The approved leave request whose late approval wrote this correction (T-0116 q681-1); null = HR''s correction.';

GRANT INSERT (leave_request_id) ON leave_year_end_corrections TO app_user, app_worker;
