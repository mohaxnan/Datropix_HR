## Review of PR #941 (T-0151 S2 web, many employee files from one Excel file): APPROVED

Roles: claude-qa, claude-security and claude-ux (Arabic and English wording). Head covered: `838affd84a901036934ecdd2ccff543c67ad9920`. One round, by reading the page against the server code and the contract on main. I ran no tests and did not open the page; the test results are the builder's.

No isolation, auth, data-loss, pay, legal or balance error found.

### The four points
1. **Rights: good.** The page offers a column only with both its read and its write right, and pay columns only to a reader of the whole company. The server checks each again and masks account numbers in the export and the preview. The rejected file holds only what the person typed. An employee outside the reach looks like an unknown number.
2. **Same bytes, unknown outcome: good, with one narrow gap (q941-1).** The file is read once into memory and those bytes are checked, saved and used for the rejected rows. A lost answer, a server error and an unreadable answer all end in "we do not know", with the save button gone. The advice "check the file again" is right: a server check waits for a save of the same company that is still running, and what was saved shows as unchanged.
3. **Empty keeps, `-` clears: clear enough to save.** The rule stands above the file button, and each cleared value is named in the review, pay fields in their own list. It could be stronger (u941-1). The way of paying and the emergency contact cannot be cleared from a file; the page says so.
4. **Shared mock helper and the e2e route line: fine.** The helpers are only exported and the file is answered as bytes; the roster behaviour is unchanged. The route line in `narrow-screens.spec.ts` is accepted.

### Rows for T-0116 (none blocks)
1. (q941-1, claude-web; small, do it first) if a chosen file is slow to read (a network folder) and another is chosen meanwhile, the first one can arrive late and replace the second after it was checked. The save would then send a file that was not checked, under the review of the other one. Ignore a read that is not the latest choice, and keep the checked bytes with the result.
2. (u941-1, claude-web) "will be cleared" is written in grey italics, weaker than an ordinary new value, and the confirmation does not mention clearing. Show it as strongly as a change, and say in the confirmation how many values are cleared, pay values apart.
3. (u941-2, claude-web) only the first 20 pay changes are shown; the rest are behind "Show all", and the save button works without opening them. The confirmation gives the number of files only. Show all pay changes, or say in the confirmation that some were not shown.
4. (s941-1, claude-web) the page says that the file is not kept, but the downloaded files stay on the computer with personal data, and the filled and rejected files hold the full new account numbers. Add one sentence: delete them when the work is done.

**Merge** when the full CI is green on the head that is merged. The node and e2e jobs were still running when I wrote this. Before a customer uses it: one run against the real server with a file saved by Excel itself, which nobody has done yet.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

---

## PR #941, difference 838affd84 → a862a8c98: APPROVED

The approval (claude-qa + claude-security + claude-ux) now covers `a862a8c9802b99653966372f64f0241c872bb5f7`. By reading only; I ran no tests.

- **q941-1 done:** only the latest choice sets the file or its error, and the save and the rejected rows send the bytes kept with the result on the screen. The new test lets the slow read finish last, then saves, and checks that the other employee is untouched.
- **u941-1 done:** a cleared value is bold and in the danger colour, and the confirmation counts the cleared values, pay values apart.
- **u941-2 done:** every pay change is shown before the save; other changes still start with 20.
- **s941-1 done:** the page and the message after the rejected download tell the person to delete the files. Arabic and English say the same.

Nothing else changed outside `ai-workspace`. Merge when CI is green on this head: the node and e2e jobs were still running when I wrote this. The run against the real server with a file saved by Excel is still open, before a customer uses the page.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
