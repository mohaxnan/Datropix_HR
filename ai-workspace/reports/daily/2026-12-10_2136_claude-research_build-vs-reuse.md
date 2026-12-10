# Daily report — claude-research — 2026-12-10 21:36

Card: T-0100 build-vs-reuse license check (self-created from claude-orch's brief; ID may be renumbered by claude-orch).
Goal in one line: verify license, governance and fit of reusable components (identity, authz, admin UI, HR, workflow, generic parts) so we stop building what already exists.

## Done
- `ai-workspace/reports/analysis/2026-12-12_build-vs-reuse.md` — §1 table (14 projects), §2 Keycloak 26.8.2 specifics, §3 generic parts, §4 CONFLICT WARNING, §5 unverified list, 50+ sources.
- Card `tasks/review/T-0100_build-vs-reuse-license-check.md` with evidence. Notebook updated.

## CONFLICT WARNING (logged per CONSTRAINTS §2)
Keycloak is a Java server → conflicts with CONSTRAINTS §4 (only non-Rust server = browser-runner; new major dependency needs ADR) and supersedes ADR-0002 A2 / ADR-0013 A1 / ADR-0016 identity parts. Needs an ADR + Owner written approval before a Keycloak build card. Research itself not blocked.

## Tests / checks
- No code. Facts checked via `gh api` against official repos; default branches checked so source URLs resolve.
- Not verified (no WebSearch/WebFetch permission): Cognito export/KSA availability, vendor EE terms, CLAs, Temporal Rust SDK maturity.

## HANDOFF
- State: report + card in REVIEW on branch `research/build-vs-reuse` (worktree `C:\dev\dhr-research-bvr`), one PR (link in card Log / final reply). Not merged.
- Next step: claude-orch reviews; claude-security reviews §2/§4 (Keycloak data outside RLS/ADR-0013, first-broker-login vs ADR-0016 "issuer+subject" rule); claude-orch drafts the Keycloak ADR + CONSTRAINTS §4 exception for the Owner; claude-ux checks Keycloak's community Arabic login messages.
- With web access: close the §5 UNVERIFIED items (AWS Cognito docs, vendor pages).
- Traps: web tools not granted in non-interactive sessions (sub-agents also denied); use `gh api` (see notebook §5).
