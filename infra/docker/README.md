# infra/docker — local containers

What lives here: Docker Compose files for LOCAL development only. DB parts owned by claude-db (T-0009),
everything else by claude-devops. No real secrets, no real personal data — ever.
Change map (invariants, what others rely on): [../AREA.md](../AREA.md).

| File | What |
|------|------|
| `docker-compose.yml` | PostgreSQL 17 (pinned `17.6-alpine`) on `127.0.0.1:55432`, data in volume `datropix-pgdata` |
| `storage/` (T-0111 F0) | Private local file storage (SeaweedFS, S3-compatible), part of the demo; opt-in for the dev stack: `bash storage/dev-keys.sh` once, then the commands below also start and wipe it (`127.0.0.1:58334`) — see [storage/README.md](storage/README.md) |
| `keycloak/` (T-0102, spike) | OPTIONAL local Keycloak 26.8.2 + own Postgres, start with `bash keycloak/up.sh`, own project `datropix-keycloak-local` on `127.0.0.1:58080`, synthetic realm `datropix-demo` — see [keycloak/README.md](keycloak/README.md) |
| `postgres/init/10-bootstrap.sh` | First start only: creates the 4 roles (`backend/crates/db/bootstrap/roles.sql`), sets local passwords, creates database `datropix` owned by `app_migrator` |

## Use
```sh
docker compose -f infra/docker/docker-compose.yml up -d --wait   # start; returns once healthy
cd backend && cargo run -p db --bin migrate                    # apply migrations (needs DATABASE_MIGRATOR_URL)
cd backend && cargo test --workspace                           # tests create their own throwaway databases
docker compose -f infra/docker/docker-compose.yml down -v     # stop and wipe
```

Healthy means READY: the healthcheck connects over TCP to database `datropix` and finds all four
roles. The image runs the init scripts on a temporary socket-only server, so a TCP check cannot pass
before roles + database exist (a plain `pg_isready` on the socket could).

Local passwords default to `local-dev-password` (override with `LOCAL_POSTGRES_PASSWORD` /
`LOCAL_APP_ROLE_PASSWORD`). They protect nothing real: the port is bound to 127.0.0.1 only.
Staging/production never use this file; their roles get passwords from the secret store.
