import { screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { todayCivilDate } from '@datropix/date-utils';
import { PayrollRunPage } from '../PayrollRunPage';
import { PayslipPage } from '../PayslipPage';
import { payrollApi } from '../payrollApi';
import type { FormulaPart } from './formulaModel';

// What a formula did in a run: the rule with its values, and the people it could not be worked out for (T-0280 S3).
vi.setConfig({ testTimeout: 40_000 });
vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));
afterEach(() => vi.restoreAllMocks());

const ALL = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunLock, PERMISSION.payrollComponentManage]);
const plain = (text: string | null | undefined) => (text ?? '').replace(/[\u2066-\u2069]/g, '');

async function setup(formula: FormulaPart[], code = 'TRANSPORT') {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find(({ month }) => month === monthOf(todayCivilDate()))!;
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  await client.PUT('/v1/payroll/pay-items/{kind}/{code}/setting', { params: { path: { kind: 'ALLOWANCE', code } }, body: { expected_version: 0, enabled: true, calculation: 'FORMULA', formula } });
  await payrollApi.calculate(client, run.id);
  const slip = db.payslips.get(run.id)!.find((one) => one.lines.some(({ formula: used }) => used) || one.warnings.includes('FORMULA_STOPPED'))!;
  return { run, slip, slips: db.payslips.get(run.id)!, client };
}
const DOUBLE: FormulaPart[] = [{ type: 'VARIABLE', key: 'FIXED_AMOUNT' }, { type: 'OPERATOR', name: 'TIMES' }, { type: 'NUMBER', value: '2' }];
const BELOW: FormulaPart[] = [{ type: 'NUMBER', value: '1' }, { type: 'OPERATOR', name: 'MINUS' }, { type: 'VARIABLE', key: 'BASIC_SALARY' }];

describe('a line that a formula worked out', () => {
  it('has the rule and the values used on the payslip', async () => {
    const { run, slip, client } = await setup(DOUBLE);
    renderScreen(<PayslipPage runId={run.id} employeeId={slip.employee_id} />, { client, permissions: ALL });
    const title = await screen.findByText('حُسب بالمعادلة');
    const block = title.closest<HTMLElement>('[data-line-formula]')!;
    expect(plain(block.textContent)).toContain('المبلغ المحدد للموظف × 2');
    const line = slip.lines.find(({ code }) => code === 'TRANSPORT')!;
    expect(within(block).getByRole('definition')).toHaveTextContent(String(line.amount / 200));
  });

  it('has them in the drawer of the amount in the run', async () => {
    const { run, slip, client } = await setup(DOUBLE);
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL, locale: 'en' });
    const row = await waitFor(() => {
      const found = document.querySelector<HTMLElement>(`tr[data-employee="${slip.employee_id}"]`);
      expect(found).not.toBeNull();
      return found!;
    }, { timeout: 10_000 });
    await user.click(row.querySelector<HTMLElement>('th button')!);
    const drawer = await screen.findByRole('dialog');
    await user.click(within(drawer).getByRole('button', { name: /Transport/ }));
    const amount = within(await screen.findByRole('dialog', { name: /Transport/ }));
    expect(amount.getByText('Worked out by the formula')).toBeInTheDocument();
    expect(amount.getByText('Amount entered for the employee × 2')).toBeInTheDocument();
  });
});

