import { addDays, todayCivilDate } from '@datropix/date-utils';
import { tripsResources } from '@datropix/i18n/trips';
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
import { createTripsMock, tripPolicyHandlers } from '@/mocks/tripPolicyHandlers';
import { approveTrip, createTripRequestHandlers, createTripRequestsDb, seedTripPolicy, storeTrip } from '@/mocks/tripRequestHandlers';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { startScreen } from '@/modules/approvals/ownScreen';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { MyTripsPage, TripsPage } from './TripsPages';
import { TRIPS_PATHS } from './paths';
import { checkTrip, emptyTrip, readRefusal, readTripFacts } from './tripModel';

vi.setConfig({ testTimeout: 40_000 });

const ar = tripsResources.ar;
const TODAY = todayCivilDate();
const day = (n: number) => addDays(TODAY, n);
const NONE = { accommodation: false, transport: false, food: false };
const ALL = { accommodation: true, transport: true, food: true };
const HR = [PERMISSION.tripRead, PERMISSION.tripRequest, PERMISSION.tripRequestOnBehalf, PERMISSION.tripManage, PERMISSION.employeeRead, PERMISSION.payrollComponentManage];

beforeEach(() => window.history.replaceState(null, '', '/'));

function setup(extra: (db: ReturnType<typeof createTripRequestsDb>) => RequestHandler[] = () => []) {
  const people = createPeopleDb({ count: 6 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db = createTripRequestsDb({ trips: createTripsMock(), employees: people.employees, approvals, today: TODAY });
  const cities = seedTripPolicy(db);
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
    ...createTripRequestHandlers(db),
  ]);
  const show = (page: React.ReactNode, codes: readonly string[] = HR) => renderScreen(<SessionProvider>{page}</SessionProvider>, { client, permissions: grantedPermissions(codes) });
  return { db, approvals, people, cities, sent, show };
}
const me = (w: ReturnType<typeof setup>) => w.people.employees[0]!;
const colleague = (w: ReturnType<typeof setup>) => w.people.employees[1]!;

