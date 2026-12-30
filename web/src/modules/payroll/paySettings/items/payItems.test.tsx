import { screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import type { SettingView } from '@/modules/settings/settingsModel';
import { loanSettings, setting } from '@/test/adminFixtures';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import { checkPolicy } from './loanPolicy';

// The pay components (T-0280 S2): four tabs over what the server holds today; every control saves or is not there.

const PAGE = '/admin/settings/pay-components';
const PAY = ['payroll.run.read', 'payroll.run.manage'];
const ADMIN = [...PAY, 'platform.settings.read', 'platform.settings.update', 'time.shift.manage', 'loans.loan.manage', 'discipline.rule.manage', 'people.employee.read'];

const attendance = (values: Record<string, unknown> = {}): SettingView[] =>
  Object.entries({
    'payroll.attendance_source': 'CONFIRMED_SHEET',
    'payroll.late_deduction': 'NONE',
    'payroll.early_leave_deduction': 'UNSET',
    'payroll.short_hours_deduction': 'MINUTE_RATE',
    ...values,
  }).map(([key, value]) => setting(key, 'ATTENDANCE', 'STRING', value, 'NONE'));

const name = (code: string, more: object = {}) => ({
  code,
  kind: 'ADDITION',
  name_ar: `اسم ${code}`,
  name_en: null,
  entry_count: 0,
  last_month: null,
  stopped_at: null,
  joined_into: null,
  legal_basis: null,
  legal_basis_note: null,
  ...more,
});

/** A server that keeps the settings: `answers` decide what each save says, in turn. */
function server(start: SettingView[], answers: Array<'ok' | 'lost' | 'lostSaved' | 'refused'> = []) {
  let now = start;
  const sent: unknown[] = [];
  const api = fakeApi({
    'GET /v1/tenancy/settings': () => jsonResponse(200, { settings: now }),
    'GET /v1/payroll/company-entry-names': () => jsonResponse(200, { items: [name('C1'), name('C2', { stopped_at: '2026-12-01T00:00:00Z' }), name('D1', { kind: 'DEDUCTION' })] }),
    'GET /v1/payroll/gosi-rates': () => jsonResponse(200, { items: [] }),
    'PATCH /v1/tenancy/settings': ({ body }) => {
      const { changes } = body as { changes: Array<{ key: string; value: unknown }> };
      sent.push(changes);
      const answer = answers.shift() ?? 'ok';
      if (answer === 'refused') return errorResponse(422, 'VALIDATION_FAILED', [{ field: 'changes[0].value', code: 'OUT_OF_RANGE' }]);
      if (answer !== 'lost') now = now.map((one) => ({ ...one, value: changes.find(({ key }) => key === one.key)?.value ?? one.value }));
      return answer === 'ok' ? jsonResponse(200, { settings: now }) : errorResponse(503, 'SERVICE_UNAVAILABLE');
    },
  });
  return { ...api, sent, set: (next: SettingView[]) => (now = next), value: (key: string) => now.find((one) => one.key === key)?.value };
}

function open(address: string, codes: string[], api = server([...attendance(), ...loanSettings()]), locale?: 'en') {
  window.history.replaceState(null, '', address);
  return { api, ...renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(codes), ...(locale ? { locale } : {}) }) };
}

const tabs = () => within(screen.getByRole('navigation', { name: 'أقسام الصفحة' })).getAllByRole('link').map((tab) => [tab.textContent, tab.getAttribute('aria-current')]);
const row = (key: string) => within(document.querySelector<HTMLElement>(`[data-item="${key}"]`)!);

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the tabs', () => {
  it('are in order and open on the allowances, where nothing can be changed', async () => {
    open(PAGE, ADMIN);
    expect(await screen.findByRole('heading', { level: 1, name: 'مكونات الراتب' })).toBeInTheDocument();
    expect(tabs()).toEqual([['البدلات', 'page'], ['السلف', null], ['الأجور المتغيرة', null], ['الخصومات', null]]);
    expect(row('BASIC').getByText('نشطة')).toBeInTheDocument();
    expect(row('HOUSING').getByText('Housing allowance')).toBeInTheDocument();
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.getByRole('link', { name: 'افتح الموظفين' })).toHaveAttribute('href', '/people/employees');
  });

  it('show only what the reader may read', async () => {
    const reader = open(PAGE, ['payroll.run.read']);
    await screen.findByRole('heading', { level: 1, name: 'مكونات الراتب' });
    expect(tabs().map(([tab]) => tab)).toEqual(['البدلات', 'الأجور المتغيرة', 'الخصومات']);
    reader.unmount();
    open(`${PAGE}?tab=deductions`, ['loans.loan.manage']);
    expect(await screen.findByRole('heading', { name: 'السياسة العامة للسلف' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'خصومات متغيرة' })).toBeNull();
  });

  it('the address of the insurance rates of before opens them among the deductions', async () => {
    open(`${PAGE}?tab=insurance`, ADMIN);
    await screen.findByRole('heading', { name: 'خصومات متغيرة' });
    expect(tabs().find(([, current]) => current)?.[0]).toBe('الخصومات');
    await waitFor(() => expect(document.activeElement).toHaveTextContent('نسب التأمينات'));
  });
});

