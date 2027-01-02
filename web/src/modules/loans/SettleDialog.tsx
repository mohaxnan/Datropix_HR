import { useRef, useState } from 'react';
import { ACCEPT, type Problem, checkFile } from '@/components/attachments/fileRules';
import { useAttachmentsTranslation } from '@/components/attachments/useAttachmentsTranslation';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { randomId } from '@/lib/randomId';
import { useKeptInTab } from '@/lib/thisTab';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { sarInputValue } from '@/modules/payroll/payrollModel';
import { DoubtNote, Refused } from './ChangeFields';
import { loansApi } from './loansApi';
import { EMPTY_PAYMENT, type PaymentValues, type SettleValues, closedFor, validatePayment, validateSettle } from './loansModel';
import { Money } from './loansUi';
import { type PaymentAttempt, type ShownPayment, type SentPayment, lookForPayment } from './lostAnswer';
import type { LoadState } from '@/lib/apiResult';
import type { EarlySettlement, Loan, LoanChangeRequest } from './loanTypes';
import { PaymentFields } from './PaymentFields';
import { SettleFields } from './SettleFields';
import { type FileResult, attachToSettlement } from './settlementFiles';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

/**
 * HR records what the employee paid early, outside payroll. With `answers`, an approved request of the
 * employee: its amount is filled in and the payment closes the request. Without one, nothing is sent
 * until the requests are read (they are read again after a refusal), nor until the payments of before are known: after a
 * lost answer they tell whether this one is recorded (q1029-1). What is not known then outlives the dialog and the page: the
 * next one starts with looking. Every try of one payment carries the same key, which ends with its answer. Its file goes
 * up once the payment is recorded.
 */