describe('asking for a trip', () => {
  it('sends the purpose, the days, the city of the policy and the chosen allowances, and multiplies no amount', async () => {
    const w = setup();
    window.history.replaceState(null, '', '/trips/mine?ask=1');
    const { user } = w.show(<MyTripsPage />, [PERMISSION.tripRead, PERMISSION.tripRequest]);
    const form = within(await screen.findByRole('dialog', { name: ar.form.title }));
    await user.type(form.getByLabelText(/الغرض من الرحلة/), 'زيارة عميل');
    await user.type(form.getByLabelText(/أول يوم/), day(5));
    await user.clear(form.getByLabelText(/آخر يوم/));
    await user.type(form.getByLabelText(/آخر يوم/), day(7));
    await user.selectOptions(await form.findByLabelText(/المدينة/), w.cities.riyadh.id);
    const terms = form.getByRole('region', { name: ar.terms.title });
    expect(terms).toHaveTextContent('450.00');
    expect(terms).toHaveTextContent(ar.terms.noteNow);
    // 450 + 150 + 120: a sum of the policy is not what the trip pays, so it is nowhere.
    expect(form.queryByText(/720\.00/)).toBeNull();
    expect(form.getByText(ar.form.noAllowance)).toBeVisible();
    await user.click(form.getByLabelText(ar.allowance.ACCOMMODATION));
    expect(form.getByText('لم تُحدَّد بعد قاعدة حساب المبلغ لهذه البدلات: السكن.')).toBeVisible();
    await user.click(form.getByRole('button', { name: ar.form.submit }));
    expect(await screen.findByText(ar.sent)).toBeVisible();
    expect(w.sent.at(-1)).toEqual({
      path: '/v1/payroll/trips',
      body: { purpose: 'زيارة عميل', first_day: day(5), last_day: day(7), city_id: w.cities.riyadh.id, allowances: { ...NONE, accommodation: true } },
    });
    const row = await screen.findByRole('row', { name: /زيارة عميل/ });
    expect(row).toHaveTextContent(ar.status.PENDING);
    expect(row).toHaveTextContent(ar.amount.later);
    expect(window.location.search).toBe('');
  });

  it('an allowance the policy pays 0 for stops nothing and is not named', async () => {
    const w = setup();
    window.history.replaceState(null, '', '/trips/mine?ask=1');
    const { user } = w.show(<MyTripsPage />);
    const form = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(form.getByLabelText(/المدينة/)).toBeEnabled());
    await user.selectOptions(form.getByLabelText(/المدينة/), w.cities.jeddah.id);
    await user.click(form.getByLabelText(ar.allowance.TRANSPORT));
    expect(form.queryByText(ar.form.openNext)).toBeNull();
    await user.click(form.getByLabelText(ar.allowance.FOOD));
    expect(form.getByText('لم تُحدَّد بعد قاعدة حساب المبلغ لهذه البدلات: الطعام.')).toBeVisible();
  });

  it('without a policy nothing can be sent, and it says whom to ask', async () => {
    const w = setup();
    w.db.trips.policies[0]!.employees = [];
    window.history.replaceState(null, '', '/trips/mine?ask=1');
    w.show(<MyTripsPage />);
    const form = within(await screen.findByRole('dialog'));
    expect(await form.findByText(ar.form.noPolicy)).toBeVisible();
    expect(form.getByRole('button', { name: ar.form.submit })).toBeDisabled();
  });

  it.each([false, true])('trips are off for his pay group: said before he fills in, and nothing can be sent (on behalf: %s)', async (onBehalf) => {
    const w = setup();
    w.db.stopped = true;
    // Also without a policy: that is not what stands in the way.
    w.db.trips.policies[0]!.employees = [];
    window.history.replaceState(null, '', onBehalf ? TRIPS_PATHS.manageFor(colleague(w).id) : '/trips/mine?ask=1');
    w.show(onBehalf ? <TripsPage /> : <MyTripsPage />);
    const form = within(await screen.findByRole('dialog'));
    expect(await form.findByText(onBehalf ? ar.form.stoppedOther : ar.form.stopped)).toBeVisible();
    expect(form.queryByText(onBehalf ? ar.form.noPolicyOther : ar.form.noPolicy)).toBeNull();
    expect(form.getByRole('button', { name: ar.form.submit })).toBeDisabled();
  });

  it('trips were turned off after the form was opened: the refusal is said and the form is read again', async () => {
    const w = setup();
    window.history.replaceState(null, '', '/trips/mine?ask=1');
    const { user } = w.show(<MyTripsPage />);
    const form = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(form.getByLabelText(/المدينة/)).toBeEnabled());
    await user.type(form.getByLabelText(/الغرض من الرحلة/), 'زيارة عميل');
    await user.type(form.getByLabelText(/أول يوم/), day(5));
    await user.selectOptions(form.getByLabelText(/المدينة/), w.cities.riyadh.id);
    w.db.stopped = true;
    await user.click(form.getByRole('button', { name: ar.form.submit }));
    expect(await form.findByText(ar.form.stopped)).toBeVisible();
    expect(form.getByRole('button', { name: ar.form.submit })).toBeDisabled();
    expect(w.db.rows).toHaveLength(0);
    // By the month of the trip: off there, and on in this one.
    expect(readRefusal([{ field: 'employee_id', code: 'TRIPS_STOPPED' }])).toEqual({ employee_id: 'refused.TRIPS_STOPPED' });
  });

  it('a day that another trip has is said at the first day', async () => {
    const w = setup();
    storeTrip(w.db, me(w), { city_id: w.cities.riyadh.id, first_day: day(5), last_day: day(7), purpose: 'أخرى', allowances: NONE });
    window.history.replaceState(null, '', '/trips/mine?ask=1');
    const { user } = w.show(<MyTripsPage />);
    const form = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(form.getByLabelText(/المدينة/)).toBeEnabled());
    await user.type(form.getByLabelText(/الغرض من الرحلة/), 'زيارة');
    await user.type(form.getByLabelText(/أول يوم/), day(7));
    await user.selectOptions(form.getByLabelText(/المدينة/), w.cities.riyadh.id);
    await user.click(form.getByRole('button', { name: ar.form.submit }));
    expect(await form.findByText(ar.refused.TRIP_OVERLAPS)).toBeVisible();
    expect(form.getByLabelText(/أول يوم/)).toBeInvalid();
  });

  it('a request whose answer was lost is looked for, and not sent twice', async () => {
    const w = setup((db) => [
      http.post('*/v1/payroll/trips', async ({ request }) => {
        storeTrip(db, db.employees[0]!, (await request.json()) as never);
        return HttpResponse.error();
      }),
    ]);
    window.history.replaceState(null, '', '/trips/mine?ask=1');
    const { user } = w.show(<MyTripsPage />);
    const form = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(form.getByLabelText(/المدينة/)).toBeEnabled());
    await user.type(form.getByLabelText(/الغرض من الرحلة/), 'زيارة');
    await user.type(form.getByLabelText(/أول يوم/), day(3));
    await user.selectOptions(form.getByLabelText(/المدينة/), w.cities.riyadh.id);
    await user.click(form.getByRole('button', { name: ar.form.submit }));
    expect(await screen.findByText(ar.sent)).toBeVisible();
    expect(w.sent.filter(({ path }) => path === '/v1/payroll/trips')).toHaveLength(1);
  });

  it('a second try with other allowances is not told as sent by the first one', async () => {
    let first = true;
    const w = setup((db) => [
      http.post('*/v1/payroll/trips', async ({ request }) => {
        if (!first) return undefined;
        storeTrip(db, db.employees[0]!, (await request.clone().json()) as never);
        return HttpResponse.error();
      }),
      http.get('*/v1/payroll/trips', ({ request }) => (first && new URL(request.url).searchParams.get('status') === 'PENDING' ? HttpResponse.error() : undefined)),
    ]);
    window.history.replaceState(null, '', '/trips/mine?ask=1');
    const { user } = w.show(<MyTripsPage />);
    const form = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(form.getByLabelText(/المدينة/)).toBeEnabled());
    await user.type(form.getByLabelText(/الغرض من الرحلة/), 'زيارة');
    await user.type(form.getByLabelText(/أول يوم/), day(3));
    await user.selectOptions(form.getByLabelText(/المدينة/), w.cities.riyadh.id);
    await user.click(form.getByRole('button', { name: ar.form.submit }));
    expect(await form.findByText(ar.form.doubt)).toBeVisible();
    first = false;
    await user.click(form.getByLabelText(ar.allowance.FOOD));
    await user.click(form.getByRole('button', { name: ar.form.submit }));
    expect(await form.findByText(ar.refused.TRIP_OVERLAPS)).toBeVisible();
    expect(screen.queryByText(ar.sent)).toBeNull();
  });

  it('for an employee: his cities come after he is chosen', async () => {
    const w = setup();
    const { user } = w.show(<TripsPage />);
    await user.click(await screen.findByRole('button', { name: ar.manage.ask }));
    const form = within(await screen.findByRole('dialog', { name: ar.form.titleOther }));
    expect(form.getByLabelText(/المدينة/)).toBeDisabled();
    await waitFor(() => expect(form.getByLabelText(/^الموظف/).querySelectorAll('option').length).toBeGreaterThan(1));
    await user.selectOptions(form.getByLabelText(/^الموظف/), colleague(w).id);
    await waitFor(() => expect(form.getByLabelText(/المدينة/)).toBeEnabled());
    await user.type(form.getByLabelText(/الغرض من الرحلة/), 'تدريب');
    await user.type(form.getByLabelText(/أول يوم/), day(3));
    await user.selectOptions(form.getByLabelText(/المدينة/), w.cities.riyadh.id);
    await user.click(form.getByRole('button', { name: ar.form.submit }));
    expect(await screen.findByText(ar.sent)).toBeVisible();
    expect(w.sent.at(-1)!.body).toMatchObject({ employee_id: colleague(w).id, last_day: day(3) });
  });

  it('starts from the new request page for oneself, and for an employee with the right only', () => {
    const type = { code: 'business_trip', module: 'payroll' } as const;
    expect(startScreen(type, null, () => false)).toBe('/trips/mine?ask=1');
    expect(startScreen(type, 'e1', (code) => code === PERMISSION.tripRequestOnBehalf)).toBe('/trips/manage?for=e1');
    expect(startScreen(type, 'e1', () => false)).toBeNull();
  });
});

