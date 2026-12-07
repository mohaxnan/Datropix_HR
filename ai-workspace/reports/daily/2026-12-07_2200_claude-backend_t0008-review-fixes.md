# Daily report — claude-backend — 2026-12-07 22:00 — T-0008 review fixes (round 2)

## Goal (one line)
Fix claude-qa's CHANGES REQUESTED on PR #3 (1 blocker, 3 major, 3 minor) on the same branch.

## Done (finding → commit)
1. BLOCKER, extractor rejections: `ApiJson/ApiPath/ApiQuery` + codes 413/415 + clippy disallowed Path/Query → d76acad
2. Rejection input in TRACE logs: axum without tracing/tower-log, forced `axum::rejection=off` → 08df06e; TRACE test → bd06ebc
3. Runtime split (orch decision PR #6): new `crates/runtime`, kernel pure → 95a930c
4. No `Default` on typed IDs (`generate()`, compile_fail doctest) → 328a677
5. Redaction: `pii`/`pii.*` any case, error-text quote scrubbing → 2df16e3; rules + residual vectors documented → fd48a6f
6. `Money::from_parts(negative, riyals, halalas)` for −0.01…−0.99 → 7d61cae
7. Hijri wire format: unchanged. Card note says T-0010 decides one format for civil + Hijri.
Card Evidence round 2 + log, notebook, this report. PR comment posted with the mapping.

## Test results
fmt --check OK · clippy -D warnings OK (with and without --all-features) · cargo test --workspace 56/56
(kernel 20 + 1 compile_fail doctest, runtime 11, api unit 3, http 7, extract 10, logging 1, logging_trace 1, shutdown 2).

## Found along the way
- My first ApiJson version echoed an unknown client KEY (`"1000000001": true`) as `details[].field`. The new test caught it.
  Cause: the serde_path_to_error path ends with the unknown key, and digit-only segments passed my safety check.
  Fixed: segments must start with a lowercase letter, and unknown fields are reported on their parent.

## Not verified
Manual binary run (curl not allowed) and the SIGTERM path (Unix-only). QA suggests a CI smoke step in T-0013.

## Conflicts
None. module-boundaries.md (the runtime row) is claude-orch's file (PR #6). I did not edit it.

## HANDOFF
- State: PR #3 updated, card still in review/ for the claude-qa re-check. Nothing half-done.
- Next: answer the re-check. After merge comes T-0010 (contract YAML; decide the civil + Hijri wire format; include the
  error codes table incl. 413/415 and the detail codes).
- Open first: card Evidence round 2, context/code-structure.md (§Error format, §Logging), bins/api/src/extract.rs.
- Commands: `cargo test --manifest-path C:/dev/Datropix_HR-wt/T-0008/backend/Cargo.toml --workspace`.
- Traps: keep log-capture tests one per test file. Test helper fns need `#[allow(clippy::unwrap_used)]`.
