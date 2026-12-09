# Runbook — database backups, retention, restore

Source: `infra/modules/platform/database.tf` (RDS automated backups) + `infra/monitoring/backup.tf`
(AWS Backup). Tested: local restore drill on the real migrations, `sh infra/monitoring/restore-drill/run.sh`
(T-0015, T-0048: PASS).

## What is backed up, where, how long

| Layer | What | When | Kept | Encryption | Where |
|---|---|---|---|---|---|
| RDS automated backup | full daily snapshot + WAL (point-in-time restore to any second) | daily 00:00–01:00 Riyadh + continuous | staging 7 d · production 35 d | environment data key (KMS, customer-managed) | same region |
| AWS Backup, daily | recovery point of the DB (+ files bucket in production) | 01:00 Riyadh | staging 14 d · production 35 d | data key (vault key) | same region |
| AWS Backup, monthly | recovery point | 1st of month 02:00 Riyadh | production 365 d · staging none | data key | same region |
| S3 files bucket | object versions | on every change | old versions: staging 7 d · production `files_noncurrent_days` in `envs/production/main.tf` | data key | same region |

- **Nothing is copied to another region or account** (ADR-0004: Saudi data stays in KSA). Guardrail G7 fails the build
  if a cross-region copy is added.
- **Expiry is automatic**: AWS deletes recovery points after the retention above. This is the PDPL "do not keep
  longer than needed" side; the per-tenant retention rules of the app (T-0006) apply to live data, and a deleted
  record disappears from backups at the latest when the last backup holding it expires (max 365 days in production).
  Say this in the privacy notice / DPA.
- Production vault lock (governance mode): no one can delete a recovery point early without
  `backup:BypassGovernanceRetention` (granted to nobody by default).
- Changing a retention = edit the env's `main.tf` (reviewed PR), never the console.

## Decide which restore you need
- Mistake in data (bad migration, bulk delete) with a known time → **A. point-in-time restore** to just before it.
- Instance lost / region problem / corrupted storage → **B. restore a recovery point** (AWS Backup) or A to latest.
- Copy of synthetic staging data, or a local rehearsal → **C. logical dump**.

Always restore into a **NEW instance**. Never overwrite the running one. Switch the app only after checks pass.

## A. Point-in-time restore (RDS)
```
aws rds restore-db-instance-to-point-in-time \
  --source-db-instance-identifier <env-name> \
  --target-db-instance-identifier <env-name>-restore-<yyyymmdd-hhmm> \
  --restore-time <UTC ISO time, e.g. 2026-12-08T09:14:00Z>   # or --use-latest-restorable-time \
  --db-subnet-group-name <env-name> --vpc-security-group-ids <db security group id> \
  --db-parameter-group-name <env-name>-pg17 --no-publicly-accessible \
  --kms-key-id alias/<env-name>-data --multi-az   # --multi-az in production only
aws rds wait db-instance-available --db-instance-identifier <env-name>-restore-<...>
```
All IDs come from `terraform output` in the env root (`terraform output -raw db_subnet_group`,
`db_security_group_id`, `db_parameter_group` — exported by `envs/<env>/outputs.tf`).

## B. Restore an AWS Backup recovery point
```
aws backup list-recovery-points-by-backup-vault --backup-vault-name <env-name>-vault
aws backup get-recovery-point-restore-metadata --backup-vault-name <env-name>-vault --recovery-point-arn <arn>
aws backup start-restore-job --recovery-point-arn <arn> --iam-role-arn <arn of <env-name>-backup> \
  --metadata file://restore-metadata.json   # metadata from the step above, with a NEW DBInstanceIdentifier
aws backup describe-restore-job --restore-job-id <id>   # until COMPLETED
```

## C. Logical dump (staging copies, local rehearsal)
`pg_dump -Fc` + `pg_dumpall --globals-only --no-role-passwords` → new server → replay globals (skip the admin role)
→ run `backend/crates/db/bootstrap/roles.sql` (re-asserts the roles) → `pg_restore --create -d postgres --exit-on-error`.
**Use `--create`**: only then does the restore bring back the database owner (`app_migrator`), its ACL
(PUBLIC has no CONNECT, migration 0001) and database-level settings. Restoring into a hand-made empty database
silently loses them (pg_dump puts database-level ACL/settings only into the `--create` part).

