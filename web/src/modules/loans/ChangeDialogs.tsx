import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { DoubtNote, InstallmentPicker, ReasonField, Refused } from './ChangeFields';
import { goToPapers } from './LoanConsent';
import { loansApi } from './loansApi';
import { lookAtSchedule } from './lostAnswer';
import { type ChangeField, type PayoutRun, checkReason, closedFor, freeInstallments } from './loansModel';
import type { Loan } from './loanTypes';
import { PlanFields, PlanPreview, usePlan } from './ReschedulePlan';
import { useMonthLabel } from './loansUi';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

interface DialogProps {
  loan: Loan;
  onClose: () => void;
  onSaved: (loan: Loan) => void;
  /** The server refused: read the loan again behind the dialog. */
  onRefused: () => void;
}

/** HR cancels an approved loan whose payout was not recorded. */
export function CancelLoanDialog({ loan, run, onClose, onSaved, onRefused }: DialogProps & { /** The run that pays it. */ run: PayoutRun }) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  const client = useApiClient();
  const [reason, setReason] = useState('');
  const { saving, errors, setErrors, refused, failure, save } = useLoanSave<ChangeField>({ fields: ['reason'], onRefused });

  function submit() {
    const wrong = checkReason(reason);
    if (wrong) {
      setErrors({ reason: wrong });
      return true;
    }
    return save(() => loansApi.cancel(client, loan.id, { reason: reason.trim() }), onSaved);
  }

  return (
    <FormDialog
      title={t('cancel.title')}
      description={t('cancel.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Boolean(errors.reason)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('cancel.confirm')}
      submitVariant="destructive"
      dismissLabel={t('cancel.keep')}
    >
      <ReasonField value={reason} error={errors.reason} required onChange={setReason} />
      {run ? <InlineMessage tone="warning">{run.known ? t('cancel.leaves', { month: monthLabel(run.month) }) : t('cancel.leavesUnknown')}</InlineMessage> : null}
      <Refused text={refused} />
    </FormDialog>
  );
}

/** HR moves installments to the end of the schedule. The new months are the server's; nothing is predicted here. */
export function PostponeDialog({
  loan,
  onClose,
  onSaved,
  onRefused,
}: Omit<DialogProps, 'onSaved'> & { onSaved: (loan: Loan, seqs: readonly number[]) => void }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const [picked, setPicked] = useState<number[]>([]);
  const [reason, setReason] = useState('');
  const { saving, errors, setErrors, refused, failure, doubt, closing, save } = useLoanSave<ChangeField>({ fields: ['reason', 'installment_seqs'], onRefused });
  // The loan may have been read again meanwhile: only what is still free is sent.
  const free = freeInstallments(loan).map((item) => item.seq);
  const seqs = picked.filter((seq) => free.includes(seq));

  function submit() {
    const reasonError = checkReason(reason);
    if (seqs.length === 0 || reasonError) {
      setErrors({ ...(seqs.length === 0 ? { installment_seqs: 'postpone.pickOne' } : {}), ...(reasonError ? { reason: reasonError } : {}) });
      return true;
    }
    const body = { installment_seqs: seqs, reason: reason.trim(), schedule_version: loan.schedule_version };
    return save(
      () => loansApi.postpone(client, loan.id, body),
      (next) => onSaved(next, seqs),
      () => lookAtSchedule(client, loan),
    );
  }

  return (
    <FormDialog
      title={t('postpone.title')}
      description={t('postpone.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={closing(onClose)}
      onSubmit={submit}
      submitLabel={t(doubt === 'unknown' ? 'lost.look' : 'postpone.confirm')}
      submitDisabled={doubt === 'moved'}
    >
      <DoubtNote of={doubt} busy={saving} />
      <InstallmentPicker loan={loan} value={seqs} error={errors.installment_seqs} onChange={setPicked} />
      <ReasonField value={reason} error={errors.reason} required onChange={setReason} />
      <Refused
        text={closedFor(refused, 'POSTPONE')}
        onPapers={() => {
          onClose();
          goToPapers();
        }}
      />
    </FormDialog>
  );
}

/** HR replaces what is left with a new plan: first the server shows it, then it is saved. */
export function RescheduleDialog({ loan, onClose, onSaved, onRefused }: DialogProps) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const plan = usePlan(loan);
  const [reason, setReason] = useState('');
  const { saving, errors, setErrors, refused, failure, doubt, closing, save } = useLoanSave<ChangeField>({
    fields: ['installment_count', 'monthly_amount', 'from_month', 'reason'],
    onRefused,
  });
  const needsConsent = plan.preview?.consent_missing === true;
  const ready = plan.preview?.ok === true && !needsConsent;
  const toPapers = () => {
    onClose();
    goToPapers();
  };

  function submit() {
    const { errors: wrong, body } = plan.check();
    const reasonError = ready ? checkReason(reason) : null;
    if (!body || reasonError) {
      setErrors({ ...wrong, ...(reasonError ? { reason: reasonError } : {}) });
      return true;
    }
    if (!ready) return save(() => loansApi.previewReschedule(client, loan.id, body), plan.show);
    return save(
      () => loansApi.reschedule(client, loan.id, { ...body, reason: reason.trim(), schedule_version: loan.schedule_version }),
      onSaved,
      () => lookAtSchedule(client, loan),
    );
  }

  return (
    <FormDialog
      title={t('reschedule.title')}
      description={t('reschedule.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={closing(onClose)}
      onSubmit={submit}
      submitLabel={doubt === 'unknown' ? t('lost.look') : ready ? t('reschedule.confirm') : t('plan.show')}
      submitDisabled={doubt === 'moved'}
      wide
    >
      <DoubtNote of={doubt} busy={saving} />
      <PlanFields plan={plan} errors={errors} />
      {plan.preview ? <PlanPreview preview={plan.preview} /> : null}
      {needsConsent && !refused ? (
        <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
          <span className="flex-1 basis-48">{t('consent.plan.staff')}</span>
          <Button type="button" size="sm" variant="outline" onClick={toPapers}>
            {t('consent.toPapers')}
          </Button>
        </InlineMessage>
      ) : null}
      {ready ? <ReasonField value={reason} error={errors.reason} required onChange={setReason} /> : null}
      <Refused text={refused} onPapers={toPapers} />
    </FormDialog>
  );
}
