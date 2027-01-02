import { useEffect, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_MAX_PAGE } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { SideDrawer } from '../run/SideDrawer';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { LeaveDialog } from './GroupPeople';
import { payGroupsApi } from './payGroupsApi';
import { type PayGroup, otherGroups } from './payGroupsModel';

/**
 * Somebody this run leaves out is paid by another group from the month after it on (T-0280 S5). The run itself keeps its
 * people; the server says from which month he can be moved.
 */
export function MovePerson({ run, person, groups, onClose, onMoved }: { run: PayrollRun; person: { id: string; code: string; name: string }; groups: readonly PayGroup[]; onClose: () => void; onMoved: (message: string) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  // The form takes the place of the drawer that says it is loading, so neither knows what was pressed.
  const [opener] = useState(() => document.activeElement);
  useEffect(
    () => () => {
      setTimeout(() => {
        const taken = document.activeElement !== null && document.activeElement !== document.body;
        if (!taken && opener instanceof HTMLElement && opener.isConnected) opener.focus();
      });
    },
    [opener],
  );
  const from = groups.find(({ id }) => id === run.pay_group_id);
  const after = shiftMonth(run.month, 1);
  const { state, reload } = useApiLoad(() => payGroupsApi.members(client, run.pay_group_id ?? '', { month: after, who: 'MEMBERS', q: person.code, limit: PAYROLL_MAX_PAGE }), [client, run.pay_group_id, after, person.code]);
  const member = state.status === 'ready' ? state.data.items.find(({ employee }) => employee.id === person.id) : undefined;
  if (from && member) return <LeaveDialog people={[member]} listed={after} targets={otherGroups(groups, from)} from={from} groups={groups} after={after} onClose={onClose} onPlaced={onMoved} />;
  return (
    <SideDrawer title={t('exclusions.moveOf', { name: person.name })} back onClose={onClose}>
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : (
        <InlineMessage tone="info">{t('exclusions.moveNot', { month: monthLabel(after) })}</InlineMessage>
      )}
    </SideDrawer>
  );
}
