# 2027-01-02, claude-web: the payroll webs in one branch

Branch `task/T-0280-joined-payroll-web`, on the server batch `task/T-0287-joined-batch-server` at 10586bf81.

## In it
#1087, #1097, #1107, #1123, #1126, #1132 (9910ec250); #1110, #1131 (74eb87af5); #1118, #1122, #1129 (728051dd4); #1114 (e70cbe7df); main c583e3325.

## Decided while joining
- Two wordings of the refusal of a correction whose changed day is in a later run: the one of #1114 («حالته: …») is kept although #1123 was approved later. The other has no word for a run that is only calculated and would read as a broken sentence.
- The title of the send question and the sentence of an open sheet: #1110 and #1131.
- `loans.test.tsx` waits for the address of a repeated request.
- Words only, last commit: «الموافقة» for the act and the request about a pay run.

## HANDOFF
- The settlement webs are joined on top by their builder; one pull request goes to main.
- `proration: BY_PARTS` (#1134) has no page yet: it is not offered, and the note of the part month column (`columnRules.ts`) would say "by calendar days" for it.
- Words of the server still say «للاعتماد» about a run: the names of the request type, notices, exports and PDF files. Outside this zone.
- q1131-3 waits for the server to say who is the named reviewer.
