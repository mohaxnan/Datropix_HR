import { CalendarDaysIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import type { EntitlementEmployee } from './EmployeeEntitlementPanel';
import { leaveApi } from './leaveApi';
import { BalanceCards, useLeaveTypes } from './leaveUi';
import { useLeaveTranslation } from './useLeaveTranslation';

/**
 * The balance cards of the employee file (T-0252 S4): annual with its leave-year breakdown and sick with the days left
 * in each pay tier. Other leave types have their own limits, shown in the request form. Reads, fails and is denied on
 * its own, like the other parts of the «الإجازات» tab.
 */
export function EmployeeLeaveBalances({ employee }: { employee: EntitlementEmployee }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const leaveTypes = useLeaveTypes();
  const { state, reload } = useApiLoad(() => leaveApi.balances(client, employee.id), [client, employee.id]);

  const heading = (
    <h2 id="employee-leave-balances" className="text-lg font-semibold">
      {t('fileBalances.title')}
    </h2>
  );
  let body: ReactNode;
  if (state.status === 'loading') body = <LoadingState lines={3} />;
  else if (state.status === 'failed') {
    body =
      state.failure.kind === 'denied' ? (
        <InlineMessage tone="info">{t('fileBalances.denied')}</InlineMessage>
      ) : (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      );
  } else {
    const shown = state.data.items.filter((balance) => balance.balance_rule === 'ACCRUAL' || balance.balance_rule === 'SICK_TIERS');
    body =
      shown.length === 0 ? (
        <EmptyState icon={CalendarDaysIcon} title={t('fileBalances.emptyTitle')} description={t('fileBalances.empty')} />
      ) : (
        <>
          <BalanceCards items={shown} typeName={leaveTypes.name} />
          <p className="text-xs text-muted-foreground">{t('fileBalances.otherTypes')}</p>
        </>
      );
  }
  return (
    <section aria-labelledby="employee-leave-balances" className="flex flex-col gap-4">
      {heading}
      {body}
    </section>
  );
}
