import { BriefcaseIcon, CircleCheckIcon, CircleMinusIcon } from 'lucide-react';
import { useState } from 'react';
import { usePeopleTranslation } from './usePeopleTranslation';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { PEOPLE_PAGE_SIZE, peopleApi } from './peopleApi';
import { Badge, Ltr, NotSet, tdClasses, thClasses, useBilingual } from './peopleUi';

/** `/people/positions` — job titles with their SSCO codes, pages of 25. */
export function PositionsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick, other, otherLang } = useBilingual();
  const [cursors, setCursors] = useState<Array<string | undefined>>([undefined]);
  const pageIndex = cursors.length - 1;
  const cursor = cursors[pageIndex];
  const { state, reload } = useApiLoad(() => peopleApi.listPositions(client, { limit: PEOPLE_PAGE_SIZE, cursor }), [client, cursor]);

  return (
    <>
      <PageHeader title={t('positions.title')} subtitle={t('positions.subtitle')} />
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={BriefcaseIcon} title={t('positions.emptyTitle')} description={t('positions.empty')} />
      ) : (
        <>
          <div
            className={cn('overflow-x-auto rounded-card border border-border', focusRingClasses)}
            role="region"
            aria-label={t('positions.caption')}
            tabIndex={0}
          >
            <table className="w-full text-sm">
              <caption className="sr-only">{t('positions.caption')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>{t('positions.col.title')}</th>
                  <th scope="col" className={thClasses}>{t('positions.col.code')}</th>
                  <th scope="col" className={thClasses}>{t('positions.col.orgUnit')}</th>
                  <th scope="col" className={thClasses}>{t('positions.col.ssco')}</th>
                  <th scope="col" className={thClasses}>{t('positions.col.count')}</th>
                  <th scope="col" className={thClasses}>{t('positions.col.status')}</th>
                </tr>
              </thead>
              <tbody>
                {state.data.items.map((position) => (
                  <tr key={position.id} className="border-t border-border">
                    <th scope="row" className={thClasses}>
                      <span className="block">{pick(position.title_ar, position.title_en)}</span>
                      <bdi lang={otherLang} className="block text-xs font-normal text-muted-foreground">
                        {other(position.title_ar, position.title_en)}
                      </bdi>
                    </th>
                    <td className={tdClasses}>
                      <Ltr>{position.code}</Ltr>
                    </td>
                    <td className={tdClasses}>
                      {position.org_unit ? pick(position.org_unit.name_ar, position.org_unit.name_en) : <NotSet />}
                    </td>
                    <td className={tdClasses}>{position.ssco_code ? <Ltr>{position.ssco_code}</Ltr> : <NotSet />}</td>
                    <td className={cn(tdClasses, 'tabular-nums')}>{position.employee_count}</td>
                    <td className={tdClasses}>
                      {position.status === 'ACTIVE' ? (
                        <Badge tone="success" icon={CircleCheckIcon}>
                          {t('positions.status.ACTIVE')}
                        </Badge>
                      ) : (
                        <Badge tone="muted" icon={CircleMinusIcon}>
                          {t('positions.status.INACTIVE')}
                        </Badge>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {pageIndex > 0 || state.data.page.has_more ? (
            <nav aria-label={t('positions.caption')} className="mt-4 flex items-center gap-3">
              <Button variant="outline" disabled={pageIndex === 0} onClick={() => setCursors((c) => c.slice(0, -1))}>
                {t('common.previous')}
              </Button>
              <span className="text-sm text-muted-foreground">{t('common.pageN', { page: pageIndex + 1 })}</span>
              <Button
                variant="outline"
                disabled={!state.data.page.has_more}
                onClick={() => {
                  const next = state.data.page.next_cursor;
                  if (next) setCursors((c) => [...c, next]);
                }}
              >
                {t('common.next')}
              </Button>
            </nav>
          ) : null}
        </>
      )}
    </>
  );
}
