import { Link } from '@/app/router';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { TIME_PATHS } from '@/modules/time/paths';
import { useMonthLabel } from '@/modules/time/timeUi';
import type { Settlement } from '../eosTypes';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';

// What attendance still holds about somebody who may never be in a run again (`eos/src/open_attendance.rs`). Worked out at reading: in the
// answer of a change it is empty.

/** What the changed days that no run has are worth, and that nothing settles them by itself. */
export function OpenDifferences({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const sum = s.attendance_differences;
  if (!sum) return null;
  return (
    <span className="block">
      {sum.to_pay > 0 ? (
        <span className="block">
          {t('openAttendance.toPay')} <Money halalas={sum.to_pay} unit />
        </span>
      ) : null}
      {sum.to_take < 0 ? (
        <span className="block">
          {t('openAttendance.toTake')} <Money halalas={-sum.to_take} unit />
        </span>
      ) : null}
      {sum.without_amount > 0 ? <span className="block">{t('openAttendance.noAmount', { number: sum.without_amount })}</span> : null}
      <span className="block">{t('openAttendance.byHand')}</span>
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
