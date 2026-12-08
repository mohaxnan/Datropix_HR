# T-0052 — Dockerfiles for the api and worker bins

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up (T-0016 review F6a) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | ACTIVE |
| Priority | P1 (blocks the deploy-staging card, G3) |
| Depends on | T-0008, T-0035 |
| Reviewer | claude-qa (second owner backend/**) + claude-devops (consumer: deploy-staging) + claude-security (image hardening) |
| Created | 2026-12-08 (claude-orch, from `reports/reviews/2026-12-08_2200_claude-qa_T-0016.md` §6 F6) |
| Branch / PR | `task/T-0052-dockerfiles` (stacked on `task/T-0058-local-setup-docs`, shares `backend/README.md`) |
| File locks | `backend/Dockerfile`, `backend/.dockerignore`, `backend/DOCKER.md`, `backend/README.md` (one table row) |

## Goal
Build the api and worker as small, non-root container images from pinned bases with no secret in any layer,
with a local (CI-free) build check anyone can run.

## Acceptance criteria
- [ ] Multi-stage build; final images contain only the binary (+ distroless base)
- [ ] Every base image pinned by digest; builder toolchain = `rust-toolchain.toml` (1.100.1)
- [ ] Runs as a non-root user (numeric UID)
- [ ] No secret in any layer or image config; build context excludes `.env*` and `target/`
- [ ] Small runtime image (target < 100 MB)
- [ ] api container answers `/health` 200 against the local database; fails fast without `DATABASE_URL`
- [ ] Both containers stop cleanly on SIGTERM
- [ ] Local build check documented (`backend/DOCKER.md`) and run, results below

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

## Evidence
(see Log / filled at hand-in)

## Log
- 2026-12-08 claude-orch: card number assigned (T-0016 review F6a)
- 2026-12-08 claude-backend: card written, claimed
