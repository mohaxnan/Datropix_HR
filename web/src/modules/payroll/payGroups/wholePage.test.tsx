import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { calcSettingsOf } from '@/mocks/calcSettingsMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { groupSettingsOf } from '@/mocks/payGroupPageMock';
import { addPayGroup } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { CalculationSettingsPage } from '../calcSettings/CalculationSettingsPage';
import { PAYROLL_PATHS } from '../paths';
import { GroupSettingsPage } from './GroupSettingsPage';

// The button at the end of the page of a pay group saves everything that was changed on it, or says what is not saved.
vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollComponentManage]);
const SETTINGS = '*/v1/payroll/pay-groups/:id/settings';
const refused = (status: number, code: string, field: string, detail: string) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r', details: [{ field, code: detail }] } }, { status });

async function open(first: RequestHandler[] = [], company = false) {
  const people = createPeopleDb({ count: 3 });
  const payroll = createPayrollDb({ people, today: '2026-12-18' });
  const group = addPayGroup(payroll, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'عمال المصنع' });
  const calc = calcSettingsOf(payroll);
  calc.offeredDayBases = ['DAYS_30', 'CALENDAR_DAYS'];
  const puts: Array<Record<string, unknown>> = [];
  const client = createMockApiClient([
    http.put(SETTINGS, async ({ request }) => void puts.push((await request.clone().json()) as Record<string, unknown>)),
    ...first,
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(payroll),
  ]);
  window.history.replaceState(null, '', company ? PAYROLL_PATHS.calculationSettings : PAYROLL_PATHS.payGroup(group.id));
  const view = renderScreen(company ? <CalculationSettingsPage /> : <GroupSettingsPage />, { client, permissions: HR });
  await screen.findByRole('region', { name: 'طريقة احتساب الراتب' });
  if (!company) await screen.findByRole('heading', { name: 'مشاركة قسيمة الراتب' });
  return { ...view, calc, puts, now: groupSettingsOf(payroll, group.id) };
}
const payDay = () => screen.getByRole('combobox', { name: 'تاريخ صرف الحوالة' });
const cutoff = () => screen.getByRole('combobox', { name: 'تاريخ الاستقطاع' });
const calendar = () => within(screen.getByRole('region', { name: 'طريقة احتساب الراتب' })).getByRole('radio', { name: 'عدد الأيام حسب التقويم' });
const saveAll = () => screen.getByRole('button', { name: 'حفظ الإعدادات' });
const notSaved = (text: string) => screen.getByText(`لم يُحفظ بعد: ${text}.`);

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('the button at the end of the page', () => {
  it('saves the cut-off day, the pay day and the sharing with it, one after the other, and never says that nothing was changed', async () => {
    const { user, puts, now } = await open();
    await user.selectOptions(cutoff(), '25');
    await screen.findByText('أيام الحضور في المسيرات القادمة');
    await user.selectOptions(payDay(), '28');
    await user.click(screen.getByRole('checkbox', { name: /البريد/ }));
    expect(notSaved('تاريخ الاستقطاع، تاريخ صرف الحوالة، مشاركة قسيمة الراتب')).toBeInTheDocument();
    await user.click(saveAll());
    expect(await screen.findByText('حُفظ: تاريخ الاستقطاع، تاريخ صرف الحوالة، مشاركة قسيمة الراتب.')).toBeInTheDocument();
    expect(screen.queryByText('لم تغيّر شيئًا، فلا شيء يُحفظ.')).toBeNull();
    expect(screen.queryByText(/لم يُحفظ بعد/)).toBeNull();
    expect(now).toMatchObject({ cutoff_day: 25, pay_day: 28, payslip_sharing: { email: false } });
    // Each starts from the answer of the one before it.
    expect(puts.map(({ expected_version: version }) => version)).toEqual([1, 2, 3]);
  });

  it('saves the calculation with the rest in one press', async () => {
    const { user, now, calc } = await open();
    await user.selectOptions(payDay(), '28');
    await user.click(calendar());
    await user.click(saveAll());
    expect(await screen.findByText('حُفظ: تاريخ صرف الحوالة.')).toBeInTheDocument();
    expect(await screen.findByText(/^حُفظت الإعدادات\. تسري على المسيرات التي تُنشأ من الآن/)).toBeInTheDocument();
    expect(now.pay_day).toBe(28);
    expect(calc.saved.at(-1)).toMatchObject({ input: { day_basis: 'CALENDAR_DAYS' } });
    expect(screen.queryByText(/لم يُحفظ بعد/)).toBeNull();
  });

  it('while it saves, what waits for its turn can neither be changed nor taken back, and the page shows what the server has', async () => {
    let answer = () => {};
    const waits = new Promise<void>((resolve) => (answer = resolve));
    const { user, puts, now, calc } = await open([http.put(SETTINGS, async ({ request }) => ('pay_day' in ((await request.clone().json()) as object) ? void (await waits) : undefined))]);
    const mail = () => screen.getByRole('checkbox', { name: /البريد/ });
    const source = () => screen.getByRole('combobox', { name: 'من أين يأخذ المسير الحضور' });
    const before = (source() as HTMLSelectElement).value;
    await user.selectOptions(payDay(), '28');
    await user.click(mail());
    await user.click(calendar());
    await user.click(saveAll());
    await waitFor(() => expect(puts).toHaveLength(1));
    await user.click(mail());
    expect(mail()).not.toBeChecked();
    expect(mail()).toBeDisabled();
    await user.selectOptions(source(), 'NONE');
    expect(source()).toHaveValue(before);
    for (const cancel of screen.getAllByRole('button', { name: 'إلغاء' })) expect(cancel).toBeDisabled();
    await user.click(screen.getByRole('radio', { name: 'على 30 يومًا بشكل ثابت' }));
    expect(calendar()).toBeChecked();
    answer();
    expect(await screen.findByText('حُفظ: تاريخ صرف الحوالة، مشاركة قسيمة الراتب.')).toBeInTheDocument();
    await waitFor(() => expect(calc.saved.at(-1)).toMatchObject({ input: { day_basis: 'CALENDAR_DAYS' } }));
    expect(now).toMatchObject({ pay_day: 28, payslip_sharing: { email: false } });
    expect(mail()).not.toBeChecked();
    expect(calendar()).toBeChecked();
    // Afterwards everything can be changed again.
    await waitFor(() => expect(mail()).toBeEnabled());
    await user.click(mail());
    expect(mail()).toBeChecked();
    expect(notSaved('مشاركة قسيمة الراتب')).toBeInTheDocument();
  });

  it('says what the server did not take, and saves the rest', async () => {
    const { user, now } = await open([
      http.put(SETTINGS, async ({ request }) => ('cutoff_day' in ((await request.clone().json()) as object) ? refused(409, 'CONFLICT', 'cutoff_day', 'GROUP_RUN_OPEN') : undefined)),
    ]);
    await user.selectOptions(cutoff(), '25');
    await screen.findByText('أيام الحضور في المسيرات القادمة');
    await user.selectOptions(payDay(), '28');
    await user.click(saveAll());
    expect(await screen.findByText('حُفظ: تاريخ صرف الحوالة.')).toBeInTheDocument();
    expect(screen.getByText('لم يُحفظ بعد: تاريخ الاستقطاع. السبب مكتوب عند الإعداد نفسه في أعلى الصفحة.')).toBeInTheDocument();
    expect(screen.getByRole('alert')).toHaveTextContent('للمجموعة مسير لم يُقفل بعد');
    expect(now).toMatchObject({ cutoff_day: null, pay_day: 28 });
  });

  it('what somebody else changed is still asked about, not written over', async () => {
    const { user, now } = await open();
    await user.selectOptions(payDay(), '28');
    Object.assign(now, { version: 2, pay_day: 25 });
    await user.click(saveAll());
    expect(await screen.findByRole('alert')).toHaveTextContent('غيّر شخص آخر هذا الإعداد');
    expect(screen.getByText(/^لم يُحفظ بعد: تاريخ صرف الحوالة\. السبب مكتوب/)).toBeInTheDocument();
    expect(now.pay_day).toBe(25);
  });

  it('a change of the calculation alone is asked about before the page is left', async () => {
    const { user } = await open();
    await user.click(calendar());
    expect(notSaved('طريقة احتساب الراتب')).toBeInTheDocument();
    await user.click(within(screen.getByRole('navigation', { name: 'أقسام إعدادات المجموعة' })).getAllByRole('link')[1]!);
    await user.click(within(await screen.findByRole('dialog', { name: 'لديك تغييرات غير محفوظة' })).getByRole('button', { name: 'ابقَ في الصفحة' }));
    expect(calendar()).toBeChecked();
  });
});

describe('the calculation settings of the company', () => {
  it('are asked about before they are left with a change', async () => {
    const { user, calc } = await open([], true);
    await user.click(calendar());
    await user.click(screen.getByRole('link', { name: /مجموعات الرواتب/ }));
    expect(await screen.findByRole('dialog', { name: 'لديك تغييرات غير محفوظة' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'ابقَ في الصفحة' }));
    await user.click(saveAll());
    // An open run takes it too: that is asked first.
    await user.click(await screen.findByRole('button', { name: 'احفظ التغيير' }));
    await waitFor(() => expect(calc.saved).toHaveLength(1));
  });
});
