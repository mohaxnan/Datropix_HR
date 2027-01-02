import { screen, waitFor, within } from '@testing-library/react';
import { http, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// How overtime is paid, for the company and a pay group (T-0280 S3o), against the mock of `attendance_items.rs`.
vi.setConfig({ testTimeout: 30_000 });

const ALL = ['payroll.run.read', 'payroll.component.manage', 'platform.settings.read', 'platform.settings.update', 'time.attendance.read'];
type Body = { payment_way?: 'IN_RUN' | 'OUTSIDE_RUN' | 'BOTH' | null; default_payment_way?: 'IN_RUN' | 'OUTSIDE_RUN' | null; description?: string };

function setup(extra: RequestHandler[] = []) {
  const db = createPayrollDb({ people: createPeopleDb({ count: 8 }) });
  const shops = addPayGroup(db, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'الفروع', name_en: 'Shops' });
  const writes: Record<string, unknown>[] = [];
  const spy = http.put('*/v1/payroll/attendance-items/:code', async ({ request }) => {
    writes.push((await request.clone().json()) as Record<string, unknown>);
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra, ...createSettingsHandlers({ payItems: db.payItems }), ...createPayrollHandlers(db)]);
  const put = async (body: Body, group?: string) => {
    const version = db.payItems.attendance.get('OVERTIME')?.get(group ?? '')?.version ?? 0;
    const { error } = await client.PUT('/v1/payroll/attendance-items/{code}', { params: { path: { code: 'OVERTIME' }, query: { pay_group_id: group } }, body: { expected_version: version, base: null, ...body } });
    expect(error).toBeUndefined();
    writes.length = 0;
  };
  return { db, shops, writes, client, put };
}
type Api = ReturnType<typeof setup>;
function open(api: Api, query = '&item=OVERTIME', locale?: 'en') {
  window.history.replaceState(null, '', `/admin/settings/pay-components?tab=additions${query}`);
  return renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(ALL), ...(locale ? { locale } : {}) });
}
const card = async () => {
  await screen.findByRole('button', { name: 'حفظ التغييرات' });
  return within(document.getElementById('item-payment')!.closest('section')!);
};
const press = (name: string) => screen.getByRole('button', { name });

afterEach(() => window.history.replaceState(null, '', '/'));

describe('how overtime is paid', () => {
  it('the company allows the way outside and makes it the default; nothing else is sent as changed', async () => {
    const api = setup();
    const { user } = open(api);
    const pay = await card();
    expect(pay.getByRole('checkbox', { name: /^داخل مسير الرواتب/ })).toBeChecked();
    await user.click(pay.getByRole('button', { name: 'تعيين كافتراضي: صرف يدوي خارج المسير' }));
    await user.click(pay.getByRole('checkbox', { name: /^داخل مسير الرواتب/ }));
    expect(pay.getByText(/^ساعات كشف الحضور تأخذ الطريقة الافتراضية/)).toBeInTheDocument();
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «العمل الإضافي»/);
    expect(api.writes).toEqual([expect.objectContaining({ payment_way: 'OUTSIDE_RUN', default_payment_way: 'OUTSIDE_RUN', base: null, formula: null })]);
  });

  it('left alone, the way is not sent: what another person chose meanwhile stays', async () => {
    const api = setup();
    await api.put({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    const { user } = open(api);
    await card();
    await user.type(screen.getByRole('textbox', { name: /^الوصف/ }), 'ساعات الفروع');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «العمل الإضافي»/);
    expect(api.writes[0]).not.toHaveProperty('payment_way');
    expect(api.db.payItems.attendance.get('OVERTIME')!.get('')!.ways).toEqual({ ways: ['IN_RUN', 'OUTSIDE_RUN'], default: 'OUTSIDE_RUN' });
  });

  it('a pay group follows the company, can have its own, and goes back to it with null', async () => {
    const api = setup();
    await api.put({ payment_way: 'OUTSIDE_RUN' });
    const { user } = open(api, `&item=OVERTIME&group=${api.shops.id}`);
    const pay = await card();
    expect(pay.getByText('طريقة الشركة: صرف يدوي خارج المسير.')).toBeInTheDocument();
    await user.selectOptions(pay.getByRole('combobox', { name: 'طريقة الدفع لهذه المجموعة' }), 'خاصة بهذه المجموعة');
    await user.click(pay.getByRole('checkbox', { name: /^داخل مسير الرواتب/ }));
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «العمل الإضافي»/);
    expect(api.writes[0]).toMatchObject({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
  });

  it('goes back to that of the company', async () => {
    const api = setup();
    await api.put({ payment_way: 'OUTSIDE_RUN' }, api.shops.id);
    const { user } = open(api, `&item=OVERTIME&group=${api.shops.id}`);
    const pay = await card();
    await user.selectOptions(pay.getByRole('combobox', { name: 'طريقة الدفع لهذه المجموعة' }), 'AS_COMPANY');
    expect(pay.getByText('طريقة الشركة: داخل مسير الرواتب.')).toBeInTheDocument();
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «العمل الإضافي»/);
    expect(api.writes[0]).toHaveProperty('payment_way', null);
  });

  it('changed by somebody else meanwhile: the way of now is named, and his own choice stays', async () => {
    const api = setup();
    const { user } = open(api);
    const pay = await card();
    await user.click(pay.getByRole('checkbox', { name: /^صرف يدوي خارج المسير/ }));
    await api.put({ payment_way: 'OUTSIDE_RUN' });
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText(/وطريقة الدفع: صرف يدوي خارج المسير/)).toBeInTheDocument();
    expect(pay.getByRole('checkbox', { name: /^داخل مسير الرواتب/ })).toBeChecked();
    await user.click(press('حفظ التغييرات'));
    await waitFor(() => expect(api.writes.at(-1)).toMatchObject({ payment_way: 'BOTH', expected_version: 1 }));
  });

  it('no other item has the choice', async () => {
    const api = setup();
    window.history.replaceState(null, '', '/admin/settings/pay-components?tab=deductions&item=ABSENCE');
    renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(ALL) });
    await screen.findByRole('button', { name: 'حفظ التغييرات' });
    expect(document.getElementById('item-payment')).toBeNull();
  });

  it('reads in English', async () => {
    open(setup(), '&item=OVERTIME', 'en');
    await screen.findByRole('button', { name: 'Save changes' });
    const pay = within(document.getElementById('item-payment')!.closest('section')!);
    expect(pay.getByText('Choose how the pay of overtime reaches the employee.')).toBeInTheDocument();
    expect(pay.getByText(/^Hours of the attendance sheet take the default way/)).toBeInTheDocument();
  });
});
