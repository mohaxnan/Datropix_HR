import { cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type EosDb, createEosDb, createEosHandlers, decideSettlement, giveMockExit } from '@/mocks/eosHandlers';
import { createCustodyDb } from '@/mocks/custodyHandlers';
import { createLoansDb, createLoansHandlers, outstandingFor, seedLoanFor } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { formatSar } from '@/modules/payroll/payrollModel';
import { renderScreen } from '@/test/fakeApi';
import { eosApi } from './eosApi';
import { EosCalculatorPage } from './EosCalculatorPage';
import { EosSettlementPage } from './EosSettlementPage';
import { EosSettlementsPage } from './EosSettlementsPage';
import { EOS_PATHS } from './paths';

// Screen flows with many mocked calls: more than the 5 s default on a busy machine.
vi.setConfig({ testTimeout: 20_000 });

const ALL = grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosManage]);
const WITH_PAPER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosManage, PERMISSION.custodyAssignmentRead]);

function mockApi(extra: RequestHandler[] = [], { withCustody = false }: { withCustody?: boolean } = {}) {
  const people = createPeopleDb({ count: 8 });
  const loans = createLoansDb({ people });
  // The custody mock gives employee 1 a laptop (4,500.00) and a phone (2,500.00) not yet returned.
  const custody = withCustody ? createCustodyDb({ people }) : null;
  const db: EosDb = createEosDb({ loans, custody });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createLoansHandlers(loans), ...createEosHandlers(db)]);
  return { client, db, people, loans, custody };
}

async function draftFor(client: ReturnType<typeof mockApi>['client'], employeeId: string, type: 'RESIGNATION' | 'CONTRACT_END' = 'RESIGNATION') {
  const created = await eosApi.create(client, { employee_id: employeeId, termination_type: type, last_working_day: '2026-06-30' });
  return created.data!;
}

/** Sending asks first: nothing can be changed afterwards. */
async function confirmSending(user: ReturnType<typeof renderScreen>['user']) {
  await user.click(await screen.findByRole('button', { name: /^(نعم، أرسل للاعتماد|Yes, send for approval)$/ }));
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('EOS calculator', () => {
  it('checks the fields, then maps the server refusal for a day before hire', async () => {
    const { client, people } = mockApi();
    const { user } = renderScreen(<EosCalculatorPage />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Calculate and save draft' }));
    expect(await screen.findByText('Check the highlighted fields and try again.')).toBeInTheDocument();
    expect(screen.getAllByText('This field is required.')).toHaveLength(3);

    const employee = people.employees[0]!;
    await waitFor(() => expect(screen.getAllByRole('option').length).toBeGreaterThan(5));
    await user.selectOptions(screen.getByLabelText(/^Employee/), employee.id);
    await user.selectOptions(screen.getByLabelText(/Reason the employment ends/), 'RESIGNATION');
    expect(screen.getByText(/Article 85: nothing under 2 years/)).toBeInTheDocument();
    await user.type(screen.getByLabelText(/Last working day/), '2019-12-31');
    await user.click(screen.getByRole('button', { name: 'Calculate and save draft' }));
    expect(await screen.findByText("The last working day is before the employee's start date.")).toBeInTheDocument();
  });

  it('saves a draft in Arabic and opens it; a second one for the same employee is refused', async () => {
    const { client, db, people } = mockApi();
    const employee = people.employees[0]!;
    window.history.replaceState(null, '', `${EOS_PATHS.calculator}?employee=${employee.id}`);
    const { user, unmount } = renderScreen(<EosCalculatorPage />, { client, permissions: ALL });
    expect(await screen.findByRole('heading', { level: 1, name: 'حاسبة نهاية الخدمة' })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByLabelText(/^الموظف/)).toHaveValue(employee.id));
    await user.selectOptions(screen.getByLabelText(/سبب انتهاء العلاقة/), 'RESIGNATION');
    await user.type(screen.getByLabelText(/آخر يوم عمل/), '2026-06-30');
    await user.click(screen.getByRole('button', { name: 'احسب واحفظ مسودة' }));
    await waitFor(() => expect(db.settlements).toHaveLength(1));
    expect(db.settlements[0]).toMatchObject({ status: 'DRAFT', termination_type: 'RESIGNATION', last_working_day: '2026-06-30' });
    expect(`${window.location.pathname}${window.location.search}`).toBe(`${EOS_PATHS.settlement(db.settlements[0]!.id)}?new=1`);
    unmount();

    window.history.replaceState(null, '', `${EOS_PATHS.calculator}?employee=${employee.id}`);
    renderScreen(<EosCalculatorPage />, { client, permissions: ALL });
    await waitFor(() => expect(screen.getByLabelText(/^الموظف/)).toHaveValue(employee.id));
    await user.selectOptions(screen.getByLabelText(/سبب انتهاء العلاقة/), 'CONTRACT_END');
    await user.type(screen.getByLabelText(/آخر يوم عمل/), '2026-06-30');
    await user.click(screen.getByRole('button', { name: 'احسب واحفظ مسودة' }));
    expect(await screen.findByText(/لدى هذا الموظف مخالصة مسودة/)).toBeInTheDocument();
  });

  it('is denied without the manage permission', async () => {
    const { client } = mockApi();
    renderScreen(<EosCalculatorPage />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead]) });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
  });
});

