import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/app/App';
import { isSelfServiceOnly } from '@/lib/selfService';
import { createCustodyDb, createCustodyHandlers } from '@/mocks/custodyHandlers';
import { createDisciplineDb, createDisciplineHandlers } from '@/mocks/disciplineHandlers';
import { createLettersDb, createLettersHandlers } from '@/mocks/lettersHandlers';
import { type MeDb, createMeDb, createMeHandlers, summaryOf } from '@/mocks/meHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { isStaleDay, MyHomePage } from './MyHomePage';
import { MyPayslipsPage } from './MyPayslipsPage';
import { MyViolationsPage } from './MyViolationsPage';

vi.setConfig({ testTimeout: 20_000 });

function mockApi(extra: RequestHandler[] = [], { linked = true, roles = ['employee'] }: { linked?: boolean; roles?: string[] } = {}) {
  const people = createPeopleDb({ count: 6 });
  const custody = createCustodyDb({ people });
  const discipline = createDisciplineDb({ people });
  const letters = createLettersDb({ people });
  const db = createMeDb({ people, custody, letters, discipline });
  if (!linked) db.employeeId = null;
  const requests: URL[] = [];
  const session = testSession({
    memberships: [{ ...testSession().memberships[0]!, role_codes: roles }],
  });
  const spy = http.all('*', ({ request }) => {
    requests.push(new URL(request.url));
    return undefined;
  });
  const client = createMockApiClient([
    spy,
    ...extra,
    http.get('*/v1/auth/session', () => HttpResponse.json(session)),
    ...createMeHandlers(db),
    ...createCustodyHandlers(custody),
    ...createDisciplineHandlers(discipline),
    ...createLettersHandlers(letters),
  ]);
  return { client, db, custody, discipline, requests };
}

function spyDownloads() {
  const saved: Blob[] = [];
  vi.spyOn(URL, 'createObjectURL').mockImplementation((blob) => {
    saved.push(blob as Blob);
    return 'blob:payslip';
  });
  vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => undefined);
  const clicks = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
  return { saved, clicks };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('self-service role helper', () => {
  it('is self-service only when every role is a self-service role', () => {
    expect(isSelfServiceOnly(['employee'])).toBe(true);
    expect(isSelfServiceOnly(['employee', 'manager'])).toBe(false);
    expect(isSelfServiceOnly(['owner'])).toBe(false);
    expect(isSelfServiceOnly([])).toBe(false);
    expect(isSelfServiceOnly(undefined)).toBe(false);
  });

  it('flags a summary of another day as stale', () => {
    expect(isStaleDay('2026-12-11', '2026-12-12')).toBe(true);
    expect(isStaleDay('2026-12-12', '2026-12-12')).toBe(false);
    expect(isStaleDay('', '2026-12-12')).toBe(false);
  });
});

describe('My home', () => {
  it('shows my balance, punches, requests, payslip, letters, custody and violations', async () => {
    const { client, db } = mockApi();
    renderScreen(<MyHomePage />, { client });
    const me = db.people.employees[0]!;
    expect(await screen.findByRole('heading', { level: 1, name: `أهلاً ${me.full_name_ar}` })).toBeInTheDocument();

    const leave = screen.getByRole('region', { name: 'رصيد الإجازات' });
    expect(within(leave).getByText('16 يوم')).toBeInTheDocument();
    const attendance = screen.getByRole('region', { name: 'حضور اليوم' });
    expect(within(attendance).getByText('07:58')).toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: 'طلباتي المعلّقة' })).getByText('طلبات بانتظار الاعتماد: 1')).toBeInTheDocument();
    const payslips = screen.getByRole('region', { name: 'قسائم الراتب' });
    expect(within(payslips).getByRole('link', { name: 'عرض الكل' })).toHaveAttribute('href', '/me/payslips');
    expect(within(screen.getByRole('region', { name: 'مخالفاتي' })).getByText('قيد الاعتماد: 1')).toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: 'خطاباتي' })).getByRole('list', { name: 'آخر خطاباتي' })).toBeInTheDocument();
  });

  it('confirms receipt of a custody item from the home page', async () => {
    const { client, custody } = mockApi();
    const { user } = renderScreen(<MyHomePage />, { client });
    const card = await screen.findByRole('region', { name: 'عهدي' });
    expect(within(card).getByText('بانتظار تأكيدك: 1')).toBeInTheDocument();
    await user.click(await within(card).findByRole('button', { name: 'استلمتها حاسب محمول 14 بوصة' }));
    await waitFor(() => expect(within(card).getByText('تم تأكيد الاستلام')).toBeInTheDocument());
    const laptop = custody.assignments.find((item) => item.asset_name === 'حاسب محمول 14 بوصة')!;
    expect(laptop).toMatchObject({ acknowledged: true, acknowledged_via: 'EMPLOYEE' });
  });

  it('downloads the latest payslip PDF in the UI language', async () => {
    const { client, db, requests } = mockApi();
    const { saved, clicks } = spyDownloads();
    const { user } = renderScreen(<MyHomePage />, { client, locale: 'en' });
    const card = await screen.findByRole('region', { name: 'Payslips' });
    await user.click(within(card).getByRole('button', { name: /^Download PDF/ }));
    await waitFor(() => expect(clicks).toHaveBeenCalledTimes(1));
    expect(saved[0]!.size).toBeGreaterThan(0);
    expect((clicks.mock.contexts[0] as HTMLAnchorElement).download).toBe(`payslip-${db.payslips[0]!.month}.pdf`);
    const pdf = requests.find((url) => url.pathname.endsWith('/pdf'))!;
    expect(pdf.pathname).toBe(`/v1/me/payslips/${db.payslips[0]!.run_id}/pdf`);
    expect(pdf.searchParams.get('language')).toBe('EN');
  });

  it('hides sections the server returns as null', async () => {
    const ref: { db?: MeDb } = {};
    const { client, db } = mockApi([
      http.get('*/v1/me/summary', () =>
        HttpResponse.json({ ...summaryOf(ref.db!), leave_balances: null, open_violations: null, custody_open: null, recent_letters: null }),
      ),
    ]);
    ref.db = db;
    renderScreen(<MyHomePage />, { client });
    expect(await screen.findByRole('region', { name: 'حضور اليوم' })).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'رصيد الإجازات' })).toBeNull();
    expect(screen.queryByRole('region', { name: 'مخالفاتي' })).toBeNull();
    expect(screen.queryByRole('region', { name: 'عهدي' })).toBeNull();
    expect(screen.queryByRole('region', { name: 'خطاباتي' })).toBeNull();
    expect(screen.getByRole('region', { name: 'قسائم الراتب' })).toBeInTheDocument();
  });

  it('explains when the account is not linked to an employee', async () => {
    const { client } = mockApi([], { linked: false });
    renderScreen(<MyHomePage />, { client });
    expect(await screen.findByText('حسابك غير مربوط بملف موظف')).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'قسائم الراتب' })).toBeNull();
  });

  it('shows the error state, and retry loads the page', async () => {
    let fail = true;
    const { client } = mockApi([
      http.get('*/v1/me/summary', () =>
        fail
          ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'req-1', details: [] } }, { status: 500 })
          : undefined,
      ),
    ]);
    const { user } = renderScreen(<MyHomePage />, { client });
    const retry = await screen.findByRole('button', { name: /إعادة المحاولة|حاول مرة أخرى/ });
    fail = false;
    await user.click(retry);
    expect(await screen.findByRole('region', { name: 'قسائم الراتب' })).toBeInTheDocument();
  });
});

