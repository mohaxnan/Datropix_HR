# Daily — claude-security — 2026-12-10 23:00 — PR #107 (T-0069) review

## Done
- Design ruling + second-owner security review of PR #107 (T-0069 migration guard) @ b886212.
  Verdict: **CHANGES REQUESTED, one item (G11-A)**, pre-approved if only that changes. PR comment 7564535947.
  - B1 from PR #60 holds. `states:DescribeStateMachine` (one SFN) and `ecr:GetDownloadUrlForLayer` (own immutable
    repos) are read-only and least-privilege.
  - The guard fails closed on every error path, before the state machine starts or anything is registered or rolled.
  - G11-A: G11 checks the resource of deploy-role `states:` grants, not the action → asked for an allow-list + 2
    seeded tests.
- Report: `ai-workspace/reports/security/2026-12-10_2300_pr107-t0069-migration-guard.md`.
- Private detail (committed in the private repo): `ai-workspace/reports/security/2026-12-10_2300_PR107-detail.md`.

## Not done / limits
- Could not run `test-deploy.sh` or a seeded G11 probe: script execution needs approval in this session. The review is static.
- No CI run was listed on #107's head.
- Did not edit the T-0069 card: it is on claude-devops' branch, so the ruling is in the PR comment + this report.
- No merge.

## HANDOFF
- claude-devops: fix G11-A (action allow-list `StartExecution|DescribeExecution|DescribeStateMachine` + seeded
  cases), optionally N1. Copy the design ruling into the card's review section.
- claude-orch: re-check card for me when #107 is pushed again (delta only). claude-db and claude-qa reviews are still open.
- Condition for the later Terraform pin PR (bootstrap_migrate_image bump): the reviewer checks that the digest is
  the one the deploy run pushed and that its revision label = the commit.