describe('the request of a trip', () => {
  function waiting(w: ReturnType<typeof setup>, allowances = ALL) {
    const trip = storeTrip(w.db, colleague(w), { city_id: w.cities.riyadh.id, first_day: day(5), last_day: day(7), purpose: 'تسليم المشروع', allowances }, MOCK_COLLEAGUE);
    assignMock(w.approvals.requests.at(-1)!, MOCK_ME);
    return trip;
  }

  it('says which allowances wait for their rule, that the request stays, and what each person can do; approving is not offered', async () => {
    const w = setup();
    const trip = waiting(w, { ...ALL, food: false });
    w.show(<RequestDetailPage id={trip.approval_request_id!} />);
    const card = within(await screen.findByRole('region', { name: ar.detail.title }));
    const open = await card.findByRole('list', { name: ar.blocked.open });
    expect(within(open).getAllByRole('listitem').map((one) => one.textContent)).toEqual(['السكن', 'المواصلات']);
    expect(card.getByText(ar.blocked.stays)).toBeVisible();
    for (const who of ['approver', 'requester', 'policies'] as const) expect(card.getByText(ar.blocked.can[who].TRIP_AMOUNT_RULE_OPEN)).toBeVisible();
    expect(card.getByText('تسليم المشروع')).toBeVisible();
    expect(screen.getByText(/لم تُحدَّد بعد قاعدة حساب المبلغ لبدل أو أكثر/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'اعتماد' })).toBeNull();
    expect(screen.getByRole('button', { name: 'رفض' })).toBeVisible();
  });

  it('the approval is refused when the policy lost the city after the page was opened: the decision was not saved', async () => {
    const w = setup();
    const trip = waiting(w, NONE);
    const { user } = w.show(<RequestDetailPage id={trip.approval_request_id!} />);
    await user.click(await screen.findByRole('button', { name: 'اعتماد' }));
    w.db.trips.policies[0]!.destinations = [];
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: /اعتماد/ }));
    expect(await dialog.findByText(/لم تعد مدينتها في سياسة الموظف\. لم يُحفظ قرارك/)).toBeVisible();
    expect(w.approvals.requests.at(-1)!.status).toBe('IN_APPROVAL');
  });

  it('one without allowances is approved', async () => {
    const w = setup();
    const trip = waiting(w, NONE);
    const { user } = w.show(<RequestDetailPage id={trip.approval_request_id!} />);
    await user.click(await screen.findByRole('button', { name: 'اعتماد' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /اعتماد/ }));
    const card = within(await screen.findByRole('region', { name: ar.detail.title }));
    expect(await card.findByText(ar.status.APPROVED)).toBeVisible();
    expect(card.queryByText(ar.blocked.title)).toBeNull();
  });

  it('shows what the request says when the trip cannot be read', async () => {
    const w = setup(() => [http.get('*/v1/payroll/trips/:id', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }))]);
    const trip = waiting(w);
    w.show(<RequestDetailPage id={trip.approval_request_id!} />, []);
    const card = within(await screen.findByRole('region', { name: ar.detail.title }));
    expect(await card.findByText(ar.detail.unavailable)).toBeVisible();
    expect(card.getByText('الرياض')).toBeVisible();
    expect(card.getByText('السكن، المواصلات، الطعام')).toBeVisible();
  });

  it('a trip that a settlement pays is in no run: HR reads so, in both languages no run is promised', async () => {
    const w = setup((db) => [http.get('*/v1/payroll/trips/:id', () => HttpResponse.json({ ...db.rows[0]!, in_settlement: true }))]);
    const trip = waiting(w);
    approveTrip(w.db, trip, 120_000);
    w.show(<RequestDetailPage id={trip.approval_request_id!} />);
    const card = within(await screen.findByRole('region', { name: ar.detail.title }));
    expect(await card.findByText(ar.amount.inSettlement)).toBeVisible();
    expect(card.queryByText(ar.amount.noRun)).toBeNull();
  });

  it('hidden amounts are said to be hidden, not missing', async () => {
    const w = setup();
    w.db.may.amounts = false;
    const trip = waiting(w);
    approveTrip(w.db, trip, 120_000);
    w.show(<RequestDetailPage id={trip.approval_request_id!} />);
    const card = within(await screen.findByRole('region', { name: ar.detail.title }));
    expect(await card.findByText(ar.amount.hidden)).toBeVisible();
    expect(card.queryByText(/1,200\.00/)).toBeNull();
  });

  it('who decides sees what it would pay, called expected, without a right on the runs; a list does not show it', async () => {
    const w = setup((db) => [
      http.get('*/v1/payroll/trips/:id', () => {
        const trip = db.rows[0]!;
        return HttpResponse.json({ ...trip, amounts_shown: true, amount: 216_000, problem: null, open_allowances: [] });
      }),
    ]);
    w.db.may.amounts = false;
    const trip = waiting(w, { ...NONE, accommodation: true });
    const { unmount } = w.show(<RequestDetailPage id={trip.approval_request_id!} />, [PERMISSION.tripRead]);
    const card = within(await screen.findByRole('region', { name: ar.detail.title }));
    expect(await card.findByText('2,160.00')).toBeVisible();
    expect(card.getByText(ar.amount.expected)).toBeVisible();
    expect(card.queryByText(ar.amount.noRun)).toBeNull();
    unmount();
    w.show(<TripsPage />);
    const row = await screen.findByRole('row', { name: /تسليم المشروع/ });
    expect(row).toHaveTextContent(ar.amount.hidden);
  });

  it('no amount is expected while something stands in the way of the approval', async () => {
    const w = setup();
    w.db.may.amounts = false;
    const trip = waiting(w);
    w.show(<RequestDetailPage id={trip.approval_request_id!} />);
    const card = within(await screen.findByRole('region', { name: ar.detail.title }));
    expect(await card.findByText(ar.amount.later)).toBeVisible();
    expect(card.queryByText(ar.amount.expected)).toBeNull();
    // A step of the chain sees the terms too.
    expect(card.getByRole('region', { name: ar.terms.title })).toHaveTextContent('450.00');
  });

  it('an approval that came as the policy changed has no amount, and says why', async () => {
    const w = setup();
    const trip = waiting(w);
    approveTrip(w.db, trip, 0);
    Object.assign(trip, { terms: null, amount: null, problem: 'NO_TRIP_POLICY' });
    w.show(<RequestDetailPage id={trip.approval_request_id!} />);
    expect(await screen.findByText(ar.detail.moved.NO_TRIP_POLICY)).toBeVisible();
  });
});

