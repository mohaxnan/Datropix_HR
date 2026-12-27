import { Tabs } from 'radix-ui';
import { useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { focusRingClasses } from '@/components/ui/field';
import { cn } from '@/lib/utils';
import { CompanyProfilePanel } from './CompanyProfilePanel';
import { LegalEntitiesPanel } from './LegalEntitiesPanel';
import { useAdminTranslation } from '@/lib/useAdminTranslation';

const tabTriggerClasses =
  'inline-flex h-(--control-height) items-center border-b-2 border-transparent px-4 text-sm font-medium text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background data-[state=active]:border-primary data-[state=active]:text-foreground';

/**
 * `/admin/company` — company details + legal entities (ux/02-company-admin.md §1). Each tab loads on
 * its own, so one failing tab never blanks the other. `?tab=entities` opens the legal entities (links from the bank file).
 */
export function CompanyPage() {
  const { t } = useAdminTranslation();
  const search = useLocationSearch();
  const [tab, setTab] = useState(() => (new URLSearchParams(search).get('tab') === 'entities' ? 'entities' : 'profile'));
  return (
    <>
      <PageHeader title={t('company.title')} />
      <Tabs.Root value={tab} onValueChange={setTab}>
        <Tabs.List aria-label={t('company.tabs')} className="mb-6 flex gap-1 border-b border-border">
          <Tabs.Trigger value="profile" className={tabTriggerClasses}>
            {t('company.tab.profile')}
          </Tabs.Trigger>
          <Tabs.Trigger value="entities" className={tabTriggerClasses}>
            {t('company.tab.entities')}
          </Tabs.Trigger>
        </Tabs.List>
        <Tabs.Content value="profile" className={cn('rounded-card', focusRingClasses)}>
          <CompanyProfilePanel />
        </Tabs.Content>
        <Tabs.Content value="entities" className={cn('rounded-card', focusRingClasses)}>
          <LegalEntitiesPanel />
        </Tabs.Content>
      </Tabs.Root>
    </>
  );
}
