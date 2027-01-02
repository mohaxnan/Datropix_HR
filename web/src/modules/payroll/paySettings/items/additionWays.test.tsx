import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// How an addition is paid (T-0280 S3f): in the run or by hand outside it, for the company and for a pay group.
vi.setConfig({ testTimeout: 30_000 });

const LIST = '/admin/settings/pay-components?tab=additions';
const SETTING = '*/v1/payroll/pay-items/ADDITION/:code/setting';
const IN = 'داخل مسير الرواتب';
const OUT = 'صرف يدوي خارج المسير';
const refusal = (status: number, code: string, details: Array<{ field: string; code: string }> = []) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r', details } }, { status });

function setup(extra: RequestHandler[] = []) {
  const db = createPayrollDb({ people: createPeopleDb({ count: 8 }) });
  const puts: Array<{ path: string; group: string | null; body: unknown }> = [];
  const spy = http.put('*', async ({ request }) => {
    const url = new URL(request.url);
    puts.push({ path: url.pathname.replace('/v1/payroll/pay-items', ''), group: url.searchParams.get('pay_group_id'), body: await request.clone().json() });
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra, ...createPayrollHandlers(db)]);
  const setWays = (code: string, body: { payment_way: 'IN_RUN' | 'OUTSIDE_RUN' | 'BOTH'; default_payment_way?: 'IN_RUN' | 'OUTSIDE_RUN' }, version = 0) =>
    client.PUT('/v1/payroll/pay-items/{kind}/{code}/setting', { params: { path: { kind: 'ADDITION', code } }, body: { expected_version: version, enabled: true, ...body } });
  return { db, client, puts, setWays };
}
function open(api: ReturnType<typeof setup>, item: string | null, locale?: 'en') {
  window.history.replaceState(null, '', item ? `${LIST}&item=${item}` : LIST);
  return renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(['payroll.run.read', 'payroll.run.manage', 'payroll.component.manage']), ...(locale ? { locale } : {}) });
}
const card = async (name = 'اختر طريقة الدفع المطلوبة') => within(await screen.findByRole('region', { name }));
const save = (user: ReturnType<typeof open>['user']) => user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the payment card of an addition', () => {
  it('starts in the run; the other way is allowed beside it and can be made the default', async () => {
    const api = setup();
    const { user } = open(api, 'BONUS');
    const pay = await card();
    const inRun = await pay.findByRole('checkbox', { name: IN });
    expect(inRun).toBeChecked();
    // The default is always allowed.
    expect(inRun).toBeDisabled();
    expect(pay.getByRole('checkbox', { name: OUT })).not.toBeChecked();
    // Nothing says that money outside the run was paid.
    expect(pay.getByRole('checkbox', { name: OUT })).toHaveAccessibleDescription(/لا يدخل في صافي الراتب.*تسجّل دفعه بعد قفل المسير/);
    await user.click(pay.getByRole('button', { name: new RegExp(OUT) }));
    expect(pay.getByRole('checkbox', { name: OUT })).toBeDisabled();
    await save(user);
    const said = await screen.findByText(/^حُفظ «/);
    // No run that is calculated changes by it.
    expect(said).not.toHaveTextContent(/احسب|الحساب/);
    expect(api.puts).toEqual([{ path: '/ADDITION/BONUS/setting', group: null, body: { expected_version: 0, enabled: true, payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN', calculation: 'FIXED_AMOUNT', formula: null } }]);
    expect(api.db.runs.every((run) => !run.needs_recalculation)).toBe(true);
  });

  it('one way alone: the other is taken out once it is no default', async () => {
    const api = setup();
    await api.setWays('BONUS', { payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    api.puts.length = 0;
    const { user } = open(api, 'BONUS');
    const pay = await card();
    await user.click(await pay.findByRole('checkbox', { name: IN }));
    await save(user);
    await screen.findByText(/^حُفظ «/);
    expect(api.puts.map(({ body }) => body)).toEqual([{ expected_version: 1, enabled: true, payment_way: 'OUTSIDE_RUN', default_payment_way: 'OUTSIDE_RUN', calculation: 'FIXED_AMOUNT', formula: null }]);
  });

  it('a pay group follows the company until it has its own', async () => {
    const api = setup();
    const group = (await api.client.POST('/v1/payroll/pay-groups', { body: { legal_entity_id: api.db.runs[0]!.legal_entity_id, name_ar: 'مجموعة الفروع' } })).data!.id;
    await api.setWays('BONUS', { payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    api.puts.length = 0;
    const { user } = open(api, 'BONUS');
    const pay = await card();
    await user.selectOptions(await pay.findByRole('combobox', { name: 'يسري على' }), group);
    const own = await pay.findByRole('combobox', { name: 'طريقة الدفع لهذه المجموعة' });
    expect(own).toHaveValue('AS_COMPANY');
    expect(pay.getByText(`الشركة تتيح الطريقتين، والافتراضي: ${OUT}.`)).toBeInTheDocument();
    expect(pay.queryByRole('checkbox')).toBeNull();
    await user.selectOptions(own, 'OWN');
    // It starts from what the company has.
    expect(pay.getByRole('checkbox', { name: OUT })).toBeChecked();
    await user.click(pay.getByRole('button', { name: new RegExp(IN) }));
    await user.click(pay.getByRole('checkbox', { name: OUT }));
    await save(user);
    await screen.findByText(/^حُفظ «/);
    expect(api.puts).toEqual([{ path: '/ADDITION/BONUS/setting', group, body: { expected_version: 0, enabled: null, payment_way: 'IN_RUN', default_payment_way: 'IN_RUN', calculation: null, formula: null } }]);
  });

  it('saving the ways of a pay group keeps the switch it has of its own', async () => {
    const api = setup();
    const group = (await api.client.POST('/v1/payroll/pay-groups', { body: { legal_entity_id: api.db.runs[0]!.legal_entity_id, name_ar: 'مجموعة الفروع' } })).data!.id;
    const path = { params: { path: { kind: 'ADDITION' as const, code: 'BONUS' }, query: { pay_group_id: group } } };
    await api.client.PUT('/v1/payroll/pay-items/{kind}/{code}/setting', { ...path, body: { expected_version: 0, enabled: false } });
    api.puts.length = 0;
    const { user } = open(api, 'BONUS');
    const pay = await card();
    await user.selectOptions(await pay.findByRole('combobox', { name: 'يسري على' }), group);
    await user.selectOptions(await pay.findByRole('combobox', { name: 'طريقة الدفع لهذه المجموعة' }), 'OWN');
    await user.click(pay.getByRole('button', { name: new RegExp(OUT) }));
    await save(user);
    await screen.findByText(/^حُفظ «/);
    expect(api.puts.map(({ body }) => body)).toEqual([expect.objectContaining({ expected_version: 1, enabled: false })]);
    expect((await api.client.GET('/v1/payroll/pay-items/{kind}/{code}/setting', path)).data).toMatchObject({ enabled: false, enabled_inherited: false, payment_way: 'BOTH' });
  });

  it.each(['ADD_READY_EXPENSE_CLAIM', 'ADD_READY_BUSINESS_TRIP'])('%s, whose switch is or was locked: a pay group can still choose how it is paid (q1102-1)', async (code) => {
    const api = setup();
    const group = (await api.client.POST('/v1/payroll/pay-groups', { body: { legal_entity_id: api.db.runs[0]!.legal_entity_id, name_ar: 'مجموعة الفروع' } })).data!.id;
    const { user } = open(api, code);
    const pay = await card();
    await user.selectOptions(await pay.findByRole('combobox', { name: 'يسري على' }), group);
    await user.selectOptions(await pay.findByRole('combobox', { name: 'طريقة الدفع لهذه المجموعة' }), 'OWN');
    await user.click(pay.getByRole('button', { name: new RegExp(IN) }));
    await save(user);
    await screen.findByText(/^حُفظ «/);
    // It follows the company's switch, and says so: left out the server refuses it.
    expect(api.puts.at(-1)).toMatchObject({ group, body: { enabled: null, default_payment_way: 'IN_RUN' } });
  });

  it('a new addition: its name is saved first, then how it is paid; a failure of the second is said as it is', async () => {
    let down = true;
    const api = setup([http.put(SETTING, () => (down ? refusal(503, 'SERVICE_UNAVAILABLE') : undefined))]);
    const { user } = open(api, 'new');
    await user.type((await screen.findAllByLabelText(/^الاسم/))[1]!, 'حافز المشروع');
    await user.type(screen.getAllByLabelText(/^الاسم/)[0]!, 'Project incentive');
    await user.click((await card()).getByRole('button', { name: new RegExp(OUT) }));
    await user.click(screen.getByRole('button', { name: 'إرسال' }));
    // The name is in the list, so the form is that of an addition that exists now; the choice waits in it.
    expect(await screen.findByText(/^أُضيف «حافز المشروع»\. لم تُحفظ طريقة الدفع حتى الآن/)).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 1, name: 'تعديل حافز المشروع' })).toBeInTheDocument();
    down = false;
    await save(user);
    await screen.findByText(/«حافز المشروع»/);
    expect(api.puts).toHaveLength(2);
    expect(api.puts[1]!.body).toEqual(api.puts[0]!.body);
    expect(api.puts[0]!.body).toMatchObject({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
  });

  it('somebody else changed it first: nothing is saved over it, and the choice stays', async () => {
    const api = setup();
    const { user } = open(api, 'BONUS');
    const pay = await card();
    await user.click(await pay.findByRole('checkbox', { name: OUT }));
    await api.setWays('BONUS', { payment_way: 'OUTSIDE_RUN' });
    await save(user);
    expect(await screen.findByText(/^لم تُحفظ طريقة الدفع، لأن شخصًا آخر غيّرها قبلك/)).toBeInTheDocument();
    expect((await card()).getByRole('checkbox', { name: IN })).toBeChecked();
  });

  it('is not on a deduction, and reads in English', async () => {
    const api = setup();
    const view = open(api, 'BONUS', 'en');
    const pay = await card('Choose the payment way');
    expect(await pay.findByRole('checkbox', { name: 'In the payroll run' })).toBeChecked();
    view.unmount();
    window.history.replaceState(null, '', '/admin/settings/pay-components?tab=deductions&item=TRAFFIC_FINE');
    renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(['payroll.run.read', 'payroll.component.manage']) });
    await screen.findByRole('region', { name: 'تفاصيل الخصم' });
    expect(screen.queryByRole('region', { name: 'اختر طريقة الدفع المطلوبة' })).toBeNull();
  });
});

describe('the ready additions', () => {
  it('have the names and the descriptions of the server, and make way for one of the company', async () => {
    const api = setup();
    const view = open(api, null);
    const row = (code: string) => document.querySelector<HTMLElement>(`[data-item="${code}"]`);
    await waitFor(() => expect(row('ADD_READY_EID')).not.toBeNull());
    expect(row('ADD_READY_EID')).toHaveTextContent('بدل العيد');
    expect(row('ADD_READY_EID')).toHaveTextContent('مكافأة بمناسبة العيد');
    expect(document.querySelectorAll('[data-item^="ADD_READY_"]')).toHaveLength(11);
    const codes = [...document.querySelectorAll<HTMLElement>('[data-item]')].map(({ dataset }) => dataset.item!);
    // After overtime, in its own card: the three that come from other parts, then the names from Z to A.
    expect(codes.slice(codes.indexOf('OVERTIME') + 1).slice(0, 4)).toEqual(['ADD_READY_EXPENSE_CLAIM', 'ADD_READY_BUSINESS_TRIP', 'ADD_READY_FLIGHT_TICKET', 'PRIOR_UNDERPAYMENT']);
    expect(row('ADD_READY_BUSINESS_TRIP')).toHaveTextContent('ما يستحقه الموظف عن رحلة عمل كلفه بها صاحب العمل');
    expect(row('ADD_READY_EXPENSE_CLAIM')).toHaveTextContent('مبلغ دفعه الموظف عن العمل ويُعاد إليه');
    view.unmount();
    api.db.entryNames.push({ code: 'NAME_EID', kind: 'ADDITION', name_ar: 'بدل العيد', name_en: null, listed: false });
    open(api, null);
    await waitFor(() => expect(row('NAME_EID')).not.toBeNull());
    expect(row('ADD_READY_EID')).toBeNull();
  });
});