Rehearsed on the REAL schema (T-0048) by one command from the repo root (needs Docker only; Linux/macOS sh or
Git Bash; one throw-away container, `--network none`, repo folders mounted read-only):
```
sh infra/monitoring/restore-drill/run.sh        # exit 0 + "RESTORE DRILL: PASS"
```
What it does (`infra/monitoring/restore-drill/drill.sh`, PostgreSQL 17.6 pinned by digest):
1. Source server: `roles.sql`, database owned by `app_migrator`, EVERY file in `backend/migrations` as `app_migrator`
   (one transaction each, recorded in `_sqlx_migrations` with sqlx's SHA-384 checksum).
2. SYNTHETIC seed (`synthetic-seed*.sql`, `.test` e-mails, placeholder hashes) written through the real roles:
   tenant rows by `app_user` under RLS, one transaction per tenant; jobs create their claims via the definer trigger.
3. Backup (globals + `pg_dump -Fc`), restore into a FRESH server as above.
4. Fingerprint source vs restored, must be identical: every table's row count + ordered hash (tables found in the
   catalog), roles + attributes + settings + memberships, database owner/ACL, schema/table/column/function ACLs,
   default privileges, RLS flags, policies, constraints, indexes, triggers, function bodies, sequences, extensions.
5. After-restore checks = the list below, automated: 4 app roles without SUPERUSER/BYPASSRLS/…; PUBLIC cannot
   CONNECT; migration count + latest version = files in git; every tenant table ENABLE + FORCE RLS + `tenant_isolation`;
   `app_user` (real login, per-request transaction) sees exactly its tenant's rows in every tenant table, 0 of the
   others, 0 with no tenant set; a cross-tenant INSERT is refused by RLS; global tables are `permission denied`;
   the `auth_*` and `jobs_claim` definer functions still work (owner + EXECUTE restored).

Negative controls (reviewers): `DRILL_TAMPER_SQL='<SQL run on the restored DB>'` [+ `DRILL_TAMPER_AT=checks`]
damages the restored database before the comparison (default) or after it; the drill must then FAIL. Examples:
`ALTER POLICY tenant_isolation ON demo_notes USING (true)` (AT=checks) → FAIL; `DROP POLICY definer_read ON
user_memberships` → FAIL. Never set them in a real drill.

Never take a logical dump of PRODUCTION to a laptop or out of the KSA region.

## Checks before switching the app to the restored DB
1. Row counts of the main tables vs. what you expect (and vs. the old instance if it is still readable).
2. `SELECT relname, relrowsecurity, relforcerowsecurity FROM pg_class WHERE relnamespace='public'::regnamespace AND relkind='r';`
   → every tenant table `true | true`. `SELECT count(*) FROM pg_policies;` same as before.
3. Roles: `app_user`, `app_worker`, `app_migrator` exist, none SUPERUSER/BYPASSRLS
   (`backend/crates/db/bootstrap/roles.sql` re-asserts them; passwords come from Secrets Manager).
4. Isolation smoke test as `app_user` with one tenant set → sees only that tenant.
5. Latest migration version = the one in git.

## Switch
Put the new endpoint into the `app/database-url`, `app/worker-database-url`, `app/migrator-database-url`
secrets (`aws secretsmanager put-secret-value`), then force a new deployment of api and worker
(`aws ecs update-service --force-new-deployment`). Import the new instance into Terraform state
(`terraform import` / rename the identifier) in a reviewed PR. Keep the old instance (stopped) for 7 days, then
delete it with a final snapshot.

## Drill schedule
- Local drill: in CI later (idea), and before every change to backup code.
- Cloud drill: once on the first apply of each environment (T-0015 staging, T-0024 production), then quarterly
  (production). Record date, recovery point, duration (RTO) and data age (RPO) in `reports/daily/`.
- Targets (our choice, not law): RPO ≤ 5 min (point-in-time), RTO ≤ 2 h.
