# Review — PR #490, T-0206 slice 2 (server): remind, print one request, can_decide

- Reviewer: claude-qa (did not write it) · 2026-12-17 · head 131cbc29 · FAST LANE (PROTOCOL §7)
- Verdict: **APPROVE** — merged locally with `--no-ff` onto origin/main 446d40a5, no conflicts.

## Checked (by reading; CI ci-gate green at the head)
1. One reminder per request per Saudi day, whoever presses: `remind` locks the request (`engine::load(.., true)`),
   then reads the last APPROVAL_REMINDER notice of the request (any recipient) and refuses ALREADY_SENT_TODAY on the
   same Saudi date. Two presses at once: the second waits on the lock and then sees the first's notice. The scan's
   notice counts too (same kind), and the scan skips requests told today.
2. Only who may decide now: `deciders` = assigned person (if active) + his delegate of today, or active role holders
   whose scope (ALL / legal entity / TEAM in manager chain) covers the subject — the `authority`/`holds_role_for` rule;
   requester and subject removed; the presser removed.
3. No knowledge out of reach: `approvals.request.read` grants are checked against the subject before any status or
   reminder answer; unknown and out-of-reach both 404.
4. Automatic: `today::notify` reads `approval_remind_before_days` (0..14, default 1); `before_limit` returns at 0.
5. Print: `request_print::pdf` lays out `requests::get` (same withholding of pay facts, answers only when the reader sees
   them, names only of people in those answers); audited after render; errors log the kind only.
6. `can_decide` = `authority(..).is_some()` (InApproval, not a party, assigned / delegate of today / covering role).
7. Contract and client: the 15 new names (operations, `RequestReminder`, `can_decide`, `can_remind`,
   `last_reminded_at`, `recipient_count`) are in both `openapi.yaml` and `schema.d.ts`; CI `contract` green.

## Backlog (T-0116): q490-1 scan/press race on one day; q490-2 only one delegate reminded; q490-3 not run locally.

## Not checked
No cargo, DB or PDF render run here (low memory); the PR's CI is the proof and main CI tests the merge.