describe('the loan policy', () => {
  /** 0 = the policy over the table, 1 = the other limits. */
  const save = (form = 1) => screen.getAllByRole('button', { name: 'حفظ التغييرات' })[form]!;
  const months = () => screen.findByRole('textbox', { name: 'أكثر عدد من أشهر السداد' });

  it('saves only what changed, and only after a change', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN);
    const box = await months();
    expect(save()).toBeDisabled();
    await user.clear(box);
    await user.type(box, '٢٤');
    expect(save(0)).toBeDisabled();
    await user.click(save());
    expect(await screen.findByText(/حُفظت سياسة السلف/)).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: 'أقصى عدد رواتب شهرية للسلفة' }), 'راتب شهرين');
    const several = screen.getByRole('checkbox', { name: 'السماح بأكثر من سلفة مفتوحة في الوقت نفسه' });
    expect(several).toBeChecked();
    await user.click(several);
    await user.click(save(0));
    await waitFor(() => expect(api.sent).toHaveLength(2));
    expect(api.sent).toEqual([
      [{ key: 'loans.max_installments', value: 24 }],
      [
        { key: 'loans.max_wage_multiple', value: 2 },
        { key: 'loans.one_active', value: true },
      ],
    ]);
    await waitFor(() => expect(save(0)).toBeDisabled());
  });

  it('refuses a number out of its limits and goes to it', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN);
    const box = await months();
    await user.clear(box);
    await user.type(box, '121');
    await user.click(save());
    expect(await screen.findByText('اكتب رقمًا من 1 إلى 120.')).toBeInTheDocument();
    await waitFor(() => expect(box).toHaveFocus());
    expect(api.sent).toEqual([]);
  });

  it('the smallest amount is never over the largest', () => {
    const settings = loanSettings({ 'loans.max_amount': 500_000 });
    expect(checkPolicy(settings, { 'loans.min_amount': '6000' }).errors).toEqual({ 'loans.min_amount': 'order' });
    expect(checkPolicy(settings, { 'loans.min_amount': '1,000.50' })).toEqual({ changes: [{ key: 'loans.min_amount', value: 100_050 }], errors: {} });
    expect(checkPolicy(settings, { 'loans.min_amount': '0.5' }).errors).toEqual({ 'loans.min_amount': 'range' });
  });

  it('stops when someone else changed the same value, and keeps what was typed in the others', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN);
    const box = await months();
    await user.clear(box);
    await user.type(box, '24');
    const service = screen.getByRole('textbox', { name: 'أشهر الخدمة قبل أول سلفة' });
    await user.clear(service);
    await user.type(service, '6');
    api.set(loanSettings({ 'loans.max_installments': 36 }));
    await user.click(save());
    expect(await screen.findByText(/لم يُحفظ شيء\. غيّر شخص آخر هذه القيم قبلك: أكثر عدد من أشهر السداد/)).toBeInTheDocument();
    expect(api.sent).toEqual([]);
    expect(await months()).toHaveValue('36');
    expect(service).toHaveValue('6');
  });

  it.each([
    ['lostSaved', /حُفظت سياسة السلف/],
    ['lost', /القيمة القديمة هي المحفوظة/],
  ] as const)('finds out what became of a save without an answer: %s', async (answer, text) => {
    const { user } = open(`${PAGE}?tab=loans`, ADMIN, server(loanSettings(), [answer]));
    const box = await months();
    await user.clear(box);
    await user.type(box, '24');
    await user.click(save());
    expect(await screen.findByText(text)).toBeInTheDocument();
    expect(box).toHaveValue('24');
  });

  it('puts the answer of the server at its field', async () => {
    const { user } = open(`${PAGE}?tab=loans`, ADMIN, server(loanSettings(), ['refused']));
    const box = await months();
    await user.clear(box);
    await user.type(box, '24');
    await user.click(save());
    expect(await screen.findByText('القيمة خارج النطاق المسموح.')).toBeInTheDocument();
    expect(box).toBeInvalid();
  });

  it('is read as text by who may not change it', async () => {
    open(`${PAGE}?tab=loans`, ['platform.settings.read'], server(loanSettings({ 'loans.max_wage_multiple': 3 }).map((one) => ({ ...one, can_change: false }))));
    expect(await screen.findByText('3 رواتب شهرية')).toBeInTheDocument();
    expect(screen.getByText('10,000,000.00 ريال')).toBeInTheDocument();
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(screen.queryByRole('switch')).toBeNull();
  });

  it('comes to the field that was looked for in the settings', async () => {
    open(`${PAGE}?tab=loans&focus=loans.min_service_months`, ADMIN);
    await waitFor(() => expect(screen.getByRole('textbox', { name: 'أشهر الخدمة قبل أول سلفة' })).toHaveFocus());
  });

  it('turns the salary advance off after a question, by keyboard too', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN);
    const toggle = await screen.findByRole('switch', { name: 'استخدام «سلفة على الراتب»' });
    expect(toggle).toBeChecked();
    toggle.focus();
    await user.keyboard(' ');
    const dialog = within(await screen.findByRole('dialog', { name: 'إيقاف «سلفة على الراتب»؟' }));
    expect(api.sent).toEqual([]);
    await user.click(dialog.getByRole('button', { name: 'إيقاف' }));
    expect(await screen.findByText('أُوقف «سلفة على الراتب».')).toBeInTheDocument();
    expect(api.value('loans.advance_enabled')).toBe(false);
    expect(row('ADVANCE').getByText('غير نشط')).toBeInTheDocument();
  });
});

