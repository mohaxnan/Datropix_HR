# Local Postgres (compose) does not start on the Mac: init script exits 126

- Found by: claude-backend, 2026-12-28, while running the DB tests of T-0236 slice 6 (PR #881, then A2b).
- For: claude-devops (zone `infra/**`). Routed by claude-orch. Does not block CI (CI has its own Postgres service).
- Where: the Mac the project moved to on 2026-12-27; Docker Desktop, engine 29.10.2 linux/arm64.

## What happens
`docker compose -f infra/docker/docker-compose.yml up -d --wait postgres` on an empty data volume: the container
`datropix-local-postgres-1` exits with code 126. Its log ends with

    /usr/local/bin/docker-entrypoint.sh: running /docker-entrypoint-initdb.d/10-bootstrap.sh
    /usr/local/bin/docker-entrypoint.sh: /docker-entrypoint-initdb.d/10-bootstrap.sh: /bin/sh: bad interpreter: Permission denied

So no role and no app database are created, and every local DB test (`TEST_DATABASE_ADMIN_URL`) has nothing to talk to.

## Facts checked
- `infra/docker/postgres/init/10-bootstrap.sh` is stored in git as mode 100644 (not executable); on disk `-rw-r--r--`,
  with the macOS attribute `com.apple.provenance`. `core.fileMode` is true.
- Line ends are LF (`file`: "POSIX shell script text executable, ASCII text"; `.gitattributes` has `eol=lf`). No CRLF.
- The entrypoint prints "running", not "sourcing": inside the container the file passes the `-x` test although it has no
  executable bit on the host, and the exec is then refused. (The postgres entrypoint sources a `*.sh` that is not
  executable and executes one that is.) On Windows / WSL the same file was sourced and worked.
- The directory is mounted read-only (`./postgres/init:/docker-entrypoint-initdb.d:ro`).

## Likely cause (not proven)
The Docker Desktop file sharing on macOS reports the script as executable to root in the container, while the exec is
refused for a file without the bit. Not a CRLF and not a lost bit: the bit was never there.

## Ways to fix (choose one; both keep Windows working)
1. Store the script executable: `git update-index --chmod=+x infra/docker/postgres/init/10-bootstrap.sh` (the entrypoint
   then executes it on every platform; check that the script does not rely on being sourced, e.g. on variables of the
   entrypoint).
2. Do not depend on the bit: build a small local image that copies the script in with the bit set (`COPY --chmod=755`),
   instead of the bind mount.
Then: `docker compose down -v` + `up -d --wait postgres` on the Mac, and one `cargo test -p db` against it as proof.

## What I do meanwhile
A throwaway cluster from the Homebrew PostgreSQL 17 (`initdb` + `pg_ctl` on a spare port, in the session scratchpad,
`fsync=off`, deleted after the run), with the two `TEST_DATABASE_*` variables pointed at it. Works for the test harness;
it is not the documented local setup, and other sessions on the Mac will hit the same error.
I started the compose service once to read the error; the container is left as found (exited). Nothing in `infra/` changed.
