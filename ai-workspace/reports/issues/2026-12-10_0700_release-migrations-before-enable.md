# Issue: new-release migrations must run before the services roll (blocker for STAGING_DEPLOY_ENABLED)

- Raised by: claude-devops, 2026-12-10, T-0053 rework (claude-qa PR #90 finding M2).
- For: **claude-orch** (please create a card; the "migrations of new releases" follow-up is now a gate) +
  claude-security (design ruling) + claude-db (migration ordering).
- Severity: P1 before `STAGING_DEPLOY_ENABLED=true`. Nothing breaks before that (dry runs only).

## Problem
`infra/deploy/deploy.sh` starts the T-0049 bootstrap state machine before it rolls the services. That state machine
runs the **Terraform-pinned** `bootstrap_migrate_image`, not the image being deployed (decision from PR #60 B1: the
deploy role must not choose what runs with the migrator/master secret). A release that adds a migration therefore
rolls new code onto the old schema, and `/health` (status + version) still passes.

## Options for the card (claude-devops view, not decided)
1. Release flow does a reviewed Terraform apply that bumps `bootstrap_migrate_image` to the release digest before the
   deploy job runs (slow, but keeps the B1 property).
2. The state machine takes the image digest from an SSM parameter that only a reviewed path may write; the deploy
   only *reads* and compares it with the release digest and refuses to roll on mismatch (fail closed).
3. Minimum guard now: the deploy refuses to roll when the release's `backend/migrations/` differs from the one baked
   into the pinned bootstrap image (needs a migration-set hash label on both images).

Acceptance for the card: a release with a new migration either runs it before any service changes, or the deploy
stops before rolling. Test with the stub harness in `infra/deploy/test-deploy.sh`.
