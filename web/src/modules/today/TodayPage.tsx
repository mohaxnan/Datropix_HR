import { RefreshCwIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { Button } from '@/components/ui/button';
import { AlertsCard } from './AlertsCard';
import { TasksCard } from './TasksCard';
import {
  ApprovalsCard,
  ContractEndingsCard,
  ExpiringDocumentsCard,
  HeadcountCard,
  OnLeaveCard,
  PeopleEventsCard,
} from './TodayCards';
import { useTodayTranslation } from './useTodayTranslation';

/**
 * `/` — the "Today" board (spec workspace-today-and-employee-360 §4.1, T-0119): what needs action today.
 * Every card loads on its own, so a slow, failing or forbidden section never blanks the others.
 * One column on phones, two from `md`, three from `xl`; alerts and approvals come first (action items).
 */
export function TodayPage() {
  const { t } = useTodayTranslation();
  const [refreshKey, setRefreshKey] = useState(0);
  return (
    <>
      <PageHeader
        title={t('page.title')}
        subtitle={t('page.subtitle')}
        actions={
          <Button variant="outline" onClick={() => setRefreshKey((n) => n + 1)}>
            <RefreshCwIcon aria-hidden="true" />
            {t('page.refresh')}
          </Button>
        }
      />
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
        <AlertsCard refreshKey={refreshKey} className="md:col-span-2 xl:col-span-2" />
        <ApprovalsCard refreshKey={refreshKey} />
        <TasksCard refreshKey={refreshKey} />
        <ExpiringDocumentsCard refreshKey={refreshKey} />
        <ContractEndingsCard refreshKey={refreshKey} />
        <OnLeaveCard refreshKey={refreshKey} />
        <PeopleEventsCard refreshKey={refreshKey} />
        <HeadcountCard refreshKey={refreshKey} className="md:col-span-2 xl:col-span-2" />
      </div>
    </>
  );
}
