import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useTodayCivilDate } from '@/lib/date';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { monthOf } from '@/modules/leave/leaveModel';
import { Choice } from './ChangeFields';
import { type PlanErrors, type PlanValues, firstPlanMonth, percentOf, validatePlan } from './loansModel';
import { Money, moneyClasses, thClasses, useMonthLabel } from './loansUi';
import type { EligibilityCheck, Loan, ReschedulePreview } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

/**
 * A new plan being written, with what the server says it would be. The preview belongs to the typed
 * values and to the schedule it was made for: changing either puts it away.
 */
export function usePlan(loan: Loan) {
  const currentMonth = monthOf(useTodayCivilDate());
  const [values, setValues] = useState<PlanValues>(() => ({ mode: 'count', count: '', amount: '', from_month: firstPlanMonth(loan, currentMonth) }));
  const [shown, setShown] = useState<{ version: number; preview: ReschedulePreview } | null>(null);
  return {
    values,
    currentMonth,
    preview: shown?.version === loan.schedule_version ? shown.preview : null,
    set: (change: Partial<PlanValues>) => {
      setValues((current) => ({ ...current, ...change }));
      setShown(null);
    },
    show: (preview: ReschedulePreview) => setShown({ version: loan.schedule_version, preview }),
    check: () => validatePlan(values, currentMonth),
  };
}

export type Plan = ReturnType<typeof usePlan>;

export function PlanFields({ plan, errors }: { plan: Plan; errors: PlanErrors }) {
  const { t } = useLoansTranslation();
  const { values, set } = plan;
  const err = (key: keyof PlanErrors) => (errors[key] ? t(errors[key]) : undefined);
  return (
    <>
      <Choice
        label={t('plan.by')}
        name="plan_mode"
        options={(['count', 'amount'] as const).map((key) => ({ key, label: t(`plan.mode.${key}`) }))}
        value={values.mode}
        onChange={(mode) => set({ mode })}
      />
      {values.mode === 'count' ? (
        <Field label={t('plan.count')} required error={err('installment_count')}>
          {(control) => (
            <Input {...control} name="installment_count" inputMode="numeric" dir="ltr" value={values.count} onChange={(event) => set({ count: event.target.value })} />
          )}
        </Field>
      ) : (
        <Field label={t('plan.amount')} hint={t('plan.amountHint')} required error={err('monthly_amount')}>
          {(control) => (
            <Input {...control} name="monthly_amount" inputMode="decimal" dir="ltr" value={values.amount} onChange={(event) => set({ amount: event.target.value })} />
          )}
        </Field>
      )}
      <Field label={t('plan.from')} required error={err('from_month')}>
        {(control) => (
          <Input {...control} type="month" name="from_month" min={plan.currentMonth} value={values.from_month} onChange={(event) => set({ from_month: event.target.value })} />
        )}
      </Field>
    </>
  );
}

interface Row {
  seq: number;
  due_month: string;
  amount: number;
  balance_after?: number;
}

function PlanTable({ caption, rows }: { caption: string; rows: readonly Row[] }) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  const balance = rows.some((row) => row.balance_after !== undefined);
  return (
    <div>
      <h3 className="mb-1 text-sm font-medium">{caption}</h3>
      <TableRegion label={caption}>
        <table className="w-full text-sm">
          <caption className="sr-only">{caption}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={thClasses}>{t('col.month')}</th>
              <th scope="col" className={moneyClasses}>{t('col.amount')}</th>
              {balance ? <th scope="col" className={moneyClasses}>{t('plan.balanceAfter')}</th> : null}
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.seq} className="border-t border-border">
                <th scope="row" className={`${thClasses} font-normal`}>{monthLabel(row.due_month)}</th>
                <td className={moneyClasses}><Money halalas={row.amount} /></td>
                {row.balance_after !== undefined ? <td className={moneyClasses}><Money halalas={row.balance_after} /></td> : null}
              </tr>
            ))}
          </tbody>
        </table>
      </TableRegion>
    </div>
  );
}

const KNOWN_CHECKS: readonly string[] = ['INSTALLMENT_SHARE', 'WAGE_UNKNOWN', 'EXIT_DATE'];

/** A policy line of the server that is not a plain pass. */
function CheckNote({ check }: { check: EligibilityCheck }) {
  const { t } = useLoansTranslation();
  if (check.outcome === 'PASS') return null;
  // T-0233b: without the payroll right the server sends only the band of the share.
  const banded = check.code === 'INSTALLMENT_SHARE' && check.actual === null && check.band !== null;
  return (
    <InlineMessage tone={check.outcome === 'FAIL' ? 'danger' : 'warning'}>
      {KNOWN_CHECKS.includes(check.code)
        ? t(banded ? 'check.INSTALLMENT_SHARE_BAND' : `check.${check.code}`, {
            share: percentOf(check.actual),
            band: check.band === null ? '' : t(`consent.band.${check.band}`),
            limit: percentOf(check.limit),
          })
        : t(`check.${check.outcome}`)}
    </InlineMessage>
  );
}

/** What is left before and after the new plan, and what the policy says about it. */
export function PlanPreview({ preview }: { preview: ReschedulePreview }) {
  const { t } = useLoansTranslation();
  return (
    <section aria-label={t('plan.effect')} className="flex flex-col gap-3">
      <p className="text-sm">
        {t('plan.freeBalance')} <Money halalas={preview.free_balance} unit />
      </p>
      <div className="grid gap-4 sm:grid-cols-2">
        <PlanTable caption={t('plan.before')} rows={preview.before.map(({ seq, due_month, amount }) => ({ seq, due_month, amount }))} />
        <PlanTable caption={t('plan.after')} rows={preview.after} />
      </div>
      {preview.checks.map((check) => (
        <CheckNote key={check.code} check={check} />
      ))}
    </section>
  );
}
