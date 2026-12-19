import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import {
  MOCK_COLLEAGUE,
  MOCK_HR,
  MOCK_ME,
  assignMock,
  createApprovalsDb,
  createApprovalsHandlers,
  mockPersonOf,
  seedOnBehalf,
  submitMockRequest,
} from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { asApiObject } from './approvalsTypes';
import { sentFor } from './forWhom';
import { InboxPage } from './InboxPage';
import { MyRequestsPage } from './MyRequestsPage';
import { RequestDetailPage } from './RequestDetailPage';

vi.setConfig({ testTimeout: 20_000 });

const colleague = mockPersonOf(MOCK_COLLEAGUE)!;
const hr = mockPersonOf(MOCK_HR)!;
const NAME = `${colleague.full_name_ar} · ${colleague.employee_code}`;
const FOR_HIM = `الطلب يخص: ${NAME}`;
const LOAN = { id: 'a0000000-0000-4000-8000-000000000001', kind: 'LOAN', principal: 1_200_000, installment_count: 6, first_month: '2027-01' };
const LETTER = { id: 'b0000000-0000-4000-8000-000000000001', letter_type: 'EMBASSY', language: 'AR' };
const READS = grantedPermissions([PERMISSION.loansRead, PERMISSION.lettersRead]);
const NOBODY = grantedPermissions([]);

const refuse = (status: number, code: string) => () =>
  HttpResponse.json({ error: { code, message: 'x', request_id: null, details: [] } }, { status });

/** `asked`: the records read. `employee` requests are always refused, as for a manager on the server. */
function setup(extra: RequestHandler[] = []) {
  const db = createApprovalsDb({ withRequests: false });
  const seeded = seedOnBehalf(db, { loan: LOAN, letter: LETTER });
  const asked: string[] = [];
  const client = createMockApiClient([
    http.all('*', ({ request }) => {
      const { pathname } = new URL(request.url);
      if (/^\/v1\/(loans|letters|people)\//.test(pathname)) asked.push(pathname);
      return undefined;
    }),
    ...extra,
    http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: db.me }))),
    http.get('*/v1/people/employees/:id', refuse(403, 'FORBIDDEN')),
    http.get('*/v1/loans/:id', () => HttpResponse.json({ ...LOAN, note: 'ظرف عائلي' })),
    http.get('*/v1/letters/:id', () => HttpResponse.json({ ...LETTER, purpose: 'سفر للعلاج', addressee: 'سفارة المثال' })),
    ...createApprovalsHandlers(db),
  ]);
  return { db, client, asked, ...seeded };
}

