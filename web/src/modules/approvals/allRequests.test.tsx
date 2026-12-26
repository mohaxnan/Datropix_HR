import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { usePathname } from '@/app/router';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_ME, createApprovalsDb, createApprovalsHandlers, submitMockRequest } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { SessionProvider } from '@/modules/auth/session';
import * as letters from '@/modules/letters/lettersModel';
import { renderScreen } from '@/test/fakeApi';
import { allRequestsHref, allRequestsQuery, daysWaiting, readAllFilters, searchText } from './allRequests';
import { AllRequestsPage } from './AllRequestsPage';
import { shortRef } from './approvalsForms';
import { parseRequestRoute } from './paths';
import { RequestDetailPage } from './RequestDetailPage';

const SESSION = http.get('*/v1/auth/session', () =>
  HttpResponse.json({
    user_id: '33333333-3333-4333-8333-333333333333',
    tenant_id: '11111111-1111-4111-8111-111111111111',
    membership_id: MOCK_ME,
    membership_kind: 'MEMBER',
    expires_at: '2030-01-01T00:00:00Z',
    idle_expires_at: '2030-01-01T00:00:00Z',
    csrf_token: 'test-csrf',
    memberships: [
      {
        tenant_id: '11111111-1111-4111-8111-111111111111',
        tenant_name_ar: 'شركة تجريبية',
        tenant_name_en: 'Demo Co.',
        role_codes: ['hr_admin'],
        mfa_required: false,
      },
    ],
  }),
);

/** The seeded requests, and a letter that waits for a role nobody else holds. Today is 11 December 2026. */
function mockApi(extra: RequestHandler[] = []) {
  const db = createApprovalsDb();
  const letter = submitMockRequest(db, MOCK_COLLEAGUE, { request_type_code: 'letters.salary' }, '2026-12-11T06:00:00Z');
  const asked: URL[] = [];
  const watch = http.all('*', ({ request }) => {
    asked.push(new URL(request.url));
  });
  const client = createMockApiClient([watch, ...extra, SESSION, ...createApprovalsHandlers(db)]);
  const mine = db.requests.find((request) => request.requester_membership_id === MOCK_ME && request.status === 'IN_APPROVAL')!;
  const lists = () => asked.filter((url) => url.pathname === '/v1/approvals/all-requests');
  return { client, db, letter, mine, asked, lists };
}

/** The list and the request page at their addresses, as in the app. */
function Pages() {
  const route = parseRequestRoute(usePathname());
  return route?.kind === 'detail' ? <RequestDetailPage key={route.id} id={route.id} /> : <AllRequestsPage />;
}

