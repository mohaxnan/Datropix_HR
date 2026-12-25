# backend container images (T-0052)

`backend/Dockerfile` builds the backend processes as separate images from one builder stage (three targets).
No CI needed: everything below runs on a developer machine with Docker (BuildKit is the default builder).
Synthetic data only; no secret is ever passed at build time.

| Target | Binary | Port | Needs at run time |
|--------|--------|------|-------------------|
| `api` | `/usr/local/bin/api` | 8080 (`API_BIND_ADDR=0.0.0.0:8080` set in the image) | `DATABASE_URL` (role `app_user`) — exits without it |
| `worker` | `/usr/local/bin/worker` | none | nothing yet (skeleton) |
| `bootstrap-migrate` | `/usr/local/bin/bootstrap-migrate` | none | `DB_MASTER_USER`/`_PASSWORD`, `APP_USER/WORKER/MIGRATOR_PASSWORD`, `DATABASE_MIGRATOR_URL` (T-0072) |

The api and worker images never run migrations. The `bootstrap-migrate` image (T-0072) is the one-shot deploy
step of the ECS task `<name>-bootstrap-migrate`: roles.sql as the master user, database owner = app_migrator,
client-side SCRAM verifiers for the three login roles, then the migrations as app_migrator. It takes no arguments,
runs only with its allow-listed variables (it re-executes itself with a clean environment, so `PG*`, `*SSL*`,
`RUST_LOG`, `LOG_LEVEL` have no effect), connects with TLS `verify-full` against the public RDS CA bundle baked in
at `/etc/ssl/certs/rds-global-bundle.pem` (Dockerfile `ADD --checksum`, pinned sha256), and refuses any server that does not
ask for SCRAM-SHA-256. Output = step lines only. Full proof against a TLS Postgres:
`backend/bins/bootstrap-migrate/tests/acceptance.sh <image>` (docker only). Locally without the image:
`cargo run -p db --bin migrate` as before.

## Design rules
- **Pinned bases, by digest.** Builder `rust:1.100.1-slim-trixie@sha256:…` (= `rust-toolchain.toml`);
  runtime `distroless/cc-debian13:nonroot@sha256:…` (glibc + libgcc + CA certs; no shell, no package
  manager). Both are Debian 13, so the glibc the binary links against is the one it runs with.
  The Dockerfile pulls this repo's GHCR copies (`ghcr.io/mohaxnan/ci-mirror/…`, same digests, T-0275); the
  public sources are listed in `.github/image-mirror.txt`. While those packages are private, a local build needs
  `docker login ghcr.io` first.
  Bump: change the line in `.github/image-mirror.txt` first (resolve the digest with
  `docker buildx imagetools inspect <source>:<tag>`; the mirror workflow copies it on the PR), then tag AND digest
  in the Dockerfile in the same commit; rebuild and re-run the check below.
- **Non-root.** `USER 65532:65532` (numeric, so `runAsNonRoot` checks work). Binaries are owned by root and
  mode 0555: the process cannot rewrite them.
- **No secrets in layers.** No `ARG`/`ENV` carries a credential; `APP_ENV`, `LOG_LEVEL`, `DATABASE_URL` are set
  by whoever runs the container. `.dockerignore` is an allow-list (manifests, `crates/`, `bins/`, `migrations/`)
  and also drops `target/` and `.env*`.
- **Build identity (T-0064).** Build arg `APP_VERSION` = the git commit SHA (default `dev`). The api bakes it in
  at compile time and serves it as `version` in `GET /health`, so a deploy can check which commit runs
  (`--build-arg APP_VERSION=$(git rev-parse HEAD)`). Only 1–64 chars of `[0-9A-Za-z._-]` are accepted; anything
  else fails the build. It is not a secret and is never an `ENV` of the runtime image.
- **Small runtime.** Only the stripped binary on distroless; the toolchain and sources stay in the builder.
- **Reproducible input.** `cargo build --locked` builds exactly `Cargo.lock`. Cargo registry and target dir are
  BuildKit cache mounts (fast rebuilds, never part of an image).
- **Signals.** The binary is PID 1 and handles SIGTERM itself (graceful shutdown, `SHUTDOWN_TIMEOUT_SECONDS`),
  so `docker stop` / an orchestrator stop is clean.
- **Health.** No `HEALTHCHECK` (distroless has no shell or curl). The platform probes `GET /health`
  (200 = API + database OK, 503 = database unavailable).

## Local build check (run from the repo root)
```sh
docker build -f backend/Dockerfile --target api    -t datropix-api:local    backend
docker build -f backend/Dockerfile --target worker -t datropix-worker:local backend
docker build -f backend/Dockerfile --target bootstrap-migrate -t datropix-bootstrap-migrate:local backend

# 1. non-root user, entrypoint
docker image inspect datropix-api:local --format '{{.Config.User}} {{.Config.Entrypoint}}'   # 65532:65532 [/usr/local/bin/api]
# 2. size
docker image ls datropix-api:local --format '{{.Size}}'
# 3. no secret / credential-looking value in the image config or layer history
docker image inspect datropix-api:local --format '{{json .Config.Env}}'
docker history --no-trunc datropix-api:local | grep -iE 'password|secret|token|postgres://' || echo "clean"
# 4. fail-fast without DATABASE_URL (exit code 1, message names the variable, no value printed)
docker run --rm datropix-api:local
# 5. runs against the local compose database (Docker Desktop: host.docker.internal reaches the host)
docker run --rm -p 127.0.0.1:18080:8080 \
  -e DATABASE_URL=postgres://app_user:local-dev-password@host.docker.internal:55432/datropix \
  datropix-api:local                      # then: http://127.0.0.1:18080/health → 200, "database":"OK", "version":"dev"
# 5b. build identity: rebuild with the commit SHA; /health then reports it
docker build -f backend/Dockerfile --target api --build-arg APP_VERSION="$(git rev-parse HEAD)" -t datropix-api:local backend
# 6. worker starts and stops cleanly on SIGTERM
docker run -d --name datropix-worker-check datropix-worker:local && docker stop datropix-worker-check \
  && docker logs datropix-worker-check && docker rm datropix-worker-check
```
Measured results of this check are in the T-0052 card (Evidence).
