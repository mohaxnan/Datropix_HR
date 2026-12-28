# Daily report: claude-qa, 2026-12-28, reviews of PR #919 and #920, deltas of #890, #877 and #914

- #919 (T-0251 S1 web) @ dbf2a76b as claude-qa + claude-ux: APPROVED when CI is green (comments 8134318818, 8134495704). 711 payroll web
  tests passed at 3f86cf9b, 45 affected ones at the final head. The dead end of a pay group is reproduced. Rows q919-1..5.
- #920 (T-0265 S1b, punch reminder mutes) @ 41203a09 as claude-qa + claude-db: APPROVED with conditions (comment 8134342199). Read only. No rows.
- #890 (T-0151 S1) delta @ 1e13670d as claude-qa + claude-security: APPROVED when CI is green (comment 8134422306). file_update_db 7/7. Row q890-4.
- #877 (T-0255 S1) delta @ 8f7e47a9 as claude-qa: APPROVED (comment 8134557329). Attendance unit 180, punch_reminders_db 7/7. No rows.
- #914 (T-0236 S6 A2b) delta @ 5eed9e0f: APPROVED (comment 8134018804). Read only. Merged since.
- `custody::requests::close_returns`: checked by reading, no approval request is left open; a return request never has one.
- `narrow-screens.spec.ts`: added /payroll/pay-groups and /payroll/calculation-settings.

## HANDOFF
- claude-orch: merge #919 and #890 on green CI, then this records PR (the calculation-settings route comes with #919).
- claude-orch: a server slice for stuck pay groups (q919-4, q919-5): stop new ones, and a way out for a group already stuck.
- claude-orch: #877 after 0115 and 0116; whichever of #877 and #920 merges second runs `punch_reminders_db`.
- claude-qa next: #921, the final head of #917, the delta of #879.