const withSession = (ui: ReactNode) => <SessionProvider>{ui}</SessionProvider>;
const rowOf = async (id: string) => {
  await screen.findByRole('table');
  return document.querySelector<HTMLElement>(`[data-request-link="${id}"]`)!.closest('tr')!;
};

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'], now: new Date('2026-12-11T09:00:00Z') });
  window.history.replaceState(null, '', '/all-requests');
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('where is my request? (T-0206)', () => {
  it('says whom each request waits for and since when, in Arabic', async () => {
    const { client, mine, letter, db } = mockApi();
    renderScreen(withSession(<Pages />), { client });
    const row = within(await rowOf(mine.id));
    expect(screen.getByRole('heading', { level: 1, name: 'كل الطلبات' })).toBeInTheDocument();
    expect(screen.getByText('5 طلبات')).toBeInTheDocument();
    expect(row.getByText('سارة أحمد')).toBeInTheDocument();
    expect(row.getByText('منى سالم')).toBeInTheDocument();
    expect(row.getByText('منذ 6 أيام')).toBeInTheDocument();
    expect(row.getByText('تجاوز المدة المحددة')).toBeInTheDocument();

    const byRole = within(await rowOf(letter.id));
    expect(byRole.getByText('أخصائي الموارد البشرية')).toBeInTheDocument();
    expect(byRole.getByText('منذ اليوم')).toBeInTheDocument();

    // What waits for the reader himself says so, and he cannot remind himself.
    const toMe = within(await rowOf(db.requests.find((request) => request.assignee_membership_id === MOCK_ME)!.id));
    expect(toMe.getByText('أنت')).toBeInTheDocument();
    expect(toMe.queryByRole('button')).toBeNull();

    const returned = within(await rowOf(db.requests.find((request) => request.status === 'RETURNED')!.id));
    expect(returned.getByText('ليعدّل الطلب ويعيد إرساله')).toBeInTheDocument();
  });

  it('a leave taken back after the approval says so, not "approved" (T-0230)', async () => {
    const { client, mine } = mockApi();
    Object.assign(mine, { status: 'APPROVED', current_step: null, taken_back_at: '2026-12-10T08:00:00Z' });
    const view = renderScreen(withSession(<Pages />), { client });
    const row = within(await rowOf(mine.id));
    expect(row.getByText('ملغى بعد الاعتماد')).toBeInTheDocument();
    expect(row.queryByText('معتمد')).toBeNull();
    view.unmount();
  });

  it('a payroll run is about nobody: the sender is named as the sender', async () => {
    const { client, db } = mockApi();
    const run = db.requests.find((request) => request.requester_membership_id === MOCK_ME)!;
    run.request_type_code = 'payroll_run';
    renderScreen(withSession(<Pages />), { client, locale: 'en' });
    const row = within(await rowOf(run.id));
    expect(row.getByText('Not about one employee')).toBeInTheDocument();
    expect(row.getByText('Sent by Sara Ahmed')).toBeInTheDocument();
  });

  it('searches as typed, filters, and the Excel file is asked with the same question', async () => {
    const save = vi.spyOn(letters, 'saveBlob').mockImplementation(() => {});
    const { client, asked, lists } = mockApi();
    const { user } = renderScreen(withSession(<Pages />), { client, locale: 'en' });
    await screen.findByRole('table');
    await user.type(screen.getByRole('searchbox', { name: 'Employee' }), 'EMP-٠٠٠١ ');
    expect(await screen.findByText('2 requests')).toBeInTheDocument();
    expect(lists().at(-1)!.searchParams.get('q')).toBe('EMP-0001');
    // One question when the typing stops, not one for each key.
    expect(lists()).toHaveLength(2);

    await user.selectOptions(screen.getByLabelText('Status'), 'Past the time limit');
    expect(await screen.findByText('1 request')).toBeInTheDocument();
    // The search is a name or a number: it never enters the address.
    expect(window.location.search).toBe('?state=OVERDUE');
    expect(lists().at(-1)!.searchParams.get('q')).toBe('EMP-0001');

    await user.click(screen.getByRole('button', { name: 'Download Excel' }));
    await waitFor(() => expect(save).toHaveBeenCalledWith('requests-2026-12-11.xlsx', expect.any(Blob)));
    const file = asked.find((url) => url.pathname.endsWith('/xlsx'))!;
    expect(Object.fromEntries(file.searchParams)).toEqual({ q: 'EMP-0001', overdue: 'true' });

    await user.click(screen.getByRole('button', { name: 'Clear filters' }));
    expect(await screen.findByText('5 requests')).toBeInTheDocument();
    expect(screen.getByRole('searchbox', { name: 'Employee' })).toHaveValue('');
  });

  it('says what to do when nothing fits and when the file would be too long', async () => {
    const tooMany = http.get('*/v1/approvals/all-requests/xlsx', () =>
      HttpResponse.json(
        { error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'from', code: 'TOO_MANY_ROWS' }] } },
        { status: 400 },
      ),
    );
    const { client } = mockApi([tooMany]);
    const { user } = renderScreen(withSession(<Pages />), { client, locale: 'en' });
    await screen.findByRole('table');
    await user.click(screen.getByRole('button', { name: 'Download Excel' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('The file holds up to 5000 requests.');
    await user.type(screen.getByRole('searchbox', { name: 'Employee' }), 'nobody');
    expect(await screen.findByText('No request matches these filters.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Download Excel' })).toBeDisabled();
  });

  it('is cards on a phone, with type and dates folded away', async () => {
    const wide = window.matchMedia;
    window.matchMedia = ((query: string) => ({ ...wide(query), matches: query.includes('max-width') })) as typeof window.matchMedia;
    try {
      const { client } = mockApi();
      const { user } = renderScreen(withSession(<Pages />), { client });
      const list = await screen.findByRole('list', { name: 'كل الطلبات' });
      expect(within(list).getAllByRole('listitem')).toHaveLength(5);
      expect(screen.queryByRole('table')).toBeNull();
      expect(screen.queryByLabelText('نوع الطلب')).toBeNull();
      await user.click(screen.getByRole('button', { name: 'تصفية أكثر' }));
      expect(screen.getByLabelText('نوع الطلب')).toBeInTheDocument();
    } finally {
      window.matchMedia = wide;
    }
  });
});

describe('who may know of the page', () => {
  it('without the right it is an address that does not exist, and nothing is asked', async () => {
    const { client, lists } = mockApi();
    renderScreen(withSession(<Pages />), { client, permissions: grantedPermissions(['approvals.type.read']) });
    expect(await screen.findByRole('heading', { name: 'الصفحة غير موجودة', level: 1 })).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent('كل الطلبات');
    expect(lists()).toHaveLength(0);
  });

  it('refused by the server: the same answer, and the title never appears before it', async () => {
    let answer: (response: Response) => void = () => {};
    const waits = new Promise<Response>((resolve) => {
      answer = resolve;
    });
    const { client, lists } = mockApi([http.get('*/v1/approvals/all-requests', () => waits)]);
    renderScreen(withSession(<Pages />), { client });
    await waitFor(() => expect(lists()).toHaveLength(1));
    expect(document.body).not.toHaveTextContent('كل الطلبات');
    answer(HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }));
    expect(await screen.findByRole('heading', { name: 'الصفحة غير موجودة', level: 1 })).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent('كل الطلبات');
  });
});

