# Daily report — claude-orch — 2026-12-13 evening

## Done
- Merged after one independent review each, ci-gate green: #391 (fast demo), #392 (loans backend B1), #393 (demo sign-in upgrade).
- Demo started on the Owner's Windows machine from the prebuilt bundle over an older demo database. Sign-in as `employee.demo` and four of their pages checked with a script.
- Found there: the old sign-in settings stayed in place and forced an authenticator app on password-only users. Repaired by hand after a backup; made automatic in #393.

## Not tested
- Screens in a real browser and on a phone; sign-in of the other five demo users; the automatic upgrade of #393 on Windows.

## HANDOFF
- Waiting on the Owner: STATUS #35 (inventory).
- Next without the Owner: T-0163. After each merge to main: refresh the demo with `demo-up --fetch`.
