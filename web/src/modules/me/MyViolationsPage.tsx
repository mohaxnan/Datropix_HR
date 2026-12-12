import { GavelIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { FilterTabs, LoadMore } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { useDisciplineTranslation } from '@/modules/discipline/useDisciplineTranslation';
import { ViolationsTable } from '@/modules/discipline/ViolationsPages';
import { meApi } from './meApi';
import type { ViolationStatus } from './meTypes';
import { useMeTranslation } from './useMeTranslation';

type Filter = 'ALL' | ViolationStatus;
const FILTERS: Filter[] = ['ALL', 'PENDING_APPROVAL', 'APPROVED', 'REJECTED', 'CANCELLED'];

/** `/me/violations` (مخالفاتي) — the violations recorded against me, by status. Read only (w124-2). */
export function MyViolationsPage() {
  const { t } = useMeTranslation();
  const { t: td } = useDisciplineTranslation();
  const client = useApiClient();
  const [filter, setFilter] = useState<Filter>('ALL');
  const list = usePaged(
    (cursor) => meApi.violations(client, { status: filter === 'ALL' ? undefined : filter, cursor }),
    [client, filter],
  );

  return (
    <>
      <PageHeader title={t('violations.title')} subtitle={t('violations.pageSubtitle')} />
      <FilterTabs
        label={t('violations.filter')}
        tabs={FILTERS.map((key) => ({ key, label: key === 'ALL' ? t('violations.all') : td(`status.${key}`) }))}
        value={filter}
        onChange={setFilter}
      />
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState
          icon={GavelIcon}
          title={t('violations.emptyTitle')}
          description={filter === 'ALL' ? t('violations.empty') : t('violations.emptyFiltered')}
        />
      ) : (
        <>
          <ViolationsTable items={list.items} caption={t('violations.caption')} withEmployee={false} linkToDetail={false} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}
