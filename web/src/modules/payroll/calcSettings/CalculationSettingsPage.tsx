import { useEffect, useState } from 'react';
import { navigate, useLocationSearch } from '@/app/router';
import { LeaveUnsaved } from '@/components/common/LeaveUnsaved';
import { ApiFailureState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { SettingsHead } from '../paySettings/SettingsHead';
import { PAYROLL_PATHS, readGroupQuery } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { calcSettingsApi } from './calcSettingsApi';
import { CalcSettingsForm, type RestOfPage } from './CalcSettingsForm';
import { useGroupRights } from '../groupRights';
import '@/modules/payroll/words/settings';
import '@/modules/payroll/words/work';

/**
 * `/payroll/calculation-settings` — how the wage of a day and a month worked in part are calculated (T-0251 S1), for
 * every pay group without a setting of its own. Those of one group are on its settings page; the old address
 * `?group=<id>` leads there. Readers (`payroll.run.read`) see what is in force; a change needs
 * `payroll.component.manage`. Only the values the server offers can be chosen.
 */
export function CalculationSettingsPage() {
  const groupId = readGroupQuery(useLocationSearch());
  useEffect(() => {
    if (groupId) navigate(PAYROLL_PATHS.payGroup(groupId), { replace: true });
  }, [groupId]);
  return groupId ? <LoadingState /> : <CompanySettings />;
}

function CompanySettings() {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const mayChange = usePermissions().can(PERMISSION.payrollComponentManage);
  const { state, reload, setData } = useApiLoad(() => calcSettingsApi.read(client, null), [client]);
  const [unsaved, setUnsaved] = useState(false);
  return (
    <>
      <SettingsHead title={t('calc.title')} about={t('calc.subtitle')} />
      <div className="mx-auto max-w-185">
        {state.status === 'loading' ? (
          <LoadingState lines={8} />
        ) : state.status === 'failed' ? (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        ) : (
          <CalcSettingsForm settings={state.data} company={null} groupId={null} mayChange={mayChange} onUnsaved={setUnsaved} onSaved={setData} onStale={reload} />
        )}
      </div>
      <LeaveUnsaved when={unsaved} />
    </>
  );
}

/** Those of one pay group, on its page; `latest` = its latest run, undefined while that is not known. */
export function GroupCalcSettings({ groupId, latest, rest, onUnsaved }: { groupId: string; latest: PayrollRun | null | undefined; rest?: RestOfPage; onUnsaved?: (unsaved: boolean) => void }) {
  const client = useApiClient();
  const mayChange = useGroupRights().may('CHANGE_SETTINGS', groupId);
  const mayCompany = usePermissions().can(PERMISSION.payrollRunRead);
  const own = useApiLoad(() => calcSettingsApi.read(client, groupId), [client, groupId]);
  // A group that follows the company shows the company's value; the choice "as the company" names it.
  const company = useApiLoad(async () => (mayCompany ? await calcSettingsApi.read(client, null) : { data: null, response: new Response() }), [client, mayCompany]);
  if (own.state.status === 'loading') return <LoadingState lines={6} />;
  if (own.state.status === 'failed') return <ApiFailureState failure={own.state.failure} onRetry={own.reload} />;
  return (
    <CalcSettingsForm
      settings={own.state.data}
      company={company.state.status === 'ready' ? company.state.data : null}
      groupId={groupId}
      mayChange={mayChange}
      latest={latest}
      rest={rest}
      onUnsaved={onUnsaved}
      onSaved={own.setData}
      onStale={own.reload}
    />
  );
}