describe('cancelling', () => {
  it('an approved trip of an employee: the reason is sent, and the row says who cancelled it', async () => {
    const w = setup();
    const trip = storeTrip(w.db, colleague(w), { city_id: w.cities.riyadh.id, first_day: day(-2), last_day: day(2), purpose: 'تدريب', allowances: ALL }, MOCK_COLLEAGUE);
    approveTrip(w.db, trip, 120_000, { run_id: trip.id, month: '2027-01', way: 'OUTSIDE_RUN' });
    const { user } = w.show(<TripsPage />);
    const row = await screen.findByRole('row', { name: /تدريب/ });
    expect(row).toHaveTextContent('1,200.00');
    expect(row).toHaveTextContent('في مسير يناير 2027، يُصرف يدويًا خارجه');
    await user.click(within(row).getByRole('button', { name: /إلغاء رحلة/ }));
    const dialog = within(await screen.findByRole('dialog', { name: ar.withdraw.title }));
    await user.click(dialog.getByRole('button', { name: ar.withdraw.confirm }));
    expect(dialog.getByLabelText(/سبب الإلغاء/)).toBeInvalid();
    await user.type(dialog.getByLabelText(/سبب الإلغاء/), 'تأجل التدريب');
    await user.click(dialog.getByRole('button', { name: ar.withdraw.confirm }));
    expect(await screen.findByText(ar.withdraw.done)).toBeVisible();
    expect(w.sent.at(-1)).toEqual({ path: `/v1/payroll/trips/${trip.id}/withdrawal`, body: { reason: 'تأجل التدريب' } });
    const after = screen.getByRole('row', { name: /تدريب/ });
    expect(after).toHaveTextContent('السبب: تأجل التدريب');
    expect(after).toHaveTextContent(ar.amount.withdrawn);
  });

  it.each(['IN_PAYROLL', 'BANK_FILE_EXPORTED'] as const)('%s: says why, and nothing more can be sent', async (code) => {
    const w = setup();
    const trip = storeTrip(w.db, colleague(w), { city_id: w.cities.riyadh.id, first_day: day(1), last_day: day(2), purpose: 'تدريب', allowances: ALL }, MOCK_COLLEAGUE);
    approveTrip(w.db, trip, 120_000, { run_id: trip.id, month: '2027-01', way: 'IN_RUN' });
    w.db.held = code;
    const { user } = w.show(<TripsPage />);
    await user.click(await screen.findByRole('button', { name: /إلغاء رحلة/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/سبب الإلغاء/), 'تأجل');
    await user.click(dialog.getByRole('button', { name: ar.withdraw.confirm }));
    expect(await dialog.findByText(ar.withdraw.refused[code])).toBeVisible();
    expect(dialog.queryByRole('button', { name: ar.withdraw.confirm })).toBeNull();
  });

  it('a waiting one of mine is cancelled in its request', async () => {
    const w = setup();
    storeTrip(w.db, me(w), { city_id: w.cities.riyadh.id, first_day: day(1), last_day: day(1), purpose: 'معرض', allowances: NONE });
    const { user } = w.show(<MyTripsPage />);
    await user.click(await screen.findByRole('button', { name: /إلغاء طلب رحلة/ }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /إلغاء الطلب/ }));
    expect(await screen.findByText(ar.cancelled)).toBeVisible();
    expect(screen.getByRole('row', { name: /معرض/ })).toHaveTextContent(ar.status.CANCELLED);
    expect(w.approvals.requests.at(-1)!.status).toBe('CANCELLED');
  });

  it('my own that has begun has no button', async () => {
    const w = setup();
    const trip = storeTrip(w.db, me(w), { city_id: w.cities.riyadh.id, first_day: TODAY, last_day: day(1), purpose: 'معرض', allowances: NONE });
    approveTrip(w.db, trip, 0);
    w.show(<MyTripsPage />);
    expect(await screen.findByRole('row', { name: /معرض/ })).toBeVisible();
    expect(screen.queryByRole('button', { name: /إلغاء/ })).toBeNull();
  });
});

