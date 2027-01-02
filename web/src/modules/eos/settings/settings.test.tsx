import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createCustodyDb } from '@/mocks/custodyHandlers';
import { createEosDb, createEosHandlers } from '@/mocks/eosHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { type SettlementSettingsDb, addFormulaVersion, createSettlementSettingsDb, createSettlementSettingsHandlers, partsOf } from '@/mocks/settlementSettingsMock';
import { renderScreen } from '@/test/fakeApi';
import { EosSettlementPage } from '../EosSettlementPage';
import { eosApi } from '../eosApi';
import type { Settlement } from '../eosTypes';
import { FinalSettlementTab } from './FinalSettlementTab';
import { LeaveSettlementTab } from './LeaveSettlementTab';
import { EosSettingsPage } from '@/modules/payroll/paySettings/PaySections';
import { sectionDef } from '@/modules/settings/settingsSections';

// The settlement settings (T-0290 W2, W3): switches saved at once, formulas by version, what leave pay is counted on.

vi.setConfig({ testTimeout: 20_000 });

const A = '11111111-1111-4111-8111-111111111111';
const B = '22222222-2222-4222-8222-222222222222';
const group = (id: string, name_ar: string, name_en: string) => ({ id, legal_entity_id: A, name_ar, name_en, is_default: id === A, active: true });
const GROUPS = [group(A, 'المجموعة الأولى', 'First group'), group(B, 'المجموعة الثانية', 'Second group')];
const MANAGER = grantedPermissions([PERMISSION.eosRead, PERMISSION.eosRuleManage, PERMISSION.payrollRunRead]);
const ITEMS = http.get('*/v1/payroll/pay-items', () => HttpResponse.json({ items: [['BASIC', 'الراتب الأساسي', 'Basic salary', null], ['HOUSING', 'بدل السكن', 'Housing allowance', null], ['TRANSPORT', 'بدل النقل', 'Transport allowance', null], ['FOOD', 'بدل طعام', 'Food allowance', '2026-01-01T00:00:00Z']].map(([code, name_ar, name_en, stopped_at]) => ({ code, name_ar, name_en, stopped_at })) }));
/** Stored, and the answer is lost on the way. */
const lostOnce = (method: 'put' | 'post', path: string, db: SettlementSettingsDb): RequestHandler => {
  const inner = createMockApiClient(createSettlementSettingsHandlers(db));
  return http[method](path, async ({ request, params }) => {
    const body = (await request.json()) as never;
    if (method === 'post') await eosApi.saveFormula(inner, String(params.id), body);
    else await eosApi.saveSettings(inner, body);
    return HttpResponse.error();
  }, { once: true });
};

function open(tab: 'eos' | 'leave', given: Partial<SettlementSettingsDb> = {}, { extra = () => [], locale = 'ar' }: { extra?: (db: SettlementSettingsDb) => RequestHandler[]; locale?: 'ar' | 'en' } = {}) {
  const db = createSettlementSettingsDb({ groups: () => GROUPS, ...given });
  const client = createMockApiClient([...extra(db), ITEMS, ...createSettlementSettingsHandlers(db)]);
  return { db, ...renderScreen(tab === 'eos' ? <FinalSettlementTab /> : <LeaveSettlementTab />, { client, permissions: MANAGER, locale }) };
}
const card = async (name: string) => within(await screen.findByRole('region', { name }));
const AWARD = 'أساس احتساب مكافأة نهاية الخدمة';
const LEAVE = 'أساس احتساب رصيد الإجازات';
const SHEET = 'يتطلب الموافقة على كشف الحضور لإتمام المخالصة النهائية';

beforeEach(() => window.history.replaceState(null, '', '/admin/settings/eos?tab=eos'));

