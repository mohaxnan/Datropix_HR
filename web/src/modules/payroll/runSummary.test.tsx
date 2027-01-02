import type { Schemas } from '@datropix/api-client';
import { screen, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { setDetails } from '@/mocks/payrollDetailsMock';
import { peopleShares } from '@/mocks/payrollExportMock';
import { calculate, createPayrollDb, createPayrollHandlers, runSummaryOf } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from './PayrollRunPage';
import { formatSar } from './payrollModel';
import { itemsByGroup, summaryGroupOf, summaryProblemOf, useRunSummary } from './RunSummary';
import { ReportState } from './run/RunReport';
import { openSummary } from './run/runPageTestKit';

vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.employeeRead]);
const SUMMARY = '/v1/payroll/runs/:runId/summary';
const OPEN = 'عرض تقرير الرواتب';

function setup({ extra = [] as RequestHandler[], firstRun = false } = {}) {
  const people = createPeopleDb({ count: 4 });
  const payroll = createPayrollDb({ people });
  const run = payroll.runs.find(({ status }) => status === 'DRAFT')!;
  calculate(payroll, run);
  if (firstRun) payroll.runs.filter(({ id }) => id !== run.id).forEach((other) => Object.assign(other, { status: 'APPROVED' }));
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  return { client, payroll, run, summary: () => runSummaryOf(payroll, run, payroll.payslips.get(run.id)!) };
}

const failWith = (status: number, code: string, details: Array<{ field: string; code: string }> = []) =>
  http.get(`*${SUMMARY}`, () => HttpResponse.json({ error: { code, message: 'x', request_id: 'r-1', details } }, { status }));

/** The figure as the page prints it (Latin digits, kept left-to-right). */
const sar = (halalas: number, signed = false) => formatSar(halalas, { signed });

/** What stands in the report, on its own: the page opens it from its button. */
function Panel({ run, outdated }: { run: Parameters<typeof useRunSummary>[0]; outdated: boolean }) {
  return <ReportState summary={useRunSummary(run)} outdated={outdated} />;
}

beforeEach(() => window.history.replaceState(null, '', '/payroll/runs/x'));

