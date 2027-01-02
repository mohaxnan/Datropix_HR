import { todayCivilDate } from '@datropix/date-utils';
import { ticketsResources } from '@datropix/i18n/tickets';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { RoutedPage } from '@/app/pages';
import { usePathname } from '@/app/router';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_ME, assignMock, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createTicketsMock, ticketPolicyHandlers } from '@/mocks/ticketPolicyHandlers';
import { approveTicket, createTicketRequestHandlers, createTicketRequestsDb, seedTicketPolicy, storeTicket } from '@/mocks/ticketRequestHandlers';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { startScreen } from '@/modules/approvals/ownScreen';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { MyTicketsPage, TicketsPage } from './TicketsPages';
import { TICKETS_PATHS } from './paths';
import { readRefusal, readTicketFacts } from './ticketModel';

vi.setConfig({ testTimeout: 40_000 });

const ar = ticketsResources.ar;
const TODAY = todayCivilDate();
const YEAR = Number(TODAY.slice(0, 4));
const MINE = [PERMISSION.ticketRead, PERMISSION.ticketRequest];
const HR = [...MINE, PERMISSION.ticketRequestOnBehalf, PERMISSION.ticketManage, PERMISSION.employeeRead, PERMISSION.payrollComponentManage];
const fill = (text: string, values: Record<string, string | number>) => text.replace(/\{\{(\w+)\}\}/g, (_, key: string) => String(values[key]));

beforeEach(() => window.history.replaceState(null, '', '/'));

function setup(extra: (db: ReturnType<typeof createTicketRequestsDb>) => RequestHandler[] = () => []) {
  const people = createPeopleDb({ count: 6 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db = createTicketRequestsDb({ tickets: createTicketsMock(), employees: people.employees, approvals, today: TODAY });
  seedTicketPolicy(db);
  const sent: Array<{ path: string; body: unknown }> = [];
  const client = createMockApiClient([
    http.post('*', async ({ request }) => {
      sent.push({ path: new URL(request.url).pathname, body: await request.clone().json() });
      return undefined;
    }),
    ...extra(db),
    http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: MOCK_ME }))),
    ...createPeopleHandlers(people),
    ...createApprovalsHandlers(approvals),
    ...createLeaveHandlers(createLeaveDb({ employees: people.employees, approvals, withRequests: false })),
    ...ticketPolicyHandlers(db.tickets, () => people.employees),
    ...createTicketRequestHandlers(db),
  ]);
  const show = (page: React.ReactNode, codes: readonly string[] = HR) => renderScreen(<SessionProvider>{page}</SessionProvider>, { client, permissions: grantedPermissions(codes) });
  return { db, approvals, people, sent, show };
}
type World = ReturnType<typeof setup>;
const me = (w: World) => w.people.employees[0]!;
const colleague = (w: World) => w.people.employees[1]!;
/** The form of one's own request, as `?ask=1` opens it. */
async function ask(w: World, codes?: readonly string[]) {
  window.history.replaceState(null, '', TICKETS_PATHS.ask);
  const { user } = w.show(<MyTicketsPage />, codes);
  return { user, form: within(await screen.findByRole('dialog', { name: ar.form.title })) };
}
const send = ar.form.submit;