describe('the switches', () => {
  it('are saved at once, and a lost answer is looked up', async () => {
    const { db, user } = open('eos', {}, { extra: (now) => [lostOnce('put', '*/v1/eos/settlement-settings', now)] });
    await user.click(await screen.findByRole('switch', { name: SHEET }));
    expect(await screen.findByText('حُفظ التغيير.')).toBeInTheDocument();
    expect(screen.getByRole('switch', { name: SHEET })).toBeChecked();
    expect(db.settings).toMatchObject({ final_needs_sheet: true, version: 1 });
  });

  it('say that somebody else was first, and show what stands', async () => {
    const { db, user } = open('eos');
    const control = await screen.findByRole('switch', { name: SHEET });
    db.settings = { ...db.settings, advance_min_days: 5, version: 1 };
    await user.click(control);
    expect(await screen.findByText(/حُفظ تغيير آخر في هذه الأثناء/)).toBeInTheDocument();
    expect(control).not.toBeChecked();
    expect(db.settings.final_needs_sheet).toBe(false);
  });

  it('without effect are shown as coming, never as active', async () => {
    open('leave', { settings: { final_needs_sheet: false, leave_needs_sheet: true, advance_min_days: 10, version: 1 } });
    const control = await screen.findByRole('switch', { name: 'يتطلب الموافقة على كشف الحضور لإتمام مخالصة الإجازة' });
    expect(control).toBeDisabled();
    expect(control).not.toBeChecked();
    expect(screen.getAllByText('قريبًا')).toHaveLength(3);
    expect(screen.getByRole('radio', { name: 'الراتب الأساسي + بدلات مختارة' })).toBeDisabled();
  });

  it('of the fewest days saves nothing before the days are chosen, and null when it is turned off', async () => {
    const { db, user } = open('leave', { notInEffect: [] });
    const name = 'ضع حدًا أدنى من أيام الإجازة للسماح بطلب الراتب مقدمًا';
    await user.click(await screen.findByRole('switch', { name }));
    expect(db.settings.version).toBe(0);
    await user.selectOptions(screen.getByLabelText('أقل عدد أيام'), '14');
    await waitFor(() => expect(db.settings.advance_min_days).toBe(14));
    await waitFor(() => expect(screen.getByRole('switch', { name })).toBeEnabled());
    await user.click(screen.getByRole('switch', { name }));
    await waitFor(() => expect(db.settings).toMatchObject({ advance_min_days: null, version: 2 }));
  });
});

describe('the pay group of the address', () => {
  const at = (address: string, page: React.ReactElement, { groups = GROUPS, extra = [] }: { groups?: typeof GROUPS; extra?: RequestHandler[] } = {}) => {
    window.history.replaceState(null, '', address);
    const db = createSettlementSettingsDb({ groups: () => groups });
    return { db, ...renderScreen(page, { client: createMockApiClient([...extra, ITEMS, ...createSettlementSettingsHandlers(db)]), permissions: grantedPermissions([PERMISSION.eosRead, PERMISSION.eosRuleManage, PERMISSION.payrollRunRead, PERMISSION.companyRead]) }) };
  };
  const picker = () => screen.findByLabelText('مجموعة الرواتب');

  it('stays when the other tab is opened, there and back (q1152-1)', async () => {
    const { user } = at(`/admin/settings/eos?tab=leave&group=${B}`, <EosSettingsPage def={sectionDef('EOS')!} />);
    expect(await picker()).toHaveValue(B);
    await user.click(screen.getByRole('link', { name: 'تسوية نهاية الخدمة' }));
    await screen.findByRole('region', { name: AWARD });
    expect(await picker()).toHaveValue(B);
    await user.click(screen.getByRole('link', { name: 'مخالصة الإجازة' }));
    await screen.findByRole('radio', { name: 'الراتب الأساسي + بدلات مختارة' });
    expect(await picker()).toHaveValue(B);
  });

  it.each(['eos', 'leave'] as const)('%s: one that is not there is said, and no other is shown in its place (q1152-2)', async (tab) => {
    const { user } = at(`/admin/settings/eos?tab=${tab}&group=33333333-3333-4333-8333-333333333333`, tab === 'eos' ? <FinalSettlementTab /> : <LeaveSettlementTab />);
    expect(await picker()).toHaveValue('');
    expect(screen.getByText('مجموعة الرواتب التي في الرابط غير موجودة. اختر مجموعة لترى إعداداتها.')).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: AWARD })).toBeNull();
    expect(screen.queryByRole('radio')).toBeNull();
    await user.selectOptions(await picker(), B);
    await waitFor(() => expect(screen.queryByText(/مجموعة الرواتب التي في الرابط غير موجودة/)).toBeNull());
    expect(await picker()).toHaveValue(B);
  });

  it('with several legal entities each group names its own (q1152-3)', async () => {
    const same = [GROUPS[0]!, { ...GROUPS[1]!, name_ar: GROUPS[0]!.name_ar, legal_entity_id: B }];
    const entities = http.get('*/v1/tenancy/legal-entities', () => HttpResponse.json({ items: [[A, 'شركة ألف'], [B, 'شركة باء']].map(([id, name_ar]) => ({ id, name_ar, name_en: '' })), page: { has_more: false, next_cursor: null } }));
    at('/admin/settings/eos?tab=eos', <FinalSettlementTab />, { groups: same, extra: [entities] });
    const select = await picker();
    await waitFor(() => expect(within(select).getAllByRole('option').map((one) => one.textContent)).toEqual(['المجموعة الأولى — شركة ألف', 'المجموعة الأولى — شركة باء']));
  });
});

