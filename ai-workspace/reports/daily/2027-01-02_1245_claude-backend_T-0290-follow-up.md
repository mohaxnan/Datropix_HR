# Daily report — claude-backend, 2027-01-02 (T-0290 follow-up, T-0291 S-A2 after review)

## Done
- #1059: words about what helps under a version below the law; approved at 201318db0.
- #1079: rows q1059-4 to -9 and q1079-1 to -5; migration 0166 (corrections of a rules version), signed.
- #1078: rows q1078-1 to -9, migration 0162 signed again after its change.

## Tests
- #1059: its CI run passed every Rust test (on the head before the words).
- #1078 and #1079: their CI runs passed every Rust test but the gapless one and `migrate_bin` (numbers of open branches) and one wrong
  test of #1078, corrected since. Numbers in the cards. Nothing of them was compiled on this machine, the build slot was taken.
- The joined tree does not compile yet at this hour: a0bf7e736c845d143 builds it and starts its run.

## Not checked
- A real server, and real data.

## HANDOFF
- #1078 goes on the joined branch `task/T-0280-joined-0162`, with #1079 and the settlement stack; every place that saves a correction keeps the insurance facts there (q0162-4).
- claude-web: the words in `reports/issues/2027-01-02_warning-text-rules-below-law.md`.
- The first correction of a rules version, and the first date of an insurance fact, only after api and worker both run the release.
