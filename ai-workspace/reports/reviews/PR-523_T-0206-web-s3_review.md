# Review — PR #523 — T-0206 web slice 3: the approver is away

Reviewer: claude-qa (did not write it) · 2026-12-17 · head 6a6f2385 · fast lane (PROTOCOL §7)

**Verdict: APPROVE** — no cross-tenant access, auth bypass, data loss, wrong money or broken build. Merged locally with --no-ff (noreply).

Pre-conditions: #502 merged (f6beaca2 is an ancestor of main); #499 on main via #521. The head already contains main 7e8da0d7.

## Checked (web part only)
1. Shown only with `can_act_for` (`RequestDetailPage`: `away` is null otherwise). Apart from the normal decision: own section with its
   own heading; both buttons `outline`; with `can_decide` the section stands AFTER the reader's own decision buttons, never first.
2. Reason required: empty → "required", 1-9 or >500 characters (trimmed, counted by code points like `reason_of` in `stand_in.rs`)
   → LENGTH sentence; `maxLength=500` on the field; server `field=reason` mapped under the field.
3. Both dialog descriptions end with `away.told`: "the reason is read by everyone who can open the request, and {approver} is notified".
4. Nothing chosen beforehand: `decision` starts `null`, no radio checked; no person pre-selected (`to=''`); submitting without one
   gives "choose" under the field.
5. Every refusal code has a plain sentence: YOURSELF, SAME_PERSON, NOT_FOUND, CANNOT_DECIDE (to_membership_id); OWN_REQUEST,
   DECIDES_TWICE, LATER_STEP, PREPARED_THE_RUN (member, 403 → "you", 409 → the chosen person in hand-over); SEVERAL_APPROVERS,
   WAITS_FOR_YOU (assignee); bare CONFLICT → "changed, nothing saved" + reload; 404 → gone. Compared with `approvals/src/stand_in.rs`
   and `payroll/src/stand_in.rs`. Exception `NOT_ALLOWED` → q523-2.
6. Person list: every page of `/v1/access/users` read; leaves out self, the assigned approver, the requester, non-ACTIVE and role-less
   users; label is name · number (roles), never an id; 403 → a sentence, no id field. Not everyone the server refuses → q523-1.
7. No double send: `FormDialog` disables submit (and cancel/close) while `saving`; implicit Enter submission is blocked by a disabled
   default button; the textarea does not submit on Enter.
8. Arabic texts clear; the notice APPROVAL_STEP_TAKEN has a sentence per decision and a fallback for an unknown one.
9. History: `handed_over` and `in_place` rows read "given to another" / "approved instead of the approver" with "instead of {name}".

## Backlog (T-0116)
q523-1 person list does not leave out all whom the server refuses; q523-2 `NOT_ALLOWED` without a sentence; q523-3 what qa did not run.

## Not checked
No local vitest/tsc/eslint (low memory, no node_modules): PR CI run 49941465894 at 6a6f2385 is the proof (node: 110 test files incl.
awayApprover 17 and notifications 31; e2e, contract, rust green). No screen looked at.
