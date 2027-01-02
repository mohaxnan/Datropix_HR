import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { groupSettingsOf, payDateIn } from '@/mocks/payGroupPageMock';
import { addPayGroup, payGroupsOf } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import type { GroupSettings } from './groupSettingsModel';
import { GroupSettingsPage } from './GroupSettingsPage';

// What a pay group chooses for itself: pay day, attendance source, sharing of payslips (T-0280 S1d).
vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage]);
const SAVED = 'حُفظت التغييرات.';
const failed = (status: number, code: string, details: Array<{ field: string; code: string }> = []) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r', details } }, { status });

function setup(first: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 6 });
  const payroll = createPayrollDb({ people });
  const group = addPayGroup(payroll, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'عمال المصنع' });
  const puts: Array<Record<string, unknown>> = [];
  const client = createMockApiClient([
    http.put('*/v1/payroll/pay-groups/:id/settings', async ({ request }) => {
      puts.push((await request.clone().json()) as Record<string, unknown>);
      return undefined;
    }),
    ...first,
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(payroll),
  ]);
  return { client, group, puts, store: payGroupsOf(payroll), now: groupSettingsOf(payroll, group.id) };
}

async function open(api: ReturnType<typeof setup>) {
  window.history.replaceState(null, '', PAYROLL_PATHS.payGroup(api.group.id));
  const view = renderScreen(<GroupSettingsPage />, { client: api.client, permissions: HR });
  await screen.findByRole('heading', { name: 'مشاركة قسيمة الراتب' });
  return view;
}
const card = (name: string) => within(screen.getByRole('region', { name }));
const payDay = () => screen.getByRole('combobox', { name: 'تاريخ صرف الحوالة' });
const save = () => screen.getByRole('button', { name: 'حفظ التغييرات' });

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('the pay day', () => {
  it('is saved with every other setting as the server has it, against its version', async () => {
    const api = setup();
    Object.assign(api.now, { version: 4, attendance_source: 'LIVE' });
    const { user } = await open(api);
    expect(payDay()).toHaveValue('');
    expect(screen.getByText(/^في الشهر الأقصر هو آخر يوم فيه\..*ولا يغيّر أي مبلغ\.$/)).toBeInTheDocument();
    await user.selectOptions(payDay(), '31');
    await user.click(save());
    expect(await screen.findByText(SAVED)).toBeInTheDocument();
    expect(api.puts).toEqual([{ pay_day: 31, attendance_source: 'LIVE', payslip_sharing: { enabled: true, share_after_days: null, email: true }, expected_version: 4 }]);
    expect(payDay()).toHaveValue('31');
    expect(payDateIn('2027-02', 31)).toBe('2027-02-28');
  });

  it('changed by somebody else meanwhile: both are shown and nothing is written before the reader decides', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.selectOptions(payDay(), '27');
    Object.assign(api.now, { version: 2, pay_day: 25 });
    await user.click(save());
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('غيّر شخص آخر هذا الإعداد بعد أن فتحته، فلم يُحفظ تغييرك.');
    expect(alert).toHaveTextContent('25 من كل شهر');
    expect(api.now.pay_day).toBe(25);
    await user.click(within(alert).getByRole('button', { name: 'احفظ تغييري مكانه' }));
    expect(await screen.findByText(SAVED)).toBeInTheDocument();
    expect(api.now.pay_day).toBe(27);
  });

  it('another setting changed meanwhile: both changes are kept', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.selectOptions(payDay(), '27');
    Object.assign(api.now, { version: 2, attendance_source: 'NONE' });
    await user.click(save());
    expect(await screen.findByText(SAVED)).toBeInTheDocument();
    expect(api.now).toMatchObject({ pay_day: 27, attendance_source: 'NONE' });
  });

  it('a day the server does not take is said at the field in its own sentence', async () => {
    const api = setup([http.put('*/v1/payroll/pay-groups/:id/settings', () => failed(400, 'VALIDATION_FAILED', [{ field: 'pay_day', code: 'OUT_OF_RANGE' }]))]);
    const { user } = await open(api);
    await user.selectOptions(payDay(), '27');
    await user.click(save());
    expect(await screen.findByRole('alert')).toHaveTextContent('اختر يومًا من 1 إلى 31.');
    expect(payDay()).toBeInvalid();
    expect(payDay()).toHaveAccessibleDescription('اختر يومًا من 1 إلى 31.');
    expect(payDay()).toHaveValue('27');
  });

  it('saved but the answer lost: read again and found, it is not sent twice', async () => {
    const api = setup([
      http.put('*/v1/payroll/pay-groups/:id/settings', () => {
        Object.assign(api.now, { version: 2, pay_day: 27 });
        return HttpResponse.error();
      }),
    ]);
    const { user } = await open(api);
    await user.selectOptions(payDay(), '27');
    await user.click(save());
    expect(await screen.findByText(SAVED)).toBeInTheDocument();
    expect(api.puts).toHaveLength(1);
  });
});

