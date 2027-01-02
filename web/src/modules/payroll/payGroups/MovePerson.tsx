import { useEffect, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_MAX_PAGE, payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { SideDrawer } from '../run/SideDrawer';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { LeaveDialog } from './GroupPeople';
import { payGroupsApi } from './payGroupsApi';
import { type PayGroup, otherGroups } from './payGroupsModel';
import '@/modules/payroll/words/settings';
import '@/modules/payroll/words/work';

/**
 * Somebody this run leaves out is paid by another group from the month after the latest run of its group on (T-0280 S5), as on
 * the page of the group. The runs keep their people; the server says from which month he can be moved.
 */
export function MovePerson({ run, person, groups, onClose, onMoved }: { run: PayrollRun; person: { id: string; code: string; name: string }; groups: readonly PayGroup[]; onClose: () => void; /** `complete` false: he was not moved, or it is not known. */ onMoved: (message: string, complete: boolean) => void }) {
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
  const group = run.pay_group_id ?? '';
  const { state, reload } = useApiLoad(async () => {
    // Newest month first: the first page has the latest run.
    const runs = await payrollApi.listRuns(client, { pay_group_id: group });
    if (!runs.data) return { ...runs, data: undefined };
    const after = shiftMonth(runs.data.items.reduce((latest, { month }) => (month > latest ? month : latest), run.month), 1);
    const members = await payGroupsApi.members(client, group, { month: after, who: 'MEMBERS', q: person.code, limit: PAYROLL_MAX_PAGE });
    return { ...members, data: members.data && { after, member: members.data.items.find(({ employee }) => employee.id === person.id) } };
  }, [client, group, run.month, person.code, person.id]);
  const { after = run.month, member } = state.status === 'ready' ? state.data : {};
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