describe('asking for the tickets of a year', () => {
  it('starts with the most family members he may ask for, sends the year of the server, and multiplies no cost', async () => {
    const w = setup();
    const { user, form } = await ask(w, MINE);
    const family = await form.findByLabelText(/أفراد العائلة/);
    // Three are in his file, and the policy takes two.
    expect(family).toHaveValue('2');
    expect(form.getByText('عدد التذاكر المطلوبة: 3')).toBeVisible();
    expect(form.getByText('1,500.00')).toBeVisible();
    expect(form.getByText(ar.fact.hired)).toBeVisible();
    expect(form.getByText(ar.paid.none)).toBeVisible();
    await user.selectOptions(family, '1');
    expect(form.getByText('عدد التذاكر المطلوبة: 2')).toBeVisible();
    expect(form.queryByText(/3,000\.00/)).toBeNull();
    await user.click(form.getByRole('button', { name: send }));
    expect(await screen.findByText(ar.sent)).toBeVisible();
    expect(w.sent.at(-1)).toEqual({ path: '/v1/payroll/tickets', body: { year: YEAR, family_members: 1 } });
    const row = await screen.findByRole('row', { name: new RegExp(String(YEAR)) });
    expect(row).toHaveTextContent(ar.status.PENDING);
    expect(row).toHaveTextContent('3,000.00');
    expect(row).toHaveTextContent(ar.amount.expected);
  });

  it('says that the ticket is for him only, and asks for no number', async () => {
    const w = setup();
    w.db.family.clear();
    const { user, form } = await ask(w);
    expect(await form.findByText(ar.form.only)).toBeVisible();
    expect(form.queryByLabelText(/أفراد العائلة/)).toBeNull();
    await user.click(form.getByRole('button', { name: send }));
    expect(await screen.findByText(ar.sent)).toBeVisible();
    expect(w.sent.at(-1)!.body).toEqual({ year: YEAR, family_members: 0 });
  });

  it.each<[keyof typeof ar.form.blocked, (w: World) => void]>([
    ['stopped', (w) => (w.db.stopped = true)],
    ['already', (w) => storeTicket(w.db, me(w), 0)],
    ['NO_TICKET_POLICY', (w) => (w.db.tickets.policy.pays = null)],
    ['TICKET_BY_CONTRACT_OPEN', (w) => (w.db.tickets.policy.pays = 'BY_CONTRACT')],
  ])('%s: said before he fills in, and nothing can be sent', async (why, change) => {
    const w = setup();
    change(w);
    const { form } = await ask(w);
    expect(await form.findByText(fill(ar.form.blocked[why], { year: YEAR }))).toBeVisible();
    expect(form.getByRole('button', { name: send })).toBeDisabled();
    expect(form.queryByLabelText(/أفراد العائلة/)).toBeNull();
  });

  it('a ticket of the year that was paid is said, and stops nothing', async () => {
    const w = setup();
    w.db.paidIn.set(me(w).id, `${YEAR}-01`);
    const { form } = await ask(w);
    expect(await form.findByText(`نعم، آخرها في مسير يناير ${YEAR}`)).toBeVisible();
    expect(form.getByRole('button', { name: send })).toBeEnabled();
  });

  it('without a cost for the nationality it is sent, and waits', async () => {
    const w = setup();
    w.db.tickets.amounts.clear();
    const { user, form } = await ask(w);
    expect(await form.findByText(new RegExp(ar.form.noCost))).toBeVisible();
    expect(form.queryByText(ar.terms.cost)).toBeNull();
    await user.click(form.getByRole('button', { name: send }));
    expect(await screen.findByText(ar.sent)).toBeVisible();
    const row = await screen.findByRole('row', { name: new RegExp(String(YEAR)) });
    expect(row).toHaveTextContent(ar.row.problem.NO_TICKET_COST);
    expect(row).toHaveTextContent(ar.amount.later);
  });

  it('the policy changed after the form was opened: the refusal is said, and the form is read again', async () => {
    const w = setup();
    const { user, form } = await ask(w);
    expect(await form.findByLabelText(/أفراد العائلة/)).toHaveValue('2');
    w.db.tickets.policy.max_family_members = 1;
    await user.click(form.getByRole('button', { name: send }));
    expect(await form.findByText(ar.refused.TOO_MANY_FAMILY_MEMBERS)).toBeVisible();
    expect(form.getByLabelText(/أفراد العائلة/)).toHaveValue('1');
    await user.click(form.getByRole('button', { name: send }));
    expect(await screen.findByText(ar.sent)).toBeVisible();
    expect(w.db.rows.map(({ family_members }) => family_members)).toEqual([1]);
  });

  it('a request whose answer was lost is looked for, and not sent twice', async () => {
    const w = setup((db) => [
      http.post('*/v1/payroll/tickets', () => {
        storeTicket(db, db.employees[0]!, 2);
        return HttpResponse.error();
      }),
    ]);
    const { user, form } = await ask(w);
    await form.findByLabelText(/أفراد العائلة/);
    await user.click(form.getByRole('button', { name: send }));
    expect(await screen.findByText(ar.sent)).toBeVisible();
    expect(w.sent.filter(({ path }) => path === '/v1/payroll/tickets')).toHaveLength(1);
  });

  it('nobody knows whether it arrived: a second try with another number is not told as sent by the first', async () => {
    let first = true;
    const w = setup((db) => [
      http.post('*/v1/payroll/tickets', () => {
        if (!first) return undefined;
        storeTicket(db, db.employees[0]!, 2);
        return HttpResponse.error();
      }),
      http.get('*/v1/payroll/tickets', () => (first && db.rows.length > 0 ? HttpResponse.error() : undefined)),
    ]);
    const { user, form } = await ask(w);
    await form.findByLabelText(/أفراد العائلة/);
    await user.click(form.getByRole('button', { name: send }));
    expect(await form.findByText(ar.form.doubt)).toBeVisible();
    first = false;
    await user.selectOptions(form.getByLabelText(/أفراد العائلة/), '0');
    await user.click(form.getByRole('button', { name: send }));
    expect(await form.findByText(fill(ar.form.blocked.already, { year: YEAR }))).toBeVisible();
    expect(screen.queryByText(ar.sent)).toBeNull();
    expect(w.db.rows).toHaveLength(1);
  });

  it('for an employee: what he may have comes after he is chosen, and a cost that is not shown is not mentioned', async () => {
    const w = setup();
    w.db.may.amounts = false;
    w.db.paidIn.set(colleague(w).id, `${YEAR}-01`);
    const { user } = w.show(<TicketsPage />);
    await user.click(await screen.findByRole('button', { name: ar.manage.ask }));
    const form = within(await screen.findByRole('dialog', { name: ar.form.titleOther }));
    expect(form.queryByText(ar.fact.hired)).toBeNull();
    await waitFor(() => expect(form.getByLabelText(/^الموظف/).querySelectorAll('option').length).toBeGreaterThan(1));
    await user.click(form.getByRole('button', { name: send }));
    expect(form.getByLabelText(/^الموظف/)).toBeInvalid();
    await user.selectOptions(form.getByLabelText(/^الموظف/), colleague(w).id);
    expect(await form.findByText(ar.fact.hired)).toBeVisible();
    expect(form.queryByText(ar.terms.cost)).toBeNull();
    // The month is hidden with the amounts: "no" would be wrong here.
    expect(form.queryByText(fill(ar.fact.paid, { year: YEAR }))).toBeNull();
    expect(form.queryByText(ar.paid.none)).toBeNull();
    await user.click(form.getByRole('button', { name: send }));
    expect(await screen.findByText(ar.sent)).toBeVisible();
    expect(w.sent.at(-1)!.body).toEqual({ employee_id: colleague(w).id, year: YEAR, family_members: 2 });
  });

  it('starts from the new request page for oneself, and for an employee with the right only', () => {
    const type = { code: 'flight_ticket', module: 'payroll' } as const;
    expect(startScreen(type, null, () => false)).toBe('/tickets/mine?ask=1');
    expect(startScreen(type, 'e1', (code) => code === PERMISSION.ticketRequestOnBehalf)).toBe('/tickets/manage?for=e1');
    expect(startScreen(type, 'e1', () => false)).toBeNull();
  });
});