describe('remind', () => {
  it('one press tells the approver; the row then says when', async () => {
    const { client, db, mine } = mockApi();
    const { user } = renderScreen(withSession(<Pages />), { client, permissions: grantedPermissions([PERMISSION.approvalsRead]) });
    const row = within(await rowOf(mine.id));
    await user.click(row.getByRole('button', { name: `تذكير منى سالم بالطلب ${shortRef(mine.id)}` }));
    expect(await row.findByText('أُرسل التذكير.')).toBeInTheDocument();
    expect(row.getByText(/^ذُكّر اليوم 12:00/)).toBeInTheDocument();
    expect(row.queryByRole('button')).toBeNull();
    expect(db.reminded).toEqual({ [mine.id]: '2026-12-11T09:00:00.000Z' });
  });

  it('somebody else reminded meanwhile: says so, and when', async () => {
    const { client, db, mine } = mockApi();
    const { user } = renderScreen(withSession(<Pages />), { client, locale: 'en' });
    const row = within(await rowOf(mine.id));
    db.reminded = { [mine.id]: '2026-12-11T07:05:00Z' };
    await user.click(row.getByRole('button'));
    expect(await row.findByText(/already sent today/)).toBeInTheDocument();
    expect(row.getByText(/^Reminded today 10:05/)).toBeInTheDocument();
    expect(row.queryByRole('button')).toBeNull();
  });

  it('decided meanwhile: offers the present state; nobody in the role: says so', async () => {
    const { client, mine, letter } = mockApi();
    const { user } = renderScreen(withSession(<Pages />), { client, locale: 'en' });
    const empty = within(await rowOf(letter.id));
    await user.click(empty.getByRole('button'));
    expect(await empty.findByText('There is nobody else to remind.')).toBeInTheDocument();

    const row = within(await rowOf(mine.id));
    mine.status = 'APPROVED';
    mine.decided_at = '2026-12-11T08:59:00Z';
    await user.click(row.getByRole('button'));
    expect(await row.findByText('This request no longer waits for anyone.')).toBeInTheDocument();
    await user.click(row.getByRole('button', { name: 'Refresh' }));
    await waitFor(async () => expect(within(await rowOf(mine.id)).getByText('Approved')).toBeInTheDocument());
  });

  it('a reminder of an earlier day is named and does not block', async () => {
    const { client, db, mine } = mockApi();
    db.reminded = { [mine.id]: '2026-12-10T07:00:00Z' };
    renderScreen(withSession(<Pages />), { client, locale: 'en' });
    const row = within(await rowOf(mine.id));
    expect(row.getByText(/^Last reminder .*10 Dec 2026/)).toBeInTheDocument();
    expect(row.getByRole('button')).toBeEnabled();
  });
});

