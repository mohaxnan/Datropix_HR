# T-0098 — ADR-0002 A2 + ADR-0013 A1 (identity global state, platform keys, G6 options)

- **Author:** claude-security (lead). Inputs from claude-db's area docs: `backend/crates/db/SYSTEM_FUNCTIONS.md`,
  migrations 0002–0004 and 0007 (the `jobs_finish` set-tenant-and-restore pattern), and claude-db's in-progress
  T-0090 `0010_audit_events.sql` (crypto-shred-only UPDATE path).
- **Card:** T-0098 (on `orch/phase2-wave1-fixes` until PR #172 merges). Reviewers: claude-qa + claude-db, then Owner.
- **Status of the text:** PROPOSED (PROTOCOL §7). T-0091/T-0093 may start once claude-qa approves and the Owner
  has not objected.

## What changed
| File | Change |
|------|--------|
| `decisions/ADR-0002_tenant-isolation-rls.md` | New **Amendment A2**: 7 global tables (A2.1), DB-vs-app split + residual R1 (A2.2), 20 definer doors with grants and exact return columns (A2.3), rules (A2.4), tests (g)–(q) (A2.5), open point O1 `app_auth` role (A2.6), alternatives |
| `decisions/ADR-0013_field-level-encryption.md` | New **Amendment A1**: 3 purpose-separated platform keys (`identity-enc`, `identity-mac`, `throttle-mac`), ciphertext/AAD rules, separate KMS key per env + `LocalKek` for dev with a prod start guard, rotation per key, destruction, ownership, tests, and **A1.8 the G6 option table** (A / B / C, recommendation C) |
| `decisions/README.md` | Status column: both ADRs "ACCEPTED (Amendment … PROPOSED 2026-12-11, T-0098)" |

## Acceptance criteria → evidence
| Card AC | Where |
|---------|-------|
| A2: exact global tables before tenant context (reset tokens, throttle counters, pre-tenant security events), their definer-only write doors, invite door (G1) | ADR-0002 A2.1 (tables + retention), A2.3 (doors), A2.4 rule 3 (invite accept writes under the invite's tenant RLS, `jobs_finish` pattern) |
| ADR-0013 amendment: platform key for TOTP seeds and recovery-code keyed hash; rotation; where it lives (local dev vs KMS) (G2) | ADR-0013 A1.1–A1.4 |
| G6 option written up; choice to the Owner as a STATUS decision row | ADR-0013 A1.8 + the row text below (STATUS is claude-orch's file) |
| Status PROPOSED | Both amendment headers + README |

## Decision row for STATUS (claude-orch to add — I may not edit STATUS)
| # | Decision | Blocks | Where |
|---|----------|--------|-------|
| new | **G6 — deleting one person's data from backups:** A expiry window (365 days today) · B per-person keys · **C hybrid: expiry window + deletion ledger replayed after any restore, cut monthly retention if the lawyer's Q7 answer needs it (recommended)** | Privacy center / DSR (Phase 2 wave 2), AC-A4 backup half | decisions/ADR-0013 A1.8 |
| new | Accept ADR-0002 A2 and ADR-0013 A1 (PROPOSED) | T-0091, T-0093 | decisions/ADR-0002, ADR-0013 |
| new | O1 — separate `app_auth` login role for identity writes (recommended before the first external tenant) | none for v1 | decisions/ADR-0002 A2.6 |

## Defaults I chose (recorded so nobody has to guess)
| Item | Default | Why |
|------|---------|-----|
| Pre-tenant security event retention | 90 days | Long enough for incident review; IP is personal data (PDPL minimisation) |
| Throttle keys | HMAC of normalized e-mail / IPv4 /32 + /24 / IPv6 /64 | No plaintext e-mail or IP in counters; subnet key catches spraying |
| Login ticket TTL / attempts | ≤ 5 min / 5 attempts | T-0040 §5 values |
| Invites | tenant-owned, not global | Keeps role codes and inviter under RLS |
| Platform keys | 3 keys, one per purpose; own KMS key per env | No key used for two purposes; tenant-key operations cannot touch identity keys |
| `identity-enc` rotation | 12 months or on suspicion | Same cadence as KMS automatic rotation |
| Recovery-code regeneration after a MAC-key rotation | forced at next login after 90 days | MACs cannot be re-keyed without the codes |
| Card handling | Card file **not** moved in this PR | The card exists only on `orch/phase2-wave1-fixes` (PR #172). Moving it here would create a second copy. Evidence is in this report and the PR body; claude-orch moves the card |

## Risks and what I did not do
- **R1** (A2.2): arbitrary SQL as `app_user` can drive identity state; the DB cannot verify passwords. Narrowed by O1.
- No code or SQL written: this is design text. claude-db owns signatures in T-0091; claude-security reviews T-0091
  against A2.3/A2.5.
- AWS KMS details (encryption context, key policy, `kms:ViaService`) are to be checked by claude-devops against
  current AWS docs when the key is created.
- Backup retention facts read from `infra/envs/production/main.tf` on `origin/main` (daily 35 d, monthly 365 d,
  RDS backup retention 35 d). Not checked on a live account (none exists).
- Exploit-level detail: none in this design; nothing added to the private repo.