describe('EOS settlement', () => {
  it('shows the breakdown and the printable settlement, recalculates with new terms, sends for approval, prints', async () => {
    const { client, db, people, loans } = mockApi();
    const employee = people.employees[0]!;
    const draft = await draftFor(client, employee.id);
    window.history.replaceState(null, '', `${EOS_PATHS.settlement(draft.id)}?new=1`);
    const print = vi.spyOn(window, 'print').mockImplementation(() => undefined);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });

    expect(await screen.findByRole('heading', { level: 1, name: 'مخالصة نهائية ومستحقات نهاية الخدمة' })).toBeInTheDocument();
    expect(screen.getByText('حُفظت المخالصة مسودة.')).toBeInTheDocument();
    expect(screen.getByText('مخالصة مبدئية: لم تُعتمد بعد.')).toBeInTheDocument();
    expect(screen.getByText('شركة المثال للتجارة')).toBeInTheDocument();
    expect(screen.getByText(new RegExp(`أقر أنا ${employee.full_name_ar}`))).toBeInTheDocument();
    // Resignation after 6+ years: two thirds; the open loan is deducted.
    expect(screen.getByText('ثلثا المكافأة')).toBeInTheDocument();
    const periods = screen.getByRole('table', { name: 'المكافأة حسب فترات الخدمة' });
    expect(within(periods).getByRole('rowheader', { name: /السنوات الخمس الأولى/ })).toBeInTheDocument();
    expect(within(periods).getByText('5.000')).toBeInTheDocument();
    const loan = outstandingFor(loans, employee.id);
    expect(loan).toBeGreaterThan(0);
    expect(screen.getByText(`-${formatSar(loan)}`)).toBeInTheDocument();
    expect(screen.getByText(formatSar(draft.net_amount))).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'أعد الحساب' }));
    const terms = await screen.findByRole('dialog', { name: 'إعادة الحساب' });
    await user.selectOptions(within(terms).getByLabelText(/سبب انتهاء العلاقة/), 'EMPLOYER_TERMINATION');
    await user.click(within(terms).getByRole('button', { name: 'أعد الحساب' }));
    expect(await screen.findByText('أُعيد الحساب ببيانات اليوم.')).toBeInTheDocument();
    expect(screen.getByText('المكافأة كاملة')).toBeInTheDocument();
    expect(db.settlements[0]!.termination_type).toBe('EMPLOYER_TERMINATION');

    await user.click(screen.getByRole('button', { name: 'طباعة' }));
    expect(print).toHaveBeenCalled();

    await user.click(screen.getByRole('button', { name: 'أرسل للاعتماد' }));
    await confirmSending(user);
    expect(await screen.findByText('أُرسلت المخالصة للاعتماد.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'افتح طلب الاعتماد' })).toHaveAttribute('href', `/requests/${db.settlements[0]!.approval_request_id}`);
    expect(screen.queryByRole('button', { name: 'أرسل للاعتماد' })).toBeNull();
  });

  it('cancels a draft after a confirm', async () => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Cancel draft' }));
    const dialog = await screen.findByRole('dialog', { name: 'Cancel this draft?' });
    await user.click(within(dialog).getByRole('button', { name: 'Yes, cancel' }));
    expect(await screen.findByText('The draft was cancelled.')).toBeInTheDocument();
    expect(db.settlements[0]!.status).toBe('CANCELLED');
    expect(screen.queryByRole('button', { name: 'Send for approval' })).toBeNull();
  });

  it('shows a negative net as what the employee owes, and a confirmed one without the draft banner', async () => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    db.settlements[0]!.net_amount = -12_345;
    const { unmount } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText('The employee still owes')).toBeInTheDocument();
    expect(screen.getByText('123.45')).toBeInTheDocument();
    unmount();
    await eosApi.submit(client, draft.id);
    decideSettlement(db, draft.id, 'APPROVED');
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead]) });
    expect(await screen.findByText('معتمدة')).toBeInTheDocument();
    expect(screen.queryByText('مخالصة مبدئية: لم تُعتمد بعد.')).toBeNull();
    expect(screen.queryByRole('button', { name: 'أعد الحساب' })).toBeNull();
  });
});

