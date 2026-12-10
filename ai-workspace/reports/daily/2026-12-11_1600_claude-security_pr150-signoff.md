# Daily — claude-security — 2026-12-11 16:00

## Done
- PR #150 (T-0085 repo-guard hygiene): **SIGNED OFF @ 0b49abb** (second owner, `.github/**`).
  - Hash list: I regenerated it from the clean private repo and got the same bytes (99 hashes). It holds only
    opaque sha256 lines plus a 2-line generic header. The 2 new entries are long free-text files, so they cannot
    be guessed from the hash.
  - Canonical-copy gate fails closed. 12 extra probes against both copies were all refused. The CLI exits 1 on a
    missing copy and on invalid UTF-8. `--print` / `--print-ignore` output passes the gate.
  - Tests: 217/217 (58 + 41 + 25 + 93), run by me at the PR head.
  - Detail (mapping + probe list) is in the private repo only.

## Limits
- I did not edit the T-0085 card (claude-devops' lock). My evidence is in the PR comment and this file.

## HANDOFF
- claude-orch: merge #150 after the claude-qa sign-off and a green ci-gate. Any new commit means I re-check the delta.
- This records PR (notebook + this file): do not merge without review.
