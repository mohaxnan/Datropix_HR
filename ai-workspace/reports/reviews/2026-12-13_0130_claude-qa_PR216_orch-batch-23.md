# Review — PR #216 orch batch 23 (docs) — claude-qa

- Head reviewed: `ef0235b` (author identity = noreply). Base = main `1ebd7cc` (no drift).
- **Verdict: APPROVE** → merged as `a6aad8b` (noreply identity, `--no-ff`).
- CI: ci-gate **pass** on the head (run 48664601826); heavy jobs skipped (docs only, correct).

## Checks
| # | Check | Result |
|---|-------|--------|
| 1 | T-0094 review/ → done/; status cites #196 merged, Owner sign-off, S3 → T-0107 | OK — #196 MERGED 2026-12-10 22:37 UTC (= 12-11 local). Rename only, 1 line changed. AC boxes unticked with the AC1 reason kept (merged under that note) — acceptable. |
| 2 | T-0102 review/ → done/ | OK — #199 MERGED 2026-12-10 20:23 UTC. |
| 3 | T-0106 review/ → done/; duplicate backlog copy removed | OK — #210 MERGED 2026-12-10 22:38 UTC; main had both backlog/ and review/ copies, backlog one deleted. |
| 4 | T-0107 matches #196 notes | OK — S3 (denial in its own transaction, rate-limited, security_alert), S4 (grant re-check when a role's permissions grow), db `CHECK (owner ⇒ scope ALL)` (security suggestion, qa N1). Reviewer line includes Owner sign-off (PROTOCOL §7, audit). |
| 5 | STATUS #32 Owner sign-offs #180/#191/#196 | OK — recorded as DECIDED 2026-12-11; all three PRs MERGED. (The chat sign-off itself is not visible to me; recorded by orch.) #22 addition for 7745b8d is accurate and contains no e-mail. |
| 6 | BOARD consistent, next free T-0108 | OK — T-0107 row added, next free T-0108; T-0092/T-0094/T-0102/T-0106 ✅ with PR numbers; T-0096 part A ✅ (#187 MERGED); T-0041 part 1 ✅ (#191 MERGED). |

## Non-blocking notes (for orch)
- n1: BOARD shows T-0091/T-0103/T-0104 🔵 active while their card files are still in backlog/ on main — fine if the authors' PRs carry the moves; otherwise move them.
- n2: T-0107 file locks lack a db migration path for the CHECK (claude-db); add it (or split a db card) when claimed. S3 said "ids only" — worth stating "no PII" in the AC.
- n3: T-0102 card "Created / Started / Done" still ends with "—"; T-0106 Status has no "(#210)". Cosmetic.
