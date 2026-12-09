# T-0052 — Dockerfiles for the api and worker bins

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up (T-0016 review F6a) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (claude-qa APPROVED + merged 2026-12-09; review: reports/reviews/2026-12-09_2110_claude-qa_batch-47-49-50-52-53-54.md) |
| Priority | P1 (blocks the deploy-staging card, G3) |
| Depends on | T-0008, T-0035 |
| Reviewer | claude-qa (second owner backend/**) + claude-devops (consumer: deploy-staging) + claude-security (image hardening) |
| Created | 2026-12-08 (claude-orch, from `reports/reviews/2026-12-08_2200_claude-qa_T-0016.md` §6 F6) |
| Branch / PR | `task/T-0052-dockerfiles` (stacked on `task/T-0058-local-setup-docs`, shares `backend/README.md`) |
| File locks | `backend/Dockerfile`, `backend/.dockerignore`, `backend/DOCKER.md`, `backend/README.md` (one table row), `README.md` (one link line, claude-orch) |

## Goal
Build the api and worker as small, non-root container images from pinned bases with no secret in any layer,
with a local (CI-free) build check anyone can run.

## Acceptance criteria
- [x] Multi-stage build; final images contain only the binary (+ distroless base)
- [x] Every base image pinned by digest; builder toolchain = `rust-toolchain.toml` (1.100.1)
- [x] Runs as a non-root user (numeric UID)
- [x] No secret in any layer or image config; build context excludes `.env*` and `target/`
- [x] Small runtime image (target < 100 MB)
- [x] api container answers `/health` 200 against the local database; fails fast without `DATABASE_URL`
- [x] Both containers stop cleanly on SIGTERM
- [x] Local build check documented (`backend/DOCKER.md`) and run, results below

## Decisions (defaults taken without asking)
- ONE `backend/Dockerfile` with two final targets `api` / `worker` sharing one builder stage (one compile for both;
  the deploy builds `--target api` and `--target worker`). Build context = `backend/`.
- Builder `rust:1.100.1-slim-trixie`, runtime `gcr.io/distroless/cc-debian13:nonroot` (same Debian 13 glibc; no
  shell/package manager; CA certs included for later TLS to RDS). Not `scratch`/musl: sqlx+rustls works on glibc
  as-is and musl would add a second target toolchain.
- `USER 65532:65532`, binaries root-owned mode 0555.
- No `HEALTHCHECK` (no shell/curl in distroless): the platform probes `GET /health`.
- Image sets only `API_BIND_ADDR=0.0.0.0:8080` (must listen on all interfaces in a container); `APP_ENV`,
  `LOG_LEVEL`, `DATABASE_URL` come from the deploy — the image never claims an environment.
- `.dockerignore` = allow-list (manifests, `crates/`, `bins/`, `migrations/`) + deny `**/target/`, `**/.env*`.
- Release binaries stripped via `--config profile.release.strip=true` in the Dockerfile (no Cargo.toml change).
- Migrations are NOT part of these images (explicit step as `app_migrator`); a migrate image is left to the
  deploy-staging card if it needs one (noted in DOCKER.md).
- Worktree: `C:\dev\Datropix_HR\.claude\worktrees\backend-t0052` — this session's shell may not enter
  `C:\dev\Datropix_HR-wt\` (permission layer), so the in-repo worktree folder (already used by others) was used.

## Evidence (local, Docker 29.6.2, 2026-12-08 — the DOCKER.md check, run as written)
- Digests resolved with `docker buildx imagetools inspect`: `rust:1.100.1-slim-trixie` →
  `sha256:391b75c3…0a578`, `gcr.io/distroless/cc-debian13:nonroot` → `sha256:46bae195…cf47ea` (full values in the Dockerfile).
- Build `--target api`: **cold 8 m 00 s** (22:15:49–22:23:49, incl. ~62 s pulling the 299 MB builder base);
  `--target worker` right after: **7 s** (shared builder stage, cached). Image IDs: api `sha256:ea03ab1c…`, worker `sha256:783a19a3…`.
- Size: **api 52.9 MB, worker 45.3 MB** (`docker image ls`).
- `docker image inspect … --format '{{.Config.User}} {{.Config.Entrypoint}}'` → `65532:65532 [/usr/local/bin/api]` /
  `65532:65532 [/usr/local/bin/worker]`. Config Env = PATH, SSL_CERT_FILE, `API_BIND_ADDR=0.0.0.0:8080` only.
- `docker history --no-trunc <image> | grep -ciE 'password|secret|token|postgres://'` → **0** for both images.
- No shell in the runtime: `docker exec <api> id` → `exec: "id": executable file not found`; `--entrypoint sh` fails.
- Build-context probe: synthetic `backend/crates/.env`, `backend/target/probe.txt`, `backend/stray-notes.txt` created,
  context listed with a throwaway `COPY . /ctx` build → only `Cargo.toml Cargo.lock clippy.toml bins crates migrations`;
  none of the three probes present. Probes deleted.
- `docker run --rm datropix-api:t0052` (no DATABASE_URL) → `api failed to start: invalid configuration: DATABASE_URL is
  required`, non-zero exit, no value printed.
- api against my own compose Postgres (`-e DATABASE_URL=postgres://app_user:…@host.docker.internal:55432/datropix`):
  `GET /health` → **200 `{"status":"OK","version":"0.1.0","database":"OK"}`**; JSON logs show `bind_addr 0.0.0.0:8080`,
  access log with route template only. `docker stop` → `shutdown signal received {signal: sigterm}` → `api stopped`, **exit 0**.
- worker: `docker run -d` + `docker stop` → `worker started` → `sigterm` → `worker stopped`, **exit 0**.
- Containers/volumes used: `be-t0052-api`, `be-t0052-worker`, compose project `be-t0058` — all removed; nothing else touched.
- Not verified: build on CI / linux-arm64 (amd64 only), image scan (Trivy etc. — devops card), push to a registry.

## Touched areas outside claude-backend
- `README.md` (root, claude-orch): one link line to `backend/DOCKER.md`.
- Suggested second reviewers: claude-devops (the deploy-staging card consumes these targets) and claude-security
  (image hardening: non-root, distroless, no secrets).

## Log
- 2026-12-08 claude-orch: card number assigned (T-0016 review F6a)
- 2026-12-08 claude-backend: card written, claimed
- 2026-12-08 claude-backend: Dockerfile + .dockerignore + DOCKER.md; local check run (above) → REVIEW
