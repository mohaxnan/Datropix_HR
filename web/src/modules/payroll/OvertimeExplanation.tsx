import type { Schemas } from '@datropix/api-client';
import { formatHours, formatSar } from './payrollModel';
import type { PayLine, Payslip } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';

/** Figures keep their own direction inside an Arabic sentence. */
const ltr = (text: string) => `\u2066${text}\u2069`;
const sar = (halalas: number) => ltr(formatSar(halalas));

/** Minutes as hours in words: 480 is 8, 576 is 9.6. */
const hoursOf = (minutes: number) => Number((minutes / 60).toFixed(2));

/**
 * How an OVERTIME line was calculated (T-0218), as a row under it. Every amount comes from the server; none is
 * calculated here. Nothing for another line, or for a payslip from before the server sent them; nor where the company wrote the
 * whole formula (T-0280 S3n): then the formula of the line says it all, and these steps would not be true.
 */
export function OvertimeRow({ line, columns }: { line: PayLine; columns: number }) {
  if (!line.overtime || line.overtime.whole_formula) return null;
  return (
    <tr className="border-b border-border">
      <td colSpan={columns} className="pb-2">
        <OvertimeSteps basis={line.overtime} line={line} />
      </td>
    </tr>
  );
}

/**
 * His overtime was calculated, and by the usual formula: only then is the sentence about the usual price of an hour true. Before
 * the first calculation nobody here knows whether the company has a formula of its own.
 */
export const byUsualHour = (payslip: Pick<Payslip, 'lines'> | null | undefined): boolean => payslip?.lines.some(({ code, overtime, formula }) => code === 'OVERTIME' && overtime && !formula) ?? false;

export function OvertimeSteps({ basis, line }: { basis: Schemas['OvertimeBasis']; /** What the hours came to. */ line: Pick<PayLine, 'amount' | 'quantity' | 'formula'> }) {
  const { t } = usePayrollTranslation();
  if (basis.whole_formula) return null;
  const days = t('payslip.days', { count: basis.month_days });
  const hours = hoursOf(basis.day_minutes);
  const day = t('overtime.dayHours', { count: hours, h: ltr(String(hours)) });
  const steps = [
    t(line.formula ? 'overtime.base' : 'overtime.wage', { month: sar(basis.monthly_wage), days, day, hour: sar(basis.hourly_wage) }),
    t('overtime.basic', { month: sar(basis.monthly_basic), days, day, hour: sar(basis.hourly_basic) }),
    t('overtime.hour', {
      wage: sar(basis.hourly_wage),
      premium: ltr(`${basis.premium_bp / 100}%`),
      basic: sar(basis.hourly_basic),
      hour: sar(basis.hour_amount),
    }),
    // Raised to the least of the law, the amount is not these hours times this hour: the formula below says it, or the next step.
    line.quantity === null || line.formula?.raised_to != null || basis.raised_to != null
      ? null
      : t('overtime.amount', { hours: ltr(formatHours(line.quantity)), hour: sar(basis.hour_amount), amount: sar(line.amount) }),
    basis.raised_to != null && line.formula?.raised_to == null ? t('overtime.raised', { amount: sar(basis.raised_to) }) : null,
  ].filter((step) => step !== null);
  return (
    <div className="rounded-input bg-muted px-3 py-2 text-xs text-muted-foreground">
      <p className="font-medium text-foreground">{t('overtime.title')}</p>
      <ol className="mt-1 flex list-decimal flex-col gap-0.5 ps-5 tabular-nums">
        {steps.map((step) => (
          // The result stays beside its "=" when the line breaks.
          <li key={step}>{step.replace('= ', '=\u00a0')}</li>
        ))}
      </ol>
      <p className="mt-1">{basis.policy_hours != null ? t('overtime.policy', { n: ltr(String(basis.policy_hours)) }) : t('overtime.rule', { rule: t(`overtime.rules.${basis.day_rule}`) })}</p>
      <p>{t('overtime.rounding')}</p>
    </div>
  );
}
