import { useState } from 'react';
import { Field, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { Choice, InstallmentPicker, ReasonField, Refused } from './ChangeFields';
import { loansApi } from './loansApi';
import { REASON_MAX, type RequestField, type SettleValues, freeInstallments, validateSettle } from './loansModel';
import type { Loan, LoanChangeInput, LoanChangeKind, ReschedulePreview } from './loanTypes';
import { PlanFields, PlanPreview, usePlan } from './ReschedulePlan';
import { BalanceLines } from './SettleDialog';
import { SettleFields } from './SettleFields';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

const KINDS: readonly LoanChangeKind[] = ['POSTPONE', 'RESCHEDULE', 'SETTLE'];

type Checked = { errors: Partial<Record<RequestField, string>>; body?: Omit<LoanChangeInput, 'kind'> };

/** The employee asks for a change to their own loan. Nothing changes until the request is approved. */
export function ChangeRequestDialog({
  loan,
  mayPay,
  onClose,
  onSent,
  onRefused,
}: {
  loan: Loan;
  /** False while an approved early payment waits for its record: the server takes no second one. */
  mayPay: boolean;
  onClose: () => void;
  onSent: () => void;
  onRefused: () => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const plan = usePlan(loan);
  const [kind, setKind] = useState<LoanChangeKind>('POSTPONE');
  const [picked, setPicked] = useState<number[]>([]);
  const [amounts, setAmounts] = useState<SettleValues>({ part: 'all', amount: '', effect: 'FEWER_INSTALLMENTS' });
  const [intendedOn, setIntendedOn] = useState('');
  const [reason, setReason] = useState('');
  const { saving, errors, setErrors, refused, failure, save } = useLoanSave<RequestField>({
    fields: ['installment_seqs', 'installment_count', 'monthly_amount', 'from_month', 'amount', 'intended_on', 'reason'],
    onRefused,
  });
  const free = freeInstallments(loan).map((item) => item.seq);
  const seqs = picked.filter((seq) => free.includes(seq));
  // A new plan is sent only after the server showed it.
  const ready = kind !== 'RESCHEDULE' || plan.preview?.ok === true;
  // The plan takes more of his wage than the limit: asking for it is his consent, so he says it himself (T-0228).
  const asksConsent = kind === 'RESCHEDULE' && plan.preview?.ok === true && plan.preview.consent_missing === true;
  const [agreedTo, setAgreedTo] = useState<ReschedulePreview | null>(null);
  const agreed = agreedTo !== null && agreedTo === plan.preview;
  const [unticked, setUnticked] = useState(false);

  function check(): Checked {
    if (kind === 'RESCHEDULE') return plan.check();
    if (kind === 'POSTPONE') return seqs.length === 0 ? { errors: { installment_seqs: 'postpone.pickOne' } } : { errors: {}, body: { installment_seqs: seqs } };
    const what = validateSettle(amounts);
    const late = intendedOn && intendedOn < today ? { intended_on: 'error.DAY_PAST' } : {};
    if (!what.body || late.intended_on) return { errors: { ...what.errors, ...late } };
    return { errors: {}, body: { ...what.body, intended_on: intendedOn || null } };
  }

  function submit() {
    const { errors: wrong, body } = check();
    const tooLong = [...reason.trim()].length > REASON_MAX;
    if (!body || tooLong) {
      setErrors({ ...wrong, ...(tooLong ? { reason: 'form.tooLong' } : {}) });
      return true;
    }
    const planned = plan.check().body;
    if (!ready && planned) return save(() => loansApi.previewReschedule(client, loan.id, planned), plan.show);
    if (asksConsent && !agreed) {
      setUnticked(true);
      return true;
    }
    return save(() => loansApi.requestChange(client, loan.id, { kind, ...body, reason: reason.trim() || null }), onSent);
  }

  return (
    <FormDialog
      title={t('change.title')}
      description={t('change.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={ready ? t('change.send') : t('plan.show')}
      wide={kind === 'RESCHEDULE'}
    >
      <Choice
        label={t('change.kindLabel')}
        name="change_kind"
        options={KINDS.filter((key) => key !== 'SETTLE' || mayPay).map((key) => ({ key, label: t(`change.kind.${key}`) }))}
        value={kind}
        onChange={(next) => {
          setKind(next);
          setErrors({});
        }}
      />
      {kind === 'POSTPONE' ? (
        <>
          <p className="text-sm text-muted-foreground">{t('change.postponeHint')}</p>
          <InstallmentPicker loan={loan} value={seqs} error={errors.installment_seqs} onChange={setPicked} />
        </>
      ) : null}
      {kind === 'RESCHEDULE' ? (
        <>
          <PlanFields plan={plan} errors={errors} />
          {plan.preview ? <PlanPreview preview={plan.preview} /> : null}
          {asksConsent ? (
            <div className="rounded-card border border-warning-border bg-warning-bg p-3 text-sm text-warning-fg">
              <label className="flex min-h-(--control-height) items-start gap-2 font-medium">
                <input
                  type="checkbox"
                  name="consent"
                  className="mt-0.5 size-4 shrink-0 accent-primary"
                  checked={agreed}
                  aria-invalid={unticked && !agreed ? true : undefined}
                  onChange={(event) => setAgreedTo(event.target.checked ? plan.preview : null)}
                />
                {t('consent.plan.tick')}
              </label>
              <p>{t('consent.plan.own')}</p>
              {unticked && !agreed ? <p className="mt-1 font-medium text-danger-fg">{t('consent.plan.needed')}</p> : null}
            </div>
          ) : null}
        </>
      ) : null}
      {kind === 'SETTLE' ? (
        <>
          <BalanceLines loan={loan} />
          <SettleFields values={amounts} error={errors.amount} onChange={(change) => setAmounts((current) => ({ ...current, ...change }))} />
          <Field label={t('change.intendedOn')} hint={t('change.intendedHint')} error={errors.intended_on ? t(errors.intended_on) : undefined}>
            {(control) => <Input {...control} type="date" name="intended_on" min={today} value={intendedOn} onChange={(event) => setIntendedOn(event.target.value)} />}
          </Field>
        </>
      ) : null}
      {ready ? <ReasonField value={reason} error={errors.reason} required={false} onChange={setReason} /> : null}
      <Refused text={refused} />
    </FormDialog>
  );
}
