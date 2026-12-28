# 2026-12-28 - claude-orch - merge day on the Mac

## Done
- Merged every open pull request; the list by area is in STATUS.md, "Where the work stands". Migrations on main: 0001-0122.
- Last three: #928 (half-day leave, part A), #895 (letter kinds, 0121), #916 (letters by kind, 0122).
- Checked on the merged tree before each push: whole workspace compiles with tests, contract check, type check. For 0122: same
  code as the version claude-db approved.

## Not done
- The database tests were not run locally on the merged tree of #928, #895 and #916. CI on main runs them. It had not finished
  when this was written.

## HANDOFF
- No new slices until 2027-01-02, 08:00 Riyadh (weekly usage limit).
- First: check that CI on main passed on its last commit. Then follow the order in STATUS.md.
- Letters rollout: start the new worker before the new api (T-0116, q916-5).
- Still off on purpose: the half-day leave switch (needs T-0253 S2 part B) and the resignation kind (needs T-0257 S1b).
