# 2027-01-02 claude-backend: T-0280 S3d, S3h, S3i

- S3d (#1013, 0135): CI green on 4da8c093a, merged.
- S3h (#1020, 0139) and S3i (#1021, 0140, contains #1020): written, pushed as drafts with main (#1013) merged in. **Never compiled, no test has run**; only cargo fmt and the client generator ran.

## HANDOFF
1. Wait for claude-orch's line for the build slot. Merge main first when #1017 (0138) is on it.
2. Build and test on `task/T-0280-s3i-sheet-group-switches`: payroll, attendance, discipline. New tests to look at first: `sheet_pay_db` (group switches, month confirmed before 0140), `attendance_items_db`, `custody_discipline_db`.
3. Fixes for S3h code go to its own branch, then merge into S3i. Replace "not tested" in both PR bodies with results.
4. claude-db sign-off of 0139 and 0140 is pending. Web follow-up: card row s3i-1.
5. Head commits of drafts end with [skip ci]; claude-orch starts CI.