describe('the trips of the employees', () => {
  it('filters by status and by name on the server', async () => {
    const w = setup();
    const input = { city_id: w.cities.riyadh.id, first_day: day(1), last_day: day(2), allowances: NONE };
    storeTrip(w.db, me(w), { ...input, purpose: 'الأولى' });
    approveTrip(w.db, storeTrip(w.db, colleague(w), { ...input, purpose: 'الثانية' }), 0);
    const { user } = w.show(<TripsPage />);
    expect(await screen.findByText('عدد الرحلات: 2')).toBeVisible();
    await user.click(screen.getByRole('button', { name: ar.status.APPROVED }));
    await waitFor(() => expect(screen.queryByText('الأولى')).toBeNull());
    expect(await screen.findByText('الثانية')).toBeVisible();
    await user.type(screen.getByRole('searchbox'), 'لا أحد{Enter}');
    expect(await screen.findByText(ar.manage.emptyFiltered)).toBeVisible();
  });

  it.each([
    ['his team', false],
    ['some employees', true],
  ])('who sees only %s chooses a person first, since the server would answer with his own trips', async (_who, limited) => {
    const w = setup();
    const asked = vi.fn();
    const { user } = setupTeam(w, asked, limited);
    expect(await screen.findByText(ar.manage.chooseTitle)).toBeVisible();
    expect(asked).not.toHaveBeenCalled();
    await user.selectOptions(screen.getByLabelText(/^الموظف/), colleague(w).id);
    await waitFor(() => expect(asked).toHaveBeenCalledWith(colleague(w).id));
  });
  function setupTeam(w: ReturnType<typeof setup>, asked: (id: string | null) => void, limited: boolean) {
    const client = createMockApiClient([
      http.get('*/v1/people/employees', () => HttpResponse.json({ items: [w.people.employees[1]], total: 1, limited: true, page: { has_more: false, next_cursor: null } })),
      http.get('*/v1/people/team', () => HttpResponse.json({ items: [w.people.employees[1]] })),
      http.get('*/v1/payroll/trips', ({ request }) => {
        asked(new URL(request.url).searchParams.get('employee_id'));
        return undefined;
      }),
      ...createLeaveHandlers(createLeaveDb({ employees: w.people.employees, approvals: w.approvals, withRequests: false })),
      ...createTripRequestHandlers(w.db),
    ]);
    return renderScreen(<TripsPage />, { client, permissions: grantedPermissions([PERMISSION.tripRead, PERMISSION.tripManage, ...(limited ? [PERMISSION.employeeRead] : [])]) });
  }
});

