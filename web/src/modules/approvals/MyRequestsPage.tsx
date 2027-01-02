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
import { TicketLinks } from '@/modules/tickets/TicketLinks';
import { TripLinks } from '@/modules/trips/TripLinks';
import { shortRef } from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import { type ApprovalRequest, OPEN_STATUSES } from './approvalsTypes';
import { FilterTabs, LoadMore, Ltr, StatusBadge, TableRegion, tdClasses, thClasses, usePick } from './approvalsUi';
import { SentForLine } from './forWhom';
import { APPROVALS_PATHS } from './paths';
import { usePaged } from './usePaged';
import { isSentFromRecord } from './requestFacts';
import { hasSomethingToEdit } from './resubmitFacts';
import { useApprovalsTranslation } from './useApprovalsTranslation';

type Tab = 'open' | 'closed';

/** `/requests` — the requests I submitted, open first; "New request" opens the submit dialog. */
export function MyRequestsPage() {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const [tab, setTab] = useState<Tab>('open');
  const list = usePaged((cursor) => approvalsApi.listMyRequests(client, { cursor }), [client]);
  const types = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);

  const typeList = types.state.status === 'ready' ? types.state.data.items : [];
  const canSubmit = permissions.can(PERMISSION.approvalsSubmit) || permissions.can(PERMISSION.approvalsSubmitOnBehalf);
  const typeOf = (request: ApprovalRequest) => typeList.find((candidate) => candidate.id === request.request_type_id);
  const typeName = (request: ApprovalRequest) => {
    const type = typeOf(request);
    return type ? pick(type.name_ar, type.name_en) : t('detail.otherType');
  };
  const shown = list.items.filter((request) => OPEN_STATUSES.includes(request.status) === (tab === 'open'));

  return (
    <>
      <PageHeader
        title={t('requests.title')}
        subtitle={t('requests.subtitle')}
        actions={
          canSubmit ? (
            <Button type="button" onClick={() => navigate(APPROVALS_PATHS.newRequest())}>
              <PlusIcon aria-hidden="true" />
              {t('requests.new')}
            </Button>
          ) : null
        }
      />
      <div className="mb-4 flex flex-wrap items-center gap-2 empty:hidden">
        <TripLinks />
        <TicketLinks />
      </div>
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
                  : !canSubmit
                    ? t('requests.noTypes')
                    : t('requests.emptyOpen')
              }
            />
          ) : (
            <TableRegion label={t('requests.caption')}>
              <table className="stack-table w-full text-sm">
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
                    const canEdit = hasSomethingToEdit(request, typeOf(request));
                    return (
                      <tr key={request.id} className="border-t border-border">
                        <th scope="row" className={thClasses}>
                          <Link
                            href={APPROVALS_PATHS.request(request.id)}
                            className="text-primary underline-offset-4 hover:underline"
                          >
                            {typeName(request)}
                          </Link>
                          <SentForLine request={request} />
                        </th>
                        <td data-label={t('requests.col.number')} className={tdClasses}>
                          <Ltr>{number}</Ltr>
                        </td>
                        <td data-label={t('requests.col.date')} className={tdClasses}>{dates.instant(request.submitted_at)}</td>
                        <td data-label={t('requests.col.status')} className={tdClasses}>
                          <StatusBadge status={request.status} takenBack={request.taken_back_at} />
                        </td>
                        <td data-label={t('requests.col.currentStep')} className={tdClasses}>
                          {request.status === 'RETURNED' && !isSentFromRecord(request.request_type_code) ? (
                            <Button
                              type="button"
                              size="sm"
                              variant="outline"
                              aria-label={t(canEdit ? 'requests.resubmitRow' : 'resubmit.actionRow', { number })}
                              onClick={() => navigate(APPROVALS_PATHS.request(request.id))}
                            >
                              {t(canEdit ? 'requests.resubmit' : 'resubmit.action')}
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
    </>
  );
}
