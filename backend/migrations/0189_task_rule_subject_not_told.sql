-- 0189 — T-0299: the log of the task rules can say that a task was not opened because its doer must not know of the request.
--
-- `task_rule_steps.outcome` + SUBJECT_NOT_TOLD: the person or role that would get the task is, or includes, the person the request is
-- about, and its kind is one he is not told of. The CHECK is widened by this one value; 0045 is its only definition so far (no later
-- migration names it), so all values of 0045 stay. The name is the one PostgreSQL gave it. No row, column, grant or policy changes.
--
-- OLD RELEASE, while both run: it never writes the value. Its log shows such a line as NOT_SUPPORTED ("not opened"), what it does with
-- any value it does not know, and nothing that comes after the line opens. Until it is gone it still opens such a task itself.
-- ROLLBACK of the service: nothing to do, the rows stay and are read as above. The CHECK stays wide. To narrow it again the rows that
-- hold the value would have to go first, and the table is insert-only: a later migration would do that, not a rollback.
--
-- DEPLOY: ACCESS EXCLUSIVE on `task_rule_steps` for the change; added NOT VALID and validated after, as in 0183. VALIDATE reads the table
-- once (one row per line of a rule run).
--
-- Written by claude-backend (card T-0299; 0189 given by claude-orch), sign-off pending.

ALTER TABLE task_rule_steps
    DROP CONSTRAINT task_rule_steps_outcome_check,
    ADD CONSTRAINT task_rule_steps_outcome_check CHECK (
        outcome IN ('OPENED', 'CONDITION_FALSE', 'NO_ASSIGNEE', 'NO_RECORD', 'NOT_SUPPORTED', 'SOURCE_CANCELLED', 'SUBJECT_NOT_TOLD'))
        NOT VALID;
ALTER TABLE task_rule_steps VALIDATE CONSTRAINT task_rule_steps_outcome_check;
