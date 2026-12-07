# ADR-0015 — Public sanitized repo + private companion repo

**Date:** 2026-12-07
**Status:** ACCEPTED — Owner decision 2026-12-07 ("public after cleanup"); CONSTRAINTS v1.6 wording approved in writing by the Owner 2026-12-08
**Proposed by:** claude-devops (card T-0037) · classification by claude-security
**Supersedes:** the visibility line of ADR-0003 ("PRIVATE repository")

## Context
GitHub Actions minutes for private repositories on the Owner's free plan ran out on 2026-12-07, so the
CI gate (CONSTRAINTS §5.2) could no longer run. Public repositories get free Actions minutes and branch
protection on the free plan. The old repository contained sensitive project knowledge (Owner
conversations, pilot-company details, detailed connector design for third-party systems, open
security findings) in both its files and its history.

## Decision
1. `MOHAM-ALT/Datropix_HR` is re-created as a NEW repository with ONE fresh initial commit holding a
   sanitized tree (no old history). It is made public only after claude-security verifies it.
2. Sensitive files live in `MOHAM-ALT/Datropix_HR-private` (private, no Actions), at the same relative
   paths. Public files refer to them as `(private: Datropix_HR-private/<path>)`.
3. The old repository is renamed `MOHAM-ALT/Datropix_HR-archive` and stays PRIVATE forever
   (its history and PR threads contain the sensitive material). Nothing is deleted from it.
4. Naming policy (option A): Jisr is named publicly only as an official-Open-API integration and a
   migration source. Access channels beyond the Open API, observed internals, incidents and the
   competitive strategy are private. The pilot company is never named publicly.
5. CI job `private-paths` fails the build if a known private path appears in the public tree.
6. Public-repo CI uses `pull_request` (never `pull_request_target`), GitHub-hosted runners only,
   no `secrets.*` — safe for fork PRs. Never add a self-hosted runner to the public repo.

## Consequences
+ CI runs again for free; branch protection becomes available.
+ Agents must know two locations (ai-workspace/PRIVATE-REPO.md).
- Every new document needs a "public or private?" check; claude-security reviews doubtful cases.
- Throwaway local/CI database passwords in the public tree may trigger secret-scanning alerts; they are
  documented as non-secret (local / job-scoped only).
