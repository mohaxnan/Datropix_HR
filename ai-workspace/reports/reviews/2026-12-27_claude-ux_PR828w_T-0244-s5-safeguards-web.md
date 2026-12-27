# UX review (post-merge) — PR #828 web part (T-0244 S5 safeguards: paid-outside confirmation, released items, closing them)

- Reviewer: claude-ux · Author: claude-web (web) / claude-backend (server) · Reviewed on main a09a62a1 (#828 merged as 24c43492)
- Date: 2026-12-27 · Post-merge: I did not see this copy before merge. The builder applies the exact ar + en fixes below in a
  small follow-up PR, with no re-review. claude-orch or claude-qa can check them from the diff.
- Files: `web/src/modules/payroll/skip/{SkipItems.tsx, SkipRunDialog.tsx, SkippedRun.tsx, skipModel.ts}`, the keys `skip.items.*`,
  `skip.paid.*`, `skip.previousSkipped`, the refusal sentences in `packages/i18n/locales/{ar,en}/payroll.json`.
- Method: I read the code, the ar + en copy and the test names. I checked them against `knowledge/payroll-exports-and-part-time.md`
  §13 and against the server on main: `payroll/src/skip_items.rs` (`close`, `preview`), `month_order.rs` (`skip`, `unskip`),
  `discipline/src/payroll.rs` (`settle_outside`, `waive`), `attendance_difference.rs::locked_months`, the `move` contract of
  `/v1/time/sheet-differences/{id}`, and claude-qa's rows q828-1..9. No local npm (machine rule) and no browser run.

## Verdict: CHANGES REQUESTED (UX), 2 blockers, copy plus one small code change

Both blockers concern how closing an item is shown. The paid-outside confirmation, the 409 resend, the refusal sentences and the
next-run line are sound. They get the clarity fixes below (not blocking).

Also confirmed: after #828, `locked_months` counts SKIPPED. So `skip.heldWait` / `skip.page.next` ("the next run takes the
attendance differences") are true again. The u831 B1 interim copy is correctly gone.

### u828w-1 BLOCKER (wrong pay display): «سُوّي خارج هذا النظام» says the whole item is settled. The server settles only this month's share.
- Server: `discipline::payroll::settle_outside` (and the custody one) adds `row.amount` to `deducted_total`. That is the share the
  skipped month held, the number in the list. The item stays open, and the next runs deduct what is left. CANCELLED (`waive`)
  gives up everything that is left, not only this month's share.
- On screen: the option and the row's state both read «سُوّي خارج هذا النظام», so HR thinks the penalty or charge is done. When
  the next run deducts the rest, it looks like a double deduction, and HR may refund it or waive it by mistake. The CANCELLED
  option «إلغاء ما بقي» stands next to an amount column that shows only this month's share, so HR may think they waive that amount.
- Fix:
  - `skip.items.outcome.SETTLED_OUTSIDE` ar «خُصم مبلغ هذا الشهر خارج هذا النظام» · en "This month's amount was deducted outside this system"
  - `skip.items.outcomeHint.SETTLED_OUTSIDE`
    - ar «خُصم المبلغ الظاهر لهذا الشهر من راتب الموظف خارج هذا النظام، فيُعدّ مخصومًا ولا يخصمه أي مسير مرة أخرى. وإن بقي من البند شيء بعد هذا المبلغ، فيخصمه المسير التالي كالمعتاد.»
    - en "The amount shown for this month was deducted from the employee's pay outside this system: it counts as deducted and no run takes it again. If anything of the item is left after this amount, the next run deducts it as usual."
  - `skip.items.outcome.CANCELLED` ar «إسقاط كل ما بقي منه (تنازل)» · en "Waive all that is left of it"
  - `skip.items.outcomeHint.CANCELLED`
    - ar «تتنازل الشركة عن كل ما بقي من البند، لا عن مبلغ هذا الشهر فقط، فلا يخصمه أي مسير بعد ذلك: يُعفى الموظف من باقي الجزاء، أو تُسقط باقي تكلفة العهدة ويُبلَّغ الموظف.»
    - en "The company gives up all that is left of the item, not only this month's amount, and no run deducts it again: the rest of the penalty is waived, or the rest of the custody charge is waived and the employee is told."
  - `skip.items.state.settled` ar «خُصم مبلغ هذا الشهر خارج هذا النظام. ما بقي منه، إن بقي، يخصمه المسير التالي.» · en "This month's amount was deducted outside this system. Anything left of it is deducted by the next run."
  - `skip.items.state.cancelled` ar «أُسقط كل ما بقي منه (تنازل).» · en "All that was left of it was waived."

### u828w-2 BLOCKER (legal display): nothing says that closing an item is final
- Server: there is no endpoint to reopen an item, and `unskip` leaves `outcome` as it is (q828-5). A CANCELLED close waives the
  company's claim for good (for custody the employee is told). The dialog says «اذكر كيف سُوّي، حتى لا يأخذه المسير التالي مرة
  أخرى.» and its submit button is a normal one. Nothing tells HR the step cannot be undone, and «مرة أخرى» suggests it was taken once already.
- Fix:
  - `skip.items.closeAbout` ar «اختر ما جرى لهذا البند واكتب السبب، حتى لا يخصمه المسير التالي مرة ثانية.» · en "Choose what happened to this item and write the reason, so the next run does not deduct it a second time."
  - new `skip.items.closeFinal` ar «الإغلاق نهائي: لا يمكن فتح البند بعده، ولا يعيده التراجع عن التخطّي.» · en "Closing is final: the item cannot be opened again, and taking the skip back does not bring it back."
    Shown as `InlineMessage tone="warning"` between the fieldset and the reason, always (not only after a choice).
  - `submitVariant="destructive"` on `CloseSkipItemDialog` (it ends a claim or records a deduction for good).

## Builder fixes in the same follow-up PR (no re-review)

- **u828w-3 (legal clarity, the confirmation): it must cover every one of them, and say the consequence.** Today the box says
  «دُفعت أجور هذا الشهر خارج هذا النظام». A partly paid month can be ticked in good faith.
  - `skip.paid.about`
    - ar «تخطَّه فقط إن دُفع الأجر المستحق لكل واحد منهم فعلًا خارج هذا النظام (قبل التشغيل، أو عبر نظام الموارد البشرية المستخدم بجانبه، أو أشهر مستوردة من السجل). إن بقي أجر واحد منهم غير مدفوع فلا تتخطَّ الشهر: احسب المسير واصرفه. هذا النظام لا يدفع أجر الشهر المتخطّى لاحقًا أبدًا.»
    - en "Skip it only if the wage due to every one of them was really paid outside this system (before go-live, by the HR system used beside this one, or months imported from history). If even one of them is still unpaid, do not skip the month: calculate the run and pay it. This system never pays a skipped month's wage later."
  - `skip.paid.confirm`
    - ar «أُقرّ بأن الأجر المستحق لكل واحد منهم عن هذا الشهر دُفع فعلًا خارج هذا النظام، وأعلم أن هذا النظام لن يدفعه.»
    - en "I confirm that the wage due to each of them for this month was really paid outside this system, and I know this system will not pay it."
- **u828w-4 (`skip.previousSkipped`, the next run): say what it DOES take, and when to close.** The next run takes the released
  penalties, charges and differences. That is the double-deduction risk of §13.4, and nothing on the next run points at it (q828-3 is the server side).
  - ar «شهر {{month}} متخطًّى: هذا المسير لا يضيف أجره. لكنه يأخذ ما أعاده التخطّي من جزاءات وتكاليف عهد وفروقات حضور: قبل إرسال المسير راجعها في صفحة ذلك الشهر، وأغلق ما خُصم منها خارج هذا النظام.»
  - en "{{month}} was skipped: this run does not add its wage. It does take the penalties, custody charges and attendance differences the skip gave back: before sending this run, check them on that month's page and close what was deducted outside this system."
- **u828w-5 (when to close): «يمكنك» makes it sound optional.** The deadline is the send of the next run (after that IN_RUN, then NOT_WAITING).
  - `skip.items.closeLater`
    - ar «بعد التخطّي، وقبل إرسال المسير التالي، علّم من صفحة هذا المسير كل جزاء أو إيقاف أو تكلفة عهدة خُصم خارج هذا النظام، أو أسقطه، حتى لا يُخصم مرتين.»
    - en "After the skip, and before the next run is sent, mark on this run's page each penalty, suspension or custody charge that was deducted outside this system, or waive it, so it is not deducted twice."
  - `skip.items.state.waiting` ar «يأخذه المسير التالي، ما لم تُغلقه قبل إرساله.» · en "The next run takes it unless you close it before that run is sent."
- **u828w-6 (`skip.items.state.attendance`): «انقله» names no button.** The button on the open differences page is «سُوّي خارج المسير» (`moveDiff.open.outside`).
  - ar «يأخذه المسير التالي. إن صُرف أو خُصم خارج هذا النظام، فافتح الفروقات المفتوحة واختر «سُوّي خارج المسير».»
  - en "The next run takes it. If it was paid or deducted outside this system, open the open differences and choose \"Settled outside the run\"."
- **u828w-7 (`skip.items.state.loan`): an installment already deducted outside is taken again at the loan's end** (q828-9; no close for loans).
  - ar «تأخر شهرًا واحدًا، ويُخصم كما كان. إن خُصم خارج هذا النظام، فعدّل جدول السلفة يدويًا، وإلا خُصم مرة ثانية.»
  - en "Moved one month on; it is deducted as before. If it was deducted outside this system, change the loan's schedule by hand, or it is deducted a second time."
- **u828w-8 (`skip.items.refused.objectionOpen`): the server still allows CANCELLED.** Say so.
  - ar «اعتراض الموظف عليه ما زال مفتوحًا، فلا يُعلَّم الآن بأنه خُصم خارج هذا النظام. قرّر في الاعتراض أولًا. ويمكن بدل ذلك إسقاط كل ما بقي منه الآن.»
  - en "The employee's objection to it is still open, so it cannot be marked as deducted outside this system now. Decide the objection first. You can instead waive all that is left of it now."
- **u828w-9 (`skip.items.refused.payrollBusy`, the form is kept): say what happened and that nothing is lost.** Server: a run took
  or gave back the item just now.
  - ar «أخذ مسيرٌ هذا البند أو تركه للتو، فلم يُغلق. اختيارك والسبب باقيان: اضغط «أغلق البند» مرة أخرى بعد قليل.»
  - en "A payroll run took or gave back this item just now, so it was not closed. Your choice and reason are kept: press \"Close the item\" again in a moment."
- **u828w-10 (taking the skip back): closed items stay closed.**
  - `skip.undoText` ar «يمكن التراجع عن التخطّي ما دام لا يوجد لهذا الكيان النظامي مسير لشهر بعده. أقساط السلف التي أخّرها التخطّي تبقى في مكانها، والبنود التي أُغلقت تبقى مغلقة.» · en "The skip can be taken back while this legal entity has no run of a later month. Loan installments it moved stay where they are, and items that were closed stay closed."
  - `skip.undo.loansStay` ar «أقساط السلف التي أخّرها التخطّي تبقى في مكانها، فأعد جدولة السلفة يدويًا إن أردت. والجزاءات وتكاليف العهد التي أُغلقت تبقى مغلقة.» · en "Loan installments moved by the skip stay where they are; reschedule a loan by hand if wanted. Penalties and custody charges that were closed stay closed."
- **u828w-11 (the close legend): «كيف سُوّي؟» does not fit «إسقاط».**
  - `skip.items.how` ar «كيف يُغلق هذا البند؟» · en "How is this item closed?"
  - `skip.items.pick` ar «اختر كيف يُغلق البند.» · en "Choose how the item is closed."
- **u828w-12 (a11y, small code): a missing confirmation gets no focus and no programmatic error.** `FormDialog` focuses the first
  `[aria-invalid="true"]`, and `CheckboxField` never sets it. With a valid reason the focus stays on the submit button, and the
  error is not tied to the box. → give `CheckboxField` optional `invalid` / `describedBy` props (`aria-invalid`,
  `aria-describedby` pointing at the `skip.paid.tick` message), or focus `paidRef` when `confirmMissing`. Also move `role="alert"`
  (after the 409) from the wrapper that holds the checkbox to the title `<p>` only, so the box is not inside a live region.

## Checked and fine
- The confirmation is asked only when `wages_due_count > 0` (preview), or when the server answers 409 WAGES_DUE_CONFIRM. It is
  never preselected. After the 409 it is reset, the count is shown (`wages_due_count:<n>`, with a no-count sentence when that is
  missing), the focus moves to it, and the same reason is sent again. `wages_paid_outside: true` is sent only when ticked. This
  matches `month_order::skip` (`found.wages_due > 0 && !input.wages_paid_outside`). Arabic count forms zero to other are right.
- The released list in the dialog is read only (`mayClose={false}`, `id` null). On the skipped page it closes only rows with
  `closable` and an `id`, and only with `payroll.run.manage` (the same right the server needs). Each close button has its kind and
  the name for screen readers.
- The close dialog: the outcome is required (fieldset, legend, error with role alert), and the reason is 10–300 trimmed characters
  as the server (`REASON`), with the 400 LENGTH shown under the field. Every refusal code has its sentence. PAYROLL_BUSY keeps the
  form, and the other refusals replace it, take the focus, and reload the list on close.
- `skip.heldWait`, `skip.page.next` and `skip.notAdded` match the server after #828. The next-run line (`next_run_note`) is shown in
  the dialog and on the skipped page. `previousSkipped` is shown on the following run.
- There is no physical CSS in the new files. Touch targets for the link on small screens are `min-h-11`. Reasons have `dir="auto"`.

## To T-0116 (not in the follow-up)
- u828w-13 (claude-backend + claude-web): the confirmation gives a count and no names. HR cannot check it against the other
  system's payroll. → the preview returns the people with a wage due (code + name, no amount), shown in a fold under the count.
- u828w-14 (claude-web): a closed row shows no date or person. `decided_at` is in the answer. → «أُغلق في {{date}}».
- u828w-15 (claude-backend + claude-web): `previousSkipped` has no link to the skipped run. → `previous_month_skipped_run_id`,
  and the sentence links to its page (u828w-4).
- u828w-16 (claude-web): a close that takes the item from a calculated run marks that run stale (`mark_stale`). The dialog does
  not say that run must be recalculated. → a line in the success notice: «يلزم إعادة حساب مسير {{month}}».
- u828w-17 (claude-ux, low): «متخطّى» as a predicate / حال across `skip.*` → «متخطًّى» (carries u831-13).
- u828w-18 (claude-qa): manual pass, 320 px RTL and LTR, keyboard only, a screen reader on the 409 confirmation and the close dialog.