describe('the run summary on the run page (T-0244 S1)', () => {
  it('shows the totals, the items by group, the payment methods and the change since the last locked run', async () => {
    const api = setup();
    const slips = api.payroll.payslips.get(api.run.id)!;
    setDetails(api.payroll.people, slips[0]!.employee_id, { salary_destination: 'CASH' });
    const data = { ...api.summary(), ...peopleShares(api.payroll, api.run, slips) };
    expect(data.previous).not.toBeNull();
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    const report = await openSummary(user);

    // The two figures are of the people who are paid, each beside the last locked run.
    const figure = (key: string) => document.querySelector(`[data-report-figure="${key}"]`)!;
    expect(figure('cost')).toHaveTextContent(sar(data.net_plus_employer!));
    expect(figure('net')).toHaveTextContent(sar(data.in_run!.net));
    expect(figure('net')).toHaveTextContent(/[+−]?\d+\.\d% مقارنة بـ /);
    expect(document.querySelector('[data-report-count="paid"]')).toHaveTextContent(String(data.counts.included));
    expect(document.querySelector('[data-report-count="left_out"]')).toBeNull();

    // Every item the server sent, in the card of its group, with the people who have it; the total is the server's.
    const card = (group: string) => document.querySelector<HTMLElement>(`[data-summary-group="${group}"]`)!;
    for (const { group, items } of itemsByGroup(data.by_item)) {
      const place = card(group === 'EMPLOYER' ? 'GOSI' : group);
      for (const item of items) {
        // The only share of the company stands under the title of its card with its short name.
        const name = group === 'EMPLOYER' && items.length === 1 ? 'حصة المنشأة' : item.name_ar;
        const line = within(place).getAllByRole('listitem').find((one) => one.textContent!.startsWith(name))!;
        expect(line).toHaveTextContent(sar(item.amount));
        expect(line).toHaveTextContent(item.employee_count === 1 ? 'موظف واحد' : item.employee_count === 2 ? 'موظفان' : String(item.employee_count));
      }
    }
    expect(card('FIXED_PAY').querySelector('[data-summary-total]')).toHaveTextContent(sar(data.totals.fixed_pay));
    expect(card('ADDITION').querySelector('[data-summary-total]')).toHaveTextContent(sar(data.totals.additions));
    expect(card('DEDUCTION').querySelector('[data-summary-total]')).toHaveTextContent(sar(data.totals.deductions));
    expect(card('GOSI').querySelector('[data-summary-total]')).toHaveTextContent(sar(data.totals.employer + data.by_item.find(({ code }) => code === 'GOSI_EMPLOYEE')!.amount));

    const methods = within(report.getByRole('region', { name: 'طريقة الدفع' }));
    // Whoever is paid in cash is not called "no bank account" (F8); the two together are the server's row.
    const cash = data.by_salary_destination.find(({ destination }) => destination === 'CASH')!;
    const [transfer, none] = ['BANK_TRANSFER', 'NO_BANK_ACCOUNT'].map((method) => data.by_payment_method.find((one) => one.method === method)!);
    expect(cash.people).toBeGreaterThan(0);
    for (const [label, net] of [['تحويل بنكي', transfer!.net], ['نقدًا', cash.net], ['لا حساب بنكي مسجل', none!.net - cash.net]] as const)
      expect(methods.getByRole('row', { name: new RegExp(`^${label}`) })).toHaveTextContent(sar(net));
    expect(methods.getByRole('row', { name: /^الإجمالي/ })).toHaveTextContent(sar(data.totals.net));

    const compare = within(screen.getByRole('region', { name: 'المقارنة بآخر مسير مقفل' }));
    const net = compare.getByRole('row', { name: /^صافي الرواتب/ });
    expect(net).toHaveTextContent(sar(data.previous!.totals.net));
    expect(net).toHaveTextContent(sar(data.change!.net, true));
    // The raise of one employee: up, said in words too.
    expect(data.change!.net).toBeGreaterThan(0);
    expect(within(net).getByText('زيادة')).toHaveClass('sr-only');
    expect(compare.getByText('تغيّرت رواتبهم').nextSibling).toHaveTextContent(String(data.change!.people_changed));
    expect(compare.getByText('جدد في هذا المسير').nextSibling).toHaveTextContent(String(data.change!.people_new));
  });

  it('says it is the first run when there is no locked run before it', async () => {
    const api = setup({ firstRun: true });
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    await openSummary(user);
    expect(await screen.findByText(/هذا أول مسير لهذه المنشأة/)).toBeInTheDocument();
    expect(screen.queryByRole('row', { name: /^صافي الرواتب/ })).toBeNull();
  });

  it('is not there at all for a reader the server refuses (403)', async () => {
    const api = setup({ extra: [failWith(403, 'FORBIDDEN')] });
    renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    expect(await screen.findByRole('region', { name: 'إجماليات المسير' })).toBeInTheDocument();
    // Give the summary call its answer, then look.
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByRole('button', { name: OPEN })).toBeNull();
  });

  it('is not shown for a run that was never calculated', async () => {
    const people = createPeopleDb({ count: 2 });
    const payroll = createPayrollDb({ people });
    const run = payroll.runs.find(({ status }) => status === 'DRAFT')!;
    const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
    renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
    expect(await screen.findByText(/احسب/, { selector: '[role="status"]' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: OPEN })).toBeNull();
  });

  it('renders the items the server sends as they are, also a merged "other" one', async () => {
    const api = setup();
    const data = api.summary();
    const merged: Schemas['RunSummary'] = {
      ...data,
      by_item: [
        ...data.by_item.filter((item) => item.group === 'FIXED_PAY'),
        { code: 'OTHER', kind: 'EARNING', group: 'ADDITION', name_ar: 'بنود أخرى', name_en: 'Other items', amount: 12_345, employee_count: 3 },
      ],
    };
    const client = createMockApiClient([http.get(`*${SUMMARY}`, () => HttpResponse.json(merged))]);
    renderScreen(<Panel run={api.run} outdated={false} />, { client });
    const line = (await screen.findByText(/^بنود أخرى/, { selector: 'li span' })).closest('li')!;
    expect(line).toHaveTextContent('123.45');
    expect(line).toHaveTextContent('3 موظفين');
  });

  const showReport = (data: Schemas['RunSummary']) =>
    renderScreen(<Panel run={setup().run} outdated={false} />, { client: createMockApiClient([http.get(`*${SUMMARY}`, () => HttpResponse.json(data))]) });
  const ring = (group: string) => document.querySelector<HTMLElement>(`[data-summary-group="${group}"]`)!;

  it('every ring without an item says which part is empty', async () => {
    showReport({ ...setup().summary(), by_item: [] });
    for (const text of ['لا توجد مستحقات في هذا المسير.', 'لا توجد إضافات في هذا المسير.', 'لا توجد استقطاعات في هذا المسير.', 'لا توجد تأمينات في هذا المسير.'])
      expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it('a million and more is short, and whole at the focus, at a tap and for a screen reader', async () => {
    const data = setup().summary();
    const basic = data.by_item.find(({ code }) => code === 'BASIC')!;
    const { user } = showReport({ ...data, by_item: [{ ...basic, amount: 123_456_789 }], totals: { ...data.totals, fixed_pay: 123_456_789, net: 234_567_891 } });
    const amounts = await within(await screen.findByRole('region', { name: 'المستحقات' })).findAllByRole('button', { name: '1,234,567.89' });
    // In the middle of the ring and in its list.
    expect(amounts).toHaveLength(2);
    expect(amounts[1]).toHaveTextContent('1.2M');
    expect(screen.getByText(/^المبالغ المختصرة، مثل 1\.2M/)).toBeInTheDocument();
    await user.click(amounts[1]!);
    expect(await screen.findByRole('tooltip')).toHaveTextContent('1,234,567.89');
    expect(within(screen.getByRole('region', { name: 'طريقة الدفع' })).getByRole('row', { name: /^الإجمالي/ })).toHaveTextContent('2.3M');
    // The two figures on top are never short.
    expect(document.querySelector('[data-report-figure="net"]')).not.toHaveTextContent('M');
  });

  it('the largest item comes first, equal ones by name; a very small one still has a piece that is seen', async () => {
    const data = setup().summary();
    const basic = data.by_item.find(({ code }) => code === 'BASIC')!;
    const item = (code: string, name_ar: string, amount: number) => ({ ...basic, code, name_ar, amount });
    showReport({ ...data, by_item: [item('A', 'صغير', 1), item('B', 'ياء', 50_000), item('C', 'ألف', 50_000), item('D', 'الأكبر', 900_000)] });
    await screen.findByText(/^الأكبر/, { selector: 'li span' });
    expect(within(ring('FIXED_PAY')).getAllByRole('listitem').map((one) => one.textContent!.split(' ')[0])).toEqual(['الأكبر', 'ألف', 'ياء', 'صغير']);
    const pieces = [...ring('FIXED_PAY').querySelectorAll('circle title')].map((title) => ({ text: title.textContent, length: Number(title.parentElement!.getAttribute('stroke-dasharray')!.split(' ')[0]) }));
    expect(pieces.at(-1)!.text).toBe('صغير: 0.01');
    expect(pieces.at(-1)!.length).toBeGreaterThan(0.5);
    // No larger than it takes to be seen: the ring would not be true.
    expect(pieces.at(-1)!.length).toBeLessThan(1);
  });
});

describe('the run summary states', () => {
  const run = { id: '90000000-0000-4000-8000-000000000001', calculated_at: '2026-12-01T00:00:00Z' };

  it('asks to calculate first on 409 NOT_CALCULATED', async () => {
    const client = createMockApiClient([failWith(409, 'CONFLICT', [{ field: 'status', code: 'NOT_CALCULATED' }])]);
    renderScreen(<Panel run={run} outdated={false} />, { client });
    expect(await screen.findByText('احسب المسير أولًا ليظهر ملخصه.')).toBeInTheDocument();
  });

  it('says the run is gone on 404', async () => {
    const client = createMockApiClient([failWith(404, 'NOT_FOUND')]);
    renderScreen(<Panel run={run} outdated={false} />, { client });
    expect(await screen.findByText(/لم نجد هذا المسير/)).toBeInTheDocument();
  });

  it('offers a retry after an error, and shows the summary when it comes', async () => {
    const api = setup();
    let calls = 0;
    const flaky = http.get(`*${SUMMARY}`, () => {
      calls += 1;
      return calls === 1
        ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 })
        : HttpResponse.json(api.summary());
    });
    const { user } = renderScreen(<Panel run={api.run} outdated={false} />, { client: createMockApiClient([flaky]) });
    expect(await screen.findByRole('alert')).toHaveTextContent('تعذّر تحميل ملخص المسير.');
    await user.click(screen.getByRole('button', { name: 'حاول مرة أخرى' }));
    expect(await screen.findByRole('region', { name: 'طريقة الدفع' })).toBeInTheDocument();
    expect(calls).toBe(2);
  });

  it('shows only the totals and counts to an approval party the server withholds the breakdown from', async () => {
    const api = setup();
    const data = api.summary();
    const withheld: Schemas['RunSummary'] = { ...data, breakdown_withheld: true, by_item: [], by_payment_method: [], in_run: null, net_plus_employer: null, previous: null, change: null };
    const client = createMockApiClient([http.get(`*${SUMMARY}`, () => HttpResponse.json(withheld))]);
    renderScreen(<Panel run={api.run} outdated={false} />, { client });
    const totals = within(await screen.findByRole('region', { name: 'الإجماليات' }));
    expect(totals.getByText('إجمالي الخصومات').nextSibling).toHaveTextContent(sar(data.totals.deductions));
    expect(document.querySelector('[data-report-figure="net"]')).toHaveTextContent(sar(data.totals.net));
    // The cost is a figure of the payroll right: the server left it out.
    expect(document.querySelector('[data-report-figure="cost"]')).toBeNull();
    expect(document.querySelector('[data-summary-group]')).toBeNull();
    expect(screen.getByText('التفاصيل تظهر لمن لديه صلاحية الرواتب فقط.')).toBeInTheDocument();
    // No item list, no payment methods, and no comparison block (not even "first run").
    expect(screen.queryByRole('region', { name: 'طريقة الدفع' })).toBeNull();
    expect(screen.queryByRole('region', { name: 'المقارنة بآخر مسير مقفل' })).toBeNull();
    expect(screen.queryByText(/هذا أول مسير/)).toBeNull();
  });

  it('warns that the figures are old when the run changed after the calculation', async () => {
    const api = setup();
    const client = createMockApiClient([http.get(`*${SUMMARY}`, () => HttpResponse.json(api.summary()))]);
    renderScreen(<Panel run={api.run} outdated />, { client });
    expect(await screen.findByText(/هذه الأرقام من قبل آخر تغيير/)).toBeInTheDocument();
  });

  it('reads in English, left to right', async () => {
    const api = setup();
    const client = createMockApiClient([http.get(`*${SUMMARY}`, () => HttpResponse.json(api.summary()))]);
    renderScreen(<Panel run={api.run} outdated={false} />, { client, locale: 'en' });
    expect(await screen.findByRole('region', { name: 'Payment method' })).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Compared with the last locked run' })).toBeInTheDocument();
    expect(document.documentElement.dir).toBe('ltr');
  });
});

