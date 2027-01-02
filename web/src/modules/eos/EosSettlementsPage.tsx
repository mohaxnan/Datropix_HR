import { CalculatorIcon, HandCoinsIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, LoadMore, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { eosApi } from './eosApi';
import type { SettlementStatus } from './eosTypes';
import { Money, SettlementStatusBadge, moneyClasses, tdClasses, thClasses } from './eosUi';
import { EOS_PATHS } from './paths';
import { useEosTranslation } from './useEosTranslation';

type Filter = 'ALL' | SettlementStatus;
const FILTERS: Filter[] = ['ALL', 'DRAFT', 'PENDING_APPROVAL', 'CONFIRMED', 'CANCELLED'];

/** `/eos/settlements` — saved end-of-service settlements (drafts, waiting for approval, confirmed). */
export function EosSettlementsPage() {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const [filter, setFilter] = useState<Filter>('ALL');
  const list = usePaged((cursor) => eosApi.list(client, { status: filter === 'ALL' ? undefined : filter, cursor }), [client, filter]);
  const mayManage = permissions.can(PERMISSION.eosManage);
  const caption = t('list.caption');
  const newButton = (variant: 'default' | 'outline') =>
    mayManage ? (
      <Button asChild variant={variant}>
        <Link href={EOS_PATHS.calculator}>
          <CalculatorIcon aria-hidden="true" />
          {t('list.new')}
        </Link>
      </Button>
    ) : null;

  return (
    <>
      <PageHeader title={t('list.title')} subtitle={t('list.subtitle')} actions={
          <>
            {permissions.can(PERMISSION.eosExitRead) ? (
              <Button asChild variant="outline">
                <Link href={EOS_PATHS.exits}>{t('exit.list.title')}</Link>
              </Button>
            ) : null}
            {newButton('default')}
          </>
        }
      />
      <FilterTabs
        label={t('list.filter')}
        tabs={FILTERS.map((key) => ({ key, label: key === 'ALL' ? t('list.all') : t(`status.${key}`) }))}
        value={filter}
        onChange={setFilter}
      />
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState
          icon={HandCoinsIcon}
          title={filter === 'ALL' ? t('list.emptyTitle') : t('list.emptyFiltered')}
          description={mayManage ? t('list.emptyManage') : t('list.empty')}
          action={newButton('outline') ?? undefined}
        />
      ) : (
        <>
          <TableRegion label={caption}>
            <table className="w-full text-sm">
              <caption className="sr-only">{caption}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>{t('col.employee')}</th>
                  <th scope="col" className={thClasses}>{t('col.type')}</th>
                  <th scope="col" className={thClasses}>{t('col.endDate')}</th>
                  <th scope="col" className={thClasses}>{t('col.status')}</th>
                  <th scope="col" className={moneyClasses}>{t('col.totalSar')}</th>
                </tr>
              </thead>
              <tbody>
                {list.items.map((settlement) => {
                  const employee = directory.byId.get(settlement.employee_id);
                  return (
                    <tr key={settlement.id} className="border-t border-border">
                      <th scope="row" className={thClasses}>
                        <Link href={EOS_PATHS.settlement(settlement.id)} className="text-primary underline-offset-4 hover:underline">
                          {directory.name(settlement.employee_id) || t('common.unknownEmployee')}
                        </Link>
                        {employee ? (
                          <span className="block text-xs text-muted-foreground">
                            <bdi dir="ltr" className="font-mono">{employee.employee_code}</bdi>
                          </span>
                        ) : null}
                      </th>
                      <td className={tdClasses}>{t(`type.${settlement.termination_type}`)}</td>
                      <td className={tdClasses}>{dates.civil(settlement.last_working_day)}</td>
                      <td className={tdClasses}>
                        <SettlementStatusBadge status={settlement.status} />
                      </td>
                      <td className={moneyClasses}>
                        <Money halalas={settlement.net_amount} />
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableRegion>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}
