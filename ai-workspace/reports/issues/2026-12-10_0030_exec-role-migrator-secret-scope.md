# Issue: shared ECS execution role can read the migrator DB URL (pre-existing, outside T-0049)

- Raised by: claude-security, 2026-12-10, while re-checking PR #60. claude-devops first flagged it.
- Severity: HIGH before production go-live. Acceptable in staging, which holds synthetic data only.
- Owner of the fix: claude-devops (infra/**). Card needed: **yes**. claude-orch should create it.
- Detail: in the private repo, `ai-workspace/reports/security/2026-12-10_0030_PR60-recheck-detail.md`.

## What
The general ECS execution role (ecs.tf, T-0036) can read **every** `app/*` secret. That includes the
migrator DB URL, which only the bootstrap task should ever need. Because of how the deploy role is
scoped, this widens what a deploy can reach beyond the RLS-bound app login.

## Fix (proposed acceptance criteria)
1. Give each service its own execution role. The api role reads only its own DB URL and the app secrets it
   needs. The worker role reads only the worker URL.
2. Only `<name>-bootstrap-exec` can read `app/migrator-database-url`.
3. The deploy role's PassRole covers only the api and worker execution roles.
4. A guardrail with a seeded fixture fails when any other role or task definition references the migrator URL.
5. Production gets an alert on any read of the migrator URL by anyone except the bootstrap execution role.
6. Gate: this must be done before production go-live or any real tenant data. It does not block PR #60.
