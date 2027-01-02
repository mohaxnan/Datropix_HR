import { Link } from '@/app/router';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { formatDaysX100 } from '@/modules/leave/leaveModel';
import type { Settlement } from '../eosTypes';
import { useEosTranslation } from '../useEosTranslation';
import { type OpenLeave, openLeavesOf } from './openLeavesModel';

/** Each open leave, or change of one: its dates and days. Its type is not known here. */
function OpenLeaveList({ leaves }: { leaves: readonly OpenLeave[] }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const mayRead = usePermissions().can(PERMISSION.approvalsRead);
  return (
    <ul className="flex list-disc flex-col gap-1 ps-5">
      {leaves.map(({ id, change, approval_request_id: request, start_date: from, end_date: to, days_x100: days, decided }) => {
        const when = from === to ? dates.civil(from) : t('openLeaves.dates', { from: dates.civil(from), to: dates.civil(to) });
        return (
          <li key={id}>
            <span className="block font-medium">
              {t(`openLeaves.kind.${change ?? 'LEAVE'}`)}: {when}
            </span>
            <span className="block">{t(!change ? 'openLeaves.days' : days < 0 ? 'openLeaves.takes' : 'openLeaves.adds', { n: formatDaysX100(Math.abs(days)) })}</span>
            {decided ? <span className="block">{t('openLeaves.decided')}</span> : null}
            {request && mayRead ? (
              <Link href={APPROVALS_PATHS.request(request)} className="inline-flex items-center font-medium underline underline-offset-4 max-sm:min-h-11">
                {t('openLeaves.open')} <span className="sr-only">{when}</span>
              </Link>
            ) : null}
          </li>
        );
      })}
    </ul>
  );
}

/** Under the warning on the settlement: which leaves are open, and what has to be done about them. */
export function OpenLeavesNote({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const leaves = openLeavesOf(s);
  if (leaves.length === 0) return null;
  return (
    <div className="flex flex-col gap-1">
      <span>{t(`openLeaves.next.${s.status === 'DRAFT' ? (leaves.every(({ decided }) => decided) ? 'APPLYING' : 'FIRST') : s.status === 'PENDING_APPROVAL' ? 'WAITING' : 'SENT'}`)}</span>
      <OpenLeaveList leaves={leaves} />
    </div>
  );
}
