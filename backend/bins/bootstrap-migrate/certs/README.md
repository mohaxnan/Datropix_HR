# RDS CA bundle (public)

`rds-global-bundle.pem` = the public Amazon RDS global certificate bundle (all regions, incl. me-central-1),
copied unchanged into the bootstrap-migrate image at `/etc/ssl/certs/rds-global-bundle.pem` (backend/Dockerfile).
The binary trusts ONLY this file for its SCRAM pre-check and adds it to sqlx's roots (`verify-full`).

| Field | Value |
|-------|-------|
| Source | https://truststore.pki.rds.amazonaws.com/global/global-bundle.pem |
| Fetched | 2026-12-10 (T-0072) |
| sha256 | `90a6f1a7978a1b1b096dca6c57511ca48d3b8cf052f8e704baf358f34ea2f21b` |
| Certificates | 114 |

Public CA certificates only (no key, nothing secret). Refresh = download again, update this table, same PR
reviewed by claude-security. The unit test `probe::tests::committed_rds_bundle_parses` keeps it loadable.