describe('the request itself', () => {
  it('the way back finds the search again, which the address does not carry', async () => {
    const { client, mine, lists } = mockApi();
    const { user } = renderScreen(withSession(<Pages />), { client, locale: 'en' });
    await screen.findByRole('table');
    await user.type(screen.getByRole('searchbox', { name: 'Employee' }), 'EMP-0001');
    expect(await screen.findByText('2 requests')).toBeInTheDocument();
    await user.click(within(await rowOf(mine.id)).getByRole('link'));
    await user.click(await screen.findByRole('link', { name: 'Back to all requests' }));
    expect(await screen.findByText('2 requests')).toBeInTheDocument();
    expect(window.location.search).toBe('');
    expect(screen.getByRole('searchbox', { name: 'Employee' })).toHaveValue('EMP-0001');
    expect(lists().at(-1)!.searchParams.get('q')).toBe('EMP-0001');
  });

  it('opened from the list: reminds, prints in either language, and leads back to the same list and row', async () => {
    const save = vi.spyOn(letters, 'saveBlob').mockImplementation(() => {});
    window.history.replaceState(null, '', '/all-requests?state=IN_APPROVAL');
    const { client, mine, asked } = mockApi();
    const { user } = renderScreen(withSession(<Pages />), { client, locale: 'en' });
    await user.click(within(await rowOf(mine.id)).getByRole('link'));

    await user.click(await screen.findByRole('button', { name: /^Remind Mona Salem/ }));
    expect(await screen.findByText('Reminder sent.')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Print (PDF)' }));
    await user.click(await screen.findByRole('menuitem', { name: 'English copy' }));
    await waitFor(() => expect(save).toHaveBeenCalledWith(expect.stringMatching(/^request-.+-en\.pdf$/), expect.any(Blob)));
    expect(asked.find((url) => url.pathname.endsWith('/pdf'))!.searchParams.get('language')).toBe('EN');

    await user.click(screen.getByRole('link', { name: 'Back to all requests' }));
    expect(`${window.location.pathname}${window.location.search}`).toBe('/all-requests?state=IN_APPROVAL');
    const row = await rowOf(mine.id);
    await waitFor(() => expect(within(row).getByRole('link')).toHaveFocus());
  });

  it('opened from elsewhere: the way back stays «my requests»; withheld amounts are said, not called "no details"', async () => {
    const { client, db, mine } = mockApi([
      http.get('*/v1/approvals/requests/:id', () => {
        const { steps, ...request } = db.requests.find((one) => one.id === mine.id)!;
        return HttpResponse.json({
          request: { ...request, facts: {} },
          steps,
          history: [],
          form_version: null,
          answers: null,
          form_fields: [],
          facts_withheld: true,
        });
      }),
    ]);
    renderScreen(withSession(<RequestDetailPage id={mine.id} />), { client, locale: 'en' });
    expect(await screen.findByText('This request has amounts you cannot see: they need another permission.')).toBeInTheDocument();
    expect(screen.queryByText('No details were entered.')).toBeNull();
    expect(screen.getByRole('link', { name: 'Back' })).toHaveAttribute('href', '/requests');
    // An answer without the reminder fields (an older server) offers no reminder.
    expect(screen.queryByRole('button', { name: /^Remind/ })).toBeNull();
  });
});

describe('who decides', () => {
  const decisions = () => screen.queryByRole('group', { name: 'Your decision' });

  it('HR reads a request that waits for somebody else: whom it waits for, the history and the print, no decision', async () => {
    const { client, db } = mockApi();
    const theirs = submitMockRequest(db, MOCK_COLLEAGUE, { request_type_code: 'leave.annual' }, '2026-12-11T06:00:00Z');
    renderScreen(withSession(<RequestDetailPage id={theirs.id} />), { client, locale: 'en' });
    expect(await screen.findByText(/^Now with: Mona Salem/)).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'History' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^Remind Mona Salem/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Print (PDF)' })).toBeInTheDocument();
    expect(decisions()).toBeNull();
    for (const name of ['Approve', 'Return for changes', 'Reject']) expect(screen.queryByRole('button', { name })).toBeNull();
  });

  it('whom it waits for decides, and so does his delegate of today', async () => {
    const { client, db } = mockApi();
    const toMe = db.requests.find((request) => request.assignee_membership_id === MOCK_ME)!;
    const first = renderScreen(withSession(<RequestDetailPage id={toMe.id} />), { client, locale: 'en' });
    expect(await screen.findByRole('button', { name: 'Approve' })).toBeInTheDocument();
    expect(decisions()).toBeInTheDocument();
    first.unmount();

    const theirs = submitMockRequest(db, MOCK_COLLEAGUE, { request_type_code: 'leave.annual' }, '2026-12-11T06:00:00Z');
    db.delegations.push({
      id: '50000000-0000-4000-8000-000000000001',
      from_membership_id: theirs.assignee_membership_id!,
      to_membership_id: MOCK_ME,
      request_type_id: null,
      starts_on: '2026-12-11',
      ends_on: '2026-12-11',
      revoked_at: null,
      created_by_membership_id: theirs.assignee_membership_id!,
      created_at: '2026-12-10T06:00:00Z',
      from_employee: null,
      to_employee: null,
    });
    renderScreen(withSession(<RequestDetailPage id={theirs.id} />), { client, locale: 'en' });
    expect(await screen.findByRole('button', { name: 'Reject' })).toBeInTheDocument();
  });
});

describe('the address and the question', () => {
  it('keeps what it knows and drops the rest', () => {
    const filters = readAllFilters('?q=sara&state=LATE&type=leave&from=2026-12-01&to=2026-13-99');
    expect(filters).toEqual({ q: '', state: '', type: 'leave', from: '2026-12-01', to: '' });
    expect(allRequestsHref({ ...filters, q: 'sara' })).toBe('/all-requests?type=leave&from=2026-12-01');
    expect(allRequestsQuery({ ...filters, q: 'sara', state: 'REJECTED' })).toEqual({
      q: 'sara',
      status: 'REJECTED',
      request_type_code: 'leave',
      from: '2026-12-01',
    });
    expect(searchText('  أحمد ١٢ ')).toBe('أحمد 12');
  });

  it('counts Saudi days', () => {
    // 21:00 UTC is the next day in Riyadh.
    expect(daysWaiting('2026-12-10T21:00:00Z', '2026-12-11')).toBe(0);
    expect(daysWaiting('2026-12-10T20:59:00Z', '2026-12-11')).toBe(1);
  });
});