describe('what the wage of a settlement is made of (T-0280 S4a)', () => {
  const TRANSPORT = { code: 'TRANSPORT', name_ar: 'بدل مواصلات', name_en: 'Transportation', amount: 60_000, entered: 60_000 };
  const PHONE = { code: 'PHONE', name_ar: 'بدل الاتصال', name_en: 'Phone allowance', amount: 45_000, entered: 30_000 };
  const section = async (name: string) => within((await screen.findByRole('heading', { level: 2, name })).closest('section')!);
  const rowOf = (label: HTMLElement) => label.closest('dt')!.parentElement!;

  it('names every part with its amount, and they add up to the wage shown', async () => {
    const { client, db, people } = mockApi();
    const employee = people.employees[0]!;
    db.pay.set(employee.id, [TRANSPORT, PHONE]);
    const draft = await draftFor(client, employee.id);
    const award = draft.wage_parts!.filter((part) => part.in_award);
    expect(award.map(({ code }) => code)).toEqual(['BASIC', 'HOUSING', 'OTHER', 'TRANSPORT', 'PHONE']);
    expect(award.reduce((sum, { amount }) => sum + amount, 0)).toBe(draft.wage_base);
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });

    const service = await section('مدة الخدمة');
    for (const [name, amount] of [['الراتب الأساسي', award[0]!.amount], ['بدل سكن', award[1]!.amount], ['البدلات الأخرى في العقد', award[2]!.amount], ['بدل مواصلات', 60_000], ['بدل الاتصال', 45_000]] as const) {
      expect(rowOf(service.getByText(name))).toHaveTextContent(formatSar(amount));
    }
    // Only the one with a formula says what was entered.
    expect(rowOf(service.getByText('بدل الاتصال'))).toHaveTextContent('نتيجة المعادلة لشهر كامل. المبلغ المكتوب: 300.00');
    expect(service.getAllByText(/نتيجة المعادلة/)).toHaveLength(1);
  });

  it('the other allowances of the contract count for the award, and the leave is paid on the same wage (q1012-4)', async () => {
    const { client, people } = mockApi();
    const employee = people.employees[0]!;
    const contract = people.contracts.get(employee.id)!.at(-1)!;
    contract.other_allowances = 50_000;
    const draft = await draftFor(client, employee.id);
    expect(draft.wage_base).toBe(contract.basic_salary + contract.housing_allowance + 50_000);
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    const service = await section('مدة الخدمة');
    expect(rowOf(service.getByText('البدلات الأخرى في العقد'))).toHaveTextContent('500.00');
    expect(screen.queryByText('الأجر الشهري الذي يُحسب عليه بدل الإجازة')).toBeNull();
  });

  it('one allowance twice, as it was kept before: both are shown, and no formula is claimed (q1012-2)', async () => {
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    const { client, db, people } = mockApi();
    const employee = people.employees[0]!;
    db.pay.set(employee.id, [TRANSPORT, { ...TRANSPORT, amount: 20_000 }, PHONE]);
    const draft = await draftFor(client, employee.id);
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    const service = await section('مدة الخدمة');
    const rows = service.getAllByText('بدل مواصلات').map(rowOf);
    expect(rows.map((row) => row.querySelector('dd')!.textContent)).toEqual([formatSar(60_000), formatSar(20_000)]);
    for (const row of rows) expect(row).not.toHaveTextContent('نتيجة المعادلة');
    expect(rowOf(service.getByText('بدل الاتصال'))).toHaveTextContent('نتيجة المعادلة');
    expect(errors.mock.calls.filter(([text]) => String(text).includes('same key'))).toEqual([]);
    errors.mockRestore();
  });

  it.each(['CONFIRMED', 'CANCELLED'] as const)('%s: what was to be done before is not said any more, a fact about the amounts is (q1012-3)', async (status) => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    Object.assign(db.settlements[0]!, { warnings: ['RULES_NEED_VERIFICATION', 'WAGE_CHANGED', 'FORMULA_STOPPED', 'CUSTODY_WAIVED'] });
    const open = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    expect(await screen.findByText(/راجعها قبل الاعتماد/)).toBeInTheDocument();
    open.unmount();
    db.settlements[0]!.status = status;
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    expect(await screen.findByText(/تم التنازل عن بعض العهد/)).toBeInTheDocument();
    for (const todo of [/راجعها قبل الاعتماد/, /أعد الحساب وراجع المبالغ/, /لا تُرسل المخالصة للاعتماد/]) expect(screen.queryByText(todo)).toBeNull();
  });

  it('a value of the rules below the legal minimum: which one, what to do, and it is not sent (T-0290)', async () => {
    const { client, db, people } = mockApi();
    db.rules = { from: '2026-01-01', below: [{ field: 'first_rate_bp', article: '84' }, { field: 'awards.RETIREMENT', article: '84' }] };
    const draft = await draftFor(client, people.employees[0]!.id);
    const shown = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText('Share for the first years: below the minimum of Article 84')).toBeInTheDocument();
    expect(screen.getByText('Award for: Retirement: below the minimum of Article 84')).toBeInTheDocument();
    expect(screen.getByText(/starts after .* and no later than/)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Open the end-of-service rules' })).toBeNull();
    await shown.user.click(screen.getByRole('button', { name: 'Send for approval' }));
    await confirmSending(shown.user);
    expect(await screen.findByRole('alert')).toHaveTextContent(/The notes under the amounts/);
    expect(db.settlements[0]!.status).toBe('DRAFT');
    shown.unmount();
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosRuleManage]), locale: 'en' });
    expect(await screen.findByRole('link', { name: 'Open the end-of-service rules' })).toHaveAttribute('href', '/admin/settings/eos');
  });

  it('rules below the minimum: a draft from before is recalculated first; one that starts on the last day is corrected for that day', async () => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    db.rules = { from: '2026-06-30', below: [{ field: 'resignation_tiers', article: '85' }] };
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Send for approval' }));
    await confirmSending(user);
    expect(await screen.findByRole('alert')).toHaveTextContent(/Recalculate to see which value it is/);
    await eosApi.recalculate(client, draft.id);
    cleanup();
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText(/so it is corrected for the same day.*Do not change the last working day for this/)).toBeInTheDocument();
    expect(screen.queryByText(/a new version is added/)).toBeNull();
  });

  it('the rules were corrected after the calculation: a draft is recalculated, one already sent keeps its amounts (0166)', async () => {
    const { client, db, people } = mockApi();
    db.rules = { from: '2026-01-01', below: [{ field: 'first_rate_bp', article: '84' }] };
    const draft = await draftFor(client, people.employees[0]!.id);
    db.settlements[0]!.warnings.push('RULES_CORRECTED');
    const show = () => renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    show();
    // Said once, not as a second warning.
    expect(await screen.findByText(/This version was corrected after the settlement was calculated/)).toBeInTheDocument();
    expect(screen.queryByText(/used here was corrected/)).toBeNull();
    cleanup();
    db.settlements[0]!.status = 'PENDING_APPROVAL';
    show();
    expect(await screen.findByText(/This does not stop the approval/)).toBeInTheDocument();
    expect(screen.getByText(/Its amounts did not change/)).toBeInTheDocument();
    expect(screen.queryByText(/cannot be sent for approval/)).toBeNull();
  });

  it('the wage of the leave balance is said when it is another one', async () => {
    const { client, db, people } = mockApi();
    const employee = people.employees[0]!;
    const contract = people.contracts.get(employee.id)!.at(-1)!;
    contract.other_allowances = 50_000;
    // A company whose rule leaves them out of the award.
    db.otherInAward = false;
    const draft = await draftFor(client, employee.id);
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    const others = await section('Other dues and deductions');
    const row = rowOf(others.getByText('Monthly wage the leave balance is paid on'));
    expect(row).toHaveTextContent(formatSar(draft.wage_base + 50_000));
    expect(row).toHaveTextContent('Other allowances of the contract');
  });

  it('a settlement calculated before the parts were kept says nothing of them', async () => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    delete db.settlements[0]!.wage_parts;
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    const service = await section('مدة الخدمة');
    expect(service.getByText('الأجر الشهري الذي تُحسب عليه المكافأة')).toBeInTheDocument();
    expect(service.queryByText('الراتب الأساسي')).toBeNull();
    expect(screen.queryByText('الأجر الشهري الذي يُحسب عليه بدل الإجازة')).toBeNull();
  });

  it('a formula that stopped: said at the part, and why it is not sent (409 wage)', async () => {
    const { client, db, people } = mockApi();
    const employee = people.employees[0]!;
    db.pay.set(employee.id, [{ ...PHONE, amount: 30_000, formula_stopped: true }]);
    const draft = await draftFor(client, employee.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    const service = await section('مدة الخدمة');
    expect(rowOf(service.getByText('بدل الاتصال'))).toHaveTextContent('تعذّر حساب معادلته، فهذا هو المبلغ المكتوب.');
    expect(screen.getByText(/تعذّر حساب معادلة في راتب هذا الموظف/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'أرسل للاعتماد' }));
    await confirmSending(user);
    expect(await screen.findByRole('alert')).toHaveTextContent('لم تُرسل المخالصة: تعذّر حساب معادلة في راتب الموظف');
    expect(db.settlements[0]!.status).toBe('DRAFT');

    // Corrected and recalculated, the refusal is gone and it is sent.
    db.pay.set(employee.id, [PHONE]);
    await user.click(screen.getByRole('button', { name: 'أعد الحساب' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'أعد الحساب' }));
    await screen.findByText('أُعيد الحساب ببيانات اليوم.');
    expect(screen.queryByText(/لم تُرسل المخالصة/)).toBeNull();
    await user.click(screen.getByRole('button', { name: 'أرسل للاعتماد' }));
    await confirmSending(user);
    expect(await screen.findByText('أُرسلت المخالصة للاعتماد.')).toBeInTheDocument();
  });

  it('without a contract it says before and after trying that it is not sent', async () => {
    const { client, people } = mockApi();
    const employee = people.employees[0]!;
    people.contracts.set(employee.id, []);
    const draft = await draftFor(client, employee.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText(/The settlement cannot be sent for approval until you add the contract/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /^Send for approval/ }));
    await confirmSending(user);
    expect(await screen.findByRole('alert')).toHaveTextContent("The settlement was not sent: no contract covers the employee's last working day");
  });

  it('a wage that changed: recalculate a draft; one that is sent goes back to draft (WAGE_CHANGED)', async () => {
    const { client, db, people } = mockApi();
    const employee = people.employees[0]!;
    const draft = await draftFor(client, employee.id);
    db.pay.set(employee.id, [TRANSPORT]);
    const first = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    expect(await screen.findByText(/تغيّر أجر الموظف في آخر يوم عمل عن الأجر الذي حُسبت به/)).toBeInTheDocument();
    first.unmount();

    await eosApi.submit(client, draft.id);
    db.pay.set(employee.id, [TRANSPORT, PHONE]);
    const second = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    // True also of one sent before the allowances counted, whose wage did not change (q1012-1).
    expect(await screen.findByText(/^الأجر في آخر يوم عمل ليس الأجر الذي حُسبت به هذه المخالصة\. إن وُوفق عليها رجعت مسودة بدل أن تُعتمد/)).toBeInTheDocument();
    expect(screen.queryByText(/أعد الحساب وراجع المبالغ/)).toBeNull();
    second.unmount();

    decideSettlement(db, draft.id, 'APPROVED');
    expect(db.settlements[0]).toMatchObject({ status: 'DRAFT', warnings: expect.arrayContaining(['WAGE_CHANGED']) });
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    expect(await screen.findByText(/أعد الحساب وراجع المبالغ/)).toBeInTheDocument();
  });
});

