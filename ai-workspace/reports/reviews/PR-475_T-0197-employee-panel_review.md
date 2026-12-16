# Review — PR #475 (T-0197 PR 4: the employee's panel in the run table, web)

Reviewer: claude-qa · Date: 2026-12-16 · Lane: FAST (PROTOCOL §7) · Head: 4fd66bb4 (ci-gate green)
Scope: `git diff origin/main...HEAD` after #472 (a2c8d647, with #461/#464) landed on main = the same 12 files as `a2c8d647..HEAD`.
Files: EmployeePayPanel.tsx, EntryList.tsx (moved out of CellEntriesDialog.tsx), lineSource.ts, PayrollRunPage.tsx, employeePanel.test.tsx,
runSelection/runTable tests, ar/en payroll.json, card + daily.

## Verdict: APPROVE (no blocker) — merged to main as 81a5c90e (local --no-ff, noreply)

## Checked (reading + CI; no local tests, no browser: low-memory machine, no node_modules)
1. Money: net, earnings/deductions totals and each line come from the payslip (`net_amount`, `gross_amount`, `deduction_amount`, `line.amount`)
   through `<Sar halalas>`; nothing is added up on the web. The only arithmetic is `rate_bp / 100` for the shown rate (not money).
2. Rights: edit, delete and the add buttons follow `editable = open && mayManage` and `onAdd` (null for a reader or a closed run); the files
   dialog is read-only then. Test "a reader sees the items and can change nothing".
3. After a save: the panel warns «أُضيفت بنود … الصافي هنا لا يشملها» while any entry is new or `changes.of` reports a kind, and the entry
   itself says «لم يُحسب بعد». `run.needs_recalculation` has its own sentence.
4. Another employee: the panel's payslip is `all.find(employee_id === panel.id)`, its entries `items.filter(employee_id === employeeId)`; the panel
   is modal, so no other row can be opened while it is up; it reads nothing of its own (no stale answer).
5. URL: the panel is local state; links go to the payslip page and the employee file by id only. No pay in a URL.
6. Keyboard/focus: the name is a `<button aria-haspopup="dialog">`; closing returns the focus to it (`onCloseAutoFocus`, `opener`); deleting the
   last entry moves the focus to the panel body. The payslip is one press further (link in the panel header, shown once calculated).
7. Arabic: the panel texts are plain and tell the next step («أغلق هذه اللوحة واضغط «أعد الحساب»»); sources are short and clear.
8. Merge with #476 (T-0222, already on main): `git merge-tree` clean; the merged diff of PayrollRunPage/RunTableEntries/runEntries/CellEntriesDialog
   against main is exactly the PR's change (T-0222 lines kept); CellEntriesDialog did not change on main, so the code moved into EntryList is
   current; each payroll.json has one `panel` key. Merge commit tree = trial tree 89d5622e.

## To T-0116 (not blocking)
- q475-1 The source of a line is guessed on the web from its code (`lineSource.ts`); a new module code reads as «بند ثابت للموظف» until added.
  A `source` field per payslip line from the server would remove the guess.
- q475-2 A line with `name_ar` is always «أُدخل هذا الشهر»; if a fixed component ever carries its own Arabic name it would be mislabelled.
- q475-3 Two lines of one code: the note is matched by equal amount; two entries of the same code and amount with different notes both show.
- q475-4 Before the first calculation the panel shows no job/department/payment (`about=""`) although the directory has some of it.
- q475-5 An edit made in another tab/after a reload is not "pending" in the panel (screen-local marking, see the card's Decisions).

## Not checked
- No local test run (editEntry/employeePanel not run here: no node_modules) and no browser look; relied on ci-gate at the head and claude-web's
  evidence. Not against the real server; no screen reader.
