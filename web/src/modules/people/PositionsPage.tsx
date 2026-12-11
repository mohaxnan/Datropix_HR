import { BriefcaseIcon } from 'lucide-react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { peopleApi } from './peopleApi';
import { Ltr, NotSet, tdClasses, thClasses, useBilingual } from './peopleUi';
import { usePeopleTranslation } from './usePeopleTranslation';

/** `/people/positions` — job titles with their SSCO codes and active headcount. */
export function PositionsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick, other, otherLang } = useBilingual();
  const { state, reload } = useApiLoad(() => peopleApi.listPositions(client), [client]);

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
                <th scope="col" className={thClasses}>{t('positions.col.ssco')}</th>
                <th scope="col" className={thClasses}>{t('positions.col.count')}</th>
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
                  <td className={tdClasses}>{position.ssco_code ? <Ltr>{position.ssco_code}</Ltr> : <NotSet />}</td>
                  <td className={cn(tdClasses, 'tabular-nums')}>{position.active_employee_count}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </>
  );
}
