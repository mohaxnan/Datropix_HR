import { BadgeCheckIcon, CircleCheckIcon, CircleMinusIcon, CircleXIcon, ClockIcon, type LucideIcon } from 'lucide-react';
import { Badge } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { repaidPercent } from './loansModel';
import type { InstallmentStatus, LoanStatus } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

export const thClasses = 'px-3 py-2.5 text-start font-medium';
export const tdClasses = 'px-3 py-2.5 text-start align-top';
export const moneyClasses = 'px-3 py-2.5 text-end align-top tabular-nums whitespace-nowrap';

/** An amount in SAR from halalas (left-to-right inside Arabic); `unit` adds "ر.س" / "SAR". */
export function Money({ halalas, unit = false }: { halalas: number; unit?: boolean }) {
  const { t } = useLoansTranslation();
  return (
    <span className="whitespace-nowrap tabular-nums">
      <bdi dir="ltr">{formatSar(halalas)}</bdi>
      {unit ? <> {t('common.sar')}</> : null}
    </span>
  );
}

type Tone = 'muted' | 'info' | 'success' | 'danger' | 'warning';

const LOAN_LOOK: Record<LoanStatus, { tone: Tone; icon: LucideIcon }> = {
  PENDING: { tone: 'info', icon: ClockIcon },
  ACTIVE: { tone: 'warning', icon: CircleCheckIcon },
  COMPLETED: { tone: 'success', icon: BadgeCheckIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

/** Loan status = icon shape + text (never colour alone). */
export function LoanStatusBadge({ status }: { status: LoanStatus }) {
  const { t } = useLoansTranslation();
  const look = LOAN_LOOK[status] ?? LOAN_LOOK.PENDING;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`status.${status}`)}
    </Badge>
  );
}

const INSTALLMENT_LOOK: Record<InstallmentStatus, { tone: Tone; icon: LucideIcon }> = {
  SCHEDULED: { tone: 'muted', icon: ClockIcon },
  DEDUCTED: { tone: 'success', icon: CircleCheckIcon },
  SETTLED: { tone: 'info', icon: BadgeCheckIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

export function InstallmentBadge({ status }: { status: InstallmentStatus }) {
  const { t } = useLoansTranslation();
  const look = INSTALLMENT_LOOK[status] ?? INSTALLMENT_LOOK.SCHEDULED;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`installment.${status}`)}
    </Badge>
  );
}

/** Repaid share as a bar + the percent in text (the bar alone is decoration). */
export function RepaidBar({ loan }: { loan: { principal: number; repaid: number } }) {
  const { t } = useLoansTranslation();
  const percent = repaidPercent(loan);
  return (
    <div className="flex min-w-32 items-center gap-2">
      <div className="h-2 flex-1 overflow-hidden rounded-badge bg-muted" aria-hidden="true">
        <div className="h-full w-(--repaid-size) bg-primary" style={{ '--repaid-size': `${percent}%` }} />
      </div>
      <span className="text-xs tabular-nums text-muted-foreground">{t('common.repaid', { percent })}</span>
    </div>
  );
}

declare module 'react' {
  interface CSSProperties {
    /** Repaid share in `RepaidBar` (a percentage), read by the `w-(--repaid-size)` utility. */
    '--repaid-size'?: string;
  }
}

export { useMonthLabel };