describe('where attendance comes from', () => {
  it('after a save without an answer the choice of before is sent, not taken for saved (q1201-1)', async () => {
    let cut = false;
    const api = setup([
      http.put('*/v1/payroll/pay-groups/:id/settings', () => {
        if (!cut) return undefined;
        // It is saved, and no answer comes.
        Object.assign(api.now, { attendance_source: 'NONE', version: api.now.version + 1 });
        return failed(503, 'SERVICE_UNAVAILABLE');
      }),
      http.get('*/v1/payroll/pay-groups/:id/settings', () => (cut ? failed(503, 'SERVICE_UNAVAILABLE') : undefined)),
    ]);
    const { user } = await open(api);
    const sheet = card('كشف الحضور');
    cut = true;
    await user.click(sheet.getByRole('switch'));
    expect(await sheet.findByRole('alert')).toBeInTheDocument();
    expect(api.now.attendance_source).toBe('NONE');
    cut = false;
    await user.click(sheet.getByRole('switch'));
    expect(await sheet.findByText(SAVED)).toBeInTheDocument();
    expect(sheet.queryByRole('alert')).toBeNull();
    expect(sheet.getByRole('switch')).toBeChecked();
    expect(api.now.attendance_source).toBeNull();
  });

  it('off and on again brings back the own choice of the group (q1201-2)', async () => {
    const api = setup();
    Object.assign(api.now, { version: 2, attendance_source: 'LIVE' });
    const { user } = await open(api);
    const sheet = card('كشف الحضور');
    await user.click(sheet.getByRole('switch'));
    await waitFor(() => expect(api.now.attendance_source).toBe('NONE'));
    expect(await sheet.findByText(SAVED)).toBeInTheDocument();
    await user.click(sheet.getByRole('switch'));
    await waitFor(() => expect(api.now.attendance_source).toBe('LIVE'));
    expect(sheet.getByRole('combobox', { name: 'من أين يأخذ المسير الحضور' })).toHaveValue('LIVE');
  });

  it('a choice the server did not take stays, with a way to send it again or take it back', async () => {
    const api = setup([http.put('*/v1/payroll/pay-groups/:id/settings', () => failed(400, 'VALIDATION_FAILED'), { once: true })]);
    const { user } = await open(api);
    const sheet = card('كشف الحضور');
    await user.click(sheet.getByRole('switch'));
    expect(await sheet.findByRole('alert')).toBeInTheDocument();
    expect(sheet.getByRole('switch')).not.toBeChecked();
    expect(api.now.attendance_source).toBeNull();
    await user.click(save());
    expect(await sheet.findByText(SAVED)).toBeInTheDocument();
    expect(api.now.attendance_source).toBe('NONE');
  });

  it('what somebody else chose meanwhile is not written over without a question', async () => {
    const api = setup();
    const { user } = await open(api);
    Object.assign(api.now, { version: 4, attendance_source: 'LIVE' });
    const sheet = card('كشف الحضور');
    await user.click(sheet.getByRole('switch'));
    expect(await sheet.findByRole('alert')).toHaveTextContent('غيّر شخص آخر هذا الإعداد بعد أن فتحته، فلم يُحفظ تغييرك.');
    expect(api.now.attendance_source).toBe('LIVE');
    await user.click(sheet.getByRole('button', { name: 'احفظ تغييري مكانه' }));
    await waitFor(() => expect(api.now.attendance_source).toBe('NONE'));
  });

  it('without a choice of its own it is that of the company, and which that is', async () => {
    const api = setup();
    api.store.companySource = 'LIVE';
    const { user } = await open(api);
    const sheet = card('كشف الحضور');
    const source = sheet.getByRole('combobox', { name: 'من أين يأخذ المسير الحضور' });
    expect(source).toHaveValue('');
    expect(source).toHaveDisplayValue('كما في إعداد الشركة: الحضور وقت الحساب');
    expect(sheet.getByRole('switch')).toBeChecked();
    // Off is "attendance changes no salary"; on again it follows the company.
    await user.click(sheet.getByRole('switch'));
    expect(source).toHaveDisplayValue('الحضور لا يؤثر على الراتب');
    // Each is saved as it is chosen, and the focus stays on it.
    expect(await sheet.findByText(SAVED)).toBeInTheDocument();
    expect(api.now.attendance_source).toBe('NONE');
    expect(sheet.getByRole('switch')).toHaveFocus();
    expect(screen.queryByRole('button', { name: 'حفظ التغييرات' })).toBeNull();
    await user.click(sheet.getByRole('switch'));
    await waitFor(() => expect(api.puts).toHaveLength(2));
    expect(await sheet.findByText(SAVED)).toBeInTheDocument();
    expect(api.now.attendance_source).toBeNull();
    expect(source).toHaveValue('');
    await user.selectOptions(source, 'CONFIRMED_SHEET');
    expect(sheet.getByText(/المسيرات التي تُنشأ بعد الحفظ/)).toBeInTheDocument();
    await waitFor(() => expect(api.now.attendance_source).toBe('CONFIRMED_SHEET'));
    expect(await sheet.findByText(SAVED)).toBeInTheDocument();
    // The page of the company's setting is no proof of the group's own choice.
    expect(sheet.queryByRole('link')).toBeNull();
  });
});

