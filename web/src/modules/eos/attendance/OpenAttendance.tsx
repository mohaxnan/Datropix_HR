import { Link } from '@/app/router';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { PAYROLL_PATHS } from '@/modules/payroll/paths';
import { TIME_PATHS } from '@/modules/time/paths';
import { useDuration, useMonthLabel } from '@/modules/time/timeUi';
import type { Settlement } from '../eosTypes';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';

// What attendance still holds about somebody who may never be in a run again (`eos/src/open_attendance.rs`). Worked out at reading: in the
// answer of a change it is empty.

/** The overtime of a month that paid it by hand stands apart on the server: it is in neither of the first two. */
const AMOUNTS = [['toPay', 'to_pay'], ['toTake', 'to_take'], ['handToPay', 'by_hand_to_pay'], ['handToTake', 'by_hand_to_take']] as const;

/** What the changed days that no run has are worth, and that nothing settles them by itself. */
export function OpenDifferences({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const duration = useDuration();
  const sum = s.attendance_differences;
  if (!sum) return null;
  return (
    <span className="block">
      {AMOUNTS.map(([word, field]) => {
        const amount = sum[field] ?? 0;
        return amount === 0 ? null : (
          <span key={field} className="block">
            {t(`openAttendance.${word}`)} <Money halalas={Math.abs(amount)} unit />
          </span>
        );
      })}
      {sum.without_amount > 0 ? <span className="block">{t('openAttendance.noAmount', { number: sum.without_amount })}</span> : null}
      {AMOUNTS.every(([, field]) => !sum[field]) && sum.without_amount === 0 ? <span className="block">{t('openAttendance.nothingYet', { number: sum.count })}</span> : null}
      {/* A server that does not send the minutes: it may be so, nobody knows. */}
      {sum.overtime_waiting_minutes === undefined ? <span className="block">{t('openAttendance.overtime')}</span> : null}
      {sum.overtime_waiting_minutes ? <span className="block">{t('openAttendance.overtimeWaiting', { time: duration(sum.overtime_waiting_minutes) })}</span> : null}
      <span className="block">{t(s.status === 'DRAFT' ? 'openAttendance.inDraft' : 'openAttendance.byHand')}</span>
    </span>
  );
}

/** The monthly sheets that are open although the run was sent without them. */
export function OpenSheets({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const month = useMonthLabel();
  const dates = useDateFormatters();
  const mayRead = usePermissions().can(PERMISSION.timeAttendanceRead);
  return (
    <ul className="list-disc ps-5">
      {(s.unconfirmed_sheets ?? []).map((one) => (
        <li key={`${one.run_id}-${one.month}-${one.pay_group_id}`}>
          {month(one.month)}
          {one.pay_group_id ? ` (${t('openAttendance.group')})` : null}: {t('openAttendance.days', { from: dates.civil(one.from), to: dates.civil(one.to) })}
          {/* The page of the sheets shows those of a legal entity only. */}
          {mayRead && !one.pay_group_id ? (
            <>
              {' '}
              <Link href={TIME_PATHS.sheet(one.legal_entity_id, one.month)} className="font-medium underline underline-offset-4">
                {t('openAttendance.open')} <span className="sr-only">{month(one.month)}</span>
              </Link>
            </>
          ) : null}
        </li>
      ))}
    </ul>
  );
}

/** Approved trips that no run pays, and who pays them then. */
export function UnpaidTrips({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const trips = s.unpaid_trips;
  return (
    <span className="block">
      {trips ? (
        <span className="block">
          {t('openAttendance.trips', { number: trips.count })} <Money halalas={trips.amount} unit />
        </span>
      ) : null}
      <span className="block">{t(s.status === 'DRAFT' ? 'openAttendance.tripsDraft' : 'openAttendance.tripsOutside')}</span>
    </span>
  );
}

/** Salaries of his that took another unpaid leave than is right now (T-0294): none of it is in this settlement before the payslip is corrected. */
export function LateLeave({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const mayRead = usePermissions().can(PERMISSION.payrollRunRead);
  const sum = s.late_unpaid_leave;
  return (
    <span className="block">
      {sum && sum.to_pay !== 0 ? (
        <span className="block">
          {t('openAttendance.toPay')} <Money halalas={sum.to_pay} unit />
        </span>
      ) : null}
      {sum && sum.to_take !== 0 ? (
        <span className="block">
          {t('openAttendance.toTake')} <Money halalas={Math.abs(sum.to_take)} unit />
        </span>
      ) : null}
      {sum && sum.without_amount > 0 ? <span className="block">{t('openAttendance.lateLeaveNoAmount', { number: sum.without_amount })}</span> : null}
      <span className="block">{t('openAttendance.lateLeaveHow')}</span>
      {mayRead ? (
        <Link href={PAYROLL_PATHS.lateUnpaidLeave({ employee: s.employee_id })} className="font-medium underline underline-offset-4">
          {t('openAttendance.lateLeaveLink')}
        </Link>
      ) : null}
    </span>
  );
}
