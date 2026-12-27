import { CircleCheckIcon, CircleMinusIcon, CircleXIcon, ClockIcon, type LucideIcon } from 'lucide-react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Badge, useMemberLabel, usePick } from '@/modules/approvals/approvalsUi';
import { BalanceBreakdownRows, SickTiersLeft } from './BalanceBreakdown';
import { breakdownOf, tiersLeftOf } from './balanceBreakdownModel';
import { dayWords, formatDaysX100, lawSource, leaveTypeLabel } from './leaveModel';
import { leaveApi } from './leaveApi';
import type { LeaveBalance, LeaveCancellation, LeaveStatus, LeaveType } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';

export const leaveThClasses = 'px-4 py-3 text-start font-medium';
export const leaveTdClasses = 'px-4 py-3 text-start align-top';

const STATUS_LOOK: Record<LeaveStatus, { tone: 'info' | 'success' | 'danger' | 'muted'; icon: LucideIcon }> = {
  PENDING: { tone: 'info', icon: ClockIcon },
  APPROVED: { tone: 'success', icon: CircleCheckIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

/** A leave status = icon shape + text (never colour alone). */
export function LeaveStatusBadge({ status }: { status: LeaveStatus }) {
  const { t } = useLeaveTranslation();
  const look = STATUS_LOOK[status] ?? STATUS_LOOK.PENDING;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`status.${status}`)}
    </Badge>
  );
}

/** T-0221: who took the approved leave back, when and why. The API names no person, so it is HR, or you. */
export function CancellationNote({ cancellation }: { cancellation: LeaveCancellation }) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const member = useMemberLabel();
  return (
    <>
      <p>
        {t('takeBack.record', {
          when: dates.instant(cancellation.cancelled_at),
          who: member(cancellation.cancelled_by_membership_id, null, t('takeBack.hr')),
        })}
      </p>
      <p className="wrap-anywhere">{t('takeBack.recordReason', { reason: cancellation.reason })}</p>
    </>
  );
}

/**
 * The tenant's leave types (version in force today) + a code → name lookup (`leaveTypeLabel`): the masked code
 * `private` reads «إجازة» / "Leave" (T-0247); failure leaves the other codes shown.
 */
export function useLeaveTypes() {
  const client = useApiClient();
  const pick = usePick();
  const { t } = useLeaveTranslation();
  const types = useApiLoad(() => leaveApi.listTypes(client), [client]);
  const list: LeaveType[] = types.state.status === 'ready' ? types.state.data.items : [];
  const name = (code: string | null | undefined): string => leaveTypeLabel(code, list, pick, t('common.privateType'));
  return { types, list, name };
}

/**
 * The source of a type's rule in the reader's language (u635-2, u645-4): «نظام العمل، المادة 109», the implementing
 * regulation with its annex, or the server's text as sent when it has another shape.
 */
export function useLawSourceText() {
  const { t } = useLeaveTranslation();
  return (ref: string): string => {
    const source = lawSource(ref);
    if (source.key === 'request.law.regulation') return t(source.key, { annex: source.annex, n: source.n });
    return t('request.law.statutory', { ref: source.key === 'request.law.article' ? t(source.key, { n: source.n }) : ref });
  };
}

/** "21 days" with the number left-to-right inside Arabic text. */
export function Days({ x100, value }: { x100?: number; value?: number }) {
  const { t } = useLeaveTranslation();
  const shown = x100 !== undefined ? formatDaysX100(x100) : String(value ?? 0);
  return <>{t('common.days', { ...dayWords(shown) })}</>;
}

/**
 * One card per balance: available big, then the leave-year breakdown when the server sends one (annual, T-0252 S4) or
 * entitled / adjustments / used / pending; a sick card also lists what is left of each pay tier.
 */
export function BalanceCards({ items, typeName }: { items: readonly LeaveBalance[]; typeName: (code: string) => string }) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  return (
    <ul className="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-3">
      {items.map((balance) => {
        const breakdown = breakdownOf(balance);
        const rows: Array<[string, number]> = [
          [balance.balance_rule === 'SICK_TIERS' ? t('balance.sickTotal') : t('balance.entitled'), balance.entitled_x100],
          [t('balance.adjustment'), balance.adjustment_x100],
          [t('balance.used'), balance.used_x100],
          [t('balance.pending'), balance.pending_x100],
          // T-0141 (UAT L12): what is not counted, so the card adds up.
          ...(balance.not_counted ? ([[t('balance.notCounted'), -balance.not_counted.days_x100]] as Array<[string, number]>) : []),
        ];
        return (
          <li key={balance.leave_type_code} className="rounded-card border border-border bg-card p-4">
            <h3 className="text-sm font-semibold">{typeName(balance.leave_type_code)}</h3>
            <p className="mt-2 text-2xl font-semibold tabular-nums">
              <Days x100={balance.available_x100} />
            </p>
            {/* u683-5: a breakdown ends with its own «المتاح الآن» row, so the figure is named once. */}
            {breakdown ? null : (
              <p className="text-xs text-muted-foreground">
                {balance.balance_rule === 'SICK_TIERS' ? t('balance.sickAvailableHint') : t('balance.availableHint')}
              </p>
            )}
            {breakdown ? (
              <BalanceBreakdownRows breakdown={breakdown} pendingX100={balance.pending_x100} availableX100={balance.available_x100} />
            ) : (
              <dl className="mt-3 grid grid-cols-2 gap-x-4 gap-y-1 text-xs">
                {rows.map(([label, value]) => (
                  <div key={label} className="contents">
                    <dt className="text-muted-foreground">{label}</dt>
                    <dd className="text-end tabular-nums">{formatDaysX100(value)}</dd>
                  </div>
                ))}
              </dl>
            )}
            <SickTiersLeft tiers={tiersLeftOf(balance)} />
            {balance.balance_rule === 'SICK_TIERS' ? (
              <p className="mt-2 text-xs text-muted-foreground">
                {balance.sick_year
                  ? t('balance.sickYear', { from: dates.civil(balance.sick_year.first_day), to: dates.civil(balance.sick_year.last_day) })
                  : t('balance.noSickYear')}
              </p>
            ) : null}
            {balance.not_counted && !breakdown ? (
              <p className="mt-2 text-xs text-muted-foreground">
                {t('balance.notCountedWhy', { max: balance.not_counted.carry_over_max_days })}
              </p>
            ) : null}
          </li>
        );
      })}
    </ul>
  );
}
