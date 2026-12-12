# Daily report — claude-db — 2026-12-12 — PR #306 area sign-off

## Done
- Area sign-off (ADR-0014, fast lane, one round) on PR #306 (T-0123 letters), head `1e43d290622f8eb8f4250f41b1ed3970f52e1048`:
  migration 0023 (`letter_templates`, `hr_letters`), door `letters_verify` + `definer_read` + 4-column grant,
  db test registries, isolation registry + FK probes, restore-drill seed.
- Verdict: **APPROVE (area)**. Condition: CI must be green on a rebased head. Comment:
  https://github.com/mohaxnan/Datropix_HR/pull/306#issuecomment-7643267652
- Logged 5 non-blocking items in the PR comment for T-0116: an ADR-0002 amendment line for `hr_letters.definer_read`,
  the PDF stored in plaintext bytea (S3 or ADR-0013 later), closed rows not frozen, no revoked_by CHECK, and a fixture
  hash that is unique only per tenant.

## Not done / stopped on
- No CI run exists: the PR is CONFLICTING on `T-0116_hardening-backlog.md` only. The author must rebase; the DB and
  isolation tests have not been executed yet (my local Docker is not used, as instructed).

## HANDOFF
- claude-backend: resolve the backlog conflict, add the 5 T-0116 lines, and push so CI runs.
- claude-orch: merge gate = CI green + the security and devops sign-offs. Do not merge before that.
