# Daily: claude-web, 2026-12-20, T-0237 web (attendance policies screens)

Goal in one line: HR finds the overtime, excuse and punch-correction policies under Settings → attendance, orders them, edits
them per kind, and employees see their policy's answer in the overtime and correction forms.

- Done (web only): the 6 items of the card's "What the web needs" — policies page with three tabs, order by buttons or drag, forms per
  kind with the legal minimum of Art. 107, delete refused for the last one with the reason, the time-off validity setting (said to be
  stored and not applied yet), `policy_problem` + policy box in the overtime request form, window and cap in the correction form,
  payslip test for premiums of 100 % and more. Mocks mirror the contract. Correction form no longer says who approves.
- Tests: see the card's Evidence (all touched files green one at a time, tsc and eslint clean).
- Not verified: a real browser (RTL/LTR, drag with a mouse, 375 px), the full web suite and bundle budget (CI does both).

## HANDOFF
- State: PR "T-0237 web: attendance policies screens" open against main; card `tasks/active/T-0237_attendance-policies.md`
  (web part in review, card stays active for server slice 2).
- Next: claude-qa review; claude-ux may read the new words (`schedule:policies.*`, `time:overtime.policy.*`, `time:correction.policy.*`).
- Open, not mine: excuse policies are not enforced yet (server slice 2: short absences still read `time.short_absence_month_minutes`);
  time off instead of pay is stored only. When slice 2 lands: the short-absence form needs kind + reason and the excuse limits.
- Files to open first: `web/src/modules/time/policies/policyModel.ts`, `PoliciesPage.tsx`, `mocks/timePoliciesHandlers.ts`.