describe('a formula', () => {
  it('starts from the rules, is shown with an example, and is saved as a version', async () => {
    const { db, user } = open('eos');
    const leave = await card(LEAVE);
    expect(await leave.findByText(/مثال: أجر شهري 10,000.00/)).toHaveTextContent('5,000.00');
    expect(leave.getByRole('button', { name: 'حفظ' })).toBeDisabled();
    await user.click(leave.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}+0{Enter}');
    await waitFor(() => expect(leave.getByRole('button', { name: 'حفظ' })).toBeEnabled(), { timeout: 4000 });
    await user.click(leave.getByRole('button', { name: 'حفظ' }));
    expect(await leave.findByText(/حُفظت المعادلة/)).toBeInTheDocument();
    expect(leave.getByText('نسخة واحدة')).toBeInTheDocument();
    expect(db.versions.get(A)).toMatchObject([{ formula: 'LEAVE_BALANCE', stated: { parts: partsOf('( LEAVE_WAGE + 0 ) / 30 * LEAVE_DAYS') } }]);
    expect(leave.getByRole('button', { name: 'حفظ' })).toBeDisabled();
  });

  it('opens on a formula of its own with what the rules give, says what is in force today, and changes nothing', async () => {
    const sent: string[] = [];
    const spy = ['put', 'post'] as const;
    const { db, user } = open('eos', {}, { extra: () => spy.map((method) => http[method]('*/v1/eos/settlement-formulas/groups/:id', ({ request }) => void sent.push(request.url))) });
    addFormulaVersion(db, B, { formula: 'AWARD', effective_from: '2026-01-01', parts: partsOf('AWARD_WAGE * SERVICE_YEARS') });
    const award = await card(AWARD);
    expect(award.getByLabelText(/يُحسب بناء على/)).toHaveValue('FORMULA');
    expect(award.getByText('المعمول به اليوم:').parentElement).toHaveTextContent('قواعد الشركة');
    expect(award.getByText('المعمول به اليوم:').parentElement).toHaveTextContent('لا يُحفظ شيء حتى تغيّرها');
    expect(document.querySelector('[data-part="0"]')).toHaveTextContent('الأجر الشهري للمكافأة');
    expect(award.getByRole('button', { name: 'حفظ' })).toBeDisabled();
    // The rules, or back from them: still nothing to save, and no question on the way to another group.
    await user.selectOptions(award.getByLabelText(/يُحسب بناء على/), 'RULES');
    expect(award.getByRole('button', { name: 'حفظ' })).toBeDisabled();
    await user.selectOptions(award.getByLabelText(/يُحسب بناء على/), 'FORMULA');
    expect(award.getByRole('button', { name: 'حفظ' })).toBeDisabled();
    await user.selectOptions(screen.getByLabelText('مجموعة الرواتب'), B);
    await waitFor(async () => expect((await card(AWARD)).getByText('المعمول به اليوم:').parentElement).toHaveTextContent(/معادلة محفوظة، تسري من/));
    expect(sent).toEqual([]);
  });

  it('shows the wage in the box and the rest in the sentence; what is saved is the whole formula, and brackets of its own stay as they are', async () => {
    const own = partsOf('( LEAVE_WAGE ) / 30 * LEAVE_DAYS');
    const versions = new Map();
    const start = createSettlementSettingsDb({ groups: () => GROUPS, versions });
    addFormulaVersion(start, A, { formula: 'LEAVE_BALANCE', effective_from: '2026-01-01', parts: own });
    const { user } = open('eos', { versions, seq: 1 });
    const leave = await card(LEAVE);
    const chips = () => [...leave.getByLabelText(/^المعادلة/).parentElement!.querySelectorAll('[data-part]')].map((one) => one.textContent);
    const save = () => leave.getByRole('button', { name: 'حفظ' });
    expect(chips()).toEqual(['الأجر الشهري لرصيد الإجازات']);
    expect(document.getElementById(leave.getByLabelText(/^المعادلة/).id + '-sentence')!.textContent!.replace(/[\u2066-\u2069]/g, '')).toBe('الأجر الشهري لرصيد الإجازات ÷ 30 × أيام الإجازة المتبقية');
    expect(save()).toBeDisabled();
    // Written and taken away again: the stored one, byte for byte, so there is nothing to save.
    await user.click(leave.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}+1{Enter}');
    await waitFor(() => expect(save()).toBeEnabled(), { timeout: 4000 });
    await user.keyboard('{Backspace}{Backspace}');
    expect(save()).toBeDisabled();
    // Opened whole it has every part that is stored.
    await user.click(leave.getByRole('button', { name: 'تعديل المعادلة كاملة' }));
    expect(chips()).toHaveLength(own.length);
    expect(save()).toBeDisabled();
    expect(versions.get(A)).toMatchObject([{ stated: { parts: own } }]);
  });

  it('of a later day: the line says what is in force today, and from when the shown one counts (q1167-1, q1167-2)', async () => {
    const versions = new Map();
    addFormulaVersion(createSettlementSettingsDb({ groups: () => GROUPS, versions }), A, { formula: 'LEAVE_BALANCE', effective_from: '2090-05-01', parts: partsOf('LEAVE_WAGE / 30 * LEAVE_DAYS + 5') });
    const { user } = open('eos', { versions, seq: 1 });
    const leave = await card(LEAVE);
    const line = () => leave.getByText('المعمول به اليوم:').parentElement!;
    expect(line()).toHaveTextContent(/قواعد الشركة تراها هنا مكتوبة كمعادلة.*وتسري نسخة أخرى محفوظة من .*2090/);
    fireEvent.change(leave.getByLabelText(/تسري لمن كان آخر يوم عمل له من/), { target: { value: '2090-06-01' } });
    await waitFor(() => expect(line()).toHaveTextContent(/قواعد الشركة المعروض هنا يسري من .*2090/));
    expect(line()).not.toHaveTextContent('تراها هنا');
    await user.click(leave.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}+1{Enter}');
    expect(line()).toHaveTextContent(/^المعمول به اليوم: قواعد الشركة$/);
  });

  it('of another shape stands in the box whole', async () => {
    const own = partsOf('LEAVE_WAGE / 30 * LEAVE_DAYS + 5');
    const versions = new Map();
    addFormulaVersion(createSettlementSettingsDb({ groups: () => GROUPS, versions }), A, { formula: 'LEAVE_BALANCE', effective_from: '2026-01-01', parts: own });
    open('eos', { versions, seq: 1 });
    const leave = await card(LEAVE);
    expect(leave.getByLabelText(/^المعادلة/).parentElement!.querySelectorAll('[data-part]')).toHaveLength(own.length);
    expect(leave.queryByRole('button', { name: 'تعديل المعادلة كاملة' })).toBeNull();
  });

  it('brackets that would close those around the wage are refused in the box', async () => {
    const { user } = open('eos');
    const leave = await card(LEAVE);
    await user.click(leave.getByLabelText(/^المعادلة/));
    await user.keyboard('{End})+(1{Enter}');
    await user.click(document.body);
    await waitFor(() => expect(leave.getByLabelText(/^المعادلة/)).toHaveAttribute('aria-invalid', 'true'));
    expect(leave.getByRole('button', { name: 'حفظ' })).toBeDisabled();
  });

  it('the formula of a resignation stands closed, and says when one of its own is in force', async () => {
    const versions = new Map();
    const db = createSettlementSettingsDb({ groups: () => GROUPS, versions });
    addFormulaVersion(db, A, { formula: 'RESIGNATION_AWARD', effective_from: '2026-01-01', parts: partsOf('AWARD_WAGE * SERVICE_YEARS') });
    open('eos', { versions, seq: 1 });
    const mark = await screen.findByText('(فيها معادلة سارية اليوم)');
    expect(mark.closest('details')).not.toHaveAttribute('open');
  });

  it('what somebody else saved meanwhile is taken over by the cards nothing was written in', async () => {
    const { db, user } = open('eos');
    const award = await card(AWARD);
    const leave = await card(LEAVE);
    addFormulaVersion(db, A, { formula: 'LEAVE_BALANCE', effective_from: '2026-01-01', parts: partsOf('LEAVE_WAGE / 30 * LEAVE_DAYS + 5') });
    addFormulaVersion(db, A, { formula: 'AWARD', effective_from: '2026-01-01', parts: partsOf('AWARD_WAGE * SERVICE_YEARS') });
    await user.click(award.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}+0{Enter}');
    await waitFor(() => expect(award.getByRole('button', { name: 'حفظ' })).toBeEnabled(), { timeout: 4000 });
    await user.click(award.getByRole('button', { name: 'حفظ' }));
    expect(await award.findByText(/حُفظت نسخة أخرى من هذه المعادلة/)).toBeInTheDocument();
    expect(leave.getByText('المعمول به اليوم:').parentElement).toHaveTextContent(/معادلة محفوظة/);
    expect(leave.getByRole('button', { name: 'حفظ' })).toBeDisabled();
  });

  it('below the law cannot be saved, and the case is told', async () => {
    const { db, user } = open('eos');
    const leave = await card(LEAVE);
    await user.click(leave.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}/2{Enter}');
    expect(await leave.findByRole('alert', {}, { timeout: 4000 })).toHaveTextContent(/أقل من الحد النظامي \(المادة 111.*بدل/);
    expect(leave.getByRole('button', { name: 'حفظ' })).toBeDisabled();
    expect(db.versions.size).toBe(0);
  });

  const FOOD = { code: 'FOOD', name_ar: 'بدل طعام', name_en: 'Food allowance', held: true };
  const HOUSING = { code: 'HOUSING', name_ar: 'بدل السكن', name_en: 'Housing allowance', held: true };
  const plain = (text: string | null | undefined) => (text ?? '').replace(/[\u2066-\u2069]/g, '');
  const withStored = (text: string, given: Partial<SettlementSettingsDb>, extra: () => RequestHandler[] = () => [], locale: 'ar' | 'en' = 'ar') => {
    const versions = new Map();
    addFormulaVersion(createSettlementSettingsDb({ groups: () => GROUPS, versions, ...given }), A, { formula: 'LEAVE_BALANCE', effective_from: '2026-01-01', parts: partsOf(text) });
    return open('eos', { versions, seq: 1, ...given }, { extra, locale });
  };

  it('offers the allowances in use, asks what each is in the example, and saves it with them (ML-1206)', async () => {
    const { db, user } = open('eos', { allowances: [HOUSING, FOOD], off: ['FOOD'] });
    const leave = await card(LEAVE);
    expect(leave.queryByText('مبالغ البدلات في المثال')).toBeNull();
    await user.click(leave.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}+');
    await user.click(leave.getByRole('button', { name: /متغير/ }));
    expect(screen.queryByText('بدل طعام')).toBeNull();
    await user.click(await screen.findByRole('option', { name: /بدل السكن/ }));
    const amount = await leave.findByLabelText(/بدل السكن \(ر\.س في الشهر\)/, {}, { timeout: 4000 });
    await waitFor(() => expect(plain(leave.getByText(/مثال: أجر شهري/).textContent)).toMatch(/بدل السكن 0\.00 ر\.س.*5,000\.00/), { timeout: 4000 });
    expect(leave.getByText(/بمبلغه الشهري في آخر يوم عمل كما هو في أجر المخالصة/)).toBeInTheDocument();
    await user.type(amount, '2500');
    // (10,000 + 2,500) / 30 × 15
    await waitFor(() => expect(plain(leave.getByText(/مثال: أجر شهري/).textContent)).toMatch(/بدل السكن 2,500\.00 ر\.س.*6,250\.00/), { timeout: 4000 });
    // What cannot be read is said, and the example keeps and names the last amount.
    await user.type(amount, 'x');
    expect(leave.getByText('اكتب مبلغًا بالريال، مثل 1500 أو 1500.50.')).toBeInTheDocument();
    expect(plain(leave.getByText(/مثال: أجر شهري/).textContent)).toContain('بدل السكن 2,500.00 ر.س');
    await user.click(leave.getByRole('button', { name: 'حفظ' }));
    await waitFor(() => expect(db.versions.get(A)).toMatchObject([{ stated: { parts: partsOf('( LEAVE_WAGE + #HOUSING ) / 30 * LEAVE_DAYS') } }]));
  });

  it('that gives too little for somebody without the allowance says so in the case', async () => {
    withStored('( BASIC_SALARY + #HOUSING ) / 30 * LEAVE_DAYS', {});
    const alert = await (await card(LEAVE)).findByRole('alert');
    expect(plain(alert.textContent)).toMatch(/أقل من الحد النظامي.*الأساسي 2,500\.00\)، بدل السكن 0\.00 ر\.س/);
  });

  it('that takes an allowance off says in the case with how much of it', async () => {
    withStored('( LEAVE_WAGE - #HOUSING ) / 30 * LEAVE_DAYS', {}, undefined, 'en');
    const alert = await (await card('How the leave balance is calculated')).findByRole('alert');
    expect(plain(alert.textContent)).toMatch(/Housing allowance SAR 7,500\.00/);
  });

  it('that names an allowance switched off since keeps its name with a mark; only a new version cannot have it', async () => {
    const asked: string[] = [];
    const { user } = withStored('LEAVE_WAGE / 30 * LEAVE_DAYS + #FOOD', { allowances: [HOUSING, FOOD], off: ['FOOD'] }, () => [http.post('*/v1/eos/settlement-formulas/preview', async ({ request }) => void asked.push(await request.clone().text()))]);
    const leave = await card(LEAVE);
    expect(await leave.findByText('بدل طعام (موقوف)')).toBeInTheDocument();
    expect(leave.getByText(/بدل طعام \(موقوف\): تبقى المعادلة المحفوظة كما هي، ويُحسب البدل لمن ما زال له/)).toBeInTheDocument();
    await user.click(leave.getByLabelText(/^المعادلة/));
    await user.click(document.body);
    expect(leave.getByLabelText(/^المعادلة/)).not.toHaveAttribute('aria-invalid');
    expect(asked.filter((text) => text.includes('FOOD'))).toEqual([]);
    await user.click(leave.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}+1{Enter}');
    await user.click(document.body);
    expect(await leave.findByText('هذا البند موقوف. فعّله أو احذفه من المعادلة.')).toBeInTheDocument();
    expect(leave.queryByText(/تبقى المعادلة المحفوظة كما هي/)).toBeNull();
    expect(leave.getByRole('button', { name: 'حفظ' })).toBeDisabled();
  });

  it('with a switched-off allowance whose name cannot be read says that it is one, and never the code', async () => {
    withStored('LEAVE_WAGE / 30 * LEAVE_DAYS + #FOOD', { allowances: [HOUSING, FOOD], off: ['FOOD'] }, () => [http.get('*/v1/payroll/pay-items', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: 'r', details: [] } }, { status: 403 }))]);
    const leave = await card(LEAVE);
    expect(await leave.findByText('بدل موقوف')).toBeInTheDocument();
    expect(leave.queryByText(/FOOD/)).toBeNull();
  });

  it('below the rules of the company only warns', async () => {
    const { db, user } = open('eos', { rules: { leaveDays: 26, firstRate: '0.5' } });
    addFormulaVersion(db, B, { formula: 'LEAVE_BALANCE', effective_from: '2026-01-01', parts: partsOf('LEAVE_WAGE / 30 * LEAVE_DAYS') });
    await user.selectOptions(await screen.findByLabelText('مجموعة الرواتب'), B);
    const leave = await card(LEAVE);
    expect(await leave.findByText(/أقل من قواعد الشركة\. يمكن حفظها/)).toBeInTheDocument();
    expect(leave.queryByRole('alert')).toBeNull();
  });

  it('whose answer is lost is one version, and is said to be saved', async () => {
    const { db, user } = open('eos', {}, { extra: (now) => [lostOnce('post', '*/v1/eos/settlement-formulas/groups/:id', now)] });
    const award = await card(AWARD);
    await user.click(award.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}+0{Enter}');
    await waitFor(() => expect(award.getByRole('button', { name: 'حفظ' })).toBeEnabled(), { timeout: 4000 });
    await user.click(award.getByRole('button', { name: 'حفظ' }));
    expect(await award.findByText(/حُفظت المعادلة/)).toBeInTheDocument();
    expect(db.versions.get(A)).toHaveLength(1);
  });

  it('somebody else saved meanwhile: what was typed stays, and nothing is stored over theirs', async () => {
    const { db, user } = open('eos');
    const award = await card(AWARD);
    await user.click(award.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}*2{Enter}');
    await waitFor(() => expect(award.getByRole('button', { name: 'حفظ' })).toBeEnabled(), { timeout: 4000 });
    addFormulaVersion(db, A, { formula: 'AWARD', effective_from: '2026-01-01', parts: partsOf('AWARD_WAGE * SERVICE_YEARS') });
    await user.click(award.getByRole('button', { name: 'حفظ' }));
    expect(await award.findByText(/حُفظت نسخة أخرى من هذه المعادلة/)).toBeInTheDocument();
    expect(db.versions.get(A)).toHaveLength(1);
    expect(award.getByText('نسخة واحدة')).toBeInTheDocument();
    await waitFor(() => expect(award.getByRole('button', { name: 'حفظ' })).toBeEnabled(), { timeout: 4000 });
    await user.click(award.getByRole('button', { name: 'حفظ' }));
    await waitFor(() => expect(db.versions.get(A)).toHaveLength(2));
  });

  it('changing only the day shows what stands on that day and saves no older formula (q1130-2)', async () => {
    const versions = new Map();
    const db = createSettlementSettingsDb({ groups: () => GROUPS, versions });
    addFormulaVersion(db, A, { formula: 'AWARD', effective_from: '2020-01-01', parts: partsOf('AWARD_WAGE * SERVICE_YEARS') });
    addFormulaVersion(db, A, { formula: 'AWARD', effective_from: '2020-06-01', parts: partsOf('AWARD_WAGE * 2') });
    const { user } = open('eos', { versions, seq: 2 });
    const award = await card(AWARD);
    const day = award.getByLabelText(/تسري لمن كان آخر يوم عمل له من/);
    const save = () => award.getByRole('button', { name: 'حفظ' });
    fireEvent.change(day, { target: { value: '2020-06-01' } });
    expect(award.queryByText(/تبدأ نسخة محفوظة في/)).toBeNull();
    expect(save()).toBeDisabled();
    fireEvent.change(day, { target: { value: '2020-02-01' } });
    await waitFor(() => expect(save()).toBeDisabled());
    // Changed first, then the day: what it takes the place of is said.
    await user.selectOptions(award.getByLabelText(/يُحسب بناء على/), 'RULES');
    expect(await award.findByText(/المعمول به الآن لمن كان آخر يوم عمل له/)).toBeInTheDocument();
    fireEvent.change(day, { target: { value: '2020-06-01' } });
    expect(award.getByText(/تبدأ نسخة محفوظة في/)).toBeInTheDocument();
    expect(versions.get(A)).toHaveLength(2);
  });

  it('another version was saved and cannot be read: what was typed was not saved (q1130-4)', async () => {
    let broken = false;
    const { db, user } = open('eos', {}, { extra: () => [http.get('*/v1/eos/settlement-formulas', () => (broken ? HttpResponse.error() : undefined))] });
    const award = await card(AWARD);
    await user.click(award.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}+0{Enter}');
    await waitFor(() => expect(award.getByRole('button', { name: 'حفظ' })).toBeEnabled(), { timeout: 4000 });
    addFormulaVersion(db, A, { formula: 'AWARD', effective_from: '2026-01-01', parts: partsOf('AWARD_WAGE * SERVICE_YEARS') });
    broken = true;
    await user.click(award.getByRole('button', { name: 'حفظ' }));
    expect(await award.findByText(/لم يُحفظ ما كتبته.*وتعذّرت قراءتها/)).toBeInTheDocument();
    expect(db.versions.get(A)).toHaveLength(1);
  });

  it('the long ones open and close, and the rules are those of today whatever the day (q1130-6)', async () => {
    const asked: Array<string | null> = [];
    const { user } = open('eos', {}, {
      extra: () => [http.post('*/v1/eos/settlement-formulas/preview', async ({ request }) => {
        const body = (await request.clone().json()) as { formula: string; effective_from?: string | null };
        if (body.formula === 'AWARD') asked.push(body.effective_from ?? null);
        return undefined;
      })],
    });
    const award = await card(AWARD);
    const fold = award.getByRole('button', { name: /العبارة النهائية ستكون/ });
    // Open at first: the box holds the wage alone.
    expect(fold).toHaveAttribute('aria-expanded', 'true');
    await user.click(fold);
    expect(fold).toHaveAttribute('aria-expanded', 'false');
    await waitFor(() => expect(asked).toEqual([null]));
    await user.click(award.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}+0{Enter}');
    await waitFor(() => expect(asked.at(-1)).not.toBeNull(), { timeout: 4000 });
  });

  it('is ended by the rules of the company, from a day on', async () => {
    const versions = new Map();
    const db = createSettlementSettingsDb({ groups: () => GROUPS, versions });
    addFormulaVersion(db, A, { formula: 'AWARD', effective_from: '2026-01-01', parts: partsOf('AWARD_WAGE * SERVICE_YEARS') });
    const { user } = open('eos', { versions, seq: 1 });
    const award = await card(AWARD);
    await user.selectOptions(award.getByLabelText(/يُحسب بناء على/), 'RULES');
    await user.click(award.getByRole('button', { name: 'حفظ' }));
    expect(await award.findByText(/تُحسب هذه المجموعة بقواعد الشركة\./)).toBeInTheDocument();
    expect(versions.get(A)).toMatchObject([{}, { stated: null }]);
  });

  it('typed and not saved: another group asks first', async () => {
    const { user } = open('eos');
    const award = await card(AWARD);
    await user.click(award.getByLabelText(/^المعادلة/));
    await user.keyboard('{End}+0{Enter}');
    await user.selectOptions(screen.getByLabelText('مجموعة الرواتب'), B);
    expect(await screen.findByText('كتبت هنا ما لم تحفظه. إن خرجت ضاع.')).toBeInTheDocument();
    expect(screen.getByLabelText('مجموعة الرواتب')).toHaveValue(A);
  });

  it('is only read without the right to change it', async () => {
    open('eos', { mayChange: false }, { locale: 'en' });
    const award = await card('How the end-of-service award is calculated');
    expect(award.getByLabelText(/Calculated with/)).toBeDisabled();
    expect(award.queryByRole('button', { name: 'Save' })).toBeNull();
    expect(screen.getByText(/Only somebody who may manage/)).toBeInTheDocument();
  });
});