const rowOf = (id: string, tag: 'tr' | 'li') => document.querySelector(`[data-request-link="${id}"]`)!.closest(tag) as HTMLElement;
const details = async (name = 'تفاصيل الطلب') => within(await screen.findByRole('region', { name }));
const value = (box: ReturnType<typeof within>, label: string) => box.getByText(label, { selector: 'dt' }).nextElementSibling;

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('whom a request is for (T-0194)', () => {
  it('compares the two employees, and never takes the sender of a payroll run for one', () => {
    const request = (requester: typeof hr | null, subject: typeof hr | null, request_type_code = 'loan') => ({ requester, subject, request_type_code });
    expect(sentFor(request(hr, colleague))).toBe(colleague);
    expect(sentFor(request(colleague, { ...colleague }))).toBeNull();
    expect(sentFor(request(null, colleague))).toBe(colleague);
    expect(sentFor(request(hr, null))).toBeNull();
    expect(sentFor(request(hr, hr, 'payroll_run'))).toBeNull();
    expect(sentFor(request(null, hr, 'payroll_run'))).toBeNull();
    expect(sentFor(request(hr, colleague, 'payroll_run'))).toBeNull();
  });

  it('inbox: the row, the buttons and the decision dialog name him; the sender stays the requester', async () => {
    const { client, loan } = setup();
    const { user } = renderScreen(<InboxPage />, { client, permissions: NOBODY });
    await screen.findByRole('table');
    const row = rowOf(loan.id, 'tr');
    expect(within(row).getByRole('rowheader')).toHaveTextContent(FOR_HIM);
    expect(within(row).getByText(`${hr.full_name_ar} · ${hr.employee_code}`)).toBeInTheDocument();
    for (const action of ['اعتماد', 'إعادة', 'رفض']) {
      const button = within(row).getByRole('button', { name: new RegExp(`^${action} الطلب .*، الطلب يخص ${NAME}$`) });
      await user.click(button);
      expect(await screen.findByRole('dialog')).toHaveTextContent(FOR_HIM);
      await user.keyboard('{Escape}');
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    }
  });

  it('inbox on a phone: the card names him', async () => {
    const original = window.matchMedia;
    window.matchMedia = ((query: string) => ({ ...original(query), matches: query.includes('max-width'), media: query, addEventListener: () => undefined, removeEventListener: () => undefined })) as typeof window.matchMedia;
    try {
      const { client, letter } = setup();
      renderScreen(<InboxPage />, { client, permissions: NOBODY, locale: 'en' });
      await screen.findAllByRole('button', { name: /^Approve request/ });
      expect(screen.queryByRole('table')).toBeNull();
      expect(rowOf(letter.id, 'li')).toHaveTextContent(`Request is for: ${colleague.full_name_en} · ${colleague.employee_code}`);
    } finally {
      window.matchMedia = original;
    }
  });

  it('one’s own request gets no such line and keeps its button names', async () => {
    const { client, db } = setup();
    db.requests.length = 0;
    const own = submitMockRequest(db, MOCK_COLLEAGUE, { request_type_code: 'loan', subject_ref: colleague.id, facts: asApiObject({}) }, '2026-12-10T08:00:00Z');
    assignMock(own, MOCK_ME);
    renderScreen(<InboxPage />, { client, permissions: NOBODY });
    await screen.findByRole('table');
    expect(screen.queryByText(/الطلب يخص/)).toBeNull();
    expect(screen.getByRole('button', { name: /^اعتماد الطلب/ })).not.toHaveAccessibleName(/يخص/);
  });

  it('my requests: those I sent for him say so', async () => {
    const { client, db } = setup();
    db.me = MOCK_HR;
    submitMockRequest(db, MOCK_HR, { request_type_code: 'loan', facts: asApiObject({}) }, '2026-12-10T08:00:00Z');
    renderScreen(<SessionProvider><MyRequestsPage /></SessionProvider>, { client });
    await screen.findByRole('table');
    const rows = screen.getAllByRole('rowheader').map((cell) => cell.textContent);
    expect(rows).toHaveLength(4);
    expect(rows.filter((text) => text?.includes(FOR_HIM))).toHaveLength(3);
  });
});

describe('the correction card (T-0194)', () => {
  const CORRECTION = {
    id: 'c0000000-0000-4000-8000-000000000001',
    employee_id: colleague.id,
    work_date: '2026-12-08',
    check_in_at: '2026-12-08T05:00:00Z',
    check_out_at: null,
    reason: 'نسيت البصمة',
    status: 'PENDING',
  };

  async function open(subject: typeof colleague | null) {
    const api = setup([http.get('*/v1/time/corrections/:id', () => HttpResponse.json(CORRECTION))]);
    Object.assign(api.loan, { request_type_code: 'attendance_correction', entity_ref: CORRECTION.id, facts: asApiObject({ work_date: '2026-12-08' }), subject });
    renderScreen(<RequestDetailPage id={api.loan.id} />, { client: api.client, permissions: NOBODY });
    await screen.findByText('نسيت البصمة');
    return { ...api, name: screen.getByText('الموظف', { selector: 'dt' }).nextElementSibling };
  }

  it('names the employee from the request and does not ask for his record', async () => {
    const { name, asked } = await open(colleague);
    expect(name).toHaveTextContent(NAME);
    expect(asked.filter((path) => path.startsWith('/v1/people/employees/') && !path.endsWith('/attendance'))).toEqual([]);
  });

  it('without a name it says so in words', async () => {
    const { name } = await open(null);
    expect(name).toHaveTextContent('لا يمكن عرض الاسم هنا. اسأل مقدّم الطلب.');
  });
});

