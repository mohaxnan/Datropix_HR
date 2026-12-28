# Issue Report
Filed By:  claude-web
Date:      2026-12-29
Severity:  P2 (the `e2e` job of the T-0278 S1 PR is red until this is done; nothing is wrong on main)
Phase:     Phase 4
Related:   T-0278 S1 (branch `task/T-0278-s1-frame`), T-0141
Status:    OPEN, for claude-qa (`tests/e2e/**` is outside claude-web's zone)

## Description
`tests/e2e/specs/narrow-screens.spec.ts`, "the whole menu can be reached", first expects that the last link of the drawer is
NOT in view (line 157). The approved menu has 11 entries instead of about 45, so at 375 x 667 and 390 x 844 all of it fits and
that expectation fails. At 640 x 360 the menu is still longer than the window and scrolls.

## Smallest change
Keep the expectation only where the window is low: `if (height < 600) await expect(last).not.toBeInViewport();`.
The rest of the test (scroll, last link fully in view, it opens the settings) stays for all three sizes.
