import { FileCheckIcon } from 'lucide-react';
import { usePeopleTranslation } from './usePeopleTranslation';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { cn } from '@/lib/utils';
import { peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import { EXPIRY_WINDOW_DAYS, ExpiryBadge, Ltr, tdClasses, thClasses, useBilingual } from './peopleUi';

/** `/people/expiring-documents` — identity documents expired or expiring in the next 60 days, soonest first. */
export function ExpiringDocumentsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const { pick } = useBilingual();
  const { state, reload } = useApiLoad(() => peopleApi.listExpiringDocuments(client, EXPIRY_WINDOW_DAYS), [client]);

  return (
    <>
      <PageHeader title={t('expiring.title')} subtitle={t('expiring.subtitle', { days: EXPIRY_WINDOW_DAYS })} />
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState
          icon={FileCheckIcon}
          title={t('expiring.emptyTitle')}
          description={t('expiring.empty', { days: EXPIRY_WINDOW_DAYS })}
        />
      ) : (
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
              {[...state.data.items]
                .sort((a, b) => (a.document.expiry_date?.gregorian ?? '').localeCompare(b.document.expiry_date?.gregorian ?? ''))
                .map(({ document, employee }) => (
                  <tr key={document.id} className="border-t border-border">
                    <th scope="row" className={thClasses}>
                      <Link
                        href={PEOPLE_PATHS.employee(employee.id)}
                        className="rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        {pick(employee.full_name_ar, employee.full_name_en)}
                      </Link>
                      <span className="block text-xs font-normal text-muted-foreground">
                        <Ltr>{employee.employee_code}</Ltr>
                      </span>
                    </th>
                    <td className={tdClasses}>{t(`docType.${document.type}`)}</td>
                    <td className={cn(tdClasses, 'whitespace-nowrap')}>
                      {document.expiry_date ? dates.recorded(document.expiry_date) : null}
                    </td>
                    <td className={tdClasses}>
                      <ExpiryBadge expiry={document.expiry_date?.gregorian ?? null} today={today} />
                    </td>
                  </tr>
                ))}
            </tbody>
          </table>
        </div>
      )}
    </>
  );
}
