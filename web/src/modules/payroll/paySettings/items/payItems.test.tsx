import { screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import type { SettingView } from '@/modules/settings/settingsModel';
import { loanSettings, setting } from '@/test/adminFixtures';
import { errorResponse, fakeApi, jsonResponse, renderScreen } from '@/test/fakeApi';
import type { PayItem, PayItemKind } from '../../payrollTypes';
import { checkPolicy } from './loanPolicy';

// The pay components (T-0280 S2): five tabs over what the server holds today; every control saves or is not there.

const PAGE = '/admin/settings/pay-components';
const PAY = ['payroll.run.read', 'payroll.run.manage'];
const ADMIN = [...PAY, 'platform.settings.read', 'platform.settings.update', 'time.shift.manage', 'loans.loan.manage', 'discipline.rule.manage', 'people.employee.read'];

const attendance = (values: Record<string, unknown> = {}): SettingView[] =>
  Object.entries({
    'payroll.attendance_source': 'CONFIRMED_SHEET',
    'payroll.late_deduction': 'NONE',
    'payroll.early_leave_deduction': 'UNSET',
    'payroll.short_hours_deduction': 'MINUTE_RATE',
    'payroll.missing_punch_deduction': 'UNSET',
    ...values,
  }).map(([key, value]) => setting(key, 'ATTENDANCE', 'STRING', value, 'NONE'));

const item = (kind: PayItemKind, code: string, more: Partial<PayItem> = {}): PayItem => ({
  kind,
  code,
  source: 'COMPANY',
  section: kind === 'ALLOWANCE' ? 'REMAINING' : 'VARIABLE',
  name_ar: `اسم ${code}`,
  name_en: null,
  description: null,
  calculation: 'FIXED_AMOUNT',
  stopped_at: null,
  version: 1,
  use_count: 0,
  employee_count: null,
  last_month: null,
  open_runs: [],
  joined_into: null,
  legal_basis: null,
  legal_basis_note: null,
  ...more,
});
const ITEMS = [
  item('ALLOWANCE', 'BASIC', { source: 'CONTRACT', section: 'FIXED', name_ar: 'الراتب الأساسي', name_en: 'Basic salary', version: 0 }),
  item('ALLOWANCE', 'HOUSING', { source: 'CONTRACT', section: 'FIXED', name_ar: 'بدل السكن', name_en: 'Housing allowance', version: 0 }),
  item('ADDITION', 'BONUS', { source: 'READY', name_ar: 'مكافأة', name_en: 'Bonus', version: 0 }),
  item('ADDITION', 'C1'),
  item('ADDITION', 'C2', { stopped_at: '2026-12-01T00:00:00Z' }),
  item('DEDUCTION', 'D1'),
];

/** What the server says of the deductions attendance works out; the minutes by the setting of the company. */
const attendanceItems = (settings: readonly SettingView[]) => {
  const keys: Record<string, string> = { LATE: 'payroll.late_deduction', EARLY_LEAVE: 'payroll.early_leave_deduction', SHORT_HOURS: 'payroll.short_hours_deduction', MISSING_PUNCH: 'payroll.missing_punch_deduction' };
  const full = { type: 'VARIABLE', key: 'FULL_PACKAGE' };
  const source = settings.find(({ key }) => key === 'payroll.attendance_source')?.value ?? 'CONFIRMED_SHEET';
  return {
    items: ['UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'ABSENCE', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'MISSING_PUNCH'].map((code) => ({
      code,
      name_ar: code,
      name_en: code,
      pay_group_id: null,
      version: 0,
      base: [full],
      base_inherited: true,
      enabled: keys[code] ? settings.find(({ key }) => key === keys[code])?.value === (code === 'MISSING_PUNCH' ? 'DAY_RATE' : 'MINUTE_RATE') : true,
      enabled_inherited: true,
      may_switch: code === 'ABSENCE',
      may_switch_on: code === 'ABSENCE',
      has_effect: ['UNPAID_LEAVE', 'SICK_LEAVE_REDUCED'].includes(code) || source === 'CONFIRMED_SHEET' || (source === 'LIVE' && (code === 'LATE' || code === 'ABSENCE')),
      setting_key: keys[code] ?? null,
      formula: { parts: [{ type: 'OPEN' }, full, { type: 'CLOSE' }], sentence: { ar: 'نص المعادلة', en: `Formula ${code}` } },
    })),
    base_words: { variables: [], items: [], max_parts: 60, max_depth: 10 },
  };
};