describe('what the loan and the letter say (T-0194)', () => {
  it('a new loan request: first month from its facts, once, and the note from the loan', async () => {
    const { client, loan } = setup();
    renderScreen(<RequestDetailPage id={loan.id} />, { client, permissions: READS });
    const box = await details();
    expect(await box.findByText('ظرف عائلي')).toBeInTheDocument();
    expect(value(box, 'ملاحظة الطلب')).toHaveTextContent('ظرف عائلي');
    expect(value(box, 'أول شهر للخصم')).toHaveTextContent('يناير 2027');
    expect(box.queryByText(/لا تظهر هنا/)).toBeNull();
  });

  it('a request for custody: the company\'s own type, when, and why come from the custody request (T-0154)', async () => {
    const { client, db } = setup([
      http.get('*/v1/custody/requests/:id', () =>
        HttpResponse.json({ custody_type: { name_ar: 'حاسب للتصميم', name_en: 'Design laptop' }, wanted_on: '2027-01-10', expected_return_on: null, reason: 'مشروع جديد' }),
      ),
    ]);
    const request = submitMockRequest(db, MOCK_COLLEAGUE, { request_type_code: 'loan', facts: asApiObject({}) }, '2026-12-10T08:00:00Z');
    // The mock's catalogue has no such type.
    Object.assign(request, { request_type_code: 'custody_request', facts: asApiObject({ kind: 'ISSUE', category: 'LAPTOP' }), entity_ref: LOAN.id });
    renderScreen(<RequestDetailPage id={request.id} />, { client, permissions: grantedPermissions([PERMISSION.custodyAssignmentRead]) });
    const box = await details();
    expect(await box.findByText('مشروع جديد')).toBeInTheDocument();
    expect(value(box, 'النوع المطلوب')).toHaveTextContent('حاسب للتصميم');
    expect(value(box, 'مطلوب من')).toHaveTextContent('10 يناير 2027');
    expect(value(box, 'الفئة')).toHaveTextContent('حاسب محمول');
    expect(box.queryByText('موعد الإعادة المتوقع')).toBeNull();
  });

  it('an older one has no first month in its facts: it comes from the loan', async () => {
    const { client, oldLoan } = setup();
    renderScreen(<RequestDetailPage id={oldLoan.id} />, { client, permissions: READS, locale: 'en' });
    const box = await details('Request details');
    expect(await box.findByText('January 2027')).toBeInTheDocument();
    expect(value(box, 'First month to deduct')).toHaveTextContent('January 2027');
    expect(value(box, 'Note with the request')).toHaveTextContent('ظرف عائلي');
  });

  it('the letter: purpose and addressee; an empty one is left out', async () => {
    const { client, letter } = setup();
    const page = renderScreen(<RequestDetailPage id={letter.id} />, { client, permissions: READS });
    let box = await details();
    expect(await box.findByText('سفر للعلاج')).toBeInTheDocument();
    expect(value(box, 'الغرض من الخطاب')).toHaveTextContent('سفر للعلاج');
    expect(value(box, 'الجهة الموجّه إليها الخطاب')).toHaveTextContent('سفارة المثال');
    page.unmount();

    const bare = setup([http.get('*/v1/letters/:id', () => HttpResponse.json({ ...LETTER, purpose: ' ', addressee: null }))]);
    renderScreen(<RequestDetailPage id={bare.letter.id} />, { client: bare.client, permissions: READS });
    box = await details();
    await waitFor(() => expect(box.queryByText('جارٍ التحميل…')).toBeNull());
    expect(box.queryByText('الغرض من الخطاب')).toBeNull();
    expect(box.queryByText('الجهة الموجّه إليها الخطاب')).toBeNull();
  });

  it.each([
    [403, 'FORBIDDEN'],
    [404, 'NOT_FOUND'],
  ])('refused with %i: the facts stay, nothing extra and no error', async (status, code) => {
    const { client, oldLoan, letter, asked } = setup([
      http.get('*/v1/loans/:id', refuse(status, code)),
      http.get('*/v1/letters/:id', refuse(status, code)),
    ]);
    for (const request of [oldLoan, letter]) {
      const page = renderScreen(<RequestDetailPage id={request.id} />, { client, permissions: READS });
      const box = await details();
      await waitFor(() => expect(asked).toContain(`/v1/${request === letter ? 'letters' : 'loans'}/${request.entity_ref}`));
      await waitFor(() => expect(box.queryByText('جارٍ التحميل…')).toBeNull());
      expect(box.getByText(request === letter ? 'نوع الخطاب' : 'مبلغ السلفة')).toBeInTheDocument();
      expect(box.queryByText(/أول شهر للخصم|ملاحظة الطلب|الغرض من الخطاب|تعذّر/)).toBeNull();
      page.unmount();
    }
  });

  it('without the right to such records it does not even ask', async () => {
    const { client, loan, letter, asked } = setup();
    for (const request of [loan, letter]) {
      const page = renderScreen(<RequestDetailPage id={request.id} />, { client, permissions: NOBODY });
      await details();
      page.unmount();
    }
    expect(asked).toEqual([]);
  });

  it('a failure of the server is said, and can be tried again', async () => {
    let broken = true;
    const { client, loan } = setup([http.get('*/v1/loans/:id', () => (broken ? HttpResponse.error() : undefined))]);
    const { user } = renderScreen(<RequestDetailPage id={loan.id} />, { client, permissions: READS });
    const retry = await screen.findByRole('button', { name: 'حاول مرة أخرى' });
    expect(screen.getByText(/تعذّر تحميل بقية تفاصيل الطلب/)).toBeInTheDocument();
    broken = false;
    await user.click(retry);
    expect(await screen.findByText('ظرف عائلي')).toBeInTheDocument();
  });
});

