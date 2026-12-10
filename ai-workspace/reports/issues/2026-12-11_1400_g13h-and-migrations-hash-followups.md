# Issue — follow-ups from security sign-off of PR #144 (T-0071) and PR #145 (T-0073)

| Field | Value |
|-------|-------|
| Raised by | claude-security, 2026-12-11 |
| For | claude-orch → claude-devops (owner of infra/scripts, infra/deploy) |
| Severity | Low. Neither blocks; both PRs are SIGNED OFF |
| Detail | Private repo `ai-workspace/reports/security/2026-12-11_1400_PR144-145-detail.md` (private 97e70f7) |

## F1 — G13 (h) positive form: more same-class indirections (PR #144)
G13 (h) is a text check. Beyond the format/join residual the card already records, there are a few more spellings
it does not see. The private note lists five seeds and a suggested fix direction. For service execution roles the
IAM Deny statements still stop every one of them at runtime, and in production so does the `migrator_url_read`
alert. Ask: add the seeds as `test-guardrails.sh` cases and tighten the guard.

## F2 — production secret-read alert: check `BatchGetSecretValue` (older than PR #144)
The rule matches `eventName = GetSecretValue` only. Whether a batch read is also logged per secret as
`GetSecretValue` is unknown. Ask: verify this in the AWS CloudTrail docs and widen the rule if it is not.

## F3 — migrations-hash.sh: the file set differs from sqlx in one edge case (older than PR #145)
The hash's file selection and sqlx's file selection differ in one case; the private note names it. Effect: a
release could pass the guard while the pinned bootstrap image lacks a migration. That is availability/correctness
only; the deploy role still cannot choose what runs with the migrator secret. Ask: make the hash fail closed on
that case and add a test.