describe('EOS settlement — un-returned custody (T-0125)', () => {
  it('a loan in an unpaid salary: a sent run stops the settlement, an open one lets the loan go (T-0279 S5)', async () => {
    const { client, db, people, loans } = mockApi();
    const employee = people.employees[5]!;
    const loan = seedLoanFor(loans, employee.id, { kind: 'LOAN', principal: 360_000, installment_count: 12, first_month: '2099-01', note: null }, true);
    Object.assign(loan, { payout_way: 'IN_RUN', payout_run_id: 'run-1' });
    let sent = true;
    loans.runs = { closed: () => sent, recalculate: () => {} } as unknown as NonNullable<typeof loans.runs>;
    const draft = await draftFor(client, employee.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'أرسل للاعتماد' }));
    await confirmSending(user);
    expect(await screen.findByRole('alert')).toHaveTextContent('في مسير رواتب لم يُصرف راتبه بعد سلفة تُصرف لهذا الموظف');
    expect(db.settlements[0]!.status).toBe('DRAFT');
    sent = false;
    await user.click(screen.getByRole('button', { name: 'أرسل للاعتماد' }));
    await confirmSending(user);
    await waitFor(() => expect(db.settlements[0]!.status).toBe('PENDING_APPROVAL'));
    expect(loan).toMatchObject({ payout_way: 'OUTSIDE', payout_run_id: null });
    expect(screen.queryByText(/LOAN_PAYOUT/)).toBeNull();
  });

  it('refuses to send while custody is unresolved, jumps to it, then charges one item and waives the other', async () => {
    const { client, db, people } = mockApi([], { withCustody: true });
    const employee = people.employees[0]!;
    const draft = await draftFor(client, employee.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });

    const section = await screen.findByRole('region', { name: 'العهد غير المسلّمة' });
    expect(section).toHaveClass('print:hidden');
    const table = within(section).getByRole('table', { name: 'العهد غير المسلّمة ومبلغ الخصم لكل منها' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 2);
    expect(within(table).getByText('4,500.00')).toBeInTheDocument();

    // 409 CUSTODY_OUTSTANDING → a clear Arabic message, focus on the custody section.
    await user.click(screen.getByRole('button', { name: 'أرسل للاعتماد' }));
    await confirmSending(user);
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('لم تُرسل المخالصة: لدى الموظف عهد لم تُعالج.');
    const heading = within(section).getByRole('heading', { name: 'العهد غير المسلّمة' });
    await waitFor(() => expect(heading).toHaveFocus());
    expect(db.settlements[0]!.status).toBe('DRAFT');

    // Charge the laptop; the phone is left → a waiver reason is required (10–1000 characters).
    const laptop = within(table).getByRole('textbox', { name: /IT-0001/ });
    await user.type(laptop, '300');
    await user.click(within(section).getByRole('button', { name: 'احفظ معالجة العهد' }));
    expect(await within(section).findByText('اكتب سبب التنازل عن العهد التي لم تُخصم.')).toBeInTheDocument();
    const reason = within(section).getByLabelText(/سبب التنازل عن العهد غير المخصومة \(1\)/);
    await user.type(reason, 'قصير');
    await user.click(within(section).getByRole('button', { name: 'احفظ معالجة العهد' }));
    expect(await within(section).findByText('السبب قصير: 10 أحرف على الأقل.')).toBeInTheDocument();
    await user.type(reason, ' — الجوال تالف بسبب حادث عمل موثّق');
    await user.click(within(section).getByRole('button', { name: 'احفظ معالجة العهد' }));
    expect(await screen.findByText('حُفظت معالجة العهد وأُعيد حساب المخالصة.')).toBeInTheDocument();
    expect(db.resolutions.get(draft.id)).toMatchObject({ charges: [{ amount: 30_000 }], reason: expect.stringContaining('حادث عمل') });

    // The deduction line is on the settlement (the part that prints).
    const document = screen.getByRole('article');
    expect(within(document).getByText('خصم العهد غير المسلّمة')).toBeInTheDocument();
    expect(within(document).getAllByText('-300.00').length).toBeGreaterThanOrEqual(1);
    expect(within(document).getByText('عهد غير مسلّمة متنازل عنها (1)')).toBeInTheDocument();
    expect(db.settlements[0]!.net_amount).toBe(draft.net_amount - 30_000);

    await user.click(screen.getByRole('button', { name: 'أرسل للاعتماد' }));
    await confirmSending(user);
    expect(await screen.findByText('أُرسلت المخالصة للاعتماد.')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it.each([
    ['ar', 'أعد الحساب', 'إعادة الحساب', /آخر يوم عمل/, 'هذه المخالصة تابعة لحالة إنهاء خدمة: غيّر آخر يوم عمل أو السبب من حالة إنهاء الخدمة، لا من المخالصة.'],
    ['en', 'Recalculate', 'Recalculate', /Last working day/, 'This settlement belongs to an exit case: change the last working day or the reason on the exit case, not on the settlement.'],
  ] as const)('a settlement of an exit case keeps its terms: the refusal says where to change them (TERMS_FROM_EXIT_CASE, %s)', async (locale, open, title, dayLabel, sentence) => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    db.fromExitCase.add(draft.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale });
    await user.click(await screen.findByRole('button', { name: open }));
    const terms = await screen.findByRole('dialog', { name: title });
    fireEvent.change(within(terms).getByLabelText(dayLabel), { target: { value: '2026-07-15' } });
    await user.click(within(terms).getByRole('button', { name: open }));
    expect(await within(terms).findByText(sentence)).toBeInTheDocument();
    expect(db.settlements[0]!.last_working_day).toBe('2026-06-30');
    // The same terms recalculate with today's data, as before.
    fireEvent.change(within(terms).getByLabelText(dayLabel), { target: { value: '2026-06-30' } });
    await user.click(within(terms).getByRole('button', { name: open }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it.each([
    [
      'ar',
      'أرسل للاعتماد',
      'أعد الحساب',
      'إعادة الحساب',
      'لم تُرسل المخالصة: تغيّر المبلغ بعد تأكيده. أعد الحساب، وراجع المبالغ الجديدة، وأكّدها من جديد، ثم أرسلها للاعتماد.',
      'أُرسلت المخالصة للاعتماد.',
    ],
    [
      'en',
      'Send for approval',
      'Recalculate',
      'Recalculate',
      'The settlement was not sent: the amount changed since it was confirmed. Recalculate, check the new amounts, confirm them again, then send it for approval.',
      'The settlement was sent for approval.',
    ],
  ] as const)('amounts that changed after they were confirmed are not sent: the refusal says what to do (CONFIRMATION_OUTDATED, %s)', async (locale, send, recalculate, title, sentence, sent) => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    db.outdatedConfirmation.add(draft.id);
    const { user } = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale });
    await user.click(await screen.findByRole('button', { name: send }));
    await confirmSending(user);
    expect(await screen.findByRole('alert')).toHaveTextContent(sentence);
    expect(db.settlements[0]!.status).toBe('DRAFT');

    // Recalculated: the sentence goes, and the settlement is sent.
    await user.click(screen.getByRole('button', { name: recalculate }));
    const terms = await screen.findByRole('dialog', { name: title });
    await user.click(within(terms).getByRole('button', { name: recalculate }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    await user.click(screen.getByRole('button', { name: send }));
    await confirmSending(user);
    expect(await screen.findByText(sent)).toBeInTheDocument();
    expect(db.settlements[0]!.status).toBe('PENDING_APPROVAL');
  });

  it('warns when the custody changed after sending (CUSTODY_CHANGED), in English too', async () => {
    const { client, db, people, custody } = mockApi([], { withCustody: true });
    const employee = people.employees[0]!;
    const draft = await draftFor(client, employee.id);
    const ids = draft.custody.map((item) => item.assignment_id);
    await eosApi.resolveCustody(client, draft.id, { charges: ids.map((id) => ({ assignment_id: id, amount: 10_000 })), override_reason: null });
    await eosApi.submit(client, draft.id);
    // The phone is handed back while the settlement waits for approval.
    custody!.assignments.find((item) => item.id === ids[1])!.status = 'RETURNED';
    decideSettlement(db, draft.id, 'APPROVED');
    expect(db.settlements[0]!.status).toBe('DRAFT');

    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    expect((await screen.findAllByText(/The unreturned custody changed after the settlement was sent/)).length).toBeGreaterThanOrEqual(1);
  });

  it('open attendance differences: the warning leads to his list, for whoever may read payroll (T-0231 1e)', async () => {
    const { client, db, people } = mockApi();
    const employee = people.employees[0]!;
    const draft = await draftFor(client, employee.id);
    db.settlements[0]!.warnings.push('ATTENDANCE_DIFFERENCES_OPEN');
    const first = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosManage, PERMISSION.payrollRunRead]), locale: 'en' });
    const link = await screen.findByRole('link', { name: 'Show his open differences' });
    expect(link).toHaveAttribute('href', `/payroll/open-differences?employee=${employee.id}`);
    expect(link.closest('li')).toHaveTextContent(/attendance differences/i);
    first.unmount();
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText(/attendance differences/i)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Show his open differences' })).toBeNull();
  });

  it.each([
    ['NOTICE_CONFIRMATION_TAKEN_BACK', 'DRAFT', /مهلة الإشعار.*أُلغي التأكيد/, /that confirmation no longer counts/],
    // A payment is recorded on a confirmed settlement.
    ['PAID_BEFORE_LAST_DAY', 'CONFIRMED', /أقدم من آخر يوم عمل/, /before the employee's last working day/],
  ] as const)('says %s in words, not as a code', async (code, status, ar, en) => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    db.settlements[0]!.warnings.push(code);
    db.settlements[0]!.status = status;
    const first = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL });
    expect(await screen.findByText(ar)).toBeInTheDocument();
    first.unmount();
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText(en)).toBeInTheDocument();
  });

  it('a confirmed settlement keeps what is still to be done, without "before sending"; a cancelled one only his open attendance (q1012-6)', async () => {
    const { client, db, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    Object.assign(db.settlements[0]!, { status: 'CONFIRMED', warnings: ['NET_NEGATIVE', 'ATTENDANCE_DIFFERENCES_OPEN'] });
    const permissions = grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosManage, PERMISSION.payrollRunRead]);
    const first = renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions });
    expect(await screen.findByText(/اتفق مع الموظف على سداد الفرق/)).toBeInTheDocument();
    const differences = screen.getByRole('link', { name: 'اعرض فروقاته المفتوحة' }).closest('li');
    expect(differences).toHaveTextContent(/^عند آخر حساب لهذه المخالصة كانت للموظف فروقات حضور/);
    expect(differences).not.toHaveTextContent(/قبل الإرسال/);
    first.unmount();
    db.settlements[0]!.status = 'CANCELLED';
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions });
    await screen.findAllByText(/ملغاة/);
    expect(screen.queryByText(/اتفق مع الموظف على سداد الفرق/)).toBeNull();
    expect(screen.getByRole('link', { name: 'اعرض فروقاته المفتوحة' })).toBeInTheDocument();
  });

  it('shows the custody read-only once sent, and “none” when nothing is out', async () => {
    const { client, people } = mockApi([], { withCustody: true });
    const none = await draftFor(client, people.employees[3]!.id);
    const { unmount } = renderScreen(<EosSettlementPage id={none.id} />, { client, permissions: ALL });
    expect(await screen.findByText('لا توجد عهد غير مسلّمة لدى الموظف.')).toBeInTheDocument();
    unmount();

    const draft = await draftFor(client, people.employees[0]!.id);
    const ids = draft.custody.map((item) => item.assignment_id);
    await eosApi.resolveCustody(client, draft.id, { charges: [{ assignment_id: ids[0]!, amount: 45_000 }], override_reason: 'الجوال مفقود ومُبلّغ عنه رسمياً' });
    await eosApi.submit(client, draft.id);
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: WITH_PAPER });
    const section = await screen.findByRole('region', { name: 'العهد غير المسلّمة' });
    expect(within(section).queryByRole('textbox')).toBeNull();
    expect(within(section).getByText('متنازل عنها')).toBeInTheDocument();
    expect(within(section).getByText('الجوال مفقود ومُبلّغ عنه رسمياً')).toBeInTheDocument();
    // Still with him until the settlement is confirmed: no clearance paper yet (T-0154 B3).
    expect(within(section).queryByRole('button', { name: /إخلاء طرف/ })).toBeNull();
  });

  it('a confirmed settlement closed the custody: the clearance paper can be printed (T-0154 B3)', async () => {
    const { client, db, people } = mockApi([], { withCustody: true });
    const draft = await draftFor(client, people.employees[0]!.id);
    db.settlements.find((item) => item.id === draft.id)!.status = 'CONFIRMED';
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: WITH_PAPER });
    const section = await screen.findByRole('region', { name: 'العهد غير المسلّمة' });
    expect(within(section).getByRole('button', { name: /إخلاء طرف العهد/ })).toBeInTheDocument();
  });
});

