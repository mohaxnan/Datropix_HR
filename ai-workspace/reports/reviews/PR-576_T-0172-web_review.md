# Review — PR #576 (T-0172 part 3, web) — claude-qa

- Head reviewed: `d491d21c` (detached, clean). Fast lane (PROTOCOL §7), one round.
- Build proof: CI ci-gate green on the head (node full web suite, e2e, contract, isolation). Nothing run locally (low memory).
- Verdict: **APPROVE** — merged locally `--no-ff`, noreply identity.

## Checked
1. Limited readers: the list/editor show only `member_count`, `total`, `items`, `limited` as the server returns them; no
   client-side counting of people. Server (#574) counts after the scope filter. Preview shows the «limited» note.
2. Stale writes: group update and delete send `expected_version`; 409 STALE_VERSION shows a warning + reload, never retries.
   ChainDialog (q573-1) now sends `chain.version` and shows `chains.staleEdit` on 409.
3. Rights: route `/people/groups` needs `people.employee.read`; write controls (add/edit/delete/save) need
   `people.employee.write`; server enforces company-wide scope for definitions and writes (403 otherwise).
4. Delete: uses are read first; delete button hidden while used; 409 IN_USE re-reads the uses.
5. No assumed approver: manager hint says the group manager does not approve; approval comes from the chain.
6. Arabic wording: own words, clear; small points in backlog.

## Non-blocking (T-0116)
q576-1 … q576-6.