describe('the request of tickets', () => {
  function waiting(w: World, family = 1) {
    const ticket = storeTicket(w.db, colleague(w), family, MOCK_COLLEAGUE);
    assignMock(w.approvals.requests.at(-1)!, MOCK_ME);
    return ticket;
  }
  const card = async () => within(await screen.findByRole('region', { name: ar.detail.title }));

  it('who decides sees the hire date, the months of service, what was paid this year and the amount, without a right on the runs', async () => {
    const w = setup();
    w.db.may.amounts = false;
    w.db.paidIn.set(colleague(w).id, `${YEAR}-01`);
    const ticket = waiting(w);
    const { user } = w.show(<RequestDetailPage id={ticket.approval_request_id!} />, MINE);
    const at = await card();
    expect(await at.findByText('3,000.00')).toBeVisible();
    expect(at.getByText(ar.amount.expected)).toBeVisible();
    expect(at.getByText(ar.fact.hired)).toBeVisible();
    expect(at.getByText(ar.fact.monthsThen).nextSibling).toHaveTextContent(String(ticket.service_months));
    expect(at.getByText(`نعم، آخرها في مسير يناير ${YEAR}`)).toBeVisible();
    expect(at.getByText(ar.detail.noWait)).toBeVisible();
    expect(at.getByRole('region', { name: ar.terms.title })).toHaveTextContent('1,500.00');
    await user.click(screen.getByRole('button', { name: 'اعتماد' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /اعتماد/ }));
    expect(await (await card()).findByText(ar.status.APPROVED)).toBeVisible();
  });

  it.each(['NO_TICKET_COST', 'NO_TICKET_POLICY', 'TICKET_BY_CONTRACT_OPEN', 'TOO_MANY_FAMILY_MEMBERS'] as const)('%s: says what is missing and what each person can do; approving is not offered', async (problem) => {
    const w = setup();
    const ticket = waiting(w);
    if (problem === 'NO_TICKET_COST') w.db.tickets.amounts.clear();
    else if (problem === 'TOO_MANY_FAMILY_MEMBERS') w.db.tickets.policy.includes_family = false;
    else w.db.tickets.policy.pays = problem === 'NO_TICKET_POLICY' ? null : 'BY_CONTRACT';
    w.show(<RequestDetailPage id={ticket.approval_request_id!} />);
    const at = await card();
    expect(await at.findByText(ar.blocked.why[problem])).toBeVisible();
    expect(at.getByText(ar.blocked.stays)).toBeVisible();
    for (const text of [ar.blocked.can.approver, ar.blocked.can.requester[problem]]) expect(at.getByText(text)).toBeVisible();
    expect(at.getByText(ar.blocked.can.policy[problem], { exact: false })).toBeVisible();
    expect(at.getByRole('link', { name: ar.toPolicy })).toHaveAttribute('href', TICKETS_PATHS.policy);
    expect(at.getByText(ar.amount.later)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'اعتماد' })).toBeNull();
    expect(screen.getByRole('button', { name: 'رفض' })).toBeVisible();
  });

  it('the approval is refused when the cost went away after the page was opened: the decision was not saved', async () => {
    const w = setup();
    const ticket = waiting(w);
    const { user } = w.show(<RequestDetailPage id={ticket.approval_request_id!} />);
    await user.click(await screen.findByRole('button', { name: 'اعتماد' }));
    w.db.tickets.amounts.clear();
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: /اعتماد/ }));
    expect(await dialog.findByText(/لا تكلفة مكتوبة للتذكرة لجنسية الموظف\. لم يُحفظ قرارك/)).toBeVisible();
    expect(w.approvals.requests.at(-1)!.status).toBe('IN_APPROVAL');
  });

  it('shows what the request says when the record cannot be read', async () => {
    const w = setup(() => [http.get('*/v1/payroll/tickets/:id', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }))]);
    w.show(<RequestDetailPage id={waiting(w).approval_request_id!} />, []);
    const at = await card();
    expect(await at.findByText(ar.detail.unavailable)).toBeVisible();
    expect(at.getByText('للموظف وأفراد من عائلته: 1')).toBeVisible();
    expect(at.getByText(ar.paid.noThen)).toBeVisible();
    expect(at.queryByText(ar.fact.monthsThen)).toBeNull();
  });

  it('who reads it without the amounts gets the yes or no of the request, never a month that is hidden as "no" (B1 of #1154)', async () => {
    const w = setup();
    w.db.may.amounts = false;
    w.db.paidIn.set(colleague(w).id, `${YEAR}-01`);
    // Not a step of it: it waits for somebody else.
    const ticket = storeTicket(w.db, colleague(w), 1, MOCK_COLLEAGUE);
    const request = w.approvals.requests.find(({ id }) => id === ticket.approval_request_id)!;
    assignMock(request, MOCK_COLLEAGUE);
    w.show(<RequestDetailPage id={request.id} />);
    const at = await card();
    expect(await at.findByText(ar.amount.hidden)).toBeVisible();
    expect(at.getByText(fill(ar.fact.paid, { year: YEAR })).nextSibling).toHaveTextContent(ar.paid.yesThen);
  });

  it('an approval that came as the policy changed has no amount, and says why', async () => {
    const w = setup();
    const ticket = waiting(w);
    w.db.tickets.policy.pays = null;
    approveTicket(w.db, ticket);
    w.show(<RequestDetailPage id={ticket.approval_request_id!} />);
    const at = await card();
    expect(await at.findByText(ar.detail.moved)).toBeVisible();
    expect(at.getByText(ar.amount.none)).toBeVisible();
  });
});