describe('the sharing of payslips', () => {
  it('before it is switched off: nobody of the group sees a payslip any more, old ones included, and HR does', async () => {
    const api = setup();
    const { user } = await open(api);
    const sharing = card('مشاركة قسيمة الراتب');
    await user.click(sharing.getByRole('switch'));
    const said = sharing.getByRole('status');
    expect(said).toHaveTextContent(/لا يرى الموظفون أي قسيمة من مسيرات هذه المجموعة، ولا القسائم القديمة/);
    expect(said).toHaveTextContent(/الموارد البشرية ما زالت تراها/);
    // The days and the mail say nothing while nothing is shared.
    expect(sharing.queryByRole('combobox')).toBeNull();
    expect(sharing.queryByRole('checkbox')).toBeNull();
    await user.click(save());
    expect(await sharing.findByText(SAVED)).toBeInTheDocument();
    expect(api.puts[0]).toMatchObject({ payslip_sharing: { enabled: false, share_after_days: null, email: true } });
    // On again: the old payslips open without a notice that they are ready; the question about the money is asked.
    await user.click(sharing.getByRole('switch'));
    expect(sharing.getByText(/وقد لا يصلهم تنبيه أن القديمة جاهزة\. ومن سُجّل صرف راتبه ولم يُسأل هل استلمه يصله السؤال/)).toBeInTheDocument();
  });

  it('the days are counted from the pay day, or from the lock when there is none; locked again they count again', async () => {
    const api = setup();
    const { user } = await open(api);
    const sharing = card('مشاركة قسيمة الراتب');
    const after = sharing.getByRole('combobox', { name: 'إرسال بعد' });
    expect(after).toHaveDisplayValue('فور إقفال المسير');
    expect(sharing.getByText(/فتُحسب الأيام من يوم إقفال المسير/)).toBeInTheDocument();
    await user.selectOptions(payDay(), '27');
    await user.click(save());
    expect(await sharing.findByText(/^تُحسب الأيام من تاريخ صرف الحوالة/)).toBeInTheDocument();
    await user.selectOptions(after, '3');
    expect(sharing.getByText(/وإن أُعيد فتح مسير مقفل.*فقد تختفي قسائمه/)).toBeInTheDocument();
    await user.click(save());
    await waitFor(() => expect(api.now.payslip_sharing.share_after_days).toBe(3));
    expect(api.now.pay_day).toBe(27);
  });

  it('the server takes no such number of days: its own sentence at the field', async () => {
    const api = setup([http.put('*/v1/payroll/pay-groups/:id/settings', () => failed(400, 'VALIDATION_FAILED', [{ field: 'payslip_sharing.share_after_days', code: 'OUT_OF_RANGE' }]))]);
    const { user } = await open(api);
    const after = screen.getByRole('combobox', { name: 'إرسال بعد' });
    await user.selectOptions(after, '3');
    await user.click(save());
    expect(await screen.findByRole('alert')).toHaveTextContent('اختر عدد أيام من 0 إلى 31.');
    expect(after).toBeInvalid();
  });

  it('says that no mail goes out while the company sends none', async () => {
    const api = setup();
    api.store.emailReady = false;
    const { user } = await open(api);
    const sharing = card('مشاركة قسيمة الراتب');
    expect(sharing.getByText(/^شركتك لا ترسل بريد «قسيمة الراتب جاهزة» الآن/)).toBeInTheDocument();
    await user.click(sharing.getByRole('checkbox', { name: 'إرسال قسيمة الراتب إلى البريد الإلكتروني للموظف' }));
    expect(sharing.queryByText(/^شركتك لا ترسل بريد/)).toBeNull();
  });
});

