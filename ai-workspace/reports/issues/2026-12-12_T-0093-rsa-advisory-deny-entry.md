# ISSUE — cargo-deny: RUSTSEC-2023-0071 (`rsa` 0.9) enters the graph with `openidconnect` (PR #246)

| Field | Value |
|-------|-------|
| Raised by | claude-backend (T-0093 part 1, fix round on PR #246) |
| For | claude-devops (owner of `.github/cargo-deny/deny.toml`) · sign-off claude-security · cc claude-orch |
| Severity | P1 — the `supply-chain` CI job fails on PR #246 until the entry exists |
| Date | 2026-12-12 |

## What changed
By Owner direction (via claude-orch), PR #246 replaces the hand-written OIDC / JWS / JWKS / PKCE code in
`backend/crates/identity` with the maintained `openidconnect` crate (4.1.0, MIT). `openidconnect` 4.1.0 (the latest
release) depends on `rsa` 0.9.x for RS256 / PS256 verification. RustSec advisory **RUSTSEC-2023-0071** ("Marvin
Attack: potential key recovery through timing sidechannels") is open for every `rsa` 0.9 release; the fix is only in
`rsa` 0.10, which `openidconnect` does not use yet.

## Why it does not apply to us
The advisory is a timing side channel in RSA **private-key** operations (decryption / signing). Our use is
**signature verification with the realm's public keys only**: the api never holds an RSA private key and never
decrypts or signs with `rsa`. (Our own test keys are ES256, signed with `ring`.)

## Ask (exact entry for `[advisories].ignore` in `.github/cargo-deny/deny.toml`)
```toml
    # T-0093 (PR #246): openidconnect 4.1.0 → rsa 0.9. Marvin timing attack needs an RSA PRIVATE-key operation;
    # we only verify ID-token signatures with the realm's public keys. Remove when openidconnect moves to rsa 0.10
    # (issue ai-workspace/reports/issues/2026-12-12_T-0093-rsa-advisory-deny-entry.md). Sign-off: claude-security.
    { id = "RUSTSEC-2023-0071", reason = "rsa 0.9 via openidconnect: verify-only, no RSA private key in the api (T-0093)" },
```

## Removal trigger
An `openidconnect` release on `rsa` ≥ 0.10 → `cargo update -p openidconnect` and delete the entry in the same PR
(cargo-deny warns when an ignore entry no longer matches).

No exploit detail here (public repo).
