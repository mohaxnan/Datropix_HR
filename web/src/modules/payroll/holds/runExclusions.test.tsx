import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers, runSummaryOf } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { holdFor, leaveOut, withhold } from '@/mocks/salaryHoldsMock';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import type { PayLine } from '../payrollTypes';
import { holdsApi } from './holdsApi';
import { openLeftOut, queryLeftOut } from '../run/runPageTestKit';

// The people a calculated run does not pay, on the run page (T-0244 S7), against the mock of exclusions.rs.
vi.setConfig({ testTimeout: 30_000 });

const PAYROLL = [PERMISSION.payrollRunRead, PERMISSION.payrollRunManage];
const HR = grantedPermissions([...PAYROLL, PERMISSION.employeeRead]);
const EXCLUSIONS = '*/v1/payroll/runs/:runId/exclusions';

function setup({ extra = [] as RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const payroll = createPayrollDb({ people });
  const run = payroll.runs.find(({ status }) => status === 'DRAFT')!;
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  calculate(payroll, run);
  // Not the first employee: he is the signed-in user, who never holds his own salary.
  const [a, b, c] = payroll.payslips
    .get(run.id)!
    .map((slip) => people.employees.find(({ id }) => id === slip.employee_id)!)
    .filter(({ id }) => id !== people.employees[0]!.id);
  return { payroll, run, client, a: a!, b: b!, c: c!, show: (permissions = HR, locale: 'ar' | 'en' = 'en') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }) };
}

const region = (name: RegExp | string) => screen.findByRole('region', { name }, { timeout: 10_000 });

/** The page with the panel of the people it leaves out open. */
type Show = ReturnType<typeof setup>['show'];
async function open(show: Show, ...args: Parameters<Show>) {
  const view = show(...args);
  await openLeftOut(view.user);
  return view;
}

beforeEach(() => window.history.replaceState(null, '', '/payroll/runs/x'));

