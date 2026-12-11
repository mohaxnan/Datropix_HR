import { FileTextIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { LEAVE_APPROVAL_TYPE_CODE } from '@/modules/leave/leaveTypes';
import { CORRECTION_APPROVAL_TYPE_CODE } from '@/modules/time/timeTypes';
import { shortRef } from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import { type ApprovalRequest, OPEN_STATUSES, type RequestType } from './approvalsTypes';
import { FilterTabs, LoadMore, Ltr, Notice, StatusBadge, TableRegion, tdClasses, thClasses, usePick } from './approvalsUi';
import { APPROVALS_PATHS } from './paths';
import { SubmitDialog } from './RequestDialogs';
import { usePaged } from './usePaged';
import { useApprovalsTranslation } from './useApprovalsTranslation';

type Tab = 'open' | 'closed';

/**
 * Types this user may submit now: enabled, and by themselves unless they may submit on behalf.
 * Leave requests start from the leave screen (they need dates, a day count and a balance check);
 * attendance corrections from the attendance calendar (they need the day and its times).
 */
const MODULE_ONLY_TYPES: ReadonlySet<string> = new Set([LEAVE_APPROVAL_TYPE_CODE, CORRECTION_APPROVAL_TYPE_CODE]);

export function submittableTypes(types: readonly RequestType[], onBehalf: boolean): RequestType[] {
  return types.filter(
    (type) => type.enabled && !MODULE_ONLY_TYPES.has(type.code) && (type.submit_mode !== 'ON_BEHALF' || onBehalf),
  );
}

/** `/requests` — the requests I submitted, open first; "New request" opens the submit dialog. */
export function MyRequestsPage() {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const [tab, setTab] = useState<Tab>('open');
  const [submitting, setSubmitting] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const list = usePaged((cursor) => approvalsApi.listMyRequests(client, { cursor }), [client]);
  const types = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);

  const typeList = types.state.status === 'ready' ? types.state.data.items : [];
  const canSubmit = permissions.can(PERMISSION.approvalsSubmit) || permissions.can(PERMISSION.approvalsSubmitOnBehalf);
  const offered = canSubmit ? submittableTypes(typeList, permissions.can(PERMISSION.approvalsSubmitOnBehalf)) : [];
  const typeName = (request: ApprovalRequest) => {
    const type = typeList.find((candidate) => candidate.id === request.request_type_id);
    return type ? pick(type.name_ar, type.name_en) : request.request_type_code;
  };
  const shown = list.items.filter((request) => OPEN_STATUSES.includes(request.status) === (tab === 'open'));

  function submitted(request: ApprovalRequest) {
    setSubmitting(false);
    setNotice(t('submit.submitted'));
    list.update((items) => [request, ...items]);
    setTab('open');
  }

  return (
    <>
      <PageHeader
        title={t('requests.title')}
        subtitle={t('requests.subtitle')}
        actions={
          offered.length > 0 ? (
            <Button type="button" onClick={() => setSubmitting(true)}>
              <PlusIcon aria-hidden="true" />
              {t('requests.new')}
            </Button>
          ) : null
        }
      />
      <Notice text={notice} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : (
        <>
          <FilterTabs
            label={t('requests.caption')}
            value={tab}
            onChange={setTab}
            tabs={[
              { key: 'open', label: t('requests.tab.open') },
              { key: 'closed', label: t('requests.tab.closed') },
            ]}
          />
          {shown.length === 0 ? (
            <EmptyState
              icon={FileTextIcon}
              title={t('requests.emptyTitle')}
              description={
                tab === 'closed'
                  ? t('requests.emptyClosed')
                  : types.state.status === 'ready' && offered.length === 0
                    ? t('requests.noTypes')
                    : t('requests.emptyOpen')
              }
            />
          ) : (
            <TableRegion label={t('requests.caption')}>
              <table className="w-full text-sm">
                <caption className="sr-only">{t('requests.caption')}</caption>
                <thead className="bg-muted text-muted-foreground">
                  <tr>
                    <th scope="col" className={thClasses}>{t('requests.col.type')}</th>
                    <th scope="col" className={thClasses}>{t('requests.col.number')}</th>
                    <th scope="col" className={thClasses}>{t('requests.col.date')}</th>
                    <th scope="col" className={thClasses}>{t('requests.col.status')}</th>
                    <th scope="col" className={thClasses}>{t('requests.col.currentStep')}</th>
                  </tr>
                </thead>
                <tbody>
                  {shown.map((request) => {
                    const number = shortRef(request.id);
                    return (
                      <tr key={request.id} className="border-t border-border">
                        <th scope="row" className={thClasses}>
                          <Link
                            href={APPROVALS_PATHS.request(request.id)}
                            className="text-primary underline-offset-4 hover:underline"
                          >
                            {typeName(request)}
                          </Link>
                        </th>
                        <td className={tdClasses}>
                          <Ltr>{number}</Ltr>
                        </td>
                        <td className={tdClasses}>{dates.instant(request.submitted_at)}</td>
                        <td className={tdClasses}>
                          <StatusBadge status={request.status} />
                        </td>
                        <td className={tdClasses}>
                          {request.status === 'RETURNED' ? (
                            <Button
                              type="button"
                              size="sm"
                              variant="outline"
                              aria-label={t('requests.resubmitRow', { number })}
                              onClick={() => navigate(APPROVALS_PATHS.request(request.id))}
                            >
                              {t('requests.resubmit')}
                            </Button>
                          ) : request.status === 'IN_APPROVAL' && request.current_step ? (
                            t('detail.stepLabel', { n: request.current_step })
                          ) : (
                            <span className="text-muted-foreground">—</span>
                          )}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableRegion>
          )}
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {submitting ? <SubmitDialog types={offered} onClose={() => setSubmitting(false)} onSubmitted={submitted} /> : null}
    </>
  );
}