describe('the ways to a trip, without an entry in the menu', () => {
  /** The pages by their address, as the app shows them. */
  function App() {
    return <RoutedPage pathname={usePathname()} />;
  }
  const slow = { timeout: 30_000 };
  function start(path: string, codes?: readonly string[]) {
    const w = setup((db) => tripPolicyHandlers(db.trips, () => []));
    window.history.replaceState(null, '', path);
    return { w, go: () => w.show(<App />, codes) };
  }

  it('an employee starts from the new request, and finds the trip among his requests', async () => {
    const { w, go } = start('/requests/new', [PERMISSION.tripRead, PERMISSION.tripRequest, PERMISSION.approvalsSubmit]);
    const { user, unmount } = go();
    await user.click(await screen.findByRole('link', { name: /^رحلة عمل/ }, slow));
    expect(await screen.findByRole('dialog', { name: ar.form.title }, slow)).toBeVisible();
    expect(window.location.pathname).toBe('/trips/mine');
    unmount();

    const trip = storeTrip(w.db, me(w), { city_id: w.cities.riyadh.id, first_day: day(5), last_day: day(5), purpose: 'معرض', allowances: NONE });
    window.history.replaceState(null, '', '/requests');
    const again = go();
    await again.user.click((await screen.findAllByRole('link', { name: /رحلة عمل/ }, slow))[0]!);
    expect(await screen.findByRole('region', { name: ar.detail.title }, slow)).toHaveTextContent(w.cities.riyadh.name);
    expect(window.location.pathname).toBe(`/requests/${trip.approval_request_id}`);
  });

  it('payroll opens the trips from the trip policies, and goes back', async () => {
    const { w, go } = start(TRIPS_PATHS.policies);
    storeTrip(w.db, colleague(w), { city_id: w.cities.riyadh.id, first_day: day(5), last_day: day(5), purpose: 'معرض', allowances: NONE });
    const { user } = go();
    await user.click(await screen.findByRole('link', { name: 'رحلات الموظفين' }, slow));
    expect(await screen.findByRole('row', { name: /معرض/ }, slow)).toBeVisible();
    expect(window.location.pathname).toBe('/trips/manage');
    await user.click(screen.getByRole('link', { name: ar.manage.policies }));
    expect(await screen.findByRole('link', { name: 'رحلات الموظفين' }, slow)).toBeVisible();
  });

  it('who may see no trips of others has no link to them on the policies', async () => {
    start(TRIPS_PATHS.policies, [PERMISSION.payrollRunRead]).go();
    expect(await screen.findByRole('heading', { name: 'سياسات رحلات العمل' }, slow)).toBeVisible();
    expect(screen.queryByRole('link', { name: 'رحلات الموظفين' })).toBeNull();
  });

  const trip = (w: ReturnType<typeof setup>, who: typeof me, by?: string) =>
    storeTrip(w.db, who(w), { city_id: w.cities.riyadh.id, first_day: day(5), last_day: day(5), purpose: 'معرض', allowances: NONE }, by);
  const MINE = [PERMISSION.tripRead, PERMISSION.tripRequest, PERMISSION.approvalsSubmit];
  const mine = () => screen.queryByRole('link', { name: ar.mine.title });
  const staff = () => screen.queryByRole('link', { name: ar.links.staff });
  const settled = () => screen.findByRole('link', { name: /^رحلة عمل/ }, slow);

  it('a trip asked for on his behalf is found from his requests, where it does not stand itself', async () => {
    const { w, go } = start('/requests', MINE);
    trip(w, me, MOCK_COLLEAGUE);
    const { user } = go();
    await user.click(await screen.findByRole('link', { name: ar.mine.title }, slow));
    expect(await screen.findByRole('row', { name: /معرض/ }, slow)).toBeVisible();
    expect(window.location.pathname).toBe('/trips/mine');
  });

  it('who files trips and may not open the policies has the way to them over his requests', async () => {
    const { w, go } = start('/requests', [...MINE, PERMISSION.tripRequestOnBehalf]);
    trip(w, colleague);
    const { user } = go();
    await user.click(await screen.findByRole('link', { name: ar.links.staff }, slow));
    await screen.findByRole('heading', { level: 1, name: ar.manage.title }, slow);
    expect(window.location.pathname).toBe('/trips/manage');
    expect(screen.queryByRole('link', { name: ar.manage.policies })).toBeNull();
  });

  it.each([
    ['who has neither a trip nor a right on those of others', MINE],
    ['who may open the trip policies: the button is there', [...HR, PERMISSION.approvalsSubmit]],
    ['who has no right on trips at all', [PERMISSION.approvalsSubmit]],
  ])('no link over the requests: %s', async (_who, codes) => {
    const asked = vi.fn();
    const w = setup(() => [http.get('*/v1/payroll/trips', ({ request }) => void asked(new URL(request.url).searchParams.get('employee_id')))]);
    trip(w, colleague);
    window.history.replaceState(null, '', '/requests');
    w.show(<App />, codes);
    await settled();
    if (codes.includes(PERMISSION.tripRead)) await waitFor(() => expect(asked).toHaveBeenCalledWith(me(w).id));
    else expect(asked).not.toHaveBeenCalled();
    expect([mine(), staff()]).toEqual([null, null]);
    expect(screen.queryByText(ar.links.failed)).toBeNull();
  });

  it('a failed read is said over the requests, and tried again', async () => {
    let down = true;
    const w = setup(() => [http.get('*/v1/payroll/trips', () => (down ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 }) : undefined))]);
    trip(w, me, MOCK_COLLEAGUE);
    window.history.replaceState(null, '', '/requests');
    const { user } = w.show(<App />, MINE);
    expect(await screen.findByText(ar.links.failed, undefined, slow)).toBeVisible();
    expect(mine()).toBeNull();
    down = false;
    await user.click(screen.getByRole('button', { name: ar.links.again }));
    expect(await screen.findByRole('link', { name: ar.mine.title })).toBeVisible();
    expect(screen.queryByText(ar.links.failed)).toBeNull();
  });

  it('an approver opens it from what waits for him', async () => {
    const { w, go } = start('/approvals');
    const trip = storeTrip(w.db, colleague(w), { city_id: w.cities.riyadh.id, first_day: day(5), last_day: day(7), purpose: 'تسليم المشروع', allowances: ALL }, MOCK_COLLEAGUE);
    assignMock(w.approvals.requests.at(-1)!, MOCK_ME);
    const { user } = go();
    await user.click((await screen.findAllByRole('link', { name: /رحلة عمل/ }, slow))[0]!);
    expect(await screen.findByRole('region', { name: ar.detail.title }, slow)).toBeVisible();
    expect(window.location.pathname).toBe(`/requests/${trip.approval_request_id}`);
  });
});