describe('what attendance takes', () => {
  const table = async () => {
    await screen.findByRole('heading', { name: 'خصومات متغيرة' });
    await waitFor(() => expect(document.querySelector('[data-item="LATE"]')).not.toBeNull());
  };

  it('shows the true state of each kind and a switch only where one works', async () => {
    open(`${PAGE}?tab=deductions`, ADMIN);
    await table();
    const states = ['UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'MISSING_PUNCH', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'ABSENCE', 'DISCIPLINARY_DEDUCTION'].map((key) => [
      key,
      row(key).queryByText('نشطة') ? 'on' : row(key).queryByText('غير نشط') ? 'off' : 'unknown',
      row(key).queryByRole('switch') !== null,
    ]);
    expect(states).toEqual([
      ['UNPAID_LEAVE', 'on', false],
      ['SICK_LEAVE_REDUCED', 'on', false],
      ['MISSING_PUNCH', 'off', false],
      ['LATE', 'off', true],
      ['EARLY_LEAVE', 'off', true],
      ['SHORT_HOURS', 'on', true],
      ['ABSENCE', 'on', false],
      ['DISCIPLINARY_DEDUCTION', 'on', false],
    ]);
    expect(row('LATE').getByRole('link')).toHaveAttribute('href', '/admin/settings/attendance?focus=payroll.late_deduction');
  });

  it('says why a kind that is turned on takes nothing', async () => {
    open(`${PAGE}?tab=deductions`, ADMIN, server(attendance({ 'payroll.attendance_source': 'LIVE', 'payroll.late_deduction': 'MINUTE_RATE' })));
    await table();
    expect(row('LATE').getByText('نشطة')).toBeInTheDocument();
    expect(row('SHORT_HOURS').getByRole('switch')).toBeChecked();
    expect(row('SHORT_HOURS').getByText('غير نشط')).toBeInTheDocument();
    expect(row('SHORT_HOURS').getAllByText(/من الكشف المؤكد/).length).toBeGreaterThan(0);
  });

  it('turns lateness on after the check of its legal basis', async () => {
    const { api, user } = open(`${PAGE}?tab=deductions`, ADMIN);
    await table();
    await user.click(row('LATE').getByRole('switch'));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/تحقق من سنده النظامي/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'تفعيل' }));
    await waitFor(() => expect(row('LATE').getByText('نشطة')).toBeInTheDocument());
    expect(api.sent).toEqual([[{ key: 'payroll.late_deduction', value: 'MINUTE_RATE' }]]);
  });

  it('a question that lost its answer says so and stays open', async () => {
    const { user } = open(`${PAGE}?tab=deductions`, ADMIN, server(attendance(), ['lost']));
    await table();
    await user.click(row('LATE').getByRole('switch'));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'تفعيل' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent('القيمة القديمة هي المحفوظة');
  });

  it('does not guess for who may not read the settings', async () => {
    const { api } = open(`${PAGE}?tab=deductions`, ['payroll.run.read']);
    await table();
    expect(row('LATE').getByText('لا تظهر لك')).toBeInTheDocument();
    expect(row('ABSENCE').getByText('لا تظهر لك')).toBeInTheDocument();
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.queryByText('اسم D1')).toBeNull();
    expect(api.requests.some(({ path }) => path === '/v1/tenancy/settings')).toBe(false);
  });
});

describe('the names of the company', () => {
  it('have their switch, pencil and state; the ready names have none', async () => {
    const { user } = open(`${PAGE}?tab=additions`, ADMIN);
    expect(await screen.findByText('اسم C1')).toBeInTheDocument();
    expect(screen.queryByText('اسم D1')).toBeNull();
    expect(row('C2').getByRole('switch')).not.toBeChecked();
    expect(row('BONUS').queryByRole('button')).toBeNull();
    expect(row('OVERTIME').getByRole('link')).toHaveAttribute('href', '/admin/settings/payroll?focus=payroll.overtime_day_hours');
    await user.click(row('C1').getByRole('switch'));
    expect(await screen.findByRole('dialog', { name: 'أوقف الاسم «اسم C1»؟' })).toBeInTheDocument();
  });

  it('are in English too', async () => {
    open(`${PAGE}?tab=additions`, ADMIN, undefined, 'en');
    expect(await screen.findByRole('heading', { name: 'Variable additions' })).toBeInTheDocument();
    expect(await screen.findByText('اسم C1')).toBeInTheDocument();
    expect(row('BONUS').getByText('Active')).toBeInTheDocument();
  });
});
