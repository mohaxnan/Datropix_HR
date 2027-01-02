import { CircleCheckIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { FilterTabs, Notice } from '@/modules/approvals/approvalsUi';
import { PAYROLL_PATHS } from './paths';
import { CorrectionCard } from './PayslipCorrections';
import { payrollApi } from './payrollApi';
import type { PayslipCorrection } from './payrollTypes';
import { usePayrollTranslation } from './usePayrollTranslation';
import '@/modules/payroll/words/work';

type Show = 'all' | 'gone' | 'next';

const PASSES: Record<Show, (one: PayslipCorrection) => boolean> = {
  all: () => true,
  // HR must act: no run settles these.
  gone: ({ waits_for }) => waits_for === 'FINAL_SETTLEMENT',
  next: ({ waits_for }) => waits_for !== 'FINAL_SETTLEMENT',
};

/** `/payroll/corrections` (T-0203): every difference that no locked run has settled yet, also of people who left. */
export function CorrectionsPage() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const list = useApiLoad(() => payrollApi.openCorrections(client), [client]);
  const [show, setShow] = useState<Show>('all');
  const [notice, setNotice] = useState<string | null>(null);
  const items = list.state.status === 'ready' ? list.state.data.items : [];
  const shown = items.filter(PASSES[show]);
  return (
    <>
      <PageHeader title={t('fix.open.title')} subtitle={t('fix.open.subtitle')} />
      <p className="mb-4 text-sm">
        <Link href={PAYROLL_PATHS.runs} className="text-primary underline-offset-4 hover:underline">
          {t('run.back')}
        </Link>
      </p>
      <Notice text={notice} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : items.length === 0 ? (
        <EmptyState icon={CircleCheckIcon} title={t('fix.open.emptyTitle')} description={t('fix.open.empty')} />
      ) : (
        <div className="max-w-3xl">
          <FilterTabs<Show>
            label={t('fix.open.filter')}
            value={show}
            onChange={setShow}
            tabs={(['all', 'gone', 'next'] as const).map((key) => ({ key, label: t(`fix.open.show.${key}`, { n: items.filter(PASSES[key]).length }) }))}
          />
          {shown.length === 0 ? <p className="text-sm text-muted-foreground">{t('fix.open.none')}</p> : null}
          <ul className="flex flex-col gap-3">
            {shown.map((one) => (
              <li key={one.id}>
                <CorrectionCard
                  correction={one}
                  all={items}
                  named
                  onChanged={(message) => {
                    setNotice(message);
                    list.reload();
                  }}
                />
              </li>
            ))}
          </ul>
        </div>
      )}
    </>
  );
}
