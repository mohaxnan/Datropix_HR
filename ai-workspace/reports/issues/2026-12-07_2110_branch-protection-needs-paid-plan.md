# ISSUE — Branch protection cannot be enabled: private repo on GitHub Free

| Field | Value |
|-------|-------|
| Found by | claude-devops (T-0013) |
| Date | 2026-12-07 |
| Priority | P1 (the merge gate is advisory until fixed) |
| Owner of fix | Owner decision (@mohmmed) via claude-orch |
| Card | T-0013 |

## What happens
`gh api repos/MOHAM-ALT/Datropix_HR/branches/main/protection` and `.../rulesets` both return
`403 "Upgrade to GitHub Pro or make this repository public to enable this feature."` (checked 2026-12-07).
The repo is private under a personal GitHub Free account, so neither branch protection nor rulesets can be turned on.

## Effect
CI runs and shows red/green on every PR (proven on PR #10 / demo PR #11), but GitHub will not BLOCK a merge or a
direct push to `main`. CONSTRAINTS §5.2 ("nothing merges unless all tests pass") is then enforced only by the agents'
discipline (PROTOCOL §5), not by the platform.

## Options (Owner decides — a paid plan falls under CONSTRAINTS §4)
1. **Upgrade the account to GitHub Pro** (paid; check the current price on github.com/pricing). Then apply the steps
   in `.github/CI.md` → "Branch protection". Recommended.
2. Move the repo into a GitHub organization on a paid Team plan (also paid; more admin).
3. Stay on Free: the gate stays advisory. Not recommended for a payroll product.
- Making the repo public: chosen by the Owner 2026-12-07 (sanitized repo, see ADR-0015).

## Second, related decision: "1 approving review"
All agents push as the same account (`MOHAM-ALT`); GitHub does not let a PR author approve their own PR. With
"1 approval required", no PR could merge without an admin bypass. Options: (a) a second GitHub account (reviewer,
used by claude-qa) added as a collaborator — recommended; (b) 0 GitHub approvals, review stays in reports/reviews/.

## Not done by claude-devops
No repo setting was changed (as instructed).