describe('cancelling', () => {
  const approved = (w: World, who = colleague(w), payment: Parameters<typeof approveTicket>[2] = null) => {
    const ticket = storeTicket(w.db, who, 1, MOCK_COLLEAGUE);
    approveTicket(w.db, ticket, payment);
    return ticket;
  };

  it('approved tickets of an employee: the reason is sent, the row says who cancelled, and the year is free again', async () => {
    const w = setup();
    const ticket = approved(w, colleague(w), { run_id: '90000000-0000-4000-8000-000000000001', month: `${YEAR}-01`, way: 'IN_RUN' });
    const { user } = w.show(<TicketsPage />);
    const row = await screen.findByRole('row', { name: new RegExp(colleague(w).full_name_ar) });
    expect(row).toHaveTextContent(`في مسير يناير ${YEAR}، مع الراتب`);
    await user.click(within(row).getByRole('button', { name: /^إلغاء تذاكر/ }));
    const dialog = within(await screen.findByRole('dialog', { name: ar.withdraw.title }));
    expect(dialog.getByText(ar.withdraw.told)).toBeVisible();
    await user.click(dialog.getByRole('button', { name: ar.withdraw.confirm }));
    expect(dialog.getByLabelText(/سبب الإلغاء/)).toBeInvalid();
    await user.type(dialog.getByLabelText(/سبب الإلغاء/), 'لن يسافر');
    await user.click(dialog.getByRole('button', { name: ar.withdraw.confirm }));
    expect(await screen.findByText(ar.withdraw.done)).toBeVisible();
    expect(w.sent.at(-1)).toEqual({ path: `/v1/payroll/tickets/${ticket.id}/withdrawal`, body: { reason: 'لن يسافر' } });
    expect(screen.getByRole('row', { name: new RegExp(colleague(w).full_name_ar) })).toHaveTextContent(ar.amount.withdrawn);
  });

  it.each(['IN_PAYROLL', 'BANK_FILE_EXPORTED'] as const)('%s: says why, and nothing more can be sent', async (code) => {
    const w = setup();
    approved(w, colleague(w), { run_id: '90000000-0000-4000-8000-000000000001', month: `${YEAR}-01`, way: 'IN_RUN' });
    w.db.held = code;
    const { user } = w.show(<TicketsPage />);
    await user.click(await screen.findByRole('button', { name: /^إلغاء تذاكر/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/سبب الإلغاء/), 'لن يسافر');
    await user.click(dialog.getByRole('button', { name: ar.withdraw.confirm }));
    expect(await dialog.findByText(ar.withdraw.refused[code])).toBeVisible();
    expect(dialog.queryByRole('button', { name: ar.withdraw.confirm })).toBeNull();
  });

  it('my own: approved has a button, and who may only read has none', async () => {
    const w = setup();
    approved(w, me(w));
    const { unmount } = w.show(<MyTicketsPage />, MINE);
    expect(await screen.findByRole('button', { name: /^إلغاء تذاكر/ })).toBeVisible();
    unmount();
    w.db.may.request = false;
    w.show(<MyTicketsPage />, [PERMISSION.ticketRead]);
    expect(await screen.findByRole('row', { name: new RegExp(String(YEAR)) })).toBeVisible();
    expect(screen.queryByRole('button', { name: /إلغاء/ })).toBeNull();
    expect(screen.queryByRole('button', { name: ar.mine.ask })).toBeNull();
  });

  it('a waiting one of mine is cancelled in its request', async () => {
    const w = setup();
    storeTicket(w.db, me(w), 0);
    const { user } = w.show(<MyTicketsPage />);
    await user.click(await screen.findByRole('button', { name: /^إلغاء طلب تذاكر/ }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /إلغاء الطلب/ }));
    expect(await screen.findByText(ar.cancelled)).toBeVisible();
    expect(screen.getByRole('row', { name: new RegExp(String(YEAR)) })).toHaveTextContent(ar.status.CANCELLED);
  });
});

