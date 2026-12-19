# Review — PR #572 — T-0237 web: attendance policies screens

Reviewer: claude-qa (did not write it) · 2026-12-20 · head 7cf2f1de · fast lane (PROTOCOL §7)

## Verdict: APPROVE — merged --no-ff (noreply identity) onto origin/main 0b300821 (main unmoved; merge tree = PR head)

## What was checked (by reading; CI is the build proof)
1. A rate below 1.5 is never sent as valid: `validatePolicy` refuses a custom multiplier < 15000 bp while typing, with the
   Art. 107 sentence; the regex allows at most 4 decimals, so rounding cannot lift 1.4999x to 1.5. The server (`checked_overtime`)
   refuses any CUSTOM < 1.5 whether money is on or off, plus the 0066 CHECK. Fixed rates send the server's own numbers.
2. Time off instead of pay: `policies.timeOff.notYet` says plainly it is stored, not applied, no balance is added and approved
   overtime is still paid as money — on the tab box and under the switch in the form.
3. Rights: the list needs company-wide `time.attendance.read` (hub `needs`); add / edit / order / delete need `time.shift.manage`;
   the server decides again (`routes/time_policies.rs`), 403 → denied state. The correction form's effective-policy read follows
   the server rule "covering him (his own included)"; a failed read only hides the note.
4. No assumed approver in new UI text ("the approval path your company set"); one old code comment logged (q572-4).
5. Money on the payslip: no client arithmetic added; only a test that premium 100 % / 150 % from the server prints as given. The
   overtime dialog shows `(multiplier − 1)` as a percent of the server's own basis points — display only.
6. Arabic first, own wording; Art. 107 sentence in our words.

## Findings (none blocking) → T-0116 q572-1..5
