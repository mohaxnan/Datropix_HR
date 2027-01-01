import { useRef, useState } from 'react';
import { ACCEPT, type Problem, checkFile } from '@/components/attachments/fileRules';
import { useAttachmentsTranslation } from '@/components/attachments/useAttachmentsTranslation';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { sarInputValue } from '@/modules/payroll/payrollModel';
import { Refused } from './ChangeFields';
import { loansApi } from './loansApi';
import { EMPTY_PAYMENT, type PaymentValues, type SettleValues, closedFor, validatePayment, validateSettle } from './loansModel';
import { Money } from './loansUi';
import type { LoadState } from '@/lib/apiResult';
import type { EarlySettlement, Loan, LoanChangeRequest } from './loanTypes';
import { PaymentFields } from './PaymentFields';
import { SettleFields } from './SettleFields';
import { attachToSettlement } from './settlementFiles';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

/**
 * HR records what the employee paid early, outside payroll. With `answers`, an approved request of the
 * employee: its amount is filled in and the payment closes the request. Without one, nothing is sent
 * until the requests are read (they are read again after a refusal). Its file goes up once the payment is recorded.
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
  onSettled: (result: EarlySettlement, problem: Problem | null) => void;
  onRefused: () => void;
}) {
  const { t } = useLoansTranslation();
  const { t: tFiles } = useAttachmentsTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const [amounts, setAmounts] = useState<SettleValues>(() => ({
    part: answers?.amount ? 'part' : 'all',
    amount: answers?.amount ? sarInputValue(answers.amount) : '',
    effect: answers?.effect ?? 'FEWER_INSTALLMENTS',
  }));
  const [payment, setPayment] = useState<PaymentValues>(EMPTY_PAYMENT);
  const [file, setFile] = useState<File | null>(null);
  const [fileProblem, setFileProblem] = useState<Problem | null>(null);
  const notThere = useRef<Problem | null>(null);
  const { saving, errors, setErrors, refused, failure, save } = useLoanSave({ fields: ['amount', 'paid_on', 'method', 'reference', 'note'], onRefused });

  const reading = !answers && requests === 'loading';
  const unread = !answers && requests === 'failed';

  async function pick(chosen: File | null) {
    setFile(chosen);
    setFileProblem(null);
    const checked = chosen ? await checkFile(chosen) : null;
    if (checked && !checked.ok) setFileProblem(checked.problem);
  }

  async function submit() {
    if (unread) {
      onReadRequests();
      return false;
    }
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
      async () => {
        const result = await loansApi.settle(client, loan.id, body);
        const id = result.data?.payment_id;
        notThere.current = file && id ? await attachToSettlement(client, id, file) : null;
        return result;
      },
      (result) => onSettled(result, notThere.current),
    );
  }

  return (
    <FormDialog
      title={t('settle.title')}
      description={t(amounts.part === 'all' ? 'settle.hint' : 'settle.hintPart')}
      saving={saving || reading}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0 || fileProblem !== null}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(unread ? 'settle.readAgain' : 'settle.confirm')}
    >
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
          {t('settle.unread')}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}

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
