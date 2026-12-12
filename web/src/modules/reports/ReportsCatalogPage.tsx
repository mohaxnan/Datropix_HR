import { ChartColumnIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { REPORT_GROUPS, REPORT_PATHS } from './paths';
import { reportsApi } from './reportsApi';
import { useReportsTranslation } from './useReportsTranslation';

/**
 * `/reports` — the reports this user may open (`GET /v1/reports`), grouped, one line each. The
 * server answers 403 when he may open none (→ denied state). Hiding is convenience: each report
 * call is checked again by the server.
 */
export function ReportsCatalogPage() {
  const { t } = useReportsTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => reportsApi.catalog(client), [client]);

  return (
    <>
      <PageHeader title={t('title')} subtitle={t('subtitle')} />
      {state.status === 'loading' ? <LoadingState lines={6} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} /> : null}
      {state.status === 'ready' ? <Catalog allowed={new Set(state.data.items)} /> : null}
    </>
  );
}

function Catalog({ allowed }: { allowed: ReadonlySet<string> }) {
  const { t } = useReportsTranslation();
  const groups = REPORT_GROUPS.map((group) => ({ ...group, codes: group.codes.filter((code) => allowed.has(code)) })).filter(
    (group) => group.codes.length > 0,
  );
  if (groups.length === 0) return <EmptyState icon={ChartColumnIcon} title={t('noneTitle')} description={t('none')} />;
  return (
    <div className="grid gap-6 md:grid-cols-2">
      {groups.map((group) => (
        <section key={group.key} aria-labelledby={`reports-group-${group.key}`} className="rounded-card border border-border bg-card p-4">
          <h2 id={`reports-group-${group.key}`} className="mb-3 text-base font-semibold">
            {t(`group.${group.key}`)}
          </h2>
          <ul className="flex flex-col divide-y divide-border">
            {group.codes.map((code) => (
              <li key={code} className="py-3 first:pt-0 last:pb-0">
                <Link href={REPORT_PATHS.report(code)} className="font-medium text-primary underline-offset-4 hover:underline">
                  {t(`report.${code}.name`)}
                </Link>
                <p className="mt-1 text-sm text-muted-foreground">{t(`report.${code}.line`)}</p>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
