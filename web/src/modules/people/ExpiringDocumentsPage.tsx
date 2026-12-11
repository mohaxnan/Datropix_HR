import type { Schemas } from '@datropix/api-client';
import { FileCheckIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { appendUnique } from '@/lib/appendUnique';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { PEOPLE_PAGE_SIZE, peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import { EXPIRY_WINDOW_DAYS, ExpiryBadge, Ltr, tdClasses, thClasses, useBilingual } from './peopleUi';
import { usePeopleTranslation } from './usePeopleTranslation';

type Row = Schemas['ExpiringDocument'];

/** `/people/expiring-documents` — documents of active employees expired or expiring in 60 days, soonest first. */
export function ExpiringDocumentsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const { state, reload, setData } = useApiLoad(
    () => peopleApi.listExpiringDocuments(client, { within_days: EXPIRY_WINDOW_DAYS, limit: PEOPLE_PAGE_SIZE }),
    [client],
  );
  const [loadingMore, setLoadingMore] = useState(false);
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);

  async function loadMore() {
    if (state.status !== 'ready' || !state.data.page.next_cursor) return;
    setLoadingMore(true);
    setMoreFailure(null);
    const outcome = await callApi(() =>
      peopleApi.listExpiringDocuments(client, {
        within_days: EXPIRY_WINDOW_DAYS,
        limit: PEOPLE_PAGE_SIZE,
        cursor: state.data.page.next_cursor ?? undefined,
      }),
    );
    setLoadingMore(false);
    if (!outcome.ok) {
      setMoreFailure(outcome.failure);
      return;
    }
    const withId = (rows: Row[]) => rows.map((row) => ({ ...row, id: row.document_id }));
    setData({ items: appendUnique(withId(state.data.items), withId(outcome.data.items)), page: outcome.data.page });
  }

  return (
    <>
      <PageHeader title={t('expiring.title')} subtitle={t('expiring.subtitle', { days: EXPIRY_WINDOW_DAYS })} />
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={FileCheckIcon} title={t('expiring.emptyTitle')} description={t('expiring.empty', { days: EXPIRY_WINDOW_DAYS })} />
      ) : (
        <>
          <div
            className={cn('overflow-x-auto rounded-card border border-border', focusRingClasses)}
            role="region"
            aria-label={t('expiring.caption')}
            tabIndex={0}
          >
            <table className="w-full text-sm">
              <caption className="sr-only">{t('expiring.caption')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>{t('expiring.col.employee')}</th>
                  <th scope="col" className={thClasses}>{t('expiring.col.document')}</th>
                  <th scope="col" className={thClasses}>{t('expiring.col.expiry')}</th>
                  <th scope="col" className={thClasses}>{t('expiring.col.state')}</th>
                </tr>
              </thead>
              <tbody>
                {state.data.items.map((row) => (
                  <tr key={row.document_id} className="border-t border-border">
                    <th scope="row" className={thClasses}>
                      <Link
                        href={PEOPLE_PATHS.employee(row.employee_id)}
                        className="rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        {pick(row.employee_full_name_ar, row.employee_full_name_en)}
                      </Link>
                      <span className="block text-xs font-normal text-muted-foreground">
                        <Ltr>{row.employee_code}</Ltr>
                      </span>
                    </th>
                    <td className={tdClasses}>{t(`docType.${row.document_type}`)}</td>
                    <td className={cn(tdClasses, 'whitespace-nowrap')}>{dates.recorded(row.expiry_date)}</td>
                    <td className={tdClasses}>
                      <ExpiryBadge daysLeft={row.days_left} />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {moreFailure ? <SaveFailureMessage failure={moreFailure} /> : null}
          {state.data.page.has_more ? (
            <div className="mt-4">
              <Button variant="outline" onClick={() => void loadMore()} disabled={loadingMore}>
                {loadingMore ? t('common.loadingMore') : t('common.loadMore')}
              </Button>
            </div>
          ) : null}
        </>
      )}
    </>
  );
}
