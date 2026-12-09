# syntax=docker/dockerfile:1
# Neutral fixture for dockerfile-build-pin.mjs (T-0043 round 5): the accepted shape of backend/Dockerfile.
# Not built by anything. The unit tests derive each refused form from this file by one small edit.
FROM docker.io/library/rust:1-slim AS builder
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
# a comment inside the RUN continuation is dropped by Docker, and by the parser
    --mount=type=cache,target=/build/target,sharing=locked \
    cargo build --release --locked -p app --bin app \
        --config profile.release.strip=true \
    && mkdir -p /out \
    && cp target/release/app /out/

FROM gcr.io/distroless/cc-debian13:nonroot AS app
COPY --from=builder /out/app /usr/local/bin/app
ENV APP_BIND_ADDR=0.0.0.0:8080
ENTRYPOINT ["/usr/local/bin/app"]
