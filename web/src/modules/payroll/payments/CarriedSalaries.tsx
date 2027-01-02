import { useId, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { newEntryKey } from '../entryMonth';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import { formatSar } from '../payrollModel';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { RiyalText } from '../RiyalText';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type CarriedSalary, reasonProblem } from './paymentsModel';

const linkClasses = 'text-primary underline-offset-4 hover:underline';

/**
 * Unpaid salaries of earlier months that are paid with this run (T-0150 slice 3, spec 16 §6.3): names, months and
 * amounts, in none of the totals of the run. Who has no payslip in this run is named: sending the run makes his
 * salary due in its own month again. `readOnly` for the approver: he decides on the run, he does not change it.
 * Nothing is shown while there is nothing, or while it is read.
 */
export function CarriedSalaries({ run, readOnly = false, className }: { run: Pick<PayrollRun, 'id' | 'month' | 'status'>; readOnly?: boolean; className?: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const pick = usePick();
  const heading = useId();
  const doneRef = useRef<HTMLParagraphElement>(null);
  const { state, reload, setData } = useApiLoad(() => payrollApi.carriedSalaries(client, run.id), [client, run.id]);
  const [undoing, setUndoing] = useState<CarriedSalary | null>(null);
  const [done, setDone] = useState<string | null>(null);

  if (state.status === 'loading') return null;
  if (state.status === 'failed') {
    // Somebody who may not read it does not learn that there is something.
    if (state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND') return null;
    return (
      <InlineMessage tone="warning" role="alert" className={className}>
        <p>{t('payments.earlier.failed')}</p>
        <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={reload}>
          {t('approval.retry')}
        </Button>
      </InlineMessage>
    );
  }
  const { items, people, amount } = state.data;
  if (items.length === 0 && !done) return null;
  const nameOf = (item: CarriedSalary) => pick(item.employee.full_name_ar ?? '', item.employee.full_name_en ?? '') || t('common.unknownEmployee');
  const outside = items.filter((item) => item.in_run === false);

  async function reread(message: string | null) {
    const fresh = await callApi(() => payrollApi.carriedSalaries(client, run.id));
    if (fresh.ok) setData(fresh.data);
    if (message) {
      setDone(message);
      requestAnimationFrame(() => doneRef.current?.focus());
    }
  }

  return (
    <section aria-labelledby={heading} className={className}>
      <div className="rounded-card border border-border bg-card p-4">
        <h2 id={heading} className="text-base font-semibold">
          {t('payments.earlier.title')}
        </h2>
        <p ref={doneRef} tabIndex={-1} role="status" className="outline-none empty:hidden">
          {done ? <span className="mt-2 block text-sm text-success-fg">{done}</span> : null}
        </p>
        {items.length > 0 ? (
          <>
            <p className="mt-1 text-sm"><RiyalText>{t('payments.earlier.info', { amount: formatSar(amount), n: people })}</RiyalText></p>
            {outside.length > 0 ? (
              <InlineMessage tone="warning" className="mt-3">
                {t(run.status === 'DRAFT' || run.status === 'CALCULATED' ? 'payments.earlier.outsideOpen' : 'payments.earlier.outside', { n: outside.length })}
              </InlineMessage>
            ) : null}
            <ul aria-label={t('payments.earlier.title')} className="mt-3 flex flex-col divide-y divide-border">
              {items.map((item) => (
                <li key={item.payslip_id} className="flex flex-wrap items-start justify-between gap-x-4 gap-y-1 py-2 text-sm">
                  <div className="min-w-0 flex-1 basis-60">
                    <span className="font-medium">{nameOf(item)}</span>{' '}
                    <span className="text-xs text-muted-foreground">
                      <bdi dir="ltr" className="font-mono">{item.employee.employee_code}</bdi>
                    </span>
                    <span className="block">{t('payments.earlier.line', { month: monthLabel(item.month) })}</span>
                    {item.in_run === false ? (
                      <span className="block text-xs text-warning-fg">{t('payments.earlier.notInRun', { month: monthLabel(item.month) })}</span>
                    ) : null}
                  </div>
                  <span className="font-semibold">
                    <Sar halalas={item.amount} unit />
                  </span>
                  {!readOnly && item.can_undo ? (
                    <div className="basis-full">
                      <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => setUndoing(item)}>
                        {t('payments.carryUndo.open')} <span className="sr-only">{nameOf(item)}</span>
                      </Button>
                    </div>
                  ) : null}
                </li>
              ))}
            </ul>
            {run.status === 'LOCKED' && !readOnly ? (
              <p className="mt-3 text-sm">
                <Link href={PAYROLL_PATHS.payments(run.id, 'due')} className={linkClasses}>
                  {t('payments.open')}
                </Link>
              </p>
            ) : null}
          </>
        ) : null}
      </div>
      {undoing ? (
        <UndoCarriedDialog
          item={undoing}
          laterMonth={monthLabel(run.month)}
          name={nameOf(undoing)}
          onClose={() => setUndoing(null)}
          onDone={() => {
            setUndoing(null);
            void reread(t('payments.carryUndo.doneOne'));
          }}
          onRefused={() => void reread(null)}
        />
      ) : null}
    </section>
  );
}

/** Takes one salary back from this run: sent to the run of the salary itself, which is where it is due again. */
function UndoCarriedDialog({
  item,
  laterMonth,
  name,
  onClose,
  onDone,
  onRefused,
}: {
  item: CarriedSalary;
  laterMonth: string;
  name: string;
  onClose: () => void;
  onDone: () => void;
  onRefused: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const month = useMonthLabel()(item.month);
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | undefined>();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  /** One key per content: the same press after a lost answer is stored once. */
  const key = useRef<{ key: string; reason: string } | null>(null);

  async function submit() {
    const problem = reasonProblem(reason);
    setError(problem);
    if (problem) return true;
    if (key.current?.reason !== reason) key.current = { key: newEntryKey(), reason };
    setSaving(true);
    setFailure(null);
    setRefusal(null);
    const outcome = await callApi(() =>
      payrollApi.undoCarry(client, item.run_id, {
        payslips: [{ payslip_id: item.payslip_id, expected_version: item.version }],
        reason: reason.trim(),
        idempotency_key: key.current!.key,
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onDone();
      return false;
    }
    const codes = outcome.failure.details.map(({ code }) => code);
    if (codes.includes('CARRY_FIXED')) setRefusal(t('payments.refused.CARRY_FIXED', { name, month: laterMonth }));
    else if (codes.includes('STALE')) setRefusal(t('payments.refused.STALE_CARRY', { name }));
    else if (codes.includes('OWN_SALARY')) setRefusal(t('payments.refused.OWN_SALARY', { name }));
    else if (outcome.failure.details.some(({ field }) => field === 'reason')) {
      setError('payments.error.reasonShort');
      return true;
    } else {
      setFailure(outcome.failure);
      return false;
    }
    onRefused();
    return false;
  }

  return (
    <FormDialog
      title={t('payments.carryUndo.titleOne', { name, month })}
      description={<Sar halalas={item.amount} unit />}
      saving={saving}
      failure={failure}
      hasErrors={!!error}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('payments.carryUndo.save')}
      hideSubmit={!!refusal}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          <p className="font-semibold">{t('payments.refused.title')}</p>
          <p>{refusal}</p>
        </InlineMessage>
      ) : null}
      <p className="text-sm">{t('payments.carryUndo.text', { month })}</p>
      <Field label={t('payments.undo.reason')} hint={t('payments.undo.hint')} required error={error ? t(error) : undefined}>
        {(control) => (
          <Input
            {...control}
            value={reason}
            onChange={({ target }) => {
              setReason(target.value);
              setError(undefined);
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}