describe('overtime by a whole formula of the company (T-0280 S3n)', () => {
  async function paid(rate: string) {
    const people = createPeopleDb({ count: 8 });
    const db = createPayrollDb({ people });
    db.payItems.wholeFormula = true;
    const run = db.runs.find(({ month }) => month === monthOf(todayCivilDate()))!;
    const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
    await payrollApi.calculate(client, run.id);
    const person = db.payslips.get(run.id)![0]!.employee_id;
    const formula: FormulaPart[] = [{ type: 'FUNCTION', name: 'IF' }, { type: 'OPEN' }, { type: 'VARIABLE', key: 'HOURS' }, { type: 'OPERATOR', name: 'MORE' }, { type: 'NUMBER', value: '1' }, { type: 'COMMA' }, { type: 'NUMBER', value: rate }, { type: 'COMMA' }, { type: 'NUMBER', value: '0' }, { type: 'CLOSE' }, { type: 'OPERATOR', name: 'TIMES' }, { type: 'VARIABLE', key: 'HOURS' }];
    expect((await payrollApi.setAttendanceItem(client, 'OVERTIME', null, { expected_version: 0, formula })).error).toBeUndefined();
    const entered = await client.POST('/v1/payroll/runs/{run_id}/entries', { params: { path: { run_id: run.id } }, body: { employee_id: person, kind: 'OVERTIME', overtime_minutes: 120 } });
    expect(entered.error).toBeUndefined();
    await payrollApi.calculate(client, run.id);
    const line = db.payslips.get(run.id)!.find(({ employee_id }) => employee_id === person)!.lines.find(({ code }) => code === 'OVERTIME')!;
    return { run, client, person, line };
  }
  async function overtime(rate: string) {
    const { run, client, person, line } = await paid(rate);
    renderScreen(<PayslipPage runId={run.id} employeeId={person} />, { client, permissions: ALL });
    const block = (await screen.findByText(/^(حُسب بالمعادلة|المعادلة)$/)).closest<HTMLElement>('[data-line-formula]')!;
    return { line, block };
  }

  it('the payslip has the formula and its values, and not the steps of the usual hour', async () => {
    const { line, block } = await overtime('900');
    expect(line).toMatchObject({ amount: 180_000, overtime: { whole_formula: true, hour_amount: 90_000 } });
    expect(plain(block.textContent)).toContain('إذا(عدد الساعات > 1، 900، 0) × عدد الساعات');
    expect(within(block).getByRole('definition')).toHaveTextContent('2');
    expect(screen.queryByText('كيف حُسب العمل الإضافي')).toBeNull();
    // `hour_amount` is an average here, so it is never shown as what an hour pays.
    expect(document.body.textContent).not.toContain('900.00');
    expect(block.querySelector('[data-limited]')).toBeNull();
  });

  it('the run table has the hours alone, and the list of his entries nothing of the usual price of an hour', async () => {
    // Not 900: that is also the annuities share of the same person.
    const { run, client, person } = await paid('910');
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL });
    const row = await waitFor(() => {
      const found = document.querySelector<HTMLElement>(`tr[data-employee="${person}"]`);
      expect(found).toHaveTextContent('1,820.00');
      return found!;
    }, { timeout: 10_000 });
    expect(row).toHaveTextContent('2:00');
    expect(row.textContent).not.toMatch(/×|(?<![\d,])910\.00/);
    await user.click(row.querySelector<HTMLElement>('th button')!);
    const drawer = await screen.findByRole('dialog');
    expect(drawer.textContent).not.toMatch(/قيمة ساعة العمل الإضافي|(?<![\d,])910\.00/);
  });

  it('a result below the law is raised, and the line says so', async () => {
    const { line, block } = await overtime('1');
    expect(line.formula?.raised_to).toBe(line.amount);
    expect(line.amount).toBeGreaterThan(200);
    expect(block.querySelector('[data-limited]')).toHaveTextContent(/^أعطت المعادلة أقل من الحد الأدنى النظامي عن هذه الساعات، فاحتُسب هذا الحد/);
  });
});

