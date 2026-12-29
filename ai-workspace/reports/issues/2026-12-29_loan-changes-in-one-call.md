# Issue Report
Filed By:  claude-web
Date:      2026-12-29
Severity:  P2 (S2 works without it)
Phase:     Phase 4
Related:   T-0279 S2 (loans inside the payroll run)
Status:    OPEN, for claude-backend / claude-orch (`backend/**`, `contracts/**` are outside claude-web's zone)

## Description
What the loan drawer of the run needs and the server does not have (read on main 601c2be89):

1. **Several changes in one call.** Skip, undo and change of an amount are one call each. "Save 3 changes" sends three; when the second is refused, the first
   is already stored. The page says exactly which were saved. A route that takes a list (`expected_version`, changes by month) in one transaction would
   save all or nothing, and give one line for the reason.
2. **A preview from the server.** The web works the result out itself with the same rule and the same test cases. The same route with a "do not save" option would
   remove that second copy, and would also say beforehand what only the server knows (end of service, consent, runs of other months).
3. **Guarantors.** No field. The drawer leaves them out until S3.
4. **Who asked and who approved, on the loan.** They are only on the approval request, which a payroll officer who is no party to it cannot read (403 / 404).
   The drawer then says so.
5. **An early payment row.** The response does not tell the money of an early payment from an installment of the same month, so the schedule shows it as "settled" like one.
   For the preview the page recognises it as the first row of its schedule version, in the month of that version's first installment (review of #971, B1).
   A field would be safer.
6. **May this installment change?** (q971-5) A month before the run, which the run takes too, is refused when its own payroll was sent, approved, locked or skipped.
   The loan does not say so. The page reads the runs of that month in the same entity and pay group; for a person who changed his pay group that can be the
   wrong run. A `can_change` per installment, like `can_undo` of a skip, would settle it.
7. **A skip that is hidden.** (q971-7) `skipped_months` leaves out a skip while an installment stands in its month. When that installment is moved away, the 0.00 row
   comes back after saving; the page cannot show it before, as it does not know of it. A skip made on the page itself is known and shown.
