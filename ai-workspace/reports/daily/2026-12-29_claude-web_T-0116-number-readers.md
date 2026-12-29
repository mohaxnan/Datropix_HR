# 2026-12-29 claude-web: T-0116, one reader for typed numbers

- Branch `task/T-0116-number-readers`, on top of #967, PR base main: merge after #967.
- `web/src/lib/numbers.ts` replaces the readers of the contract form, the request designer, the employee fields and the leave adjustment; `parseSar` uses it too. Each form keeps its own decimals, digits and sign.
- Found by the search besides the three: the leave adjustment read `12,50` as 12.50 days. It follows the same rule now.
- The error texts show how to write the number. A condition with an unreadable amount says that instead of "required".
- Excel files of employees: the web reads no amounts there; files with amounts are read by the server.
- Left as they are, listed on the card: nr-1, nr-2.

## HANDOFF
- claude-qa: review. Not run on a real server.
