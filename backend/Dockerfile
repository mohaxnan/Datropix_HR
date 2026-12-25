# syntax=ghcr.io/mohaxnan/ci-mirror/dockerfile:1@sha256:572cebbc2b15e6f84c077742952674889cb63cd5e9b80abdffcbe587b6f19183
#
# Container images for the backend (T-0052, T-0072). One file, three final targets:
#
#   docker build -f backend/Dockerfile --target api               -t datropix-api:local               backend
#   docker build -f backend/Dockerfile --target worker            -t datropix-worker:local            backend
#   docker build -f backend/Dockerfile --target bootstrap-migrate -t datropix-bootstrap-migrate:local backend
#
# Build context = backend/ (see backend/.dockerignore). All targets share one builder stage, so
# building the next image reuses the compiled workspace.
#
# Rules this file keeps (backend/DOCKER.md explains each):
# - Base images pinned by digest. Builder = the exact toolchain of rust-toolchain.toml (1.100.1).
#   Bump = new tag AND new digest in the same commit (resolve with `docker buildx imagetools inspect`).
# - Every image here (and the # syntax= frontend) is this repo's GHCR copy of a public image, same digest
#   (T-0275, list + sources: .github/image-mirror.txt). While those packages are private, a local build needs
#   `docker login ghcr.io` first.
# - No secrets in any layer: no ARG/ENV carries a credential; config arrives at `docker run` time.
# - Runtime = distroless (glibc + libgcc, no shell, no package manager), user 65532 (nonroot).
# - `--locked`: the image builds exactly Cargo.lock.

# ---------------------------------------------------------------------------------------------
# Builder: compiles api + worker + bootstrap-migrate in release mode.
# ---------------------------------------------------------------------------------------------
FROM ghcr.io/mohaxnan/ci-mirror/rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS builder

WORKDIR /build

# The whole workspace is needed: the db crate embeds ../../migrations at compile time.
COPY Cargo.toml Cargo.lock clippy.toml ./
COPY crates ./crates
COPY bins ./bins
COPY migrations ./migrations

# Build identity (T-0064): the git commit SHA, served by GET /health as `version` and logged at
# start-up. The deploy passes `--build-arg APP_VERSION=<sha>`; unset/empty → "dev". A public
# value, not a secret. Anything but 1-64 chars of [0-9A-Za-z._-] fails the build (api
# build_info.rs). An ARG is visible to RUN as an env var (read by option_env!) and never reaches
# the runtime images. Declared after the COPYs so a new SHA keeps the source layers cached.
ARG APP_VERSION=dev

# Cache mounts keep the registry and target dir between builds on the same machine; they are
# never part of an image layer. Binaries are copied OUT of the cached target dir.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,target=/build/target,sharing=locked \
    cargo build --release --locked -p api --bin api -p worker --bin worker -p bootstrap-migrate --bin bootstrap-migrate \
        --config profile.release.strip=true \
    && mkdir -p /out \
    && cp target/release/api target/release/worker target/release/bootstrap-migrate /out/

# ---------------------------------------------------------------------------------------------
# Runtime base shared by all targets.
# ---------------------------------------------------------------------------------------------
FROM ghcr.io/mohaxnan/ci-mirror/cc-debian13:nonroot@sha256:46bae1955087b0be4992274c775bbc94896c664fad4a45c0ab0cbbb6d4cf47ea AS runtime-base

# Non-root numerically, so a platform `runAsNonRoot` check can verify it without /etc/passwd.
USER 65532:65532
# No APP_ENV/LOG_LEVEL baked in: the deploy sets them (code defaults: local / info). An image must
# not claim an environment it does not know.

# ---------------------------------------------------------------------------------------------
# api: HTTP server. DATABASE_URL (role app_user) is REQUIRED at run time; the api exits otherwise.
# Inside a container it must listen on all interfaces; the host decides what is published.
# ---------------------------------------------------------------------------------------------
FROM runtime-base AS api
COPY --from=builder --chown=0:0 --chmod=0555 /out/api /usr/local/bin/api
ENV API_BIND_ADDR=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/api"]

# ---------------------------------------------------------------------------------------------
# worker: background job runner (skeleton: starts, logs, stops on SIGTERM). No port.
# ---------------------------------------------------------------------------------------------
FROM runtime-base AS worker
COPY --from=builder --chown=0:0 --chmod=0555 /out/worker /usr/local/bin/worker
ENTRYPOINT ["/usr/local/bin/worker"]

# ---------------------------------------------------------------------------------------------
# bootstrap-migrate (T-0072, contract: issue 2026-12-09_0300): one-shot deploy task. roles.sql as
# the RDS master user, client-side SCRAM verifiers for app_user/app_worker/app_migrator, then the
# migrations as app_migrator. No arguments (any argument → exit 2). TLS verify-full against the
# public RDS CA bundle at the FIXED path below (compiled into the binary; never from the env).
# The bundle (public CA certificates, all regions incl. me-central-1, 114 certs, fetched 2026-12-10)
# is pinned by sha256: if AWS changes it the build fails closed. Refresh = new checksum in the same
# commit (+ canonical copy), claude-security review. Root-owned and read-only, like the binary.
# Run with a read-only root filesystem (ECS task).
# ---------------------------------------------------------------------------------------------
FROM runtime-base AS bootstrap-migrate
ADD --checksum=sha256:90a6f1a7978a1b1b096dca6c57511ca48d3b8cf052f8e704baf358f34ea2f21b --chown=0:0 --chmod=0444 https://truststore.pki.rds.amazonaws.com/global/global-bundle.pem /etc/ssl/certs/rds-global-bundle.pem
COPY --from=builder --chown=0:0 --chmod=0555 /out/bootstrap-migrate /usr/local/bin/bootstrap-migrate
ENTRYPOINT ["/usr/local/bin/bootstrap-migrate"]
