import { DownloadIcon, FileSearchIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { saveBlob } from '@/modules/letters/lettersModel';
import { type AllFilters, EXCEL_MAX, NO_FILTERS, allRequestsHref, allRequestsQuery, readAllFilters, searchOfOpened, takeOpened } from './allRequests';
import { AllRequestsFilters } from './AllRequestsFilters';
import { AllRequestsTable } from './AllRequestsTable';
import { approvalsApi } from './approvalsApi';
import type { RequestOverviewItem } from './approvalsTypes';
import { LoadMore } from './approvalsUi';
import { usePaged } from './usePaged';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/**
 * `/all-requests` (T-0206): every request in the reader's reach, for "where is my request?". Without the right the
 * address answers like any address that does not exist: nothing here says that there is such a page.
 */
export function AllRequestsPage() {
  const { can } = usePermissions();
  return can(PERMISSION.approvalsRead) ? <AllRequests /> : <NotFoundPage />;
}

function AllRequests() {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const search = useLocationSearch();
  // The typed name stays in memory: not in the address, and so not in the history of the browser.
  const [q, setQ] = useState(() => searchOfOpened(allRequestsHref(readAllFilters(search))));
  const filters = { ...readAllFilters(search), q };
  const href = allRequestsHref(filters);
  const list = usePaged<RequestOverviewItem>((cursor) => approvalsApi.listAllRequests(client, allRequestsQuery(filters), cursor), [client, href, q]);
  const { state } = list;
  const ready = state.status === 'ready';
  // The server's first answer decides whether this reader may know of the page at all.
  const [allowed, setAllowed] = useState(false);
  useEffect(() => {
    if (ready) setAllowed(true);
  }, [ready]);
  const listRef = useReturnToRequest(href, ready);

  if (state.status === 'failed' && state.failure.kind === 'denied') return <NotFoundPage />;
  if (!allowed && state.status === 'loading') return <LoadingState lines={8} />;

  // `total` stands beside the page of items in the same answer, so the two never come from different questions.
  const total = ready && 'total' in state.data && typeof state.data.total === 'number' ? state.data.total : null;
  const filtered = Object.values(filters).some((value) => value !== '');
  const apply = (next: AllFilters) => {
    setQ(next.q);
    navigate(allRequestsHref(next), { replace: true });
  };

  return (
    <>
      <PageHeader title={t('all.title')} subtitle={t('all.subtitle')} />
      <AllRequestsFilters filters={filters} filtered={filtered} onApply={apply} />
      <div className="mb-3 flex min-h-11 flex-wrap items-center justify-between gap-3">
        <p role="status" className="text-sm font-medium">
          {total === null ? '' : t('all.count', { count: total })}
        </p>
        <ExcelButton key={`${href} ${q}`} filters={filters} total={total} />
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState
          icon={FileSearchIcon}
          title={t('all.emptyTitle')}
          description={t(filtered ? 'all.emptyFiltered' : 'all.empty')}
          action={
            filtered ? (
              <Button type="button" variant="outline" onClick={() => apply(NO_FILTERS)}>
                {t('all.clear')}
              </Button>
            ) : undefined
          }
        />
      ) : (
        <div ref={listRef}>
          <AllRequestsTable
            items={list.items}
            href={href}
            search={q}
            onReminder={(id, next) => list.update((items) => items.map((item) => (item.id === id ? { ...item, ...next } : item)))}
            onStale={list.reload}
          />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </div>
      )}
    </>
  );
}

/** Back from a request: the focus returns to its row, if the first page of the list has it. */
function useReturnToRequest(href: string, ready: boolean) {
  const ref = useRef<HTMLDivElement>(null);
  const done = useRef(false);
  useEffect(() => {
    if (!ready || done.current) return;
    done.current = true;
    const id = takeOpened(href);
    const link = id ? ref.current?.querySelector<HTMLElement>(`[data-request-link="${id}"]`) : null;
    link?.scrollIntoView({ block: 'center' });
    link?.focus({ preventScroll: true });
  }, [href, ready]);
  return ref;
}

/** The file holds every request of the count beside it, also those not loaded yet: the same question to the server. */
function ExcelButton({ filters, total }: { filters: AllFilters; total: number | null }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function download() {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => approvalsApi.exportAllRequests(client, allRequestsQuery(filters)));
    setBusy(false);
    if (outcome.ok) saveBlob(`requests-${today}.xlsx`, outcome.data as Blob);
    else setFailure(outcome.failure);
  }

  return (
    <div className="flex flex-col items-end gap-2">
      <Button type="button" variant="outline" className="max-sm:h-11" disabled={busy || !total} aria-busy={busy || undefined} onClick={() => void download()}>
        <DownloadIcon aria-hidden="true" />
        {busy ? t('all.excelBusy') : t('all.excel')}
      </Button>
      {failure?.details.some((detail) => detail.code === 'TOO_MANY_ROWS') ? (
        <InlineMessage tone="warning" role="alert">
          {t('all.excelTooMany', { max: EXCEL_MAX })}
        </InlineMessage>
      ) : failure ? (
        <SaveFailureMessage failure={failure} />
      ) : null}
    </div>
  );
}