describe('run summary model', () => {
  const item = (over: Partial<Schemas['RunColumn']>): Schemas['RunColumn'] => ({
    code: 'X',
    kind: 'EARNING',
    name_ar: 'س',
    name_en: 'X',
    amount: 1,
    employee_count: 1,
    ...over,
  });

  it('keeps the server group, and without one goes by kind (an earning is never guessed to be salary)', () => {
    expect(summaryGroupOf(item({ group: 'FIXED_PAY' }))).toBe('FIXED_PAY');
    expect(summaryGroupOf(item({ group: undefined }))).toBe('EARNING');
    expect(summaryGroupOf(item({ group: undefined, kind: 'DEDUCTION' }))).toBe('DEDUCTION');
    expect(summaryGroupOf(item({ group: undefined, kind: 'EMPLOYER' }))).toBe('EMPLOYER');
  });

  it('orders the groups and drops the empty ones', () => {
    const groups = itemsByGroup([item({ group: 'DEDUCTION', code: 'D' }), item({ group: 'FIXED_PAY', code: 'B' }), item({ group: 'DEDUCTION', code: 'E' })]);
    expect(groups.map(({ group, items }) => [group, items.map(({ code }) => code)])).toEqual([
      ['FIXED_PAY', ['B']],
      ['DEDUCTION', ['D', 'E']],
    ]);
  });

  it('the salary items stand in the order of the table (T-0278)', () => {
    const came = ['OTHER', 'PHONE', 'X1', 'TRANSPORT', 'HOUSING', 'BASIC'].map((code) => item({ group: 'FIXED_PAY', code }));
    expect(itemsByGroup(came)[0]!.items.map(({ code }) => code)).toEqual(['BASIC', 'HOUSING', 'TRANSPORT', 'PHONE', 'X1', 'OTHER']);
  });

  it('maps failures to what the panel shows', () => {
    const failure = (kind: 'denied' | 'error', code: string, details: Array<{ field: string; code: string }> = []) => ({ kind, code, requestId: null, details });
    expect(summaryProblemOf(failure('denied', 'FORBIDDEN'))).toBe('hidden');
    expect(summaryProblemOf(failure('error', 'NOT_FOUND'))).toBe('notFound');
    expect(summaryProblemOf(failure('error', 'CONFLICT', [{ field: 'status', code: 'NOT_CALCULATED' }]))).toBe('notCalculated');
    expect(summaryProblemOf(failure('error', 'INTERNAL'))).toBe('failed');
  });
});
