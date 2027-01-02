import { ClockIcon, CircleCheckIcon, CircleMinusIcon, HourglassIcon, type LucideIcon } from 'lucide-react';
import { Badge } from '@/modules/approvals/approvalsUi';
import { formatHours, formatSar } from './payrollModel';
import type { PayslipCorrection, PayslipCorrectionLine } from './payrollTypes';
import { RiyalText } from './RiyalText';
import { usePayrollTranslation } from './usePayrollTranslation';

const LOOK: Record<PayslipCorrection['status'], { tone: 'info' | 'success' | 'warning' | 'muted'; icon: LucideIcon }> = {
  WAITING: { tone: 'warning', icon: HourglassIcon },
  IN_RUN: { tone: 'info', icon: ClockIcon },
  SETTLED: { tone: 'success', icon: CircleCheckIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

export function CorrectionBadge({ status }: { status: PayslipCorrection['status'] }) {
  const { t } = usePayrollTranslation();
  const { tone, icon } = LOOK[status];
  return (
    <Badge tone={tone} icon={icon}>
      {t(`fix.status.${status}`)}
    </Badge>
  );
}

/** What a difference means for the employee, in a sentence: the sign alone is easily misread. */
export function DifferenceSentence({ amount }: { amount: number }) {
  const { t } = usePayrollTranslation();
  const key = amount > 0 ? 'fix.says.owed' : amount < 0 ? 'fix.says.takenBack' : 'fix.says.none';
  return <RiyalText>{t(key, { amount: formatSar(Math.abs(amount)) })}</RiyalText>;
}

/** Days or hours under an amount; nothing for a line that is not counted. */
/** How many days or hours a side of a line is for; `exact` = the days in hundredths, when they are not whole. */
export function Quantity({ value, exact, unit }: { value: number | null; exact?: number | null; unit: PayslipCorrectionLine['unit'] }) {
  const { t } = usePayrollTranslation();
  if (value === null || unit === null) return null;
  return (
    <span className="block text-xs font-normal whitespace-nowrap text-muted-foreground">
      {unit === 'DAYS' ? t('payslip.days', { count: exact == null ? value : exact / 100 }) : t('payslip.hours', { h: formatHours(value) })}
    </span>
  );
}