describe('what leave pay is counted on', () => {
  it('takes the allowances that are on, and says when it is below the full wage', async () => {
    const { db, user } = open('leave', { notInEffect: [] });
    await user.click(await screen.findByRole('radio', { name: 'الراتب الأساسي + بدلات مختارة' }));
    const list = within(await screen.findByRole('group', { name: 'البدلات التي تدخل في راتب الإجازة' }));
    expect(list.getAllByRole('checkbox').map((one) => one.parentElement?.textContent)).toEqual(['بدل السكن', 'بدل النقل']);
    expect(screen.getByRole('button', { name: 'حفظ' })).toBeDisabled();
    await user.click(list.getByRole('checkbox', { name: 'بدل السكن' }));
    await user.click(screen.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText(/أقل من الأجر الكامل الذي يوجبه النظام لمن له: بدل النقل/)).toBeInTheDocument();
    expect(db.leavePay.get(A)).toEqual({ basis: 'BASIC_PLUS', codes: ['HOUSING'], version: 1 });
    await user.click(screen.getByRole('radio', { name: 'كامل الراتب' }));
    await waitFor(() => expect(db.leavePay.get(A)).toEqual({ basis: 'FULL', codes: [], version: 2 }));
  });
});

describe('a basis that is not in effect yet', () => {
  it('says nothing about being below the full wage (q1130-3)', async () => {
    open('leave', { leavePay: new Map([[A, { basis: 'BASIC_PLUS', codes: ['HOUSING'], version: 1 }]]) });
    expect(await screen.findByRole('radio', { name: 'الراتب الأساسي + بدلات مختارة' })).toBeDisabled();
    expect(screen.queryByText(/أقل من الأجر الكامل/)).toBeNull();
  });
});