describe('employees the run does not pay (T-0244 S7)', () => {
  it('groups them by reason with counts and a short explanation, each with the place to put it right', async () => {
    const api = setup();
    leaveOut(api.payroll, api.run.id, api.a.id, 'NO_CONTRACT');
    leaveOut(api.payroll, api.run.id, api.b.id, 'CONTRACT_ENDED');
    leaveOut(api.payroll, api.run.id, api.c.id, 'NET_NEGATIVE');
    await open(api.show);

    const list = within(await screen.findByRole('dialog', { name: '3 employees this run does not pay' }));
    const groups = [...document.querySelectorAll('[data-exclusion-reason]')].map((node) => node.getAttribute('data-exclusion-reason'));
    // The server's order of the reasons.
    expect(groups).toEqual(['NO_CONTRACT', 'CONTRACT_ENDED', 'NET_NEGATIVE']);

    const noContract = within(list.getByRole('region', { name: 'No contract for the month (1)' }));
    expect(noContract.getByText('No contract covers this month. Add or correct his contract.')).toBeVisible();
    expect(noContract.getByRole('link', { name: `Open the contracts (${api.a.full_name_en})` })).toHaveAttribute('href', `/people/employees/${api.a.id}?tab=contract`);

    const ended = within(list.getByRole('region', { name: 'Contract ended before the month (1)' }));
    expect(ended.getByText(/Renew the contract, or settle his end of service/)).toBeVisible();

    const negative = within(list.getByRole('region', { name: 'Deductions above the pay (1)' }));
    expect(negative.getByRole('link', { name: /^Open the payslip/ })).toHaveAttribute('href', `/payroll/runs/${api.run.id}/payslips/${api.c.id}`);
    const slip = api.payroll.payslips.get(api.run.id)!.find(({ employee_id }) => employee_id === api.c.id)!;
    expect(negative.getByText(/^Net:/).parentElement).toHaveTextContent(formatSar(slip.net_amount));
    // No hold, no held figure (held_amount null).
    expect(negative.queryByText(/^Kept back by a court order:/)).toBeNull();

    // The summary counts the same people.
    expect(runSummaryOf(api.payroll, api.run, api.payroll.payslips.get(api.run.id)!).counts.left_out).toBe(3);
  });

  it('a held employee is listed once with SALARY_HELD and a link to the hold in his file', async () => {
    const api = setup();
    await holdsApi.hold(api.client, api.a.id, {
      reason_code: 'COURT_ORDER',
      document_reference: '44/1447',
      debt_kind: 'NAFAQA',
      from_month: api.run.month,
      share_bp: 5000,
      reason: 'Order of the enforcement court',
    });
    calculate(api.payroll, api.run);
    // The calculation's own hold line: the reason SALARY_HELD needs the whole net kept, which the half rarely leaves.
    expect(holdFor(api.payroll, api.a.id, api.run.month)).toBeDefined();
    leaveOut(api.payroll, api.run.id, api.a.id, 'SALARY_HELD');
    await open(api.show);
    const held = within(await region('Salary held by court order (1)'));
    expect(held.getByText(/A court-order hold kept back his whole net/)).toBeVisible();
    expect(held.getByRole('link', { name: /^Open the hold/ })).toHaveAttribute('href', `/people/employees/${api.a.id}?tab=pay`);
    // The figure is the payslip's net, named so (u811-1).
    const slip = api.payroll.payslips.get(api.run.id)!.find(({ employee_id }) => employee_id === api.a.id)!;
    expect(held.getByText(/^Net:/)).toHaveTextContent(formatSar(slip.net_amount));
    // Beside it, what the hold kept back of the payslip (u811-17).
    const kept = slip.lines.filter((line) => line.code === 'SALARY_HELD').reduce((sum, line) => sum + line.amount, 0);
    expect(kept).toBeGreaterThan(0);
    expect(held.getByText(/^Kept back by a court order:/)).toHaveTextContent(formatSar(kept));
    // Once: one reason per person.
    expect(held.getAllByRole('listitem')).toHaveLength(1);
    expect(await screen.findByRole('dialog', { name: 'One employee this run does not pay' })).toBeVisible();
  });

  it('marks a held salary given back by a correction, and a held row with nothing kept says so (#842, u859-1)', async () => {
    let answer: Record<string, unknown> = {};
    const api = setup({ extra: [http.get(EXCLUSIONS, () => HttpResponse.json(answer))] });
    const facts = (person: typeof api.a) => ({
      employee_id: person.id,
      employee_code: person.employee_code,
      full_name_ar: person.full_name_ar,
      full_name_en: person.full_name_en,
      job_title_ar: null,
      job_title_en: null,
      nationality: 'SAU',
      org_unit_name_ar: null,
      org_unit_name_en: null,
      payment_method: 'BANK_TRANSFER',
    });
    const row = (person: typeof api.a, held_amount: number | null, given_back: boolean) => ({
      employee: facts(person),
      hold_id: '92000000-0000-4000-8000-000000000001',
      net_amount: 0,
      held_amount,
      given_back,
    });
    answer = {
      run_id: api.run.id,
      month: api.run.month,
      status: api.run.status,
      total: 2,
      groups: [{ reason: 'SALARY_HELD', count: 2, people: [row(api.a, 450_000, true), row(api.b, null, false)] }],
    };
    const view = await open(api.show);
    const held = within(await region('Salary held by court order (2)'));
    const [back, unknown] = held.getAllByRole('listitem');

    // Given back: the badge and what it means, beside the figure the run kept.
    expect(within(back!).getByText('Given back by a correction')).toBeVisible();
    expect(within(back!).getByText(/^The court order was cancelled: what was kept back is now a correction of this month/)).toBeVisible();
    expect(within(back!).getByText(/^Kept back by a court order:/)).toHaveTextContent(formatSar(450_000));

    // Not given back, and no held figure: "Nothing held", no badge.
    expect(within(unknown!).queryByText('Given back by a correction')).toBeNull();
    const figure = unknown!.querySelector('[data-held-amount]')!;
    expect(figure).toHaveTextContent(/^Kept back by a court order: Nothing held$/);
    expect(unknown!.querySelector('[data-given-back]')).toBeNull();
    view.unmount();

    // In Arabic.
    await open(api.show, HR, 'ar');
    const arabic = within(await region('راتب محجوز بأمر قضائي (2)'));
    expect(arabic.getByText('رُدّ بتصحيح')).toBeVisible();
  });

  it('without the employee file, says that there is no way in instead of a dead link', async () => {
    const api = setup();
    leaveOut(api.payroll, api.run.id, api.a.id, 'NO_CONTRACT');
    await open(api.show, grantedPermissions(PAYROLL));
    const list = within(await screen.findByRole('dialog', { name: 'One employee this run does not pay' }));
    expect(list.queryByRole('link')).toBeNull();
    expect(list.getByText('You cannot open the place to fix it.')).toBeVisible();
  });

  it('in Arabic', async () => {
    const api = setup();
    leaveOut(api.payroll, api.run.id, api.a.id, 'NET_ZERO');
    leaveOut(api.payroll, api.run.id, api.b.id, 'NET_ZERO');
    await open(api.show, HR, 'ar');
    const list = within(await screen.findByRole('dialog', { name: 'موظفان لا يصرف لهما هذا المسير' }));
    expect(list.getByRole('region', { name: 'الحسميات تأخذ الراتب كله (2)' })).toBeVisible();
    expect(list.getAllByRole('link', { name: /^افتح القسيمة/ })).toHaveLength(2);
  });

  it('nothing when nobody is left out, when the reader may not see it, and a retry when it fails', async () => {
    const empty = setup();
    const first = empty.show();
    expect(await screen.findByRole('button', { name: 'View payroll report' })).toBeVisible();
    await waitFor(() => expect(queryLeftOut()).toBeNull());
    first.unmount();

    const refused = setup({
      extra: [http.get(EXCLUSIONS, () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: 'r', details: [] } }, { status: 403 }))],
    });
    leaveOut(refused.payroll, refused.run.id, refused.a.id, 'NO_CONTRACT');
    const second = refused.show();
    expect(await screen.findByRole('button', { name: 'View payroll report' })).toBeVisible();
    await waitFor(() => expect(queryLeftOut()).toBeNull());
    second.unmount();

    let fail = true;
    const flaky = setup({
      extra: [
        http.get(EXCLUSIONS, () =>
          fail ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined,
        ),
      ],
    });
    leaveOut(flaky.payroll, flaky.run.id, flaky.a.id, 'NO_CONTRACT');
    const { user } = await open(flaky.show);
    const box = within(await screen.findByRole('dialog', { name: 'Employees this run does not pay' }));
    // The region is there while it loads too: wait for the failure.
    expect(await box.findByText('The list of employees this run does not pay could not be loaded.')).toBeVisible();
    fail = false;
    await user.click(box.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByRole('dialog', { name: 'One employee this run does not pay' })).toBeVisible();
  });

  it('the mock, as holds::withhold: a whole-wage order of another debt keeps a third, and says it was limited', async () => {
    const api = setup();
    await holdsApi.hold(api.client, api.a.id, {
      reason_code: 'COURT_ORDER',
      document_reference: '7',
      debt_kind: 'OTHER',
      from_month: api.run.month,
      share_bp: 10_000,
      reason: 'Order of the enforcement court',
    });
    const lines: PayLine[] = [{ code: 'BASIC', kind: 'EARNING', amount: 900_000, quantity: null, unit: null, rate_bp: null }];
    expect(withhold(api.payroll, api.run, api.a.id, lines)).toBe(true);
    expect(lines.at(-1)).toMatchObject({ code: 'SALARY_HELD', kind: 'DEDUCTION', amount: 300_000 });
  });
});
