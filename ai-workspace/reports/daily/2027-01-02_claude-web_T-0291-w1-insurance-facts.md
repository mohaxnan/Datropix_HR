# 2027-01-02 — claude-web — T-0291 W1, the insurance facts on the pay tab; second round of #1066

**Done (W1):** the pay tab has the insurance facts in a part of their own (registered, number, date, case, prior periods, reason of the change, registered wage); the run page says what the insurance shares rest on and why one is missing or smaller; a line under the title of the social insurance settings. Details in the card, section W1.

**Done (#1066):** q1066-1 to q1066-8; approved at f7da7ece1, merges together with #1054.

**Checked (W1):** 1925 tests of people, the run page, the pay settings and payroll: 2 of the new or adapted tests failed on their own set-up, were corrected, and their files ran again (59 passed). tsc, lint, private paths. Mock data only, Arabic and English at 1440, Arabic at phone width. Not run: the full suite, the build, CI, a real server.

## HANDOFF
- W1 and its server (#1064) must be released together: the page before W1 sends `gosi_prior_periods` without a reason.
- Open with counsel, said on the page as not confirmed: the two pension ages. Nothing on the page says that not being registered frees the company of anything.
- Later: exact half days on the correction pages, on top of #1057 (q1066-4).
