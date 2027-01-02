import {
  BadgeCheckIcon,
  CalculatorIcon,
  CalendarClockIcon,
  CircleAlertIcon,
  CircleCheckIcon,
  CircleMinusIcon,
  CircleXIcon,
  ClockIcon,
  HandCoinsIcon,
  HandHeartIcon,
  type LucideIcon,
} from 'lucide-react';
import { Badge } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { repaidPercent } from './loansModel';
import type { InstallmentState, Loan, LoanInstallment, LoanStage } from './loanTypes';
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

const STAGE_LOOK: Record<LoanStage, { tone: Tone; icon: LucideIcon }> = {
  AWAITING_APPROVAL: { tone: 'info', icon: ClockIcon },
  AWAITING_PAYOUT: { tone: 'warning', icon: HandCoinsIcon },
  REPAYING: { tone: 'info', icon: CircleCheckIcon },
  REPAID: { tone: 'success', icon: BadgeCheckIcon },
  FORGIVEN: { tone: 'muted', icon: HandHeartIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

/** Loan stage = icon shape + text (never colour alone). */
export function LoanStageBadge({ stage }: { stage: LoanStage }) {
  const { t } = useLoansTranslation();
  const look = STAGE_LOOK[stage] ?? STAGE_LOOK.AWAITING_APPROVAL;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`stage.${stage}`)}
    </Badge>
  );
}

const STATE_LOOK: Record<InstallmentState, { tone: Tone; icon: LucideIcon }> = {
  SCHEDULED: { tone: 'muted', icon: ClockIcon },
  IN_RUN: { tone: 'info', icon: CalculatorIcon },
  DEDUCTED: { tone: 'success', icon: CircleCheckIcon },
  CARRIED: { tone: 'warning', icon: CircleAlertIcon },
  POSTPONED: { tone: 'warning', icon: CalendarClockIcon },
  SETTLED_EARLY: { tone: 'success', icon: BadgeCheckIcon },
  SETTLED_EOS: { tone: 'success', icon: BadgeCheckIcon },
  FORGIVEN: { tone: 'muted', icon: HandHeartIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
  RESCHEDULED: { tone: 'muted', icon: CircleMinusIcon },
};

/** The state of one installment as the server gives it, with the month it was moved from. */
export function InstallmentStateBadge({ installment }: { installment: Pick<LoanInstallment, 'state' | 'postponed_from_month'> }) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  const look = STATE_LOOK[installment.state] ?? STATE_LOOK.SCHEDULED;
  return (
    <>
      <Badge tone={look.tone} icon={look.icon}>
        {t(`state.${installment.state}`)}
      </Badge>
      {installment.postponed_from_month ? (
        <span className="mt-1 block text-xs text-muted-foreground">{t('detail.movedFrom', { month: monthLabel(installment.postponed_from_month) })}</span>
      ) : null}
    </>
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

/** What the company forgave, under what was repaid and never in it; nothing where nothing was forgiven. */
export function ForgivenLine({ loan }: { loan: Pick<Loan, 'forgiven'> }) {
  const { t } = useLoansTranslation();
  return loan.forgiven ? (
    <span className="mt-1 block text-xs font-normal text-muted-foreground">
      {t('forgiven.label')} <Money halalas={loan.forgiven} />
    </span>
  ) : null;
}

declare module 'react' {
  interface CSSProperties {
    /** Repaid share in `RepaidBar` (a percentage), read by the `w-(--repaid-size)` utility. */
    '--repaid-size'?: string;
  }
}

export { useMonthLabel };