describe('the tickets of the employees', () => {
  it('filters by status and by name on the server', async () => {
    const w = setup();
    storeTicket(w.db, me(w), 0);
    approveTicket(w.db, storeTicket(w.db, colleague(w), 0));
    const { user } = w.show(<TicketsPage />);
    expect(await screen.findByText('عدد الطلبات: 2')).toBeVisible();
    await user.click(screen.getByRole('button', { name: ar.status.APPROVED }));
    expect(await screen.findByText('عدد الطلبات: 1')).toBeVisible();
    expect(screen.getByRole('row', { name: new RegExp(colleague(w).full_name_ar) })).toBeVisible();
    await user.type(screen.getByRole('searchbox'), 'لا أحد{Enter}');
    expect(await screen.findByText(ar.manage.emptyFiltered)).toBeVisible();
  });
});

describe('the ways to the tickets, without an entry in the menu', () => {
  function App() {
    return <RoutedPage pathname={usePathname()} />;
  }
  const slow = { timeout: 30_000 };

  it('an employee starts from the new request', async () => {
    const w = setup();
    window.history.replaceState(null, '', '/requests/new');
    const { user } = w.show(<App />, [...MINE, PERMISSION.approvalsSubmit]);
    await user.click(await screen.findByRole('link', { name: /^تذاكر الطيران/ }, slow));
    expect(await screen.findByRole('dialog', { name: ar.form.title }, slow)).toBeVisible();
    expect(window.location.pathname).toBe('/tickets/mine');
  });

  it('a request sent on his behalf is found from his requests, where it does not stand itself', async () => {
    const w = setup();
    storeTicket(w.db, me(w), 0, MOCK_COLLEAGUE);
    window.history.replaceState(null, '', '/requests');
    const { user } = w.show(<App />, [...MINE, PERMISSION.approvalsSubmit]);
    await user.click(await screen.findByRole('link', { name: ar.mine.title }, slow));
    expect(await screen.findByRole('row', { name: new RegExp(String(YEAR)) }, slow)).toBeVisible();
  });

  it('payroll opens them from the ticket policy, and goes back', async () => {
    const w = setup();
    storeTicket(w.db, colleague(w), 0);
    window.history.replaceState(null, '', TICKETS_PATHS.policy);
    const { user } = w.show(<App />);
    await user.click(await screen.findByRole('link', { name: 'تذاكر الموظفين' }, slow));
    expect(await screen.findByRole('row', { name: new RegExp(colleague(w).full_name_ar) }, slow)).toBeVisible();
    expect(window.location.pathname).toBe('/tickets/manage');
    await user.click(screen.getByRole('link', { name: ar.manage.policy }));
    expect(await screen.findByRole('link', { name: 'تذاكر الموظفين' }, slow)).toBeVisible();
  });

  it('who may see no tickets of others has no link to them on the policy', async () => {
    const w = setup();
    window.history.replaceState(null, '', TICKETS_PATHS.policy);
    w.show(<App />, [PERMISSION.payrollRunRead]);
    expect(await screen.findByText('إعدادات التذاكر', undefined, slow)).toBeVisible();
    expect(screen.queryByRole('link', { name: 'تذاكر الموظفين' })).toBeNull();
  });
});

describe('the rules', () => {
  it('a refusal it does not know is left to the general message', () => {
    expect(readRefusal([{ field: 'year', code: 'SOMETHING_NEW' }, { field: 'x', code: 'ONE_A_YEAR' }])).toEqual({});
    expect(readRefusal([{ field: 'year', code: 'ONE_A_YEAR' }])).toEqual({ year: 'refused.ONE_A_YEAR' });
  });
  it('facts that are not as documented are left out', () => {
    expect(readTicketFacts({ ticket_year: 2027, ticket_count: -1, hire_date: '2027-02-31', ticket_paid_this_year: 'YES' })).toEqual({ year: 2027, tickets: null, family_members: null, hire_date: null, paid: true });
  });
});
