import { InboxIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FilterTabs, LoadMore, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { Countdown, OverdueChip } from './caseUi';
import { disciplineApi } from './disciplineApi';
import type { Objection, ObjectionStatus } from './disciplineTypes';
import { Money, tdClasses, thClasses } from './disciplineUi';
import { DISCIPLINE_PATHS } from './paths';
import { useDisciplineTranslation } from './useDisciplineTranslation';

type Filter = 'OPEN' | 'OVERDUE' | 'ANSWERED' | 'WITHDRAWN';
const FILTERS: Filter[] = ['OPEN', 'OVERDUE', 'ANSWERED', 'WITHDRAWN'];

function queryOf(filter: Filter): { status?: ObjectionStatus; overdue?: boolean } {
  switch (filter) {
    case 'OPEN':
      return { status: 'SUBMITTED' };
    case 'OVERDUE':
      return { overdue: true };
    case 'WITHDRAWN':
      return { status: 'WITHDRAWN' };
    default:
      return {};
  }
}

/** Open first, then by answer deadline (spec 09 §4: sort by answer due ascending). */
function byDue(a: Objection, b: Objection): number {
  return a.answer_due_on.localeCompare(b.answer_due_on);
}

/**
 * `/discipline/objections` (spec 09 §4): employees' objections to answer within 15 days (Art. 72). Default
 * «مفتوحة»; «المتأخرة فقط» = `overdue=true`. A row opens the case at its objection section.
 */
export function ObjectionsPage() {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const directory = useEmployeeDirectory();
  const initial: Filter = new URLSearchParams(useLocationSearch()).get('overdue') === '1' ? 'OVERDUE' : 'OPEN';
  const [filter, setFilter] = useState<Filter>(initial);
  const list = usePaged((cursor) => disciplineApi.listObjections(client, { ...queryOf(filter), cursor }), [client, filter]);
  const items = (filter === 'ANSWERED' ? list.items.filter((o) => o.status !== 'SUBMITTED' && o.status !== 'WITHDRAWN') : list.items).slice().sort(byDue);
  const caseLink = (o: Objection) => `${DISCIPLINE_PATHS.violation(o.violation_id)}#objection`;
  const name = (o: Objection) => directory.name(o.employee_id) || t('common.unknownEmployee');

  function change(next: Filter) {
    setFilter(next);
    navigate(next === 'OVERDUE' ? `${DISCIPLINE_PATHS.objections}?overdue=1` : DISCIPLINE_PATHS.objections, { replace: true });
  }

  return (
    <>
      <PageHeader title={t('obj.queue')} subtitle={t('obj.subtitle')} />
      <FilterTabs label={t('obj.filter')} tabs={FILTERS.map((key) => ({ key, label: t(`obj.tab.${key}`) }))} value={filter} onChange={change} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : items.length === 0 ? (
        <EmptyState icon={InboxIcon} title={filter === 'OPEN' ? t('obj.empty') : t('obj.emptyFiltered')} />
      ) : (
        <>
          <ul aria-label={t('obj.caption')} className="flex flex-col gap-3 sm:hidden">
            {items.map((o) => (
              <li key={o.id} className="flex flex-col gap-1.5 rounded-card border border-border bg-card p-3 text-sm">
                <span className="font-medium">{t('obj.col.answerDue')}: {dates.civil(o.answer_due_on)}</span>
                {o.status === 'SUBMITTED' ? <Countdown today={today} due={o.answer_due_on} withDate={false} /> : null}
                <Link href={caseLink(o)} className="text-primary underline-offset-4 hover:underline">
                  {name(o)}
                </Link>
                <span className="inline-flex flex-wrap gap-1.5">
                  {t(`obj.status.${o.status}`)}
                  {o.overdue && o.status === 'SUBMITTED' ? <OverdueChip /> : null}
                </span>
              </li>
            ))}
          </ul>
          <div className="hidden sm:block">
            <TableRegion label={t('obj.caption')}>
              <table className="w-full text-sm">
                <caption className="sr-only">{t('obj.caption')}</caption>
                <thead className="bg-muted text-muted-foreground">
                  <tr>
                    <th scope="col" className={thClasses}>{t('col.employee')}</th>
                    <th scope="col" className={thClasses}>{t('obj.col.penalty')}</th>
                    <th scope="col" className={thClasses}>{t('obj.col.submitted')}</th>
                    <th scope="col" className={thClasses}>{t('obj.col.answerDue')}</th>
                    <th scope="col" className={thClasses}>{t('obj.col.status')}</th>
                  </tr>
                </thead>
                <tbody>
                  {items.map((o) => (
                    <tr key={o.id} className="border-t border-border">
                      <th scope="row" className={thClasses}>
                        <Link href={caseLink(o)} className="text-primary underline-offset-4 hover:underline">
                          {name(o)}
                        </Link>
                      </th>
                      <td className={tdClasses}>{o.penalty_amount > 0 ? <Money halalas={o.penalty_amount} unit /> : '—'}</td>
                      <td className={tdClasses}>{dates.instant(o.submitted_at)}</td>
                      <td className={tdClasses}>
                        {dates.civil(o.answer_due_on)}
                        {o.status === 'SUBMITTED' ? (
                          <span className="block">
                            <Countdown today={today} due={o.answer_due_on} withDate={false} />
                          </span>
                        ) : null}
                      </td>
                      <td className={tdClasses}>
                        <span className="inline-flex flex-wrap gap-1.5">
                          {t(`obj.status.${o.status}`)}
                          {o.overdue && o.status === 'SUBMITTED' ? <OverdueChip /> : null}
                        </span>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableRegion>
          </div>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}