describe('My payslips', () => {
  it('lists my locked payslips newest first and reports a failed download on its row', async () => {
    const { client, db } = mockApi([
      http.get('*/v1/me/payslips/:runId/pdf', () =>
        HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'x', request_id: 'req-2', details: [] } }, { status: 404 }),
      ),
    ]);
    const { user } = renderScreen(<MyPayslipsPage />, { client });
    const table = await screen.findByRole('table', { name: 'قسائم راتبي، الأحدث أولاً' });
    const rows = within(table).getAllByRole('row');
    expect(rows).toHaveLength(1 + db.payslips.length);
    await user.click(within(rows[1]!).getByRole('button', { name: /^تنزيل PDF/ }));
    expect(await within(rows[1]!).findByText(/req-2/)).toBeInTheDocument();
  });

  it('shows the empty state', async () => {
    const { client } = mockApi([], { linked: false });
    renderScreen(<MyPayslipsPage />, { client });
    expect(await screen.findByText('لا توجد قسائم راتب')).toBeInTheDocument();
  });

  it('shows the denied state on 403', async () => {
    const { client } = mockApi([
      http.get('*/v1/me/payslips', () =>
        HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
      ),
    ]);
    renderScreen(<MyPayslipsPage />, { client });
    expect(await screen.findByRole('heading', { name: /صلاحية/ })).toBeInTheDocument();
  });
});

describe('My violations', () => {
  it('lists only my violations, read only, filtered by status', async () => {
    const { client, requests } = mockApi();
    const { user } = renderScreen(<MyViolationsPage />, { client });
    expect(await screen.findByRole('heading', { level: 1, name: 'مخالفاتي' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'المخالفات المسجّلة عليّ' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 2);
    expect(screen.queryByRole('button', { name: /تسجيل/ })).toBeNull();
    // T-0131: no link to the HR detail page (it holds the investigation notes).
    expect(within(table).queryAllByRole('link')).toHaveLength(0);

    await user.click(screen.getByRole('button', { name: 'بانتظار الاعتماد' }));
    await waitFor(() => expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(1 + 1));
    expect(requests.some((url) => url.pathname === '/v1/me/violations' && url.searchParams.get('status') === 'PENDING_APPROVAL')).toBe(true);
  });
});

describe('self-service navigation', () => {
  it('an employee-only user lands on his home and sees only his own menu', async () => {
    const { client } = mockApi([], { roles: ['employee'] });
    renderScreen(<App />, { client });
    expect(await screen.findByRole('heading', { level: 1, name: /^أهلاً / })).toBeInTheDocument();
    const nav = screen.getAllByRole('navigation', { name: 'القائمة الرئيسية' })[0]!;
    expect(within(nav).getByRole('link', { name: 'قسائم راتبي' })).toHaveAttribute('href', '/me/payslips');
    expect(within(nav).getByRole('link', { name: 'مخالفاتي' })).toHaveAttribute('href', '/me/violations');
    expect(within(nav).queryByRole('link', { name: 'الموظفون' })).toBeNull();
    expect(within(nav).queryByRole('link', { name: 'الموافقات' })).toBeNull();
  });

  it('other roles keep the Today board and get the self-service group', async () => {
    const { client } = mockApi([], { roles: ['hr_admin', 'employee'] });
    renderScreen(<App />, { client });
    const nav = (await screen.findAllByRole('navigation', { name: 'القائمة الرئيسية' }))[0]!;
    expect(within(nav).getByRole('link', { name: 'اليوم' })).toHaveAttribute('href', '/');
    expect(within(nav).getByRole('link', { name: 'صفحتي' })).toHaveAttribute('href', '/me');
    expect(within(nav).getByRole('link', { name: 'الموظفون' })).toBeInTheDocument();
  });
});
