import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { addMockSettlement, createEosDb, createEosHandlers, decideSettlement, giveMockExit } from '@/mocks/eosHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { formatSar } from '@/modules/payroll/payrollModel';
import { renderScreen } from '@/test/fakeApi';
import { EosSettlementsPage } from '../EosSettlementsPage';
import { eosApi } from '../eosApi';
import { DEFAULT_ORDER, NO_FILTERS, nextOrder, panelCount, queryOf, withoutPanel } from './settlementFilters';

vi.setConfig({ testTimeout: 30_000 });
const { saveBlob } = vi.hoisted(() => ({ saveBlob: vi.fn() }));
vi.mock('@/modules/letters/lettersModel', async (original) => ({ ...(await original<object>()), saveBlob }));
afterEach(() => saveBlob.mockReset());

const LIST = '*/v1/eos/settlements';
const READ = [PERMISSION.employeeRead, PERMISSION.eosRead];
const ALL = [...READ, PERMISSION.eosManage, PERMISSION.eosExport, PERMISSION.eosExitManage, PERMISSION.eosExitRead];

/** Three settlements: an old draft, one overdue from an exit case, one paid. Every query of the list is kept. */
async function world({ locale = 'en' as 'ar' | 'en', may = ALL as readonly string[], count = 3 } = {}) {
  const people = createPeopleDb({ count: 8 });
  const loans = createLoansDb({ people });
  loans.loans.length = 0;
  const db = createEosDb({ loans });
  const days = ['2026-03-31', '2026-02-28', '2026-01-31'];
  for (let i = 0; i < count; i += 1) addMockSettlement(db, { employee_id: people.employees[i]!.id, termination_type: 'CONTRACT_END', last_working_day: days[i]! });
  const queries: URLSearchParams[] = [];
  const extra: RequestHandler[] = [];
  const handlers = [...createPeopleHandlers(people), ...createEosHandlers(db)];
  const server = createMockApiClient(handlers);
  if (count > 1) giveMockExit(db, db.settlements[1]!, { initiated_by: 'EMPLOYER', notice_owed_by: null, required: 0, given: 0 });
  if (count > 2) {
    await eosApi.submit(server, db.settlements[2]!.id);
    decideSettlement(db, db.settlements[2]!.id, 'APPROVED');
    await eosApi.recordPayment(server, db.settlements[2]!.id, { paid_on: '2026-02-01', method: 'BANK_TRANSFER', reference: 'TRF-1', idempotency_key: '11111111-1111-4111-8111-111111111111' });
  }
  const open = () =>
    renderScreen(<EosSettlementsPage />, {
      client: createMockApiClient([http.get(LIST, ({ request }) => void queries.push(new URL(request.url).searchParams)), ...extra, ...handlers]),
      permissions: grantedPermissions(may as typeof ALL),
      locale,
    });
  const name = (i: number) => people.employees[i]![locale === 'ar' ? 'full_name_ar' : 'full_name_en'];
  return { db, people, queries, extra, open, name, last: () => Object.fromEntries([...queries.at(-1)!].filter(([key]) => key !== 'limit')) };
}
const names = () => screen.getAllByRole('rowheader').map((cell) => within(cell).getByRole('link').textContent);

