import { useState } from 'react';
import { Link } from '@/app/router';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { PAYROLL_PATHS } from '@/modules/payroll/paths';
import { Choice, Refused } from './ChangeFields';
import type { Loan, LoanPayoutWay } from './loanTypes';
import type { PayoutRun } from './loansModel';
import { loansApi } from './loansApi';
import { useMonthLabel } from './loansUi';
import { useTodayCivilDate } from '@/lib/date';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

// How a loan reaches the employee: with a payroll run or by hand (T-0279 S5).

/** The run that pays it or paid it, in words; its month leads to the run, for who may read it. */
export function PayoutRunText({ loan, run }: { loan: Loan; run: PayoutRun }) {
  const { t } = useLoansTranslation();
  const { can } = usePermissions();
  const monthLabel = useMonthLabel();
  const paid = loan.disbursement !== null;
  if (!run) return <>{t(paid ? 'payout.way.runPaidUnknown' : 'payout.way.runNext')}</>;
  const text = run.known ? t(paid ? 'payout.way.runPaid' : 'payout.way.runWaits', { month: monthLabel(run.month) }) : t(paid ? 'payout.way.runPaidUnknown' : 'payout.way.runUnknown');
  return run.known && loan.payout_run_id && can(PERMISSION.payrollRunRead) ? (
    <Link href={PAYROLL_PATHS.run(loan.payout_run_id)} className="text-primary underline underline-offset-4">
      {text}
    </Link>
  ) : (
    <>{text}</>
  );
}

/** Another way for a loan that is not paid out yet, and the day it is due when it is paid by hand. */
export function PayoutWayDialog({ loan, run, onClose, onSaved, onRefused }: { loan: Loan; run: PayoutRun; onClose: () => void; onSaved: (loan: Loan) => void; /** The server refused: read the loan again behind the dialog. */ onRefused: () => void }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const now = loan.payout_way ?? 'OUTSIDE';
  const ways = loan.payout_ways ?? [];
  const [chosen, setChosen] = useState<LoanPayoutWay>(now);
  const today = useTodayCivilDate();
  const [due, setDue] = useState(loan.payout_due_on ?? '');
  const { saving, errors, refused, failure, save } = useLoanSave<'payout_due_on'>({ fields: ['payout_due_on'], onRefused });
  // The type may have changed meanwhile: only what is allowed now is sent.
  const way = ways.includes(chosen) ? chosen : now;

  function submit() {
    const dueOn = way === 'OUTSIDE' ? due || null : null;
    if (way === now && dueOn === (loan.payout_due_on ?? null)) {
      onClose();
      return false;
    }
    return save(() => loansApi.setPayoutWay(client, loan.id, { payout_way: way, ...(way === 'OUTSIDE' ? { payout_due_on: dueOn } : {}) }), onSaved);
  }

  return (
    <FormDialog title={t('payout.way.title')} description={t('payout.way.hint')} saving={saving} failure={failure} hasErrors={Boolean(errors.payout_due_on)} onClose={onClose} onSubmit={submit} submitLabel={t('payout.way.save')}>
      {ways.length > 1 ? <Choice label={t('payout.way.label')} name="payout-way" options={ways.map((key) => ({ key, label: t(`payout.way.${key}`), about: t(`payout.way.about.${key}`) }))} value={way} onChange={setChosen} /> : null}
      {way === 'OUTSIDE' ? (
        <Field label={t('payout.due')} hint={t('payout.dueHint')} error={errors.payout_due_on ? t('payout.dueRange') : undefined}>
          {(control) => <Input {...control} type="date" name="payout_due_on" min={today} value={due} onChange={(event) => setDue(event.target.value)} />}
        </Field>
      ) : null}
      {run && way === 'OUTSIDE' && way !== now ? (
        <InlineMessage tone="warning">{run.known ? t('payout.way.leaves', { month: monthLabel(run.month) }) : t('payout.way.leavesUnknown')}</InlineMessage>
      ) : null}
      <Refused text={refused === 'refused.NOT_AWAITING_PAYOUT' ? 'refused.WAY_NOT_AWAITING' : refused} />
    </FormDialog>
  );
}