/** A server that keeps the settings: `answers` decide what each save says, in turn. */
function server(start: SettingView[], answers: Array<'ok' | 'lost' | 'lostSaved' | 'refused'> = [], mayChange = true) {
  let now = start;
  const sent: unknown[] = [];
  const api = fakeApi({
    'GET /v1/loan-policy/legal-entities': () => jsonResponse(200, { items: [], reads_company: true }),
    'GET /v1/tenancy/settings': () => jsonResponse(200, { settings: now }),
    'GET /v1/payroll/pay-items': ({ query }) => jsonResponse(200, { items: ITEMS.filter(({ kind }) => kind === query.get('kind')), may_change: mayChange }),
    'GET /v1/payroll/pay-groups': () => jsonResponse(200, { items: [] }),
    'GET /v1/payroll/attendance-items': () => jsonResponse(200, attendanceItems(start)),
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
  it('are in order and open on the allowances, where those of the contract cannot be changed', async () => {
    const { user } = open(PAGE, ADMIN);
    expect(await screen.findByRole('heading', { level: 1, name: 'مكونات الراتب' })).toBeInTheDocument();
    expect(tabs()).toEqual([['البدلات', 'page'], ['السلف', null], ['الأجور المتغيرة', null], ['الخصومات', null], ['مصاريف أخرى', null]]);
    await screen.findByText('Housing allowance');
    expect(row('BASIC').getByText('نشطة')).toBeInTheDocument();
    expect(row('HOUSING').getByText('Housing allowance')).toBeInTheDocument();
    // Housing alone can be switched off.
    expect(screen.getAllByRole('switch')).toEqual([row('HOUSING').getByRole('switch')]);
    await user.click(screen.getByRole('button', { name: 'معلومات عن «باقي البدلات»' }));
    expect(await screen.findByRole('link', { name: 'افتح الموظفين' })).toHaveAttribute('href', '/people/employees');
  });

  it('show only what the reader may read', async () => {
    const reader = open(PAGE, ['payroll.run.read']);
    await screen.findByRole('heading', { level: 1, name: 'مكونات الراتب' });
    expect(tabs().map(([tab]) => tab)).toEqual(['البدلات', 'الأجور المتغيرة', 'الخصومات', 'مصاريف أخرى']);
    reader.unmount();
    open(`${PAGE}?tab=deductions`, ['loans.loan.manage']);
    expect(await screen.findByRole('heading', { name: 'السياسة العامة للسلف' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'خصومات متغيرة' })).toBeNull();
  });

  it('the insurance rates have a page of their own; their old address leads to it', async () => {
    const list = open(`${PAGE}?tab=deductions`, ADMIN);
    await screen.findByRole('heading', { name: 'خصومات متغيرة' });
    expect(screen.queryByRole('heading', { name: 'نسب التأمينات' })).toBeNull();
    list.unmount();
    open(`${PAGE}?tab=insurance`, ADMIN);
    await waitFor(() => expect(window.location.pathname).toBe('/admin/settings/social-insurance'));
    // Remembered as itself among the pages opened lately (q1036-3).
    await waitFor(() => expect(JSON.parse(window.localStorage.getItem('datropix.settings.recent') ?? '[]')).toContain('SOCIAL_INSURANCE'));
  });

  it('name the browser tab: the tab, then the page', async () => {
    const { user } = open(PAGE, ADMIN);
    await screen.findByRole('heading', { level: 1, name: 'مكونات الراتب' });
    expect(document.title).toBe('البدلات - مكونات الراتب');
    await user.click(screen.getByRole('link', { name: 'السلف' }));
    await waitFor(() => expect(document.title).toBe('السلف - مكونات الراتب'));
  });
});

describe('the loan policy', () => {
  const months = () => screen.findByRole('textbox', { name: 'أكثر عدد من أشهر السداد' });
  const wages = () => screen.findByRole('combobox', { name: 'أقصى عدد رواتب شهرية للسلفة' });

  const fill = async (user: ReturnType<typeof open>['user'], field: string, value: string, done: 'tab' | 'enter' | 'stay' = 'tab') => {
    const box = await screen.findByRole('textbox', { name: field });
    await user.clear(box);
    await user.type(box, done === 'enter' ? `${value}{Enter}` : value);
    if (done === 'tab') await user.tab();
    return box;
  };

  it('saves each rule at once: a choice when it is chosen, a number when its field is left or with Enter', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN);
    const box = await fill(user, 'أكثر عدد من أشهر السداد', '٢٤', 'stay');
    expect(api.sent).toEqual([]);
    await user.tab();
    expect(await screen.findByText(/حُفظت سياسة السلف/)).toBeInTheDocument();
    expect(box).toHaveValue('24');
    await user.selectOptions(await wages(), '2');
    const several = screen.getByRole('checkbox', { name: 'إتاحة أكثر من سلفة نشطة للموظف في الوقت نفسه (لا يؤثر على حد السلفة)' });
    expect(several).toBeChecked();
    await user.click(several);
    expect(several).toHaveFocus();
    await waitFor(() => expect(api.sent).toHaveLength(3));
    await fill(user, 'أشهر الخدمة قبل أول سلفة', '6', 'enter');
    await user.tab();
    await waitFor(() => expect(api.sent).toHaveLength(4));
    expect(api.sent).toEqual([
      [{ key: 'loans.max_installments', value: 24 }],
      [{ key: 'loans.max_wage_multiple', value: 2 }],
      [{ key: 'loans.one_active', value: true }],
      [{ key: 'loans.min_service_months', value: 6 }],
    ]);
    expect(screen.queryByRole('button', { name: 'حفظ التغييرات' })).toBeNull();
  });

  it('sends nothing for a field that is left as it was, and Escape brings the saved number back', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN);
    const before = ((await months()) as HTMLInputElement).value;
    const box = await fill(user, 'أكثر عدد من أشهر السداد', '9', 'stay');
    await user.keyboard('{Escape}');
    expect(box).toHaveValue(before);
    await user.tab();
    await fill(user, 'أكثر عدد من أشهر السداد', before);
    expect(api.sent).toEqual([]);
    expect(window.dispatchEvent(new Event('beforeunload', { cancelable: true }))).toBe(true);
  });

  it('a choice that is changed twice ends with the last one', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN);
    const box = await wages();
    await user.selectOptions(box, '2');
    await user.selectOptions(box, '5');
    await waitFor(() => expect(api.value('loans.max_wage_multiple')).toBe(5));
    await screen.findByText(/حُفظت سياسة السلف/);
    expect(box).toHaveValue('5');
  });

  // The server reads three rules again for loans that exist: loans/src/lifecycle.rs (postponement, new schedule), consent.rs (share).
  it.each([
    ['أكثر عدد من أشهر السداد', '24', /كل جدول سداد جديد/, /كل جدول سداد جديد يوضع لسلفة قائمة/],
    ['ما يُخصم من الأجر للسلف بلا موافقة الموظف (٪)', '5', /عند الموافقة الأخيرة، والصرف، ووضع جدول جديد، والتأجيل الذي يزيد/, /عند الموافقة الأخيرة، والصرف، ووضع جدول جديد، والتأجيل الذي يزيد/],
    ['مرات تأجيل القسط في السنة', '0', /يسري من لحظة الحفظ على كل السلف، والقائمة منها/, /يسري من الآن على كل السلف، والقائمة منها/],
  ])('a rule that reaches running loans says so at the rule and after saving: %s', async (field, value, atField, after) => {
    const { user } = open(`${PAGE}?tab=loans`, ADMIN);
    const box = await fill(user, field, value);
    expect(box).toHaveAccessibleDescription(atField);
    const saved = await screen.findByText(/حُفظت سياسة السلف/);
    expect(saved).toHaveTextContent(after);
    expect(saved).not.toHaveTextContent('الطلبات الجديدة فقط');
  });

  it('says "new requests only" where that is true', async () => {
    const { user } = open(`${PAGE}?tab=loans`, ADMIN);
    await fill(user, 'أشهر الخدمة قبل أول سلفة', '6');
    expect(await screen.findByText('حُفظت سياسة السلف. تُطبّق على الطلبات الجديدة فقط.')).toBeInTheDocument();
  });

  it('asks before a number that could not be saved is lost: another tab, and a reload (q985-3)', async () => {
    const { user } = open(`${PAGE}?tab=loans`, ADMIN);
    const reload = () => window.dispatchEvent(new Event('beforeunload', { cancelable: true }));
    await months();
    expect(reload()).toBe(true);
    const box = await fill(user, 'أشهر الخدمة قبل أول سلفة', '999');
    expect(reload()).toBe(false);
    await user.click(screen.getByRole('link', { name: 'الخصومات' }));
    const question = () => screen.findByRole('dialog', { name: 'عندك تغييرات لم تُحفظ' });
    await user.click(within(await question()).getAllByRole('button', { name: 'ابقَ في الصفحة' })[0]!);
    expect(box).toHaveValue('999');
    expect(window.location.search).toBe('?tab=loans');
    await user.click(screen.getByRole('link', { name: 'الخصومات' }));
    await user.click(within(await question()).getByRole('button', { name: 'اخرج بلا حفظ' }));
    expect(await screen.findByRole('heading', { name: 'خصومات متغيرة' })).toBeInTheDocument();
    expect(reload()).toBe(true);
  });

  it('leaving by a link right after typing saves the number and asks nothing', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN);
    await fill(user, 'أشهر الخدمة قبل أول سلفة', '6', 'stay');
    await user.click(screen.getByRole('link', { name: 'الخصومات' }));
    expect(await screen.findByRole('heading', { name: 'خصومات متغيرة' })).toBeInTheDocument();
    await waitFor(() => expect(api.value('loans.min_service_months')).toBe(6));
  });

  it('refuses a number out of its limits at its field', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN);
    const box = await fill(user, 'أكثر عدد من أشهر السداد', '121');
    expect(await screen.findByText('اكتب رقمًا من 1 إلى 120.')).toBeInTheDocument();
    expect(box).toBeInvalid();
    expect(api.sent).toEqual([]);
  });

  it('the smallest and the largest amount wait for each other and are saved together', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN, server(loanSettings({ 'loans.min_amount': 100_000, 'loans.max_amount': 500_000 })));
    await screen.findByRole('textbox', { name: 'أقل مبلغ للسلفة' });
    await fill(user, 'أقل مبلغ للسلفة', '6000');
    expect(await screen.findByText('أقل مبلغ لا يزيد على أعلى مبلغ.')).toBeInTheDocument();
    expect(api.sent).toEqual([]);
    await fill(user, 'أعلى مبلغ للسلفة', '9000');
    await waitFor(() => expect(api.sent).toHaveLength(1));
    expect(api.sent[0]).toEqual([
      { key: 'loans.min_amount', value: 600_000 },
      { key: 'loans.max_amount', value: 900_000 },
    ]);
  });

  it('the smallest amount is never over the largest', () => {
    const settings = loanSettings({ 'loans.max_amount': 500_000 });
    expect(checkPolicy(settings, { 'loans.min_amount': '6000' }).errors).toEqual({ 'loans.min_amount': 'order' });
    expect(checkPolicy(settings, { 'loans.min_amount': '1,000.50' })).toEqual({ changes: [{ key: 'loans.min_amount', value: 100_050 }], errors: {} });
    expect(checkPolicy(settings, { 'loans.min_amount': '0.5' }).errors).toEqual({ 'loans.min_amount': 'range' });
  });

  it('stops when someone else changed the same value, and shows it', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN);
    await months();
    api.set(loanSettings({ 'loans.max_installments': 36 }));
    await fill(user, 'أكثر عدد من أشهر السداد', '24');
    expect(await screen.findByText(/لم يُحفظ شيء\. غيّر شخص آخر هذه القيم قبلك: أكثر عدد من أشهر السداد/)).toBeInTheDocument();
    expect(api.sent).toEqual([]);
    expect(await months()).toHaveValue('36');
  });

  it.each([
    ['lostSaved', /حُفظت سياسة السلف/],
    ['lost', /القيمة القديمة هي المحفوظة/],
  ] as const)('finds out what became of a save without an answer: %s', async (answer, text) => {
    const { user } = open(`${PAGE}?tab=loans`, ADMIN, server(loanSettings(), [answer]));
    const box = await fill(user, 'أكثر عدد من أشهر السداد', '24');
    expect(await screen.findByText(text)).toBeInTheDocument();
    expect(box).toHaveValue('24');
  });

  it('puts the answer of the server at its field; a choice goes back to what is saved', async () => {
    const { api, user } = open(`${PAGE}?tab=loans`, ADMIN, server(loanSettings({ 'loans.max_wage_multiple': 3 }), ['refused', 'refused']));
    const box = await fill(user, 'أكثر عدد من أشهر السداد', '24');
    expect(await screen.findByText('القيمة خارج النطاق المسموح.')).toBeInTheDocument();
    expect(box).toBeInvalid();
    expect(box).toHaveValue('24');
    await user.selectOptions(await wages(), '5');
    await waitFor(() => expect(api.sent).toHaveLength(2));
    await waitFor(async () => expect(await wages()).toHaveValue('3'));
    expect(await wages()).toBeInvalid();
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
});

