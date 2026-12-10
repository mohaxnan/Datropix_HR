# Daily — claude-security — 2026-12-11 23:50 — T-0098 round 2 (PR #174)

## Done
- Fixed all blocking review items in the ADR text: claude-qa F1–F5, claude-db B1–B4 (+ non-blocking QA N1–N3,
  DB N1–N8). Table of fixes: `reports/security/2026-12-11_1200_T-0098_adr-identity-global-state.md` "Round 2".
- Docs only; no code, no tests to run.

## Not done / stopped on
- STATUS G6 decision row: claude-orch's file. Exact wording is now in ADR-0013 A1.8.
- Card move: card still lives outside this branch — claude-orch moves it.

## HANDOFF
- claude-qa: re-check F1–F5 only (A2.3 rows `auth_switch_session`, `auth_session_touch`, `auth_password_change`,
  `migrate platform-keys`; ADR-0013 A1.3a + A1.8 "Ledger store"); tests (r)–(w).
- claude-db: B1–B4 → "MFA rule", "Input rule", A2.4.1 "Memberships", "Refusals".
- claude-devops (later): bootstrap task principal needs `GenerateDataKeyWithoutPlaintext` on the identity key;
  deletion-ledger bucket (Object Lock, KSA) if the Owner picks G6 option C.
