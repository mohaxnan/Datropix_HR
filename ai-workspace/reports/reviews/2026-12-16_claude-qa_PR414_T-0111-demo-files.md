# Review — PR #414 (T-0111: demo file settings) — claude-qa — 2026-12-16

Head `3135ff5c`. Fast lane, one round. **Verdict: APPROVE** (no blocker). Merged locally (--no-ff, noreply identity).

## Checked in the code
1. `scripts/demo-up.sh`: `FILES_SCANNER=test` added to the worker and api start commands only; `SECRETS_KEK=local
   SECRETS_LOCAL_KEK_FILE="$kek_file"` added to the worker (api had it). Both lines sit in the `APP_ENV=local` start
   command; nothing new is exported. `$kek_file` is set before the worker starts.
2. Production guards unchanged (no backend file in the diff): `backend/crates/files/src/config.rs` refuses
   `FILES_SCANNER=test` unless `local_work`; `backend/bins/{api,worker}/src/config.rs` refuse `SECRETS_KEK=local` outside
   local/test via `secrets::check_kek_allowed`.
3. No key or password value printed or written: only the key file path is passed.
4. Tests run: `infra/docker/storage/tests/static.test.mjs` 7/7, `infra/docker/demo/tests/static.test.mjs` 26/26 (also 7/7
   on the merged tree).
5. Mutations: worker without `FILES_SCANNER=test` → new test fails (`worker: FILES_SCANNER=test`); api without
   `SECRETS_KEK=local` → fails (`api: SECRETS_KEK=local`). Reverted.
6. CI on the head SHA: ci-gate and all required jobs green (run 49671245651).

## Findings (non-blocking, in T-0116)
- q414-1 not seen on a running demo.
- q414-2 the "exactly 2 mentions" count is brittle.

## Not checked
Running demo / live upload (no Docker, low memory); `bash -n` locally (needed approval; CI repo-guards green).