describe('a base that gives nothing for somebody who has no such day this month', () => {
  const withBases = async (stops: boolean, locked = false) => {
    const { run, slip, client } = await setup(DOUBLE);
    if (locked) run.status = 'LOCKED';
    const rule = { sentence: { ar: '((الراتب الأساسي − 9000) ÷ أيام الشهر) × عدد الأيام', en: '((Basic salary − 9000) ÷ Days of the month) × Number of days' }, values: [] };
    slip.facts.attendance = {
      ...slip.facts.attendance!,
      rates: { monthly_wage: 0, hours_in_day_minutes: 480, ...slip.facts.attendance?.rates, bases: { ABSENCE: { monthly: '0', rule, problem: 'BELOW_ZERO' }, LATE: { monthly: '8000', rule } } } as unknown as NonNullable<NonNullable<typeof slip.facts.attendance>['rates']>,
    };
    if (stops) slip.facts.formula_stops = [{ code: 'ABSENCE', name_ar: 'خصم الغياب', name_en: 'Absence', problem: 'BELOW_ZERO', text_ar: 'x', text_en: 'x' }];
    renderScreen(<PayslipPage runId={run.id} employeeId={slip.employee_id} />, { client, permissions: ALL });
    await screen.findByText('حُسب بالمعادلة');
  };

  it('is said with its formula and the reason, and only of the item it is about', async () => {
    await withBases(false);
    const block = document.querySelector<HTMLElement>('[data-base-problems]')!;
    expect(within(block).getAllByRole('listitem')).toHaveLength(1);
    expect(plain(block.textContent)).toContain('نتيجة المعادلة أقل من صفر.');
    expect(plain(block.textContent)).toContain('الراتب الأساسي − 9000');
    // The rates are kept with the payslip: only a calculation before the lock takes the corrected formula.
    expect(block).toHaveTextContent('صحّح المعادلة في «مكونات الراتب» وأعد حساب المسير قبل إقفاله. وإن تغيّر شيء من هذه في حضور هذا الشهر بعد الإقفال');
  });

  it('of a locked run: nothing is promised for this month any more', async () => {
    await withBases(false, true);
    const block = document.querySelector<HTMLElement>('[data-base-problems]')!;
    expect(block).toHaveTextContent('إن تغيّر شيء من هذه في حضور هذا الشهر فلن يُحسب مبلغ التغيير، وتسوّيه يدويًا.');
    expect(block).not.toHaveTextContent('صحّح المعادلة');
  });

  it('is not said twice when the month stopped for it', async () => {
    await withBases(true);
    expect(document.querySelector('[data-base-problems]')).toBeNull();
  });
});

describe('housing, when the formula gives less than the contract', () => {
  const NOTHING: FormulaPart[] = [{ type: 'VARIABLE', key: 'FIXED_AMOUNT' }, { type: 'OPERATOR', name: 'TIMES' }, { type: 'NUMBER', value: '0' }];

  it('says on the payslip that the amount of the contract was paid', async () => {
    const { run, slip, client } = await setup(NOTHING, 'HOUSING');
    const line = slip.lines.find(({ code }) => code === 'HOUSING')!;
    expect(line.amount).toBeGreaterThan(0);
    expect(line.formula).toMatchObject({ raised_to: line.amount });
    renderScreen(<PayslipPage runId={run.id} employeeId={slip.employee_id} />, { client, permissions: ALL });
    const said = await screen.findByText(/أعطت المعادلة أقل من بدل السكن في العقد عن أيام هذا الشهر، فصُرف ما في العقد/);
    expect(said.textContent).toContain((line.amount / 100).toLocaleString('en', { minimumFractionDigits: 2 }));
    expect(said.closest('[data-line-formula]')).not.toBeNull();
  });

  it('says it in the drawer of the amount too', async () => {
    const { run, slip, client } = await setup(NOTHING, 'HOUSING');
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL, locale: 'en' });
    const row = await waitFor(() => {
      const found = document.querySelector<HTMLElement>(`tr[data-employee="${slip.employee_id}"]`);
      expect(found).not.toBeNull();
      return found!;
    }, { timeout: 10_000 });
    await user.click(row.querySelector<HTMLElement>('th button')!);
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /Housing/ }));
    const amount = within(await screen.findByRole('dialog', { name: /Housing/ }));
    expect(amount.getByText(/The formula gave less than the housing allowance of the contract/)).toBeInTheDocument();
  });

  it('says nothing of it when the formula gives the amount of the contract or more', async () => {
    const { run, slip, client } = await setup(DOUBLE, 'HOUSING');
    renderScreen(<PayslipPage runId={run.id} employeeId={slip.employee_id} />, { client, permissions: ALL });
    await screen.findByText('حُسب بالمعادلة');
    expect(document.querySelector('[data-limited]')).toBeNull();
  });
});