describe('the consent to a loan deduction (T-0228)', () => {
  const consent_check = { state: 'MISSING', month: '2027-01', together: 200_000, share_bp: 2000, share_band: 'ABOVE_LIMIT', limit_bp: 1000, ticked_for_him: true };
  const loan = http.get('*/v1/loans/:id', () => HttpResponse.json({ ...LOAN, stage: 'AWAITING_APPROVAL', consent_check }));

  it('the approver reads what is taken, what is missing, and that the tick of somebody else does not count', async () => {
    const { client, loan: request } = setup([loan]);
    const { user } = renderScreen(<RequestDetailPage id={request.id} />, { client, permissions: READS });
    expect(await screen.findByText('موافقة الموظف ناقصة')).toBeInTheDocument();
    expect(screen.getByText(/2,000\.00 ر\.س في يناير 2027، أي 20٪ من أجره الشهري اليوم\. تُطلب موافقته فوق 10٪/)).toBeInTheDocument();
    expect(screen.getByText(/ولا تُحتسب: الموافقة من الموظف نفسه/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'إلى الورقة الموقّعة' }));
    expect(`${window.location.pathname}${window.location.hash}`).toBe(`/loans/${LOAN.id}#papers`);
  });

  it('without the right to loans nothing of it is shown', async () => {
    const { client, loan: request } = setup([loan]);
    renderScreen(<RequestDetailPage id={request.id} />, { client, permissions: NOBODY });
    await details();
    expect(screen.queryByText('موافقة الموظف ناقصة')).toBeNull();
  });
});
