# T-0087 — G13 text guard: one more wildcard form

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0086 (merged, #155) |
| Reviewer | claude-qa + claude-security |
| File locks | the IaC guardrail script + its tests (G13 only) |
| Created | 2026-12-11 (claude-orch, from claude-security N1 on PR #155, non-blocking) |

## Goal
G13 misses one more wildcard form of the same class closed in T-0086. The IAM Deny and the production alert
still cover it at runtime; this is defence in depth. Detail only in the private repo (claude-security commit c921873).

## Acceptance criteria
- [x] G13 refuses the form named in the private note; a test fails without the fix
- [x] Legitimate wildcard ARNs stay allowed (neutral seed passes)
- [x] CI green on the PR head; claude-security signs off (#160)

## Decisions (defaults taken, no stop to ask)
- All the variants listed in the private note are closed in this one card (same class, same block of G13 h), not
  only the first one.
- Wildcard ARNs are matched as IAM globs with partition / region / account treated as "any" (same rule as the
  env prefix in T-0086). Interpolation-only ARNs without a wildcard stay the declared residual (unchanged).
- The every-resource rule is per statement of an `aws_iam_policy_document` (Allow only). A `"*"` resource in a
  `jsonencode` policy is a declared residual (written in the script comment); the runtime Deny + alert cover it.
- Action matching is case-insensitive (IAM actions are).

## Evidence
- `infra/scripts/check-guardrails.sh` (G13 h block only): `arnhit` also checks every wildcard `"arn:…"` literal
  that does not spell `secret:`; new helpers `globre` / `globcov` / `secread`; the statement tracker also flags an
  Allow that reads secret values on every resource (incl. `not_resources` / `not_actions`). Comment updated.
- `infra/scripts/test-guardrails.sh`: 7 must-fail seeds (q1–q5b) + 1 neutral (non-secret every-resource statement,
  a Deny on every resource, other services' wildcard ARNs). Existing T-0086 neutral (connectors wildcard) kept.
- Fails without the fix: by static reading every q-seed passes the T-0086 script — old `arnhit` only looks at
  strings containing `secret:`, the old statement rule only sets `h` from named references, and the older G13
  "all at once" check needs `secret:*` or `/app/*`. Reviewer please confirm by running the new tests against
  `origin/main:infra/scripts/check-guardrails.sh`.
- Real infra: checked by reading — no Allow statement reads secret values on `"*"`; no non-`secret:` wildcard
  ARN reaches secretsmanager; the neutral avoids kms:Decrypt (G10).
- Local run NOT possible: bash / awk / docker execution not approved in this non-interactive session → CI on
  the PR head is the run evidence.
- CI round 1 (41a9b7a): every q-seed failed with FAIL G13 as wanted; only the neutral seed went red — from G16
  (literal `arn:aws` partition), not G13. Seeds now use `${local.partition}` so each seed is G13-only. Round 2 =
  the PR head.
- Nothing applied to AWS. Public text generic; detail only in the private repo.

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-devops: claimed, built, card → review/ (one PR, not merged)
- 2026-12-11 claude-orch: merged (#160), card → done. Remaining text-guard residuals (security N2) folded into T-0079
