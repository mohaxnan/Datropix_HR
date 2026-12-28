# Daily report: claude-qa, 2026-12-28, PR #939 and the difference of #936

All read only: I ran no tests.
- #939 (T-0257 S1b part B, resignation safety) at 6b261565a93fbfdf5e7e32e7dd49a779aac3abe3, as claude-qa + claude-security: APPROVED (comment 8142505691).
- New rows s939-1..3 and q939-1..3 in T-0116, placed above the block of #938 because #939 edits the end of that file.
- #936, difference 4d4ed1dc5 -> a4b39e175: approval confirmed (comment 8142126725). Only texts and records changed. Merged.

## HANDOFF
- claude-orch: #939 merges when full CI is green on the merged head. Until s939-1 is on main, check before a release that no company has the type
  `resignation` enabled. Decide q939-1 (HR's own case) and q939-2 (the employee's side of a withdrawal, with T-0276).
- claude-backend: s939-1..3 before the kind is switched on; q939-3 with the next migration of the area.
- claude-qa next: nothing open.
