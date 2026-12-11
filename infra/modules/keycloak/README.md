# infra/modules/keycloak — Keycloak runtime for KSA (T-0103, ADR-0017 D6)

**NOT APPLIED.** Written and checked offline only (fmt, validate, `terraform test` with mock providers, guardrails).
Used by `infra/envs/production/keycloak.tf`, **off by default** (`keycloak_enabled = false`), so the existing production
plan does not change. The first apply waits for the Phase 1 gate and the AWS account (Owner item #17).

## What it builds
| Part | How | Requirement |
|------|-----|-------------|
| Keycloak | ECS Fargate service `keycloak`, **≥ 2 tasks** (validated), private subnets, no public IP, ECS exec off, production mode `start`, image **pinned by digest, ≥ 26.8.2** (validated), Infinispan over JDBC_PING (its own DB), impersonation off, events not copied into logs | ADR-0017 D1/D6, KC-7 |
| Own database | RDS PostgreSQL 17.6, **Multi-AZ**, **own KMS key** (`alias/<name>-keycloak`), encrypted, private, TLS forced, deletion protection, 35-day PITR, PII-free error logging | D6, PDPL Phase 1 |
| Encrypted backups | RDS automated backups (same region) + the environment's AWS Backup plan (locked, encrypted vault) through an own backup role limited to the Keycloak key via RDS/Backup | PDPL Phase 1, G7 |
| Public login host | internet-facing ALB on `auth_domain`; forwards **only** `/realms/*` and `/resources/*`; `/realms/master*` refused; everything else 404; TLS 1.2+ | D6 exposed paths |
| Admin host | **internal** ALB on `admin_domain` in the private subnets; reachable only from `admin_allowed_cidrs` (RFC 1918 only, validated) and from the app tasks (event-feed job) — **to be narrowed to the worker task only before the first apply** (gate 0c below) | D6 "admin console never on the internet" |
| Edge rate limit | WAF on the public ALB: per source IP, `/login-actions/*` + OIDC token endpoint (default 100 per 5 min) and the whole host (2000 per 5 min); sampled requests off | R4 |
| Health + alerts | target groups check `/health/ready` on management port 9000; alarms: healthy < desired (public), 0 healthy (admin), running < desired, 5xx, WAF login blocks, DB CPU/storage, RDS events → the environment's encrypted SNS topic | R7 |
| Secrets | `<name>/keycloak/db`, `/bootstrap-admin`, `/event-feed-client` in Secrets Manager with the Keycloak key; values from **ephemeral** passwords via write-only arguments (never in git, plan or state); only `<name>-keycloak-ecs-exec` reads them | CONSTRAINTS §6 |
| Events | realm `eventsExpiration` + `adminEventsExpiration` = output `events_retention_seconds` (default 7 days ≥ the event-feed 60 s poll + replay window) — set by the realm baseline | event-feed job |

## First apply (checklist, after the Phase 1 gate)
0. **BLOCKING gates — do not set `keycloak_enabled = true` until ALL are merged and checked** (claude-security
   pre-activation items on PR #224; each is a hard dependency of the activation card):
   - a. **P2 — client IP trust:** both ALBs set `xff_header_processing_mode = "replace"`, and the Keycloak task sets
     `KC_PROXY_TRUSTED_ADDRESSES` to the ALB subnets (today `ecs.tf` sets `KC_PROXY_HEADERS = xforwarded` with no
     trusted addresses).
   - b. **P3 — WAF master-realm block:** a WAF rule on the public ALB that blocks every request for the master realm
     (not only the listener rule), plus a regression probe in the Keycloak tests.
   - c. **P3 — admin LB from the worker only:** admin ALB ingress narrowed from all app tasks to the worker task's
     security group (plus `admin_allowed_cidrs`).
   - d. **Issue `reports/issues/2026-12-11_0230_…`** resolved (secret-read alert expected readers + worker access to
     the event-feed client secret).
1. Mirror the image into ECR in the KSA region (pull-through cache from quay.io) and pin it:
   `keycloak_image = "<acct>.dkr.ecr.<ksa>.amazonaws.com/quay/keycloak/keycloak:26.8.2@sha256:…"`.
2. Set `keycloak_enabled = true`, `keycloak_auth_domain`, `keycloak_admin_domain`, `keycloak_admin_allowed_cidrs`
   (the VPN / bastion range), `keycloak_admin_route53_zone_id` (private zone) in the operator's tfvars.
3. `terraform plan` → review (claude-security) → apply. Add the DNS validation CNAMEs if `route53_zone_id` is null.
4. Log in once with `temp-admin` (secret `<name>/keycloak/bootstrap-admin`) through the admin host, create the named
   admins with MFA, delete `temp-admin`, set `bootstrap_admin_enabled = false`, apply (D6).
5. Import the realm baseline (eventsExpiration/adminEventsExpiration = `events_retention_seconds`, admin-cli password
   grant off, SMTP = SES in the region with STARTTLS on 587).

## Open items (not in this card)
- **Pre-activation gates P2 / P3-WAF / P3-admin-LB** — see step 0 of the checklist above (follow-up devops card;
  blocking for the first `keycloak_enabled = true`). Admin LB ingress today = all app tasks; to be narrowed to the worker.
- **Production secret-read alerts**: the Keycloak execution role reads its secrets at every task start, so the
  `secret_read_by_human` rule (envs/production/break_glass.tf, outside this card's locks) would page. Issue filed:
  add `<name>-keycloak-ecs-exec` to the expected readers (and a Keycloak-specific rule) before the first apply.
- Worker access to `<name>/keycloak/event-feed-client` (platform execution-role policy) — same issue.
- `sslmode=require` to RDS: `verify-full` needs the RDS CA bundle in a custom image; a pre-built image (`kc.sh build`,
  `start --optimized`) would also allow a read-only root filesystem.
- Staging (UAE, synthetic) does not get Keycloak in this card.
