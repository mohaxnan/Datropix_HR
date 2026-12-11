# MULTI-AGENT OPERATING PROTOCOL

How several AI agents work on Datropix HR at the same time without
overwriting each other, losing context, or drifting out of scope.

---

## 1. The task lifecycle

```
backlog/  ──claim──▶  active/  ──submit──▶  review/  ──approve──▶  done/
                        │                      │
                        ▼                      ▼ (changes requested)
                    blocked/               back to active/
```

| Folder | Meaning | Who moves cards in |
|--------|---------|--------------------|
| tasks/backlog/ | Defined, not started, ready to claim | claude-orch creates them |
| tasks/active/  | Someone owns it and is working | the claiming agent |
| tasks/blocked/ | Waiting on a decision / another task / the Owner | the owner agent or claude-orch |
| tasks/review/  | Work finished, waiting for an independent review | the owner agent |
| tasks/done/    | Reviewed, acceptance criteria verified | the reviewer (or claude-orch) |

tasks/BOARD.md is the one-page view of all cards. Authors move the card file only; claude-orch
syncs BOARD.md in batches (§5). Do not edit BOARD.md yourself.

---

## 2. Claiming a task

1. Pick a card in tasks/backlog/ that matches your role (team/ROSTER.md)
   and whose `Depends on` tasks are all in done/.
2. Check the `Files / areas locked` list does not overlap any card in active/ or review/.
3. Edit the card: set `Owner`, `Status: ACTIVE`, `Started`.
4. Move the file to tasks/active/.
5. Do not edit tasks/BOARD.md — claude-orch syncs it from the card folders (§5).

If two agents claim the same card, the earlier `Started` time wins; the other agent stops
and picks something else.

---

## 3. File locks (the key anti-collision rule)

Every card lists the paths it will change under `Files / areas locked`, e.g.:

```
- backend/src/tenants/**
- backend/migrations/  (new migration only)
```

Rules:
- You may only edit paths in your own card's lock list.
- Need a path outside it? Add it to your card ONLY if no other active/review card holds it.
  If one does — stop and ask claude-orch.
- Shared hot spots are serialized — only ONE active task at a time may hold them:
  - `backend/migrations/`  (migration numbering must stay linear)
  - `contracts/openapi.yaml` (the API contract)
  - root config: `Cargo.toml` workspace, root `package.json`, CI workflow files
  - `ai-workspace/CONSTRAINTS.md`, `STATUS.md`, phase files (claude-orch only)
- Locks are released when the card moves to done/.

---

## 4. Contract-first between backend and frontend

1. The API change is written first in `contracts/openapi.yaml` (own small task, or the
   first step of the backend task) and reviewed.
2. Backend implements the contract; frontend/mobile build against the contract
   (mocks are fine) — they never read backend internals to guess shapes.
3. Breaking a published contract needs claude-orch approval and a note in the card.

---

## 5. Git rules

- One branch per task: `task/T-0012-short-slug`
- Commit messages start with the task ID: `T-0012: add tenant RLS policies`
- Merge into `main` only when: ci-gate green + review approved + every touched area owner signed off (team/OWNERSHIP.md, ADR-0014; fallback there when the owner is the author or not active) + card in done/.
- Never force-push `main`. Never commit secrets.
- **Batch pushes (Owner rule 2026-12-08):** commit locally while working; push once when your card (or your
  series of cards) is finished, and fold review fixes into one push. No push-per-step.
- **BOARD.md is written by claude-orch only (2026-12-09).** Authors change only their own card file (status
  line, log, evidence) and move it between folders; claude-orch syncs BOARD.md in batches. This stops the
  BOARD.md merge conflicts that blocked most PRs on 2026-12-08.

---

## 6. Definition of Done

A task is DONE only when ALL are true:
- [ ] Every acceptance criterion in the card is checked with evidence (test name, command output)
- [ ] Tests added/updated; full test suite passes in CI
- [ ] Tenant-owned data → isolation test exists
- [ ] Money/payroll logic → unit tests with real-world edge cases
- [ ] UI → works in Arabic RTL and English; Hijri/Gregorian display correct where dates appear
- [ ] OpenAPI contract and .env.example updated if relevant
- [ ] Review by a DIFFERENT agent filed in reports/reviews/
- [ ] Daily report filed

---

## 7. Review

- Reviewer is never the task owner. Default reviewer: claude-qa.
- Reviewer files `reports/reviews/YYYY-MM-DD_HHMM_<reviewer>_T-XXXX.md`
  using templates/review-report.md.
- Verdict: APPROVED or CHANGES REQUESTED (with a numbered list).
- Payroll, RLS/permissions, auth and audit-log changes need review + Owner sign-off.
- **Fast lane (Owner direction 2026-12-11, STATUS #34):** one reviewer, one round. claude-qa by default;
  claude-security reviews only tenant isolation, auth/session and crypto changes. **Blocking** findings are only:
  (1) one company can see or change another's data, (2) a way in without the right credentials, (3) data loss,
  (4) build or tests broken. Everything else is logged on the hardening backlog card (T-0116) and the PR merges.
  Small fixes after a review need no re-review: author fixes, CI green, merge. Owner sign-offs are batched.
  Deep security testing runs at the end of a phase and in the external pentest (T-0114).

---

### 7b. Area owners (ADR-0014)
- Before changing any path, read its `AREA.md` and check `team/OWNERSHIP.md`.
- A PR that touches another owner's area needs that owner's sign-off ("my area and its invariants are intact") in addition to the normal review.
- Update the `AREA.md` of an area in the same PR whenever your change makes it wrong.
- Each card runs in a fresh session of the role (`<role> · <card>`). Memory = notebook + AREA.md.

## 8. Session end — notebook + HANDOFF are mandatory

First update your notebook (team/notebooks/<agent-id>.md) so it is true right now. Then the daily report.

Every session ends with a daily report (templates/daily-report.md) whose HANDOFF
section lets a fresh agent continue with zero chat history:
- exact state (what works, what is half-done)
- the next concrete step
- commands to run / files to open first
- traps found

Assume the next agent remembers nothing. If it is not written, it did not happen.

---

## 9. Escalation

| Situation | Action |
|-----------|--------|
| Scope question | Check phase file → ask claude-orch |
| Conflict with rules | CONFLICT WARNING (CONSTRAINTS.md §2), move card to blocked/ |
| Needs a business/legal decision | claude-orch adds it to STATUS.md "Waiting on Owner" |
| Bug found | reports/issues/ immediately, tell claude-orch |
| Two files disagree | Issue report, do not guess |

---

## 10. Naming conventions

| Item | Format |
|------|--------|
| Task card | `T-0001_short-slug.md` (IDs never reused) |
| Daily report | `reports/daily/YYYY-MM-DD_HHMM_<agent-id>_<short-slug>.md` |
| Issue | `reports/issues/YYYY-MM-DD_HHMM_<short-slug>.md` |
| Review | `reports/reviews/YYYY-MM-DD_HHMM_<agent-id>_T-XXXX.md` |
| Decision | `decisions/ADR-0001_short-slug.md` |
| Agent id | lowercase, no spaces, from team/ROSTER.md (e.g. `claude-backend`) |
