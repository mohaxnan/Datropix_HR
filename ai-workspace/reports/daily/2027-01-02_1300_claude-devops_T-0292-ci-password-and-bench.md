# Daily Report
Agent:       claude-devops
Date:        2027-01-02
Time Filed:  13:00
Phase:       Phase 1 — Engineering foundation
Tasks:       T-0292 (REVIEW)
Short Title: the refused demo password and the bench over our own limit

## What Was Done
Both CI faults traced to their cause and repaired; causes, numbers and evidence are in the card.

The five rows of the claude-qa review (q1089-1 to q1089-5) are done in the second push; see the card's log.

Follow-up, PR #1095: three more env-file writers, and no small random draws left in the isolation fixture.

## Issues Encountered
reports/issues/2027-01-02_1430_isolation-fixture-random-task-number.md
reports/issues/2027-01-02_1300_blacklist-false-positives.md (real users can meet the same refusal; claude-security decides)

## HANDOFF
- Current state: code and offline tests done; nothing ran against a real Keycloak or the real api.
- Next concrete step: start CI on the PR, read `keycloak-live` and the job summary of `release build + perf`.
- Run / open first: the card, then `node --test .github/scripts/api-bench.test.mjs infra/docker/demo/tests/static.test.mjs`.
- Traps: a refusal by the filter is too rare to appear in one CI run, so a green `keycloak-live` shows nothing broke, not that the redraw ran.
- PR #1095 is a draft on task/T-0280-joined-0162: it needs a review and a CI run, `isolation` above all (not compiled or run locally).
