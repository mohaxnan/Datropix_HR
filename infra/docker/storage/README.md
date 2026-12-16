# infra/docker/storage — local file storage (T-0111, part F0)

What lives here: one private, S3-compatible storage container for local work, so uploads and downloads can be built and
tried on one computer without a cloud account. What must not: real files, real personal data, keys, anything for
staging or production (there the files are in the bucket of `infra/modules/platform/storage.tf`, inside the Kingdom).

## Use
| Stack | Start | Wipe | Address | Keys |
|-------|-------|------|---------|------|
| Demo | `scripts/demo-up` (always part of it) | `scripts/demo-down` (files, databases, everything) | `http://127.0.0.1:58333` (`DEMO_S3_PORT`) | generated into `infra/docker/demo/.env` |
| Dev | once per checkout: `bash infra/docker/storage/dev-keys.sh`; then the usual `docker compose -f infra/docker/docker-compose.yml up -d --wait` | the usual `… down -v` | `http://127.0.0.1:58334` (`LOCAL_S3_PORT`) | generated into `infra/docker/.env` |

Both `.env` files are gitignored, and no script prints a key. In the dev stack storage is off until `dev-keys.sh` ran,
so everyone who only needs the database starts only the database. If `dev-keys.sh` has run, keep `infra/docker/.env`
until after `down -v`: it is what makes `down -v` include the storage.

```sh
bash infra/docker/storage/check.sh demo     # or: dev. Upload, download, same bytes; refused without the right key
```

## Settings for the application (claude-backend, part F1)
`scripts/demo-up.sh` already passes these to the api and the worker; `.env.example` lists them for a dev run.
| Setting | Local | Later, in the Kingdom |
|---------|-------|-----------------------|
| `FILES_S3_ENDPOINT` | `http://127.0.0.1:58333` (demo), `:58334` (dev) | empty: the AWS address of the region |
| `FILES_S3_REGION` | `us-east-1` (only a name inside the signature; nothing leaves the computer) | the Saudi region's code |
| `FILES_S3_BUCKET` | `datropix-files` | Terraform output `files_bucket` |
| `FILES_S3_ACCESS_KEY_ID`, `FILES_S3_SECRET_ACCESS_KEY` | generated | both empty: the service's own AWS role signs |
| `FILES_SCANNER` | `test` (approves only the invented samples; refused outside `APP_ENV` local or test) | no real scanner chosen yet: empty, files stay off |

Files also need the encryption key (`SECRETS_KEK` and its setting) in both programs; `demo-up` passes the demo's local key.

Notes for F1:
- Use path-style addresses (`http://host:port/bucket/key`) when an endpoint is set. Plain `http` is for a loopback
  address only; refuse it elsewhere, like `OIDC_ISSUER` does.
- "Empty" must mean "not set" for the endpoint and the two keys. With that, moving to the real bucket changes settings only.
- The key pair has full rights on this local storage. The real role may only list, read, write and delete in the one
  bucket, so do not create buckets or change bucket settings from the application.
- The container does not encrypt by itself. Encryption of sensitive files is the application's job (ADR-0013); the real
  bucket also accepts an upload only with our KMS key or the bucket's default encryption.
- A presigned link is signed for the address in `FILES_S3_ENDPOINT`, so it works only in a browser on the same computer.

## Files
| File | What |
|------|------|
| `service.yml` | the container: image, flags, limits, healthcheck. Both compose files use it through `extends` |
| `dev-keys.sh` | keys for the dev stack, once per checkout |
| `check.sh` | live check with `curl`, which signs the requests itself; `keep` / `verify` prove files survive a restart |
| `tests/static.test.mjs` | offline rules, and `check.sh` against a stub server (CI job `iac`; on Windows run it from Git Bash). The real container is checked in CI job `keycloak-live` |

## Image and licence
| Image | Version | Licence | Why this one |
|-------|---------|---------|--------------|
| `ghcr.io/chrislusf/seaweedfs` (the publisher's copy on GitHub, same digest as on Docker Hub, about 300 MB to download) | 4.57, pinned by digest | Apache-2.0 (`LICENSE` at tag 4.57, read 2026-12-15) | T-0101 report: MinIO is AGPL-3.0 and archived, Garage is AGPL-3.0 |

It runs in SeaweedFS's single-process mode `mini`, with its own start-up bucket and key options, and these choices:
- **Without keys SeaweedFS serves everyone**, so the container refuses to start when a key is missing.
- Usage statistics to the vendor are on by default upstream; they are switched off here.
- Its other parts (admin page, WebDAV, message broker, vector engine, table catalogues) are off. The internal file index
  has no sign-in, so the container has its own network and only the S3 port is published, on `127.0.0.1`.
- Memory limit 256 MiB, with Go's collector told to stay under 200 MiB. This is a chosen value, **not measured**: the
  computer had under 0.5 GB free when this was built. CI job `keycloak-live` prints the real use in its summary.