describe('the list of settlements (T-0290 W5)', () => {
  it('says whose it is, where it stands, whether it is paid, and how much; the newest first', async () => {
    const { open, name, people, db } = await world();
    open();
    await screen.findByRole('table', { name: 'End-of-service settlements' });
    expect(names()).toEqual([name(2), name(1), name(0)]);
    expect(screen.getByText('3 settlements')).toBeInTheDocument();
    const paid = screen.getByRole('row', { name: new RegExp(name(2)) });
    expect(paid).toHaveTextContent(people.employees[2]!.employee_code);
    expect(paid).toHaveTextContent('Confirmed');
    expect(paid).toHaveTextContent(/Paid/);
    expect(paid).toHaveTextContent(formatSar(db.settlements[2]!.net_amount));
    expect(screen.getByRole('row', { name: new RegExp(name(1)) })).toHaveTextContent('Past the last day to pay');
    expect(screen.getByRole('row', { name: new RegExp(name(0)) })).not.toHaveTextContent('Past the last day to pay');
    expect(within(paid).getByRole('link', { name: `View the settlement of ${name(2)}` })).toHaveAttribute('href', expect.stringContaining(db.settlements[2]!.id));
  });

  it('search, state and filters go to the server together; clearing the filters keeps the search', async () => {
    const { open, name, last, people } = await world();
    const { user } = open();
    await screen.findByRole('table');
    await user.type(screen.getByRole('searchbox'), people.employees[1]!.employee_code);
    await waitFor(() => expect(names()).toEqual([name(1)]));
    await user.click(screen.getByRole('button', { name: 'Filters' }));
    const panel = await screen.findByRole('dialog', { name: 'Filters' });
    await user.selectOptions(within(panel).getByLabelText('Payment'), 'NOT_PAID');
    expect(within(panel).getByText(/Drafts, cancelled settlements and those with a net of zero or less are found too/)).toBeInTheDocument();
    await user.selectOptions(within(panel).getByLabelText('Payment'), 'OVERDUE');
    expect(within(panel).getByText(/Only settlements of exit cases are found/)).toBeInTheDocument();
    await user.type(within(panel).getByLabelText('Last working day from'), '2026-02-01');
    await user.type(within(panel).getByLabelText('To'), '2026-01-01');
    await user.click(within(panel).getByRole('button', { name: 'Apply' }));
    expect(screen.getByRole('dialog')).toHaveTextContent('This date is before the start.');
    await user.clear(within(panel).getByLabelText('To'));
    await user.click(within(panel).getByRole('button', { name: 'Apply' }));
    await waitFor(() => expect(last()).toEqual({ q: people.employees[1]!.employee_code, overdue: 'true', last_day_from: '2026-02-01' }));
    await waitFor(() => expect(names()).toEqual([name(1)]));
    await user.click(screen.getByRole('button', { name: 'Draft' }));
    await waitFor(() => expect(last()).toMatchObject({ status: 'DRAFT', overdue: 'true' }));
    expect(screen.getByRole('button', { name: 'Filters (2)' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Clear the filters' }));
    await waitFor(() => expect(last()).toEqual({ q: people.employees[1]!.employee_code, status: 'DRAFT' }));
  });

  it('nothing found: says so and clears everything', async () => {
    const { open, last } = await world();
    const { user } = open();
    await screen.findByRole('table');
    await user.type(screen.getByRole('searchbox'), 'nobody of this name');
    expect(await screen.findByText('No settlements match these filters')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Clear the filters' }));
    expect(await screen.findByRole('table')).toBeInTheDocument();
    expect(last()).toEqual({});
    expect(screen.getByRole('searchbox')).toHaveValue('');
  });

  it('a heading sorts, and turns round when pressed again', async () => {
    const { open, last, name } = await world();
    const { user } = open();
    await screen.findByRole('table');
    await user.click(screen.getByRole('button', { name: /Last working day/ }));
    await waitFor(() => expect(last()).toEqual({ sort: 'LAST_WORKING_DAY', order: 'DESC' }));
    await waitFor(() => expect(names()).toEqual([name(0), name(1), name(2)]));
    expect(screen.getByRole('columnheader', { name: /Last working day/ })).toHaveAttribute('aria-sort', 'descending');
    await user.click(screen.getByRole('button', { name: /Last working day/ }));
    await waitFor(() => expect(names()).toEqual([name(2), name(1), name(0)]));
    // The name is what one reads, the number is what it sorts by (q1101-3).
    await user.click(screen.getByRole('button', { name: 'Sort by employee number' }));
    await waitFor(() => expect(last()).toEqual({ sort: 'EMPLOYEE', order: 'ASC' }));
  });

  it('the filters change while the file is prepared: says that it holds the earlier ones (q1101-2)', async () => {
    const { open, extra } = await world();
    let release = () => {};
    const held = new Promise<void>((done) => (release = done));
    extra.push(http.get(`${LIST}/xlsx`, async () => void (await held)));
    const { user } = open();
    await screen.findByRole('table');
    await user.click(screen.getByRole('button', { name: 'Download Excel' }));
    await user.click(screen.getByRole('button', { name: 'Draft' }));
    release();
    expect(await screen.findByText(/it holds what you had chosen before/)).toBeInTheDocument();
    expect(saveBlob).toHaveBeenCalledTimes(1);
    await user.click(screen.getByRole('button', { name: 'Confirmed' }));
    await waitFor(() => expect(screen.queryByText(/it holds what you had chosen before/)).toBeNull());
  });

  it('a place in the list that is gone: the list starts again and says so, until something else is asked (q1068-1)', async () => {
    const { open, extra, db, name } = await world();
    let first = 0;
    extra.push(
      http.get(LIST, ({ request }) => {
        if (new URL(request.url).searchParams.has('cursor')) return HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'cursor', code: 'INVALID_VALUE' }] } }, { status: 400 });
        first += 1;
        return HttpResponse.json({ items: [db.settlements[0]!].map((one) => ({ ...one, employee: null })), total: 3, page: { has_more: true, next_cursor: 'x' } });
      }),
    );
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Show more' }));
    expect(await screen.findByText(/it is shown from the start again/)).toBeInTheDocument();
    // The sentence can be drawn before the second request is counted.
    await waitFor(() => expect(first).toBe(2));
    expect(await screen.findByRole('table')).toBeInTheDocument();
    expect(screen.queryByRole('alert')).toBeNull();
    expect(name(0)).toBeTruthy();
    await user.click(screen.getByRole('button', { name: 'Draft' }));
    await waitFor(() => expect(screen.queryByText(/it is shown from the start again/)).toBeNull());
  });

  it('a later page that comes after another filter was chosen is not put under the new list', async () => {
    const { open, extra, name, db } = await world();
    let release = () => {};
    const held = new Promise<void>((done) => (release = done));
    extra.push(
      http.get(LIST, async ({ request }) => {
        const query = new URL(request.url).searchParams;
        if (query.has('status')) return undefined;
        const page = (i: number, more: boolean) => HttpResponse.json({ items: [db.settlements[i]], total: 2, page: { has_more: more, next_cursor: more ? 'x' : null } });
        if (!query.has('cursor')) return page(0, true);
        await held;
        return page(1, false);
      }),
    );
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Show more' }));
    await user.click(screen.getByRole('button', { name: 'Confirmed' }));
    await waitFor(() => expect(names()).toEqual([name(2)]));
    release();
    await new Promise((done) => setTimeout(done, 50));
    expect(names()).toEqual([name(2)]);
  });

  it('downloads what the filters find; too many says what to do, and the message goes with the filter', async () => {
    const { open, extra } = await world();
    const files: string[] = [];
    extra.push(http.get(`${LIST}/xlsx`, ({ request }) => void files.push(new URL(request.url).search)));
    const first = open();
    await screen.findByRole('table');
    await first.user.click(screen.getByRole('button', { name: 'Confirmed' }));
    await first.user.click(screen.getByRole('button', { name: 'Download Excel' }));
    expect(await screen.findByText(/The file was downloaded with every settlement the filters find/)).toBeInTheDocument();
    expect(files).toEqual(['?status=CONFIRMED']);
    expect(saveBlob).toHaveBeenCalledWith(expect.stringMatching(/^settlements-\d{4}-\d{2}-\d{2}\.xlsx$/), expect.anything());
    first.unmount();

    extra.push(http.get(`${LIST}/xlsx`, () => HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'last_day_from', code: 'TOO_MANY_ROWS' }] } }, { status: 400 })));
    const { user } = open();
    await screen.findByRole('table');
    await user.click(screen.getByRole('button', { name: 'Download Excel' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('There are more than 5,000 settlements');
    await user.click(screen.getByRole('button', { name: 'Draft' }));
    expect(screen.queryByRole('alert')).toBeNull();
    expect(saveBlob).toHaveBeenCalledTimes(1);
  });

  it('who only reads is offered nothing else', async () => {
    const { open } = await world({ locale: 'ar', may: READ });
    open();
    expect(await screen.findByText('3 مخالصات')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تنزيل Excel' })).toBeNull();
    for (const name of ['إنهاء خدمة موظف', 'حساب جديد', 'حالات إنهاء الخدمة']) expect(screen.queryByRole('link', { name })).toBeNull();
  });

  it('whoever runs exits starts one from here', async () => {
    const { open } = await world({ count: 1 });
    open();
    expect(await screen.findByText('1 settlement')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: "End an employee's service" })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'New calculation' })).toBeInTheDocument();
  });
});

