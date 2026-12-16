import type { ApiClient } from '@datropix/api-client';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import type { PayHistoryMonth } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';

/** His locked months of the newest two years that are still due. */
async function unpaidMonths(client: ApiClient, employeeId: string): Promise<ClientResult<PayHistoryMonth[]>> {
  const newest = await payrollApi.payHistory(client, employeeId);
  if (!newest.data) return { response: newest.response, error: newest.error };
  const { year, years, months } = newest.data;
  const before = years.filter((one) => one < year).sort((a, b) => b - a)[0];
  const older = before === undefined ? undefined : (await payrollApi.payHistory(client, employeeId, before)).data;
  return { response: newest.response, data: [...months, ...(older?.months ?? [])].filter((month) => month.payment?.status === 'DUE') };
}

/**
 * "Pay of an earlier month" beside a salary that is still due: entered here it would be paid twice. It warns
 * and stops nothing; without an answer it says nothing.
 */
export function UnpaidSalaryHint({ employeeId }: { employeeId: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const { state } = useApiLoad(() => unpaidMonths(client, employeeId), [client, employeeId]);
  if (state.status !== 'ready' || state.data.length === 0) return null;
  return (
    <InlineMessage tone="warning">
      <p>{t('payments.entryHasDue')}</p>
      <ul className="list-disc ps-5">
        {state.data.map((month) => (
          <li key={month.run_id}>
            {monthLabel(month.month)}: <Sar halalas={month.payslip?.net_amount ?? 0} unit />
          </li>
        ))}
      </ul>
    </InlineMessage>
  );
}