describe('exit lines of a settlement (T-0152 S2)', () => {
  /** He owes 20 days of notice. */
  async function owing(locale?: 'en', extra: RequestHandler[] = []) {
    const world = mockApi(extra);
    const draft = await draftFor(world.client, world.people.employees[0]!.id);
    giveMockExit(world.db, world.db.settlements[0]!, { initiated_by: 'EMPLOYEE', notice_owed_by: 'EMPLOYEE', required: 30, given: 10 });
    const debt = world.db.settlements[0]!.exit!.notice_owed_calculated;
    return { ...world, id: draft.id, debt, saved: () => world.db.settlements[0]!, open: (permissions = ALL) => renderScreen(<EosSettlementPage id={draft.id} />, { client: world.client, permissions, locale }) };
  }
  /** The employer owes notice pay and the Art. 77 compensation. */
  async function both() {
    const world = mockApi();
    const created = await eosApi.create(world.client, { employee_id: world.people.employees[0]!.id, termination_type: 'ART_77_UNLAWFUL', last_working_day: '2026-06-30' });
    giveMockExit(world.db, world.db.settlements[0]!, {
      initiated_by: 'EMPLOYER',
      notice_owed_by: 'EMPLOYER',
      required: 60,
      given: 15,
      compensation: { amount: 2_500_000, basis: '15_DAYS_PER_YEAR', days: 1_460 },
    });
    return { ...world, id: created.data!.id, saved: () => world.db.settlements[0]! };
  }

  it('shows the debt with its reason; HR deducts it, then takes the deduction back (Arabic)', async () => {
    const { open, saved, debt } = await owing();
    const net = saved().net_amount;
    const { user } = open();
    const section = await screen.findByRole('region', { name: 'مبالغ إنهاء الخدمة' });
    expect(debt).toBeGreaterThan(0);
    expect(section).toHaveTextContent(formatSar(debt));
    expect(section).toHaveTextContent('مهلة الإشعار 30 يومًا، أُعطي منها 10، والناقص 20.');
    expect(section).toHaveTextContent('على الموظف مبلغ عن مهلة الإشعار لم يُخصم من هذا الصافي.');

    await user.click(within(section).getByRole('checkbox', { name: 'أؤكد خصم مبلغ مهلة الإشعار من مستحقات الموظف' }));
    await user.click(within(section).getByRole('button', { name: 'احفظ التأكيد' }));
    expect(await screen.findByText('حُفظ ما أكّدته وأُعيد حساب المخالصة.')).toBeInTheDocument();
    expect(saved()).toMatchObject({ notice_owed: debt, notice_owed_confirmed: true, net_amount: net - debt });
    expect(screen.queryByText(/لم يُخصم من هذا الصافي/)).toBeNull();
    // On the paper too, so the net adds up.
    expect(screen.getByText('خصم مهلة الإشعار الناقصة (المادة 76)')).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole('heading', { name: 'مبالغ إنهاء الخدمة' })).toHaveFocus());

    await user.click(screen.getByRole('checkbox', { name: /أؤكد خصم/ }));
    await user.click(screen.getByRole('button', { name: 'احفظ التأكيد' }));
    await waitFor(() => expect(saved()).toMatchObject({ notice_owed: 0, notice_owed_confirmed: false, net_amount: net }));
    expect((await screen.findAllByText(/لم يُخصم من هذا الصافي/)).length).toBeGreaterThan(0);
  });

  it('without the write permission: the lines and the warning, no control', async () => {
    const { open, debt } = await owing('en');
    open(grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead]));
    const section = await screen.findByRole('region', { name: 'Exit amounts' });
    expect(section).toHaveTextContent(formatSar(debt));
    expect(section).toHaveTextContent('Not deducted from the dues');
    expect(section).toHaveTextContent(/not deducted from this net/);
    expect(within(section).queryByRole('checkbox')).toBeNull();
    expect(within(section).queryByRole('button')).toBeNull();
  });

  it('a ticked confirmation that is not saved stops the sending', async () => {
    const { open, saved } = await owing('en');
    const { user } = open();
    await user.click(await screen.findByRole('checkbox', { name: /I confirm deducting/ }));
    await user.click(screen.getByRole('button', { name: 'Send for approval' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('the exit amounts have a change that is not saved');
    expect(saved().status).toBe('DRAFT');
    await user.click(screen.getByRole('button', { name: 'Save confirmation' }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    await user.click(screen.getByRole('button', { name: 'Send for approval' }));
    await confirmSending(user);
    await waitFor(() => expect(saved()).toMatchObject({ status: 'PENDING_APPROVAL', notice_owed_confirmed: true }));
  });

  it('both amounts: not sent before HR confirms them; the contract amount is checked, then goes in halalas', async () => {
    const { client, id, saved } = await both();
    const { user } = renderScreen(<EosSettlementPage id={id} />, { client, permissions: ALL, locale: 'en' });
    const section = await screen.findByRole('region', { name: 'Exit amounts' });
    expect(section).toHaveTextContent('15 days of wage for each year of service, over 1460 days of service.');
    await user.click(screen.getByRole('button', { name: 'Send for approval' }));
    await confirmSending(user);
    expect(await screen.findByRole('alert')).toHaveTextContent('it has both the notice pay and the Article 77 compensation');
    expect(saved().status).toBe('DRAFT');
    await waitFor(() => expect(screen.getByRole('heading', { name: 'Exit amounts' })).toHaveFocus());

    const amount = screen.getByRole('textbox', { name: 'Compensation fixed in the contract (SAR)' });
    await user.type(amount, '12x');
    await user.click(screen.getByRole('button', { name: 'Save confirmation' }));
    expect(await screen.findByText('Type an amount above zero with at most 2 decimals, such as 1,250.50 or 12.50.')).toBeInTheDocument();
    await waitFor(() => expect(amount).toHaveFocus());
    await user.clear(amount);
    await user.type(amount, '30000.50');
    await user.click(screen.getByRole('checkbox', { name: /I confirm that both/ }));
    await user.click(screen.getByRole('button', { name: 'Save confirmation' }));
    expect(await screen.findByText('What you confirmed was saved and the settlement recalculated.')).toBeInTheDocument();
    // The server keeps the warning; the page no longer says that sending is blocked.
    expect(saved().warnings).toContain('NOTICE_AND_COMPENSATION_BOTH');
    expect(screen.queryByText(/cannot be sent for approval until HR confirms/)).toBeNull();
    expect(saved()).toMatchObject({ compensation: 3_000_050, contract_compensation: 3_000_050, notice_and_compensation_confirmed: true });
    await user.click(screen.getByRole('button', { name: 'Send for approval' }));
    await confirmSending(user);
    await waitFor(() => expect(saved().status).toBe('PENDING_APPROVAL'));
  });

  it('the debt changed after it was confirmed: recalculate, confirm the new amount, send (CONFIRMATION_OUTDATED)', async () => {
    const { client, db, id, open, saved } = await owing('en');
    await eosApi.resolveExitLines(client, id, { deduct_notice_owed: true, confirm_notice_and_compensation: false });
    db.exits.get(id)!.given = 5;
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Send for approval' }));
    await confirmSending(user);
    expect(await screen.findByRole('alert')).toHaveTextContent('the amount changed since it was confirmed');
    // The amounts on the screen are old: nothing to confirm yet.
    expect(screen.queryByRole('checkbox', { name: /I confirm deducting/ })).toBeNull();
    expect(screen.getByText(/Recalculate first, then confirm the new amounts here/)).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Recalculate' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Recalculate' }));
    const confirm = await screen.findByRole('checkbox', { name: /I confirm deducting/ });
    expect(confirm).not.toBeChecked();
    await waitFor(() => expect(screen.getByRole('heading', { name: 'Exit amounts' })).toHaveFocus());
    await user.click(confirm);
    await user.click(screen.getByRole('button', { name: 'Save confirmation' }));
    await waitFor(() => expect(saved().notice_owed_confirmed).toBe(true));
    await user.click(screen.getByRole('button', { name: 'Send for approval' }));
    await confirmSending(user);
    await waitFor(() => expect(saved().status).toBe('PENDING_APPROVAL'));
  });

  it('the amount is another one by now: nothing is stored, and after a recalculation it is confirmed (409 AMOUNTS_CHANGED)', async () => {
    const { db, id, open, saved } = await owing('en');
    const { user } = open();
    await user.click(await screen.findByRole('checkbox', { name: /I confirm deducting/ }));
    db.exits.get(id)!.given = 5;
    await user.click(screen.getByRole('button', { name: 'Save confirmation' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Nothing was saved: the amounts changed since the last calculation');
    expect(saved().notice_owed_confirmed).toBe(false);

    await user.click(screen.getByRole('button', { name: 'Recalculate' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Recalculate' }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    await user.click(screen.getByRole('checkbox', { name: /I confirm deducting/ }));
    await user.click(screen.getByRole('button', { name: 'Save confirmation' }));
    await waitFor(() => expect(saved().notice_owed_confirmed).toBe(true));
  });

  it('a compensation calculated by this very save is shown as another amount; sent meanwhile: says so', async () => {
    const { client, db, id, saved } = await both();
    await eosApi.resolveExitLines(client, id, { deduct_notice_owed: false, confirm_notice_and_compensation: true, contract_compensation: 3_000_000 });
    const { user } = renderScreen(<EosSettlementPage id={id} />, { client, permissions: ALL, locale: 'en' });
    await user.clear(await screen.findByRole('textbox', { name: 'Compensation fixed in the contract (SAR)' }));
    await user.click(screen.getByRole('button', { name: 'Save confirmation' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('the amounts changed while saving');

    // Somebody else sends it.
    db.settlements[0] = { ...saved(), status: 'PENDING_APPROVAL' };
    await user.click(screen.getByRole('button', { name: 'Save confirmation' }));
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('the settlement is no longer a draft'));
    expect(screen.queryByRole('button', { name: 'Save confirmation' })).toBeNull();
    expect(screen.getByRole('region', { name: 'Exit amounts' })).toBeInTheDocument();
  });

  it('a refusal of the server stands at its field (NOTHING_OWED)', async () => {
    const { open } = await owing('en', [
      http.put('*/v1/eos/settlements/:id/exit-lines', () => HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'deduct_notice_owed', code: 'NOTHING_OWED' }] } }, { status: 400 })),
    ]);
    const { user } = open();
    const box = await screen.findByRole('checkbox', { name: /I confirm deducting/ });
    await user.click(box);
    await user.click(screen.getByRole('button', { name: 'Save confirmation' }));
    expect(await screen.findByText(/By today's data the employee owes nothing for notice/)).toBeInTheDocument();
    expect(box).toHaveAttribute('aria-invalid', 'true');
  });

  it('hides the terms on a settlement of an exit case: it is only recalculated (q917-5)', async () => {
    const { open } = await owing('en');
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Recalculate' }));
    const dialog = await screen.findByRole('dialog', { name: 'Recalculate' });
    expect(dialog).toHaveTextContent('come from the exit case and can be changed only there');
    expect(within(dialog).queryByLabelText(/Last working day/)).toBeNull();
    expect(within(dialog).queryByRole('combobox')).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'Recalculate' }));
    expect(await screen.findByText("Recalculated with today's data.")).toBeInTheDocument();
  });

  it('a settlement without exit lines has no such section', async () => {
    const { client, people } = mockApi();
    const draft = await draftFor(client, people.employees[0]!.id);
    renderScreen(<EosSettlementPage id={draft.id} />, { client, permissions: ALL, locale: 'en' });
    await screen.findByRole('heading', { level: 1 });
    expect(screen.queryByRole('region', { name: 'Exit amounts' })).toBeNull();
  });
});

describe('EOS settlements list', () => {
  it('shows the empty state, then the saved settlements with a status filter', async () => {
    const { client, people } = mockApi();
    const first = renderScreen(<EosSettlementsPage />, { client, permissions: ALL });
    expect(await screen.findByText('لا توجد مخالصات بعد')).toBeInTheDocument();
    first.unmount();

    await draftFor(client, people.employees[1]!.id, 'CONTRACT_END');
    const { user } = renderScreen(<EosSettlementsPage />, { client, permissions: ALL });
    const table = await screen.findByRole('table', { name: 'المخالصات النهائية' });
    expect(within(table).getByText('انتهاء مدة العقد')).toBeInTheDocument();
    expect(within(table).getByText('مسودة')).toBeInTheDocument();
    expect(await within(table).findByRole('link', { name: people.employees[1]!.full_name_ar })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'معتمدة' }));
    expect(await screen.findByText('لا توجد مخالصات بهذه التصفية')).toBeInTheDocument();
  });

  it('shows the denied state on 403', async () => {
    const { client } = mockApi([
      http.get('*/v1/eos/settlements', () =>
        HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
      ),
    ]);
    renderScreen(<EosSettlementsPage />, { client });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
  });
});