describe('settlementFilters', () => {
  it('asks only for what is set', () => {
    expect(queryOf(NO_FILTERS, DEFAULT_ORDER)).toEqual({});
    expect(queryOf({ ...NO_FILTERS, q: '  ', payment: 'NOT_PAID', unit: 'u' }, { sort: 'EMPLOYEE', descending: false })).toEqual({ paid: false, org_unit_id: 'u', sort: 'EMPLOYEE', order: 'ASC' });
    const set = { ...NO_FILTERS, q: 'a', status: 'DRAFT' as const, from: '2026-01-01', nationality: 'SAU' };
    expect(panelCount(set)).toBe(2);
    expect(withoutPanel(set)).toEqual({ ...NO_FILTERS, q: 'a', status: 'DRAFT' });
  });
  it('names start at the first, everything else at the newest or largest', () => {
    expect(nextOrder(DEFAULT_ORDER, 'EMPLOYEE')).toEqual({ sort: 'EMPLOYEE', descending: false });
    expect(nextOrder(DEFAULT_ORDER, 'NET_AMOUNT')).toEqual({ sort: 'NET_AMOUNT', descending: true });
    expect(nextOrder(DEFAULT_ORDER, 'CREATED')).toEqual({ sort: 'CREATED', descending: false });
  });
});
