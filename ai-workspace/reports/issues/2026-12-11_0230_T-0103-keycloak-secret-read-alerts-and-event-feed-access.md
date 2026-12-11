# Issue Report
Filed By:  claude-devops
Date:      2026-12-11   Time: 02:30
Severity:  P2 (would page falsely / feature not wired; no data risk — nothing is applied)
Phase:     Phase 2
Related:   T-0103 (Keycloak runtime IaC)
Status:    OPEN

## Description
T-0103 adds `infra/modules/keycloak` (not applied, off by default in production). Two wiring items sit in files
outside T-0103's locks (`infra/envs/production/break_glass.tf` + event patterns, `infra/modules/platform/ecs.tf`):

1. **Secret-read alerts.** The production EventBridge rule `secret_read_by_human` alerts on every `GetSecretValue`
   whose session issuer is not one of the expected readers (api/worker/bootstrap execution roles). The new role
   `dxhr-production-keycloak-ecs-exec` reads `dxhr-production/keycloak/{db,bootstrap-admin}` at every Keycloak task
   start → the Owner would get an alert for every Keycloak start once `keycloak_enabled = true`.
2. **Event-feed client secret.** The worker's event-feed job will need `dxhr-production/keycloak/event-feed-client`
   (created empty by the module). The worker execution role (platform ecs.tf, `local.service_db_secret`) cannot read it.

## Steps to Reproduce
Apply production with `keycloak_enabled = true` (do NOT do this before the Phase 1 gate) and start the service.

## Expected
Keycloak reads its own secrets silently; any OTHER reader of the Keycloak secrets alerts. Worker can read only the
event-feed client secret.

## Actual
1. Every Keycloak start pages. 2. The worker cannot read the event-feed secret.

## Affected Files
`infra/envs/production/break_glass.tf` (`local.event_pattern_vars.expected_secret_readers`), new
`infra/envs/production/event-patterns/keycloak_secret_read.json.tftpl`, `infra/envs/production/tests/production.tftest.hcl`,
`infra/modules/platform/ecs.tf` (worker execution policy), guardrail G13 if the reader list is pinned there.

## Root Cause (if known)
Card locks: T-0103 may edit only `keycloak*` files; the alert reader list and the platform execution roles live elsewhere.

## Proposed Fix
One small devops card before the first Keycloak apply: add `module.keycloak[0].execution_role_name` (output exists)
to the expected readers when enabled; add a rule "Keycloak secret read by anyone but the Keycloak exec role";
grant the worker execution role `GetSecretValue` on the event-feed secret ARN only (+ KMS via secretsmanager on the
Keycloak key). Plan tests for both.
