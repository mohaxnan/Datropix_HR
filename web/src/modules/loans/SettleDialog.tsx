import { useRef, useState } from 'react';
import { ACCEPT, type Problem, checkFile } from '@/components/attachments/fileRules';
import { useAttachmentsTranslation } from '@/components/attachments/useAttachmentsTranslation';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { sarInputValue } from '@/modules/payroll/payrollModel';
import { DoubtNote, Refused } from './ChangeFields';
import { loansApi } from './loansApi';
import { EMPTY_PAYMENT, type PaymentValues, type SettleValues, closedFor, validatePayment, validateSettle } from './loansModel';
import { Money } from './loansUi';
import { type SentPayment, lookForPayment } from './lostAnswer';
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
 * lost answer they tell whether this one is recorded (q1029-1). Its file goes up once the payment is recorded.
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
  /** `problem`: it is recorded, and its file did not get there. */
  onSettled: (result: EarlySettlement, problem: FileResult | null) => void;
  onRefused: () => void;
}) {
  const { t } = useLoansTranslation();
  const { t: tFiles } = useAttachmentsTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const [amounts, setAmounts] = useState<SettleValues>(() => amountsOf(answers));
  // A request that is read while the dialog is open fills its amounts in too.
  const [filled, setFilled] = useState(answers?.id);
  if (answers && answers.id !== filled) {
    setFilled(answers.id);
    setAmounts(amountsOf(answers));
  }
  const [payment, setPayment] = useState<PaymentValues>(EMPTY_PAYMENT);
  const [file, setFile] = useState<File | null>(null);
  const [fileProblem, setFileProblem] = useState<Problem | null>(null);
  const [attaching, setAttaching] = useState(false);
  const { saving, errors, setErrors, refused, failure, doubt, save } = useLoanSave({ fields: ['amount', 'paid_on', 'method', 'reference', 'note'], onRefused });

  const [{ loanId }] = useState({ loanId: loan.id });
  /** The payments of before, read once: what is new after a lost answer is not among them. */
  const before = useApiLoad(() => loansApi.settlements(client, loanId), [client, loanId]);
  const sent = useRef<SentPayment[]>([]);

  const reading = (!answers && requests === 'loading') || before.state.status === 'loading';
  const unread = (!answers && requests === 'failed') || before.state.status === 'failed';

  async function pick(chosen: File | null) {
    setFile(chosen);
    setFileProblem(null);
    const checked = chosen ? await checkFile(chosen) : null;
    if (checked && !checked.ok) setFileProblem(checked.problem);
  }

  async function submit() {
    if (before.state.status !== 'ready' || unread) {
      if (before.state.status === 'failed') before.reload();
      if (!answers && requests === 'failed') onReadRequests();
      return false;
    }
    const known = new Set(before.state.data.items.map(({ id }) => id));
    const what = validateSettle(amounts);
    const paid = validatePayment(payment, today);
    const wrongFile = file ? await checkFile(file) : null;
    if (wrongFile && !wrongFile.ok) setFileProblem(wrongFile.problem);
    if (!what.body || !paid.body || (wrongFile && !wrongFile.ok)) {
      setErrors({ ...what.errors, ...paid.errors });
      return true;
    }
    const body = { ...what.body, ...paid.body, schedule_version: loan.schedule_version, change_request_id: answers?.id ?? null };
    return save(
      () => {
        sent.current.push({ ...paid.body!, amount: body.amount ?? loan.outstanding - loan.in_payroll });
        return loansApi.settle(client, loan.id, body);
      },
      (result) => void finish(result),
      () => lookForPayment(client, loan.id, known, sent.current),
    );
  }

  /** It is recorded; what happens to its file changes nothing about that. */
  async function finish(result: EarlySettlement) {
    if (!file || !result.payment_id) return onSettled(result, null);
    setAttaching(true);
    onSettled(result, await attachToSettlement(client, result.payment_id, file));
  }

  return (
    <FormDialog
      title={t('settle.title')}
      description={t(amounts.part === 'all' ? 'settle.hint' : 'settle.hintPart')}
      saving={saving || reading || attaching}
      savingLabel={attaching ? t('settle.attaching') : undefined}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0 || fileProblem !== null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(unread ? 'settle.readAll' : doubt === 'unknown' ? 'lost.look' : 'settle.confirm')}
    >
      {attaching ? (
        <InlineMessage tone="success" role="status">
          {t('settle.recorded')}
        </InlineMessage>
      ) : (
        <DoubtNote of={doubt} />
      )}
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

const amountsOf = (answers: LoanChangeRequest | null): SettleValues => ({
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
