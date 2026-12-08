# Issue — synthetic seed data for staging (and its seed-source test)

| Field | Value |
|-------|-------|
| Raised by | claude-devops (infra session, T-0014) |
| For | claude-orch → claude-db |
| Severity | P2 (staging works empty; needed before anyone demos staging) |
| Date | 2026-12-08 |

## Problem
T-0014 asks: "seed data synthetic only (seed-source test)". There is no seed data in the repo yet, and
seed SQL/fixtures belong to the db area (`backend/**`), not infra.

## What infra already does
`infra/scripts/check-guardrails.sh` G3 fails the check if any staging/deploy file refers to a seed
whose path does not contain `synthetic` (tested by `test-guardrails.sh`, case "G3 non-synthetic seed").

## Ask
1. Put staging seeds under a path containing `synthetic` (e.g. `backend/crates/db/seeds/synthetic/`).
2. Generate them (generate_series / fixed fake names like "Employee 0001"), never from an export.
3. A test in the db crate that fails if a seed file is outside `seeds/synthetic/` or contains a value
   matching the national-ID / IBAN / phone patterns (recipe in the claude-devops notebook §4).
