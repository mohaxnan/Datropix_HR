import { useDateFormatters } from '@/lib/date';
import { InlineMessage } from '@/components/ui/field';
import { usePick } from '@/modules/approvals/approvalsUi';
import type { AllowedByCourt as Allowed } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** From whom the run takes more than half with a court decision: for who sends it and, above all, who approves it. */
export function AllowedByCourt({ items }: { items: readonly Allowed[] }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  if (items.length === 0) return null;
  return (
    <InlineMessage tone="warning" className="my-4">
      <p className="font-semibold">{t('allowed.title')}</p>
      <ul className="mt-1 flex list-disc flex-col gap-1 ps-5">
        {items.map(({ employee, amount, half, over_by: over, decided_on: decided }) => (
          <li key={employee.id}>
            <span className="font-medium">{pick(employee.full_name_ar, employee.full_name_en)}</span> <bdi dir="ltr" className="font-mono text-xs">{employee.employee_code}</bdi>:{' '}
            {t('allowed.taken')} <Sar halalas={amount} unit />
            {t('common.comma')}
            {t('allowed.half')} <Sar halalas={half} unit />
            {t('common.comma')}
            {t('allowed.over')} <Sar halalas={over} unit />.{' '}
            {decided ? t('allowed.decided', { date: dates.civil(decided) }) : <strong>{t('allowed.ended')}</strong>}
          </li>
        ))}
      </ul>
    </InlineMessage>
  );
}