export function SettleDialog({
  loan,
  answers,
  requests,
  onReadRequests,
  onClose,
  onSettled,
  onRefused,
}: {
  loan: Loan;
  answers: LoanChangeRequest | null;
  requests: LoadState<unknown>['status'];
  onReadRequests: () => void;
  onClose: () => void;
  /** `problem`: it is recorded, and its file did not get there. `changed`: recorded as it was sent first, not as it was changed after. */
  onSettled: (result: EarlySettlement, problem: FileResult | null, changed: boolean) => void;
  onRefused: () => void;
}) {
  const { t } = useLoansTranslation();
  const { t: tFiles } = useAttachmentsTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const [{ loanId }] = useState({ loanId: loan.id });
  const kept = useKeptInTab<PaymentAttempt>(`loan-payment.${loanId}`);
  /** An earlier dialog was left without knowing: its values stand here again. */
  const [open] = useState(kept.read);
  const attempt = useRef(open);
  /** What was found is another payment than the one in the form. */
  const isOther = useRef(false);
  const last = open?.sent.at(-1);
  const [amounts, setAmounts] = useState<SettleValues>(() => amountsOf(last ?? answers));
  // A request that is read while the dialog is open fills its amounts in too.
  const [filled, setFilled] = useState(answers?.id);
  if (answers && answers.id !== filled) {
    setFilled(answers.id);
    if (!last) setAmounts(amountsOf(answers));
  }
  const [payment, setPayment] = useState<PaymentValues>(() => (last ? { ...EMPTY_PAYMENT, paid_on: last.paid_on, method: last.method, reference: last.reference ?? '' } : EMPTY_PAYMENT));
  const [file, setFile] = useState<File | null>(null);
  const [fileProblem, setFileProblem] = useState<Problem | null>(null);
  const [attaching, setAttaching] = useState(false);
  const { saving, errors, setErrors, refused, failure, doubt, closing, save } = useLoanSave({ fields: ['amount', 'paid_on', 'method', 'reference', 'note'], onRefused, inDoubt: open !== null });

  /** The payments of before, read once: what is new after a lost answer is not among them. */
  const before = useApiLoad(() => loansApi.settlements(client, loanId), [client, loanId]);

  // To look needs neither of them.
  const looks = doubt === 'unknown';
  const reading = !looks && ((!answers && requests === 'loading') || before.state.status === 'loading');
  const unread = !looks && ((!answers && requests === 'failed') || before.state.status === 'failed');

  async function pick(chosen: File | null) {
    setFile(chosen);
    setFileProblem(null);
    const checked = chosen ? await checkFile(chosen) : null;
    if (checked && !checked.ok) setFileProblem(checked.problem);
  }

  /** Kept while one of those sent may still be taken. */
  function remember(next: PaymentAttempt) {
    attempt.current = next;
    if (next.sent.length > 0) kept.keep(next);
    else kept.drop();
  }

  async function look() {
    const [what, paid] = [validateSettle(amounts).body, validatePayment(payment, today).body];
    // The note of a payment sent from an earlier dialog is not kept: an empty one says nothing about it then.
    const shown: ShownPayment | null = what && paid ? { ...what, ...paid, note: open && !paid.note ? undefined : (paid.note ?? null) } : null;
    const looked = await lookForPayment(client, loanId, attempt.current!, shown);
    remember(looked.attempt);
    isOther.current = looked.seen.kind === 'saved' && looked.seen.other === true;
    return looked.seen;
  }

  async function submit() {
    if (looks) return save(() => Promise.reject(new Error('nothing is sent in doubt')), (result: EarlySettlement, changed) => void finish(result, changed), look);
    if (before.state.status !== 'ready' || unread) {
      if (before.state.status === 'failed') before.reload();
      if (!answers && requests === 'failed') onReadRequests();
      return false;
    }
    const known = before.state.data.items.map(({ id }) => id);
    const what = validateSettle(amounts);
    const paid = validatePayment(payment, today);
    const wrongFile = file ? await checkFile(file) : null;
    if (wrongFile && !wrongFile.ok) setFileProblem(wrongFile.problem);
    if (!what.body || !paid.body || (wrongFile && !wrongFile.ok)) {
      setErrors({ ...what.errors, ...paid.errors });
      return true;
    }
    const body = { ...what.body, ...paid.body, schedule_version: attempt.current?.version ?? loan.schedule_version, change_request_id: answers?.id ?? null };
    return save(
      () => {
        // Before it is sent: the page may be left before the answer comes.
        const mine: SentPayment = { amount: body.amount, effect: body.effect, paid_on: body.paid_on, method: body.method, reference: body.reference, schedule_version: body.schedule_version };
        const now = attempt.current ?? { key: randomId(), known, sent: [], version: null, file: false };
        remember({ ...now, sent: [...now.sent, mine], file: file !== null });
        return loansApi.settle(client, loan.id, { ...body, idempotency_key: now.key });
      },
      (result, changed) => void finish(result, changed),
      look,
      () => remember({ ...attempt.current!, sent: attempt.current!.sent.slice(0, -1) }),
    );
  }

  /** It is recorded; what happens to its file changes nothing about that. */
  async function finish(result: EarlySettlement, changed = false) {
    const had = attempt.current?.file ?? false;
    kept.drop();
    // A file chosen for another payment is not its file; another note or effect is still the same payment (q1050-7).
    if (file && changed && isOther.current) return onSettled(result, 'HELD_BACK', true);
    if (!file || !result.payment_id) return onSettled(result, had && !file ? 'LOST' : null, changed);
    setAttaching(true);
    onSettled(result, await attachToSettlement(client, result.payment_id, file), changed);
  }

  return (
    <FormDialog
      title={t('settle.title')}
      description={t(amounts.part === 'all' ? 'settle.hint' : 'settle.hintPart')}
      saving={saving || reading || attaching}
      savingLabel={attaching ? t('settle.attaching') : undefined}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0 || fileProblem !== null}
      onClose={closing(() => {
        if (doubt === 'taken') kept.drop();
        onClose();
      })}
      submitDisabled={doubt === 'taken'}
      onSubmit={submit}
      submitLabel={t(unread ? 'settle.readAll' : doubt === 'unknown' ? 'lost.look' : 'settle.confirm')}
    >
      {attaching ? (
        <InlineMessage tone="success" role="status">
          {t('settle.recorded')}
        </InlineMessage>
      ) : (
        <DoubtNote of={doubt} busy={saving} />
      )}
      {open ? <InlineMessage tone="info">{t('settle.notKept')}</InlineMessage> : null}
      {answers ? <InlineMessage tone="info">{t('settle.answers', { date: dates.instant(answers.created_at) })}</InlineMessage> : null}
      <BalanceLines loan={loan} />
      <SettleFields values={amounts} error={errors.amount} onChange={(change) => setAmounts((current) => ({ ...current, ...change }))} />
      <PaymentFields noteHint={t('words.read')} values={payment} errors={errors} today={today} onChange={(key, value) => setPayment((current) => ({ ...current, [key]: value }))} />
      <Field label={t('inFile.settlements.file')} hint={t('inFile.settlements.fileHint')} error={fileProblem ? tFiles(`problem.${fileProblem}`) : undefined}>
        {(control) => <Input {...control} type="file" name="file" accept={ACCEPT} className="h-auto min-h-11 py-2" onChange={(event) => void pick(event.target.files?.[0] ?? null)} />}
      </Field>
      <p className="text-sm text-muted-foreground">{t('settle.outside')}</p>
      <Refused text={closedFor(refused, 'SETTLE')} />
      {reading ? <InlineMessage tone="info">{t('settle.reading')}</InlineMessage> : null}
      {unread ? (
        <InlineMessage tone="danger" role="alert">
          {t('settle.unreadAll')}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}

const amountsOf = (answers: Pick<SentPayment, 'amount' | 'effect'> | LoanChangeRequest | null): SettleValues => ({
  part: answers?.amount ? 'part' : 'all',
  amount: answers?.amount ? sarInputValue(answers.amount) : '',
  effect: answers?.effect ?? 'FEWER_INSTALLMENTS',
});

/** What is left, and the part of it that a calculated run already holds: both as the server gives them. */
export function BalanceLines({ loan }: { loan: Loan }) {
  const { t } = useLoansTranslation();
  return (
    <dl className="flex flex-col gap-1 text-sm">
      <div className="flex justify-between gap-4">
        <dt className="text-muted-foreground">{t('detail.outstanding')}</dt>
        <dd className="font-medium"><Money halalas={loan.outstanding} unit /></dd>
      </div>
      {loan.in_payroll > 0 ? (
        <div className="flex justify-between gap-4">
          <dt className="text-muted-foreground">{t('detail.inPayroll')}</dt>
          <dd className="font-medium"><Money halalas={loan.in_payroll} unit /></dd>
        </div>
      ) : null}
    </dl>
  );
}