describe('what attendance takes', () => {
  const table = async () => {
    await screen.findByRole('heading', { name: 'خصومات متغيرة' });
    await waitFor(() => expect(document.querySelector('[data-item="LATE"]')).not.toBeNull());
  };

  it('shows the true state of each kind and a switch only where one works', async () => {
    const { user } = open(`${PAGE}?tab=deductions`, ADMIN);
    await table();
    const states = ['UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'MISSING_PUNCH', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'ABSENCE', 'DISCIPLINARY_DEDUCTION'].map((key) => [
      key,
      row(key).queryByText('نشطة') ? 'on' : row(key).queryByText('غير نشط') ? 'off' : 'unknown',
      row(key).queryByRole('switch') === null ? 'none' : (row(key).getByRole('switch') as HTMLButtonElement).disabled ? 'locked' : 'free',
    ]);
    expect(states).toEqual([
      ['UNPAID_LEAVE', 'on', 'locked'],
      ['SICK_LEAVE_REDUCED', 'on', 'locked'],
      ['MISSING_PUNCH', 'off', 'free'],
      ['LATE', 'off', 'free'],
      ['EARLY_LEAVE', 'off', 'free'],
      ['SHORT_HOURS', 'on', 'free'],
      ['ABSENCE', 'on', 'none'],
      ['DISCIPLINARY_DEDUCTION', 'on', 'locked'],
    ]);
    expect(row('LATE').getByRole('link')).toHaveAttribute('href', '/admin/settings/attendance?focus=payroll.late_deduction');
    expect(row('UNPAID_LEAVE').getByRole('switch', { name: 'استخدام «إجازة غير مدفوعة»، لا يُوقف' })).toBeChecked();
    // Each is worked out by a formula, and what the formula does stands under that.
    expect(row('UNPAID_LEAVE').getAllByText('معادلة مخصصة').length).toBeGreaterThan(0);
    await user.click(row('UNPAID_LEAVE').getByRole('button', { name: 'معلومات عن «إجازة غير مدفوعة»' }));
    expect(await screen.findByText('نص المعادلة')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    // Only where it can be changed (q1011-2).
    expect(row('MISSING_PUNCH').getAllByText('معادلة مخصصة').length).toBeGreaterThan(0);
    expect(row('DISCIPLINARY_DEDUCTION').queryByText('معادلة مخصصة')).toBeNull();
    expect(screen.getByText('خصومات تلقائية وفقًا للحضور')).toBeInTheDocument();
    expect(screen.getByText('خصومات فردية أو مخصصة مدخلة يدويًا')).toBeInTheDocument();
  });

  it('turns the missing punch on with the wage of the day, at once', async () => {
    const { api, user } = open(`${PAGE}?tab=deductions`, ADMIN);
    await table();
    expect(row('MISSING_PUNCH').getAllByText(/وقُرر في كشف الحضور أن الموظف لم يعمل فيه/).length).toBeGreaterThan(0);
    await user.click(row('MISSING_PUNCH').getByRole('switch'));
    await waitFor(() => expect(row('MISSING_PUNCH').getByText('نشطة')).toBeInTheDocument());
    expect(api.sent).toEqual([[{ key: 'payroll.missing_punch_deduction', value: 'DAY_RATE' }]]);
  });

  it('says why a kind that is turned on takes nothing', async () => {
    const { user } = open(`${PAGE}?tab=deductions`, ADMIN, server(attendance({ 'payroll.attendance_source': 'LIVE', 'payroll.late_deduction': 'MINUTE_RATE' })));
    await table();
    expect(row('LATE').getByText('نشطة')).toBeInTheDocument();
    expect(row('SHORT_HOURS').getByRole('switch')).toBeChecked();
    expect(row('SHORT_HOURS').getByText('غير نشط')).toBeInTheDocument();
    await user.click(row('SHORT_HOURS').getByRole('button', { name: /^تنبيه عن/ }));
    expect(await screen.findByText(/من الكشف المؤكد/)).toBeInTheDocument();
  });

  it('turns lateness on at once and says to check its legal basis; the focus stays on the switch', async () => {
    const { api, user } = open(`${PAGE}?tab=deductions`, ADMIN);
    await table();
    await user.click(row('LATE').getByRole('switch'));
    expect(await screen.findByText(/فُعّل «تأخير»\. هذا خصم من الأجر، فتحقق من سنده النظامي/)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(row('LATE').getByText('نشطة')).toBeInTheDocument();
    expect(row('LATE').getByRole('switch')).toHaveFocus();
    expect(api.sent).toEqual([[{ key: 'payroll.late_deduction', value: 'MINUTE_RATE' }]]);
  });

  // Server: a confirmed sheet keeps its rule (attendance/src/sheet/mod.rs scope_of); live, lateness alone is deducted, and the
  // lock sends an approved run back (payroll/src/runs.rs). Each kind by each source, turned off.
  const SHEET = /الشهر الذي أُكد كشفه يبقى على ما أُكد به/;
  const LIVE = /المرسل أو المعتمد إذا تغيّر فيه راتب موظف لا يُقفل، بل يعود محسوبًا.*المقفل وحده لا يتغيّر/;
  const NOT_NOW = /لا يُخصم الآن/;
  const ALL = [SHEET, LIVE, NOT_NOW];
  it.each([
    ['LATE', 'CONFIRMED_SHEET', [SHEET]],
    ['LATE', 'LIVE', [LIVE]],
    ['LATE', 'NONE', []],
    ['LATE', undefined, [SHEET, LIVE]],
    ['EARLY_LEAVE', 'CONFIRMED_SHEET', [SHEET]],
    ['EARLY_LEAVE', 'LIVE', []],
    ['EARLY_LEAVE', 'NONE', []],
    ['EARLY_LEAVE', undefined, [SHEET]],
    ['SHORT_HOURS', 'CONFIRMED_SHEET', [SHEET]],
    ['SHORT_HOURS', 'LIVE', []],
    ['SHORT_HOURS', 'NONE', []],
    ['SHORT_HOURS', undefined, [SHEET]],
  ] as const)('the question before %s says from when it holds, with attendance from %s', async (kind, source, said) => {
    const key = { LATE: 'payroll.late_deduction', EARLY_LEAVE: 'payroll.early_leave_deduction', SHORT_HOURS: 'payroll.short_hours_deduction' }[kind];
    const settings = attendance({ 'payroll.attendance_source': source, [key]: 'MINUTE_RATE' }).filter((one) => one.value !== undefined);
    const { api, user } = open(`${PAGE}?tab=deductions`, ADMIN, server(settings));
    await table();
    await user.click(row(kind).getByRole('switch'));
    if (said.length === 0) {
      // It takes nothing from anybody: nothing is asked.
      await waitFor(() => expect(api.sent).toEqual([[{ key, value: 'NONE' }]]));
      expect(screen.queryByRole('dialog')).toBeNull();
      return;
    }
    const text = (await screen.findByRole('dialog')).textContent ?? '';
    expect(api.sent).toEqual([]);
    for (const one of ALL) expect([String(one), one.test(text)]).toEqual([String(one), (said as readonly RegExp[]).includes(one)]);
    expect(/لا يظهر لك هذا الإعداد/.test(text)).toBe(source === undefined);
    // With the confirmed sheet only the months that are not confirmed stop; live, every run that is not locked.
    expect(/كل شهر لم يُؤكد كشفه بعد/.test(text)).toBe(source === 'CONFIRMED_SHEET');
    expect(/كل مسير لم يُقفل/.test(text)).toBe(source === 'LIVE' && kind === 'LATE');
  });

  it('a switch that lost its answer says so and can be tried again', async () => {
    const { user } = open(`${PAGE}?tab=deductions`, ADMIN, server(attendance(), ['lost']));
    await table();
    await user.click(row('LATE').getByRole('switch'));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByRole('alert')).toHaveTextContent('القيمة القديمة هي المحفوظة');
    await user.click(dialog.getByRole('button', { name: 'تفعيل' }));
    await waitFor(() => expect(row('LATE').getByText('نشطة')).toBeInTheDocument());
  });

  it('does not guess for who may not read the settings', async () => {
    const { api } = open(`${PAGE}?tab=deductions`, ['payroll.run.read'], server([], [], false));
    await table();
    // The list says both whether it is on and whether it reaches a run (`has_effect`): no setting is needed for that.
    expect(row('LATE').getByText('غير نشط')).toBeInTheDocument();
    expect(row('ABSENCE').getByText('نشطة')).toBeInTheDocument();
    expect(screen.queryByRole('switch')).toBeNull();
    expect(await screen.findByText('اسم D1')).toBeInTheDocument();
    expect(api.requests.some(({ path }) => path === '/v1/tenancy/settings')).toBe(false);
  });
});