it('who may not change them reads them in words', async () => {
  const api = setup();
  api.store.settingsAllowed = false;
  Object.assign(api.now, { pay_day: 27 });
  await open(api);
  expect(screen.getByText('27 من كل شهر')).toBeInTheDocument();
  expect(card('كشف الحضور').getByText('كما في إعداد الشركة: الكشف المؤكد فقط')).toBeInTheDocument();
  expect(card('مشاركة قسيمة الراتب').queryByRole('switch')).toBeNull();
});

it('settings that cannot be read are said with a retry; the rest of the part stands', async () => {
  const down = { on: true };
  const api = setup([http.get('*/v1/payroll/pay-groups/:id/settings', () => (down.on ? failed(500, 'INTERNAL') : undefined))]);
  window.history.replaceState(null, '', PAYROLL_PATHS.payGroup(api.group.id));
  const { user } = renderScreen(<GroupSettingsPage />, { client: api.client, permissions: HR });
  const again = await screen.findByRole('button', { name: /حاول|إعادة/ });
  expect(screen.getByRole('button', { name: 'تغيير الاسم' })).toBeInTheDocument();
  down.on = false;
  await user.click(again);
  expect(await screen.findByRole('heading', { name: 'مشاركة قسيمة الراتب' })).toBeInTheDocument();
});

it('leaving with a change that is not saved is asked first', async () => {
  const api = setup();
  const { user } = await open(api);
  fireEvent.change(payDay(), { target: { value: '5' } satisfies Partial<Record<string, string>> });
  await user.click(screen.getByRole('link', { name: 'موظفي المسير' }));
  expect(await screen.findByRole('dialog')).toBeInTheDocument();
  expect((api.now satisfies Partial<GroupSettings>).pay_day).toBeNull();
});
