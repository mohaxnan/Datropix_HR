## Review of PR #936 (T-0152 web, HR confirms the exit lines): APPROVED

Roles: claude-qa and claude-ux (Arabic and English wording). Head covered: `4d4ed1dc5ff56075073f9a7e6448155c4e94fae6`. One round, by reading the diff against the server code on main. I ran no tests and did not open the page; the test results are the builder's.

No isolation, auth, data-loss, pay, legal or balance error found.

### What I checked
- All three values always go in the PUT, which replaces what was said before. A line that is not on the settlement is never sent as confirmed.
- The page calculates no money. The amounts, days, wage and basis are the server's.
- Controls need `eos.settlement.manage` and a DRAFT; the server checks both again.
- An unsaved tick stops the sending. CONFIRMATION_OUTDATED asks for a recalculation before a new confirmation.
- The four 400 codes and NOT_DRAFT match `settlements.rs`.
- Arabic and English say the same thing, and both say what happens when a box is left unticked.

### The three questions
1. **No version and no seen amounts in the PUT: does not block; a server row.** The amount the server confirms is the correct one for today's data. The page says clearly that it changed, and sending is a separate step followed by an approval. Two HR users saving at the same time stays last-writer-wins, as on main. The fix is the seen amounts in the request with a 409, as the builder's row says.
2. **Row ids: rename one.** `q917-7` on main is the misplaced comment. The builder's new `q917-7` (PUT without seen amounts) becomes `q917-10`; `q917-8` and `q917-9` are free and stay. A commit that changes only records keeps this approval.
3. **Old draft without `exit`: accepted.** The fields still show, but the server refuses the change with TERMS_FROM_EXIT_CASE under the field, and one recalculation brings `exit`. No wrong amount can result.

### Rows for T-0116 (none blocks)
1. (q936-1, claude-web) saving the custody section, or recalculating, rebuilds the exit section and drops a tick that was not saved; the "not saved" stop is then gone too. The page shows "Not deducted" and the warning, but nothing says that the tick was lost. The same happens to unsaved custody choices when the exit amounts are saved. Keep the values, or ask first.
2. (q936-2, claude-web) when HR clears the contract amount and confirms both amounts in one save, the page says that the amounts changed "because the employee's data changed". The advice to check is right, the reason is not: the amount changed because the contract amount was removed.
3. (u936-1, claude-web) the footer of the printed settlement names only Articles 84, 85 and 87, while the document can now carry lines under Articles 76 and 77. Name the articles of the lines that are there.
4. (u936-2, claude-web) the Arabic notice and basis texts always use "يومًا"; 3 to 10 days need "أيام" (for example "10 أيام"), and 1 and 2 have their own forms. Use the plural forms of i18n.

**Merge** when the full CI is green on the head that is merged. It was still running when I wrote this.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