describe('a formula that could not be worked out', () => {
  it('has its reason in the drawer of the amount, and no source that is not true', async () => {
    // More than some of them earn, so that the others still have a line and the table its column.
    const some = (limit: number): FormulaPart[] => [{ type: 'VARIABLE', key: 'BASIC_SALARY' }, { type: 'OPERATOR', name: 'MINUS' }, { type: 'NUMBER', value: String(limit) }];
    const probe = await setup(some(0));
    const wages = probe.slips.flatMap(({ lines }) => lines.filter(({ code }) => code === 'TRANSPORT').map(({ amount }) => amount / 100)).sort((a, b) => a - b);
    const { run, slips, client } = await setup(some(wages.at(-1)! - 1));
    const slip = slips.find(({ warnings }) => warnings.includes('FORMULA_STOPPED'))!;
    // The grouped table: wide screen, in the frame of payroll.
    vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
    const { user } = renderScreen(<ThemeScopeProvider value="payroll"><PayrollRunPage runId={run.id} /></ThemeScopeProvider>, { client, permissions: ALL, locale: 'en' });
    const row = await waitFor(() => {
      const found = document.querySelector<HTMLElement>(`tr[data-employee="${slip.employee_id}"]`);
      expect(found).not.toBeNull();
      return found!;
    }, { timeout: 10_000 });
    await user.click(within(row).getByRole('button', { name: /Transport/ }));
    const drawer = within(await screen.findByRole('dialog', { name: /Transport/ }));
    expect(drawer.getByText('The result of the formula is below zero for this employee.')).toBeInTheDocument();
    expect(drawer.queryByText('Source')).toBeNull();
    expect(drawer.queryByText(/by hand/i)).toBeNull();
  });

  it('is said on the payslip with its reason, and nothing is paid of it', async () => {
    const { run, slip, client } = await setup(BELOW);
    expect(slip.lines.some(({ code }) => code === 'TRANSPORT')).toBe(false);
    renderScreen(<PayslipPage runId={run.id} employeeId={slip.employee_id} />, { client, permissions: ALL });
    expect(await screen.findByText(/تعذّر حساب بدل بمعادلته لهذا الموظف/)).toBeInTheDocument();
    expect(screen.getByText(/نتيجة المعادلة أقل من صفر لهذا الموظف/)).toBeInTheDocument();
  });

  it('stops the run from being sent, and leads to the formula', async () => {
    const { run, client } = await setup(BELOW);
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL, locale: 'en' });
    await screen.findByText('The run cannot be sent for approval yet.', {}, { timeout: 10_000 });
    await user.click(screen.getByRole('button', { name: 'Show employees' }));
    const panel = within(await screen.findByRole('dialog', { name: 'Who stops the run from being sent' }));
    expect(panel.getAllByText(/The formula of these allowances cannot be worked out for him/).length).toBeGreaterThan(0);
    expect(panel.getAllByRole('link', { name: 'Open the allowances and their formulas' })[0]).toHaveAttribute('href', '/admin/settings/pay-components?tab=allowances');
    expect(panel.queryByText(/take back what he was overpaid/)).toBeNull();
  });

  it('in a reopened run only his data help, so there is no way to the formula', async () => {
    const { run, client } = await setup(BELOW);
    run.reopen_count = 1;
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL, locale: 'en' });
    await screen.findByText('The run cannot be sent for approval yet.', {}, { timeout: 10_000 });
    await user.click(screen.getByRole('button', { name: 'Show employees' }));
    const panel = within(await screen.findByRole('dialog', { name: 'Who stops the run from being sent' }));
    expect(panel.getAllByText(/keeps the formula it was approved with/).length).toBeGreaterThan(0);
    expect(panel.queryByRole('link', { name: 'Open the allowances and their formulas' })).toBeNull();
  });
});
