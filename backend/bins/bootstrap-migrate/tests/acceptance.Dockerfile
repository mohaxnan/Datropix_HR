# Test-only images for tests/acceptance.sh (T-0072). Never deployed, never pushed.
#
#   certs        synthetic, throwaway: a test CA + server cert for pg.t0072.test (2 days), and a "rogue" CA
#   pg           the CI/local Postgres image with that server cert (TLS on)
#   client       the bootstrap-migrate image under test, with the test CA at the fixed bundle path
#   client-rogue the same image trusting only the rogue CA (verify-full must then fail)
#
# All stages come from one file, so BuildKit reuses the SAME certs stage for every target.
# Base images: this repo's GHCR copies (T-0275, .github/image-mirror.txt); private → `docker login ghcr.io` first.
ARG BOOTSTRAP_IMAGE

FROM ghcr.io/mohaxnan/ci-mirror/rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS certs
WORKDIR /c
RUN openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 2 \
        -subj "/CN=t0072 acceptance test CA" -keyout ca.key -out ca.pem \
    && openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
        -subj "/CN=pg.t0072.test" -keyout server.key -out server.csr \
    && printf '%s\n' 'subjectAltName=DNS:pg.t0072.test' 'basicConstraints=CA:FALSE' \
        'keyUsage=digitalSignature' 'extendedKeyUsage=serverAuth' > ext.cnf \
    && openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 2 \
        -extfile ext.cnf -out server.crt \
    && openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 2 \
        -subj "/CN=t0072 rogue CA" -keyout rogue.key -out rogue.pem

FROM ghcr.io/mohaxnan/ci-mirror/postgres:17.6-alpine@sha256:ef257d85f76e48da1c64832459b59fcaba1a4dac97bf5d7450c77753542eee94 AS pg
# Create the directory first: COPY --chmod would also give an auto-created parent the file mode (0600).
RUN install -d -o postgres -g postgres -m 0755 /certs
COPY --from=certs --chown=postgres:postgres --chmod=0600 /c/server.key /certs/server.key
COPY --from=certs --chown=postgres:postgres --chmod=0644 /c/server.crt /certs/server.crt

FROM ${BOOTSTRAP_IMAGE} AS client
COPY --from=certs --chown=0:0 --chmod=0444 /c/ca.pem /etc/ssl/certs/rds-global-bundle.pem

FROM ${BOOTSTRAP_IMAGE} AS client-rogue
COPY --from=certs --chown=0:0 --chmod=0444 /c/rogue.pem /etc/ssl/certs/rds-global-bundle.pem