describe('the rules', () => {
  const good = { ...emptyTrip(), purpose: 'زيارة', first_day: '2027-01-10', last_day: '2027-01-10', city_id: 'c' };
  it.each([
    [{}, {}],
    [{ purpose: ' أب ' }, { purpose: 'refused.PURPOSE' }],
    [{ last_day: '2027-01-09' }, { last_day: 'refused.BEFORE_FIRST_DAY' }],
    [{ last_day: '2028-01-10' }, {}],
    [{ last_day: '2028-01-11' }, { last_day: 'refused.TOO_LONG' }],
    [{ first_day: '2028-01-05', last_day: '2028-01-05' }, { first_day: 'refused.OUT_OF_RANGE' }],
    [{ city_id: '' }, { city_id: 'form.required' }],
  ])('%o', (change, errors) => expect(checkTrip({ ...good, ...change }, '2027-01-02')).toEqual(errors));

  it('a refusal it does not know is left to the general message', () => {
    expect(readRefusal([{ field: 'first_day', code: 'SOMETHING_NEW' }, { field: 'x', code: 'NOT_LINKED' }])).toEqual({});
  });
  it('facts that are not as documented are left out', () => {
    expect(readTripFacts({ city: 'جدة', first_day: '2027-02-31', days: 0, allowances: 'FOOD,OTHER' })).toEqual({ city: 'جدة', first_day: null, last_day: null, days: null, allowances: ['FOOD'] });
  });
});
