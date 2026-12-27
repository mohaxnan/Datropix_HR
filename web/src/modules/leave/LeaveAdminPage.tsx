import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { FilterTabs } from '@/modules/approvals/approvalsUi';
import { HolidaysPanel } from './HolidaysPanel';
import { LeaveEntitlementsPanel } from './LeaveEntitlementsPanel';
import { LeaveTypesPanel } from './LeaveTypesPage';
import { useLeaveTranslation } from './useLeaveTranslation';

type Tab = 'types' | 'entitlements' | 'holidays';

const TABS: readonly Tab[] = ['types', 'entitlements', 'holidays'];

/**
 * `/admin/leave` — leave types (the law's and the company's own, versioned; T-0248), annual entitlements (T-0252) and
 * public holidays as ranges with a scope (T-0254 S4).
 */
export function LeaveAdminPage() {
  const { t } = useLeaveTranslation();
  // `?tab=holidays` / `?tab=entitlements` opens that tab directly (links from the settings hub, T-0146).
  const [tab, setTab] = useState<Tab>(() => {
    const asked = new URLSearchParams(window.location.search).get('tab');
    return TABS.find((key) => key === asked) ?? 'types';
  });
  return (
    <>
      <PageHeader title={t('admin.title')} subtitle={t('admin.subtitle')} />
      <FilterTabs
        label={t('admin.title')}
        value={tab}
        onChange={setTab}
        tabs={[
          { key: 'types', label: t('admin.tab.types') },
          { key: 'entitlements', label: t('admin.tab.entitlements') },
          { key: 'holidays', label: t('admin.tab.holidays') },
        ]}
      />
      {tab === 'types' ? <LeaveTypesPanel /> : tab === 'entitlements' ? <LeaveEntitlementsPanel /> : <HolidaysPanel />}
    </>
  );
}
