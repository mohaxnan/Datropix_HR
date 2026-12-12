import { GavelIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FilterTabs, LoadMore } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { caseStage, employeeActions, needsEmployee, stageDeadline } from '@/modules/discipline/caseModel';
import { Countdown, StageBadge } from '@/modules/discipline/caseUi';
import { useTypeName } from '@/modules/discipline/disciplineUi';
import { useDisciplineTranslation } from '@/modules/discipline/useDisciplineTranslation';
import { meApi } from './meApi';
import type { ViolationStatus } from './meTypes';
import { ME_PATHS } from './paths';
import { useMeTranslation } from './useMeTranslation';

type Filter = 'ALL' | ViolationStatus;
const FILTERS: Filter[] = ['ALL', 'PENDING_APPROVAL', 'APPROVED', 'REJECTED', 'CANCELLED'];

/**
 * `/me/violations` (مخالفاتي, spec 09 §7) — mobile-first cards: type, date, stage in my words, the one action
 * I can take now and its countdown. A banner when a case waits for me.
 */
export function MyViolationsPage() {
  const { t } = useMeTranslation();
  const { t: td } = useDisciplineTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const typeName = useTypeName();
  const [filter, setFilter] = useState<Filter>('ALL');
  const list = usePaged(
    (cursor) => meApi.violations(client, { status: filter === 'ALL' ? undefined : filter, cursor }),
    [client, filter],
  );
  const waiting = list.items.some((v) => needsEmployee(v, today));

  return (
    <>
      <PageHeader title={t('violations.title')} subtitle={t('disc.subtitle')} />
      {waiting ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('disc.banner')}
        </InlineMessage>
      ) : null}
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
        <EmptyState icon={GavelIcon} title={t('violations.emptyTitle')} description={filter === 'ALL' ? t('disc.empty') : t('violations.emptyFiltered')} />
      ) : (
        <>
          <ul aria-label={t('violations.caption')} className="grid gap-3 md:grid-cols-2">
            {list.items.map((v) => {
              const stage = caseStage(v, today);
              const due = stageDeadline(stage, v);
              const [action] = employeeActions(v, today);
              const href = ME_PATHS.violation(v.id);
              return (
                <li key={v.id} className="flex flex-col gap-2 rounded-card border border-border bg-card p-4 text-sm">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <Link href={href} className="font-medium text-primary underline-offset-4 hover:underline">
                      {typeName(v)}
                    </Link>
                    <span className="text-xs text-muted-foreground">{dates.civil(v.occurred_on)}</span>
                  </div>
                  <StageBadge stage={stage} audience="employee" />
                  {due && stage !== 'S2' ? <Countdown today={today} due={due} /> : null}
                  {action ? (
                    <Button asChild className="mt-1 w-full sm:w-auto">
                      <Link href={href}>{t(`disc.action.${action}`)}</Link>
                    </Button>
                  ) : null}
                </li>
              );
            })}
          </ul>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}
