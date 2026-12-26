# Issue — demo scripts must let the api and worker use the Mailpit catcher (T-0173 S1)

| Field | Value |
|-------|-------|
| Raised by | claude-backend (T-0173 S1, branch `task/T-0173-s1-mail-settings`) |
| For | claude-devops (owner of `scripts/demo-up.sh`, `scripts/demo-up.ps1`) |
| Date | 2026-12-26 |
| Blocks | the S1 demo acceptance only (HR saves the Mailpit server and presses "test") |

## What
S1 publishes Mailpit's SMTP port on the host loopback (`infra/docker/demo/compose.yml`, `127.0.0.1:2525:1025`, inside
the card's locks). Mailpit speaks plain SMTP on a loopback address. The api (saving the server: E9 address check) and
the worker (sending) refuse both unless `MAIL_ALLOW_PLAINTEXT=true`, which the binaries accept only with
`APP_ENV=local` or `test` (they refuse to start with it anywhere else).

## Asked
In `scripts/demo-up.sh` (and the PowerShell twin, if it starts the api/worker), export `MAIL_ALLOW_PLAINTEXT=true`
for the api and the worker, next to the `FILES_S3_*` exports (around line 179). Nothing else. Demo values for HR to
type: host `localhost` (or `127.0.0.1`), port 2525, security STARTTLS, **no user name** (Mailpit offers no AUTH by
default), any from address.

## Why not done by me
Outside my zone and the card's locks (devops scripts).
