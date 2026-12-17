import { ArrowLeftRightIcon } from 'lucide-react';
import { useDateFormatters } from '@/lib/date';
import { type CarryWhy, carriedTotal, carryReasons, carryWhy } from './payrollModel';
import type { CarriedLine } from './payrollTypes';
import { Sar, useLineLabel } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

/** Under a charge for a custody item: what it is, and that a month takes only a part (T-0154 B3). */
export function DamageLineNote({ code }: { code: string }) {
  const { t } = usePayrollTranslation();
  return code === 'CUSTODY_DAMAGE' ? <span className="block text-xs font-normal text-muted-foreground">{t('custodyDamage')}</span> : null;
}

/** The cap in plain words: short name with the article. */
export function useCarryReason() {
  const { t } = usePayrollTranslation();
  return (reason: CarryWhy) => t(`carried.reason.${reason}`, { defaultValue: reason });
}

/**
 * Payslip section (printed too): what was due this month but moved to next month by a legal cap,
 * one row per amount with its reason, then why in plain words.
 */
export function CarriedForwardSection({ lines }: { lines: CarriedLine[] }) {
  const { t } = usePayrollTranslation();
  // The name of a carried line (loan installment, penalty…): the same list as the payslip lines.
  const label = useLineLabel();
  const reasonOf = useCarryReason();
  const dates = useDateFormatters();
  if (lines.length === 0) return null;
  const title = t('carried.title');
  return (
    <section aria-labelledby="payslip-carried" className="break-inside-avoid">
      <h2 id="payslip-carried" className="mb-1 text-sm font-semibold">{title}</h2>
      <p className="mb-2 text-xs text-muted-foreground">{t('carried.hint')}</p>
      <table className="w-full text-sm">
        <caption className="sr-only">{title}</caption>
        <thead className="border-b border-border text-muted-foreground">
          <tr>
            <th scope="col" className="py-1.5 text-start font-medium">{t('payslip.item')}</th>
            <th scope="col" className="py-1.5 text-start font-medium">{t('carried.why')}</th>
            <th scope="col" className="py-1.5 text-end font-medium">{t('payslip.amount')}</th>
          </tr>
        </thead>
        <tbody>
          {lines.map((line, index) => (
            <tr key={`${line.code}-${line.reason}-${index}`} className="border-b border-border">
              <th scope="row" className="py-1.5 text-start font-normal">{label(line.code)}</th>
              <td className="py-1.5">
                {reasonOf(carryWhy(line))}
                {line.until ? <span className="block text-xs text-muted-foreground">{t('carried.until', { date: dates.civil(line.until) })}</span> : null}
              </td>
              <td className="py-1.5 text-end"><Sar halalas={line.amount} /></td>
            </tr>
          ))}
        </tbody>
        <tfoot className="font-semibold">
          <tr>
            <th scope="row" colSpan={2} className="py-1.5 text-start">{t('carried.total')}</th>
            <td className="py-1.5 text-end"><Sar halalas={carriedTotal(lines)} unit /></td>
          </tr>
        </tfoot>
      </table>
      <ul className="mt-2 list-disc ps-5 text-xs text-muted-foreground">
        {carryReasons(lines).map((reason) => (
          <li key={reason}>{t(`carried.explain.${reason}`)}</li>
        ))}
      </ul>
    </section>
  );
}

/** Run preview row: "carried to next month 150.00 — Art. 70 monthly penalty cap" under the employee. */
export function CarriedForwardNote({ lines }: { lines: CarriedLine[] }) {
  const { t } = usePayrollTranslation();
  const reasonOf = useCarryReason();
  if (lines.length === 0) return null;
  return (
    <span className="mt-0.5 flex items-start gap-1 text-xs font-normal text-info-fg">
      <ArrowLeftRightIcon className="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
      <span>
        {t('carried.note')} <Sar halalas={carriedTotal(lines)} unit />
        {' — '}
        {carryReasons(lines).map(reasonOf).join(t('carried.and'))}
      </span>
    </span>
  );
}
