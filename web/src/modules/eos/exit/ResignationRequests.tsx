import { CircleCheckIcon, CircleMinusIcon, CircleXIcon, ClockIcon, type LucideIcon } from 'lucide-react';
import type { Schemas } from '@datropix/api-client';
import { Link } from '@/app/router';
import { ApiFailureState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, LoadMore, TableRegion } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { usePaged } from '@/modules/approvals/usePaged';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { tdClasses, thClasses } from '../eosUi';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';
import { exitApi } from './exitApi';

const LOOK: Record<Schemas['ResignationStatus'], { tone: 'info' | 'success' | 'danger' | 'muted'; icon: LucideIcon }> = {
  PENDING: { tone: 'info', icon: ClockIcon },
  APPROVED: { tone: 'success', icon: CircleCheckIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  WITHDRAWN: { tone: 'muted', icon: CircleMinusIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

/** What employees sent themselves. Read only: it is decided among the approvals. Not there while employees cannot send one and none was sent. */
export function ResignationRequests() {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const mayOpen = usePermissions().can(PERMISSION.approvalsRead);
  const list = usePaged((cursor) => exitApi.resignations(client, cursor), [client]);
  const settings = useApiLoad(() => exitApi.resignationSettings(client), [client]);
  if (list.state.status === 'loading') return null;
  const title = (
    <h2 className="mb-3 text-lg font-semibold">
      {t('exit.requests.title')}
    </h2>
  );
  if (list.state.status === 'failed') {
    return (
      <section className="mt-8">
        {title}
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      </section>
    );
  }
  if (list.items.length === 0 && !(settings.state.status === 'ready' && settings.state.data.available)) return null;
  const caption = t('exit.requests.title');
  return (
    <section className="mt-8">
      {title}
      {list.items.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('exit.requests.empty')}</p>
      ) : (
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                {(['employee', 'sentOn', 'lastDay', 'reason', 'status', 'next'] as const).map((key) => (
                  <th key={key} scope="col" className={thClasses}>
                    {t(`exit.requests.col.${key}`)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {list.items.map((one) => (
                <tr key={one.id} className="border-t border-border">
                  <th scope="row" className={thClasses}>
                    {directory.name(one.employee_id) || t('common.unknownEmployee')}
                  </th>
                  <td className={cn(tdClasses, 'whitespace-nowrap')}>{dates.civil(one.requested_on)}</td>
                  <td className={cn(tdClasses, 'whitespace-nowrap')}>{dates.civil(one.last_working_day)}</td>
                  <td className={tdClasses}>{t(`exit.requests.reason.${one.reason_code}`)}</td>
                  <td className={tdClasses}>
                    <Badge tone={LOOK[one.status].tone} icon={LOOK[one.status].icon}>
                      {t(`exit.requests.status.${one.status}`)}
                    </Badge>
                    {one.open_days !== null ? <span className="mt-1 block text-xs text-muted-foreground">{t('exit.requests.waiting', { days: t('exit.days', { count: one.open_days }) })}</span> : null}
                    {one.withdrawal_recorded_on ? <span className="mt-1 block text-xs text-muted-foreground">{t('exit.requests.takenBack', { date: dates.civil(one.withdrawal_recorded_on) })}</span> : null}
                  </td>
                  <td className={tdClasses}>
                    <span className="flex flex-col items-start gap-1">
                      {one.exit_case_id ? (
                        <Link href={EOS_PATHS.exitCase(one.exit_case_id)} className="text-primary underline-offset-4 hover:underline">
                          {t('exit.form.openCase')}
                        </Link>
                      ) : null}
                      {one.approval_request_id && mayOpen ? (
                        <Link href={APPROVALS_PATHS.request(one.approval_request_id)} className="text-primary underline-offset-4 hover:underline">
                          {t('exit.requests.open')}
                        </Link>
                      ) : null}
                      {one.case_problem ? <InlineMessage tone="warning">{t(`exit.requests.problem.${one.case_problem}`)}</InlineMessage> : null}
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
    </section>
  );
}
