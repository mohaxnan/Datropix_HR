import { screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { addDays, todayCivilDate } from '@datropix/date-utils';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { groupSettingsOf } from '@/mocks/payGroupPageMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { PayrollRunsPage } from '../PayrollRunsPage';

vi.setConfig({ testTimeout: 20_000 });
const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.employeeRead]);

function setup() {
  const people = createPeopleDb({ count: 6 });
  const payroll = createPayrollDb({ people });
  const locked = payroll.runs.find(({ status }) => status === 'LOCKED')!;
  const open = payroll.runs.find(({ status, legal_entity_id: entity }) => status !== 'LOCKED' && entity === locked.legal_entity_id)!;
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  return { client, payroll, locked, open };
}
type Api = ReturnType<typeof setup>;
const showRun = async (api: Api, run: Api['locked']) => {
  const view = renderScreen(<PayrollRunPage runId={run.id} />, { client: api.client, permissions: HR });
  await screen.findByRole('heading', { level: 1, name: /مسير/ });
  return view;
};
const PAY_DATE = /تاريخ صرف الحوالة:/;
const SHARED = /تظهر القسائم للموظفين ابتداءً من/;

describe('the dates of a run (T-0280 S1d)', () => {
  it('an open run has the pay day of its group; a group without one shows none', async () => {
    const api = setup();
    const first = await showRun(api, api.open);
    expect(screen.queryByText(PAY_DATE)).toBeNull();
    first.unmount();
    groupSettingsOf(api.payroll, api.open.pay_group_id!).pay_day = 27;
    await showRun(api, api.open);
    expect(screen.getByText(PAY_DATE)).toHaveTextContent('27');
    expect(screen.queryByText(SHARED)).toBeNull();
  });

  it('a locked run says from which day its people see the payslips, while that day is ahead', async () => {
    const api = setup();
    Object.assign(api.locked, { payslips_shared_from: addDays(todayCivilDate(), 2) });
    const first = await showRun(api, api.locked);
    expect(await screen.findByText(SHARED)).toBeInTheDocument();
    first.unmount();
    Object.assign(api.locked, { payslips_shared_from: todayCivilDate() });
    await showRun(api, api.locked);
    expect(screen.queryByText(SHARED)).toBeNull();
  });

  it('no day is promised while the group shares no payslips', async () => {
    const api = setup();
    Object.assign(api.locked, { payslips_shared_from: addDays(todayCivilDate(), 2) });
    groupSettingsOf(api.payroll, api.locked.pay_group_id!).payslip_sharing.enabled = false;
    await showRun(api, api.locked);
    await waitFor(() => expect(screen.queryAllByRole('status', { name: /تحميل/ })).toHaveLength(0));
    expect(screen.queryByText(SHARED)).toBeNull();
  });

  it('the month overview names the pay day of the groups that have one', async () => {
    const api = setup();
    groupSettingsOf(api.payroll, api.open.pay_group_id!).pay_day = 27;
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    expect(await screen.findAllByText(PAY_DATE)).toHaveLength(1);
  });
});