describe('a settlement calculated with formulas', () => {
  const sentence = { ar: 'معادلة', en: 'formula' };
  const used = { version_id: A, effective_from: '2026-01-01', parts: partsOf('AWARD_WAGE'), sentence, problem: null, problem_ar: null, problem_en: null };
  async function openWith(change: (settlement: Settlement) => Partial<Settlement>) {
    const people = createPeopleDb({ count: 3 });
    const db = createEosDb({ loans: createLoansDb({ people }), custody: createCustodyDb({ people }) });
    const handlers = [...createPeopleHandlers(people), ...createEosHandlers(db)];
    const made = (await eosApi.create(createMockApiClient(handlers), { employee_id: people.employees[2]!.id, termination_type: 'CONTRACT_END', last_working_day: '2026-06-30' })).data!;
    const now = { ...made, ...change(made) };
    const client = createMockApiClient([
      http.get('*/v1/eos/settlements/:id', () => HttpResponse.json(now)),
      http.get('*/v1/eos/settlements/:id/document', async () => HttpResponse.json({ ...(await eosApi.document(createMockApiClient(handlers), made.id)).data!, settlement: now })),
      ...handlers,
    ]);
    renderScreen(<EosSettlementPage id={made.id} />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead]), locale: 'en' });
  }

  it('says what each gave, and speaks of the calculated amount only (q1130-1)', async () => {
    await openWith((s) => ({
      lines: [...s.lines, { code: 'AWARD_BY_FORMULA', kind: 'EARNING', amount: 123_400, quantity: null, unit: null, rate: null, wage_base: null }],
      warnings: ['GROUP_FORMULA_RAISED'],
      formulas: [
        { ...used, formula: 'AWARD', amount: 500_000, by_rules: 376_600, calculated: 500_000, raised: false },
        { ...used, formula: 'LEAVE_BALANCE', amount: 10_000, by_rules: 20_000, calculated: 20_000, raised: true },
      ],
    }));
    const section = await card('Formulas of the pay group in this settlement');
    expect(section.getAllByRole('listitem')).toHaveLength(2);
    expect(section.getByText(/gave less than the company's rules, so the calculated amount/)).toBeInTheDocument();
    expect(screen.getByText("Added by the formula of the pay group above the company's rules").parentElement).toHaveTextContent('1,234.00');
    expect(screen.getByText(/gives this employee less than the company's rules/)).toBeInTheDocument();
  });

  it('does not tell of the Article 77 formula once the amount of the contract was typed', async () => {
    await openWith(() => ({ contract_compensation: 100_000, formulas: [{ ...used, formula: 'ART_77', amount: 1, by_rules: 2, calculated: 2, raised: true }] }));
    await screen.findByRole('heading', { name: 'End-of-service award' });
    expect(screen.queryByText('Formulas of the pay group in this settlement')).toBeNull();
  });
});