describe('the variable additions', () => {
  it('overtime: the share comes from the policy, and hours come by themselves from the sheet only', async () => {
    const { user, unmount } = open(`${PAGE}?tab=additions`, ADMIN);
    await screen.findByText('اسم C1');
    // The page of the policies is not for everybody who reads this one.
    expect(row('OVERTIME').queryByRole('link')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'معلومات عن «قائمة على الحضور والانصراف»' }));
    expect(screen.getByText('سياسة العمل الإضافي يغيّرها من يدير الحضور والانصراف في شركتك.')).toBeInTheDocument();
    expect(row('OVERTIME').queryByText('معادلة مخصصة')).toBeNull();
    expect(screen.getByRole('link', { name: 'كيف تُحسب الساعة' })).toHaveAttribute('href', '/admin/settings/payroll?focus=payroll.overtime_day_hours');
    unmount();
    open(`${PAGE}?tab=additions`, [...ADMIN, 'time.attendance.read']);
    await screen.findByText('اسم C1');
    expect(row('OVERTIME').getByRole('link', { name: 'سياسة العمل الإضافي' })).toHaveAttribute('href', '/admin/time/policies');
    expect(row('OVERTIME').getByRole('switch')).toBeDisabled();
    expect(screen.getByText('مرتبطة بحضور الموظف أو عدد ساعات العمل')).toBeInTheDocument();
    expect(screen.getByText('بناءً على الأداء أو المبيعات أو المناسبات الخاصة')).toBeInTheDocument();
    expect(row('OVERTIME').getAllByText(/من سياسة العمل الإضافي للموظف، و50٪ على الأقل/).length).toBeGreaterThan(0);
    expect(row('OVERTIME').getAllByText(/تعويض عن العمل بعد ساعات الدوام/).length).toBeGreaterThan(0);
  });

  it('are in English too', async () => {
    open(`${PAGE}?tab=additions`, ADMIN, undefined, 'en');
    expect(await screen.findByRole('heading', { name: 'Variable additions' })).toBeInTheDocument();
    expect(await screen.findByText('اسم C1')).toBeInTheDocument();
    expect(row('BONUS').getByText('Active')).toBeInTheDocument();
    expect(row('C2').getByText('Inactive')).toBeInTheDocument();
  });
});
