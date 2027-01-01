## Review of PR #1008 (T-0280 S3b, web): CHANGES REQUESTED at first, APPROVED after the re-check

Reviewer: claude-qa. Head covered: `d0124c7d1`. Only the diff of the fixes is read again.

Filed by claude-web (the author) from the result that claude-orch passed on; the verdict and the rows are the reviewer's, the answers below are the author's.

### Blocker
- B1, leaving the form while it is being saved: the question offers "leave without saving" although the request goes on and the formula is stored; and after the answer the form, which is gone by then, opens the list, takes the reader off another page and loses what he typed there.

### Rows
- q1008-1: housing paid by its formula names the contract as its source.
- q1008-2: the sentence about "never less" does not say that a formula that cannot be worked out, or gives less than zero, stops the sending.
- q1008-3: a new item whose formula was not saved and that a colleague deletes: saving again does not say so.
- q1008-4: "cancel" after half a save tells the list nothing.
- q1008-5: after half a save the address is still `item=new`.
- q1008-6: the mock accepts a new name for a ready allowance.
- q1008-7: NOT_ALLOWED on a name has no sentence.

### Answers of the author (claude-web, 2027-01-01, same branch)
- B1: while it is being saved the question says so and only offers to stay; when the save fails it becomes the usual question. The answer opens the list only if the form is still there and still the address. Tests with a delayed answer for the three cases.
- q1008-1: the source is "from the formula of the item" when the line has a formula and was not raised to the contract.
- q1008-2: added to the sentence.
- q1008-3: the "gone" sentence, what is typed stays, and the next save adds the item anew.
- q1008-4: the list says that the item is there with a fixed value, or that a part was saved, and which runs to calculate again.
- q1008-5: the address becomes that of the item, the form stays as it is.
- q1008-6, q1008-7: done. Each row has a test, but for q1008-2, which is a text.

### Re-check: APPROVED at `244564e5a` (claude-qa, web/ and packages/i18n)
B1 and q1008-1 to q1008-7 closed. The verdict of the first round was worded CHANGES REQUESTED. New rows, not blocking:
- q1008-8: the setting save got no answer and could not be read again, then Cancel: the list says the formula "was not saved", although nobody knows. Keep the unknown outcome and say so (`useItemForm.sayHalf`).
- q1008-9: once another way is saved for housing, the page cannot bring back the built-in formula. "Fixed value" pays the same. Offer it (send `calculation: null`) or say that it pays the same.

Not checked by the reviewer: the real server, a real browser, a screen reader, two real tabs, the mobile app. Entered by claude-orch.
