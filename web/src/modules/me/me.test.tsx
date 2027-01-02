import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/app/App';
import { isSelfServiceOnly } from '@/lib/selfService';
import { createCustodyDb, createCustodyHandlers } from '@/mocks/custodyHandlers';
import { createDisciplineDb, createDisciplineHandlers, decideObjection, exemptMock, fileObjection } from '@/mocks/disciplineHandlers';
import { createLettersDb, createLettersHandlers } from '@/mocks/lettersHandlers';
import { type MeDb, createMeDb, createMeHandlers, summaryOf } from '@/mocks/meHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createLoansDb, createLoansHandlers } from '@/mocks/loansHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { isStaleDay, MyHomePage } from './MyHomePage';
import { MyPayslipsPage } from './MyPayslipsPage';
import { MyViolationPage } from './MyViolationPage';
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
    expect(within(leave).getByText('16 يومًا')).toBeInTheDocument();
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
    await user.click(await within(card).findByRole('button', { name: 'راجع وأكّد حاسب محمول 14 بوصة' }));
    // He reads the undertaking before he confirms (T-0154).
    const dialog = await screen.findByRole('dialog', { name: 'تأكيد استلام عهدة' });
    await user.click(await within(dialog).findByRole('checkbox', { name: /^قرأت التعهد/ }));
    await user.click(within(dialog).getByRole('button', { name: 'أؤكّد الاستلام' }));
    await waitFor(() => expect(within(card).getByText('تم تأكيد الاستلام')).toBeInTheDocument());
    const laptop = custody.assignments.find((item) => item.asset_name === 'حاسب محمول 14 بوصة')!;
    expect(laptop).toMatchObject({ acknowledged: true, acknowledged_via: 'EMPLOYEE' });
  });

  it('asks about a loan deduction that waits for my answer, above the cards (T-0228)', async () => {
    const loans = createLoansDb({ people: createPeopleDb({ count: 6 }) });
    const { client } = mockApi(createLoansHandlers(loans));
    renderScreen(<MyHomePage />, { client });
    const box = within(await screen.findByRole('region', { name: 'سؤال ينتظر جوابك' }));
    expect(box.getByRole('link', { name: /^اقرأ المبالغ وأجب/ })).toHaveAttribute('href', `/loans/${loans.loans[0]!.id}/consent`);
  });

  it('says when it could not check the loans, and nothing to who may not read them', async () => {
    const answer = (status: number, code: string) =>
      http.get('*/v1/loans', () => HttpResponse.json({ error: { code, message: 'x', request_id: null, details: [] } }, { status }));
    const broken = renderScreen(<MyHomePage />, { client: mockApi([answer(500, 'INTERNAL')]).client });
    expect(await screen.findByText(/تعذّر التحقق مما إذا كانت سلفة لك تنتظر جوابك/)).toBeInTheDocument();
    broken.unmount();
    renderScreen(<MyHomePage />, { client: mockApi([answer(403, 'FORBIDDEN')]).client });
    expect(await screen.findByRole('region', { name: 'قسائم الراتب' })).toBeInTheDocument();
    expect(screen.queryByText(/سلفة لك تنتظر جوابك/)).toBeNull();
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
    vi.spyOn(window, 'matchMedia').mockImplementation(
      (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
    );
    const { user } = renderScreen(<MyPayslipsPage />, { client });
    const table = await screen.findByRole('table', { name: 'قسائم راتبي، الأحدث أولاً' });
    const rows = within(table).getAllByRole('row');
    expect(rows).toHaveLength(1 + db.payslips.length);
    await user.click(within(rows[1]!).getByRole('button', { name: /^تنزيل PDF/ }));
    expect(await within(rows[1]!).findByText(/req-2/)).toBeInTheDocument();
  });

  it('on a phone each month is a card that says whether it was paid, and when (T-0150)', async () => {
    vi.spyOn(window, 'matchMedia').mockImplementation(
      (query) => ({ matches: false, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
    );
    const { client } = mockApi();
    renderScreen(<MyPayslipsPage />, { client });
    const cards = within(await screen.findByRole('list', { name: 'قسائم راتبي، الأحدث أولاً' })).getAllByRole('listitem');
    expect(cards[0]).toHaveTextContent('لم يُسجَّل صرف هذا الراتب بعد');
    expect(cards[1]).toHaveTextContent(/سُجّل صرف راتبك في .*، تحويل بنكي\./);
    // A month that nobody followed says nothing: it is not called unpaid.
    expect(cards[2]).not.toHaveTextContent(/صرف/);
  });

  describe('did the money arrive? (T-0150 slice 2)', () => {
    const phone = () =>
      vi.spyOn(window, 'matchMedia').mockImplementation(
        (query) => ({ matches: false, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
      );
    const cardOf = async (index: number) =>
      within(within(await screen.findByRole('list', { name: 'قسائم راتبي، الأحدث أولاً' })).getAllByRole('listitem')[index]!);

    it('"not received" goes to HR with a note, and he can still confirm later; his own yes is final', async () => {
      phone();
      const sent: unknown[] = [];
      const { client, db } = mockApi([
        http.post('*/v1/me/payslips/:runId/receipt', async ({ request }) => {
          sent.push(await request.clone().json());
          return undefined;
        }),
      ]);
      const { user } = renderScreen(<MyPayslipsPage />, { client });
      const card = await cardOf(1);
      expect(card.getByText('هل وصلك المبلغ؟')).toBeInTheDocument();
      // A salary that is still due asks nothing.
      expect((await cardOf(0)).queryByText('هل وصلك المبلغ؟')).toBeNull();
      await user.click(card.getByRole('button', { name: /^لم أستلم/ }));
      const dialog = within(await screen.findByRole('dialog'));
      expect(dialog.getByText(/قد يحتاج التحويل البنكي وقتًا/)).toBeInTheDocument();
      await user.type(dialog.getByLabelText(/^ملاحظة/), 'لم يصل شيء إلى حسابي');
      await user.click(dialog.getByRole('button', { name: 'أرسل: لم أستلم' }));
      expect(await card.findByText(/وصلت إجابتك إلى الموارد البشرية/)).toBeInTheDocument();
      expect(sent).toEqual([{ answer: 'NOT_RECEIVED', note: 'لم يصل شيء إلى حسابي', expected_version: 1 }]);

      await user.click(card.getByRole('button', { name: /^وصل المبلغ، استلمت/ }));
      const confirm = within(await screen.findByRole('dialog'));
      expect(confirm.getByText('لا يمكنك التراجع عن التأكيد بعد ذلك.')).toBeInTheDocument();
      await user.click(confirm.getByRole('button', { name: 'نعم، استلمت' }));
      expect(await card.findByText('أكّدت أنك استلمت المبلغ.')).toBeInTheDocument();
      expect(card.queryByRole('button', { name: /أستلم|استلمت/ })).toBeNull();
      expect(db.payslips[1]!.payment).toMatchObject({ status: 'RECEIVED', receipt_via: 'EMPLOYEE' });
    });

    it('a signed sheet that HR recorded leaves him the word "not received"', async () => {
      phone();
      const { client, db } = mockApi();
      Object.assign(db.payslips[1]!.payment!, { status: 'RECEIVED', receipt_via: 'SIGNED_SHEET', can_answer: true, version: 2 });
      renderScreen(<MyPayslipsPage />, { client });
      const card = await cardOf(1);
      expect(card.getByText(/سجّلت الموارد البشرية أنك وقّعت على استلامه/)).toBeInTheDocument();
      expect(card.getByRole('button', { name: /^لم أستلم/ })).toBeInTheDocument();
      expect(card.queryByRole('button', { name: /^نعم/ })).toBeNull();
    });

    it('the record changed before his answer: nothing is saved, and he sees how it is now', async () => {
      phone();
      const { client, db } = mockApi();
      const { user } = renderScreen(<MyPayslipsPage />, { client });
      const card = await cardOf(1);
      await user.click(card.getByRole('button', { name: /^نعم، استلمت/ }));
      // HR took the record back meanwhile.
      db.payslips[1]!.payment = { status: 'DUE', paid_on: null, method: null, receipt_via: null, can_answer: false, version: 2 };
      await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'نعم، استلمت' }));
      expect(await card.findByText(/تغيّر سجل هذا الراتب قبل إجابتك/)).toBeInTheDocument();
      expect(card.getByText(/لم يُسجَّل صرف هذا الراتب بعد/)).toBeInTheDocument();
      expect(card.queryByRole('button', { name: /استلمت/ })).toBeNull();
    });

    it('the home page asks too, for the latest salary', async () => {
      const { client, db } = mockApi();
      db.payslips[0]!.payment = { status: 'HANDED_OVER', paid_on: '2026-12-01', method: 'BANK_TRANSFER', receipt_via: null, can_answer: true, version: 1 };
      renderScreen(<MyHomePage />, { client });
      const card = within(await screen.findByRole('region', { name: 'قسائم الراتب' }));
      expect(card.getByRole('button', { name: /^نعم، استلمت/ })).toBeInTheDocument();
      expect(card.getByRole('button', { name: /^لم أستلم/ })).toBeInTheDocument();
    });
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
  it('lists my cases as cards with the stage in my words, the one action and the countdown (spec 09 §7)', async () => {
    const { client, requests, discipline, db } = mockApi();
    const { user } = renderScreen(<MyViolationsPage />, { client });
    expect(await screen.findByRole('heading', { level: 1, name: 'مخالفاتي' })).toBeInTheDocument();
    const list = await screen.findByRole('list', { name: 'المخالفات المسجّلة عليّ' });
    const cards = within(list).getAllByRole('listitem');
    expect(cards).toHaveLength(2);
    expect(screen.getByText('لديك مخالفة تحتاج إجراءً منك قبل انتهاء مهلتها.')).toBeInTheDocument();
    const [pending, decided] = [discipline.violations[1]!, discipline.violations[0]!];
    expect(pending.employee_id).toBe(db.employeeId);
    const pendingCard = within(list).getByRole('link', { name: 'تقديم إفادتي' }).closest('li')!;
    expect(within(pendingCard).getByText('بانتظار إفادتك')).toBeInTheDocument();
    expect(within(pendingCard).getByText(/متبقٍ 5 أيام/)).toBeInTheDocument();
    expect(within(pendingCard).getByRole('link', { name: 'تقديم إفادتي' })).toHaveAttribute('href', `/me/violations/${pending.id}`);
    const decidedCard = within(list).getByRole('link', { name: 'الاطلاع والإقرار' }).closest('li')!;
    expect(within(decidedCard).getByText('صدر القرار · يمكنك الاعتراض')).toBeInTheDocument();
    expect(within(decidedCard).getByText(/متبقٍ يوم واحد/)).toBeInTheDocument();
    expect(within(decidedCard).getAllByRole('link')[0]).toHaveAttribute('href', `/me/violations/${decided.id}`);
    // No HR page link (T-0131) and nothing to record.
    expect(within(list).queryAllByRole('link').some((link) => link.getAttribute('href')?.startsWith('/discipline'))).toBe(false);
    expect(screen.queryByRole('button', { name: /تسجيل/ })).toBeNull();

    await user.click(screen.getByRole('button', { name: 'بانتظار الاعتماد' }));
    await waitFor(() => expect(within(screen.getByRole('list', { name: 'المخالفات المسجّلة عليّ' })).getAllByRole('listitem')).toHaveLength(1));
    expect(requests.some((url) => url.pathname === '/v1/me/violations' && url.searchParams.get('status') === 'PENDING_APPROVAL')).toBe(true);
  });

  it('says so, positively, when nothing is recorded', async () => {
    const { client, discipline } = mockApi();
    discipline.violations.length = 0;
    renderScreen(<MyViolationsPage />, { client, locale: 'en' });
    expect(await screen.findByText('You have no recorded violations.')).toBeInTheDocument();
  });
});

describe('My violation page (spec 09 §8)', () => {
  it('S1: shows my rights and the days left, takes my statement once, and HR sees it in the timeline (check 1)', async () => {
    const { client, discipline } = mockApi();
    const pending = discipline.violations[1]!;
    const { user } = renderScreen(<MyViolationPage id={pending.id} />, { client });
    expect(await screen.findByRole('heading', { level: 1, name: 'التأخر عن العمل حتى 15 دقيقة' })).toBeInTheDocument();
    expect(screen.getByText('بانتظار إفادتك')).toBeInTheDocument();
    expect(screen.getByText(/متبقٍ 5 أيام/)).toBeInTheDocument();
    expect(screen.getByText('المرة 2 لهذا النوع من بين المخالفات التي تُحسب عند التكرار.')).toBeInTheDocument();
    expect(screen.getByText(/الجزاء المقترح: خصم 5٪ من أجر يوم/)).toBeInTheDocument();
    expect(screen.getByText(/لن يُعتمد الجزاء قبل .* إلا إذا قدّمت إفادتك قبل ذلك/)).toBeInTheDocument();
    // Never the investigation notes (D4/A2).
    expect(screen.queryByText(/زحمة الطريق/)).toBeNull();
    // One primary action.
    expect(screen.getAllByRole('button', { name: /تقديم|الاطلاع|سحب/ })).toHaveLength(1);

    await user.click(screen.getByRole('button', { name: 'تقديم إفادتي' }));
    const dialog = await screen.findByRole('dialog', { name: 'تقديم إفادتي' });
    expect(within(dialog).getByText('لا يمكن تعديل الإفادة بعد إرسالها.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'إرسال الإفادة' }));
    expect(within(dialog).getByText('اكتب النص قبل الإرسال.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^إفادتك/), 'تأخرت بسبب حادث على الطريق.');
    await user.click(within(dialog).getByRole('button', { name: 'إرسال الإفادة' }));
    await waitFor(() => expect(pending.statement).toBe('تأخرت بسبب حادث على الطريق.'));
    expect(await screen.findByText('أُرسلت إفادتك.')).toBeInTheDocument();
    expect(await screen.findByText('قيد القرار')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تقديم إفادتي' })).toBeNull();
    expect(discipline.events.get(pending.id)!.map((event) => event.kind)).toContain('STATEMENT_SUBMITTED');
    // The timeline is collapsed by default.
    const toggle = screen.getByRole('button', { name: /السجل الزمني/ });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    await user.click(toggle);
    expect(await screen.findByText('قدّم الموظف إفادته')).toBeInTheDocument();
  });

  it('S3 → S4 → S5: acknowledge (not agreement), file one objection, then withdraw it (check 4)', async () => {
    const { client, discipline } = mockApi();
    const decided = discipline.violations[0]!;
    const { user } = renderScreen(<MyViolationPage id={decided.id} />, { client, locale: 'en' });
    expect(await screen.findByText('Decided · you can object')).toBeInTheDocument();
    expect(screen.getByText(/You can file one written objection until/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Acknowledge receipt' })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Acknowledge receipt' }));
    const ack = await screen.findByRole('dialog', { name: 'Acknowledge receipt' });
    expect(within(ack).getByText(/It is not agreement and doesn't stop you from objecting/)).toBeInTheDocument();
    await user.click(within(ack).getByRole('button', { name: 'I have read it' }));
    await waitFor(() => expect(decided.acknowledged_at).not.toBeNull());
    expect(await screen.findByText('Your acknowledgement was recorded.')).toBeInTheDocument();

    await user.click(await screen.findByRole('button', { name: 'File an objection' }));
    const objection = await screen.findByRole('dialog', { name: 'File an objection' });
    expect(within(objection).getByText(/Only one objection per case/)).toBeInTheDocument();
    await user.type(within(objection).getByLabelText(/^Objection text/), 'I was on an approved errand.');
    await user.click(within(objection).getByRole('button', { name: 'Send objection' }));
    await waitFor(() => expect(decided.objection_status).toBe('SUBMITTED'));
    expect(await screen.findByText('Your objection is under review')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'File an objection' })).toBeNull();

    await user.click(screen.getByRole('button', { name: 'Withdraw objection' }));
    const withdraw = await screen.findByRole('dialog', { name: 'Withdraw objection' });
    expect(within(withdraw).getByText(/you can't file another objection/)).toBeInTheDocument();
    await user.click(within(withdraw).getByRole('button', { name: 'Withdraw objection' }));
    await waitFor(() => expect(decided.objection_status).toBe('WITHDRAWN'));
    expect(await screen.findByText('Final')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /objection/i })).toBeNull();
  });

  it('a day after the deadline the server refuses the objection (409) and the page explains it', async () => {
    const { client, discipline } = mockApi();
    const decided = discipline.violations[0]!;
    // Still open on the screen (deadline = today) but the server has turned the day.
    decided.objection_deadline = discipline.today;
    discipline.today = shiftDay(discipline.today, 1);
    const { user } = renderScreen(<MyViolationPage id={decided.id} />, { client });
    await user.click(await screen.findByRole('button', { name: 'تقديم اعتراض' }));
    const dialog = await screen.findByRole('dialog', { name: 'تقديم اعتراض' });
    await user.type(within(dialog).getByLabelText(/^نص الاعتراض/), 'اعتراض.');
    await user.click(within(dialog).getByRole('button', { name: 'إرسال الاعتراض' }));
    expect(await screen.findByText(/^انتهت مهلة الاعتراض في/)).toBeInTheDocument();
    expect(decided.objection_id).toBeNull();
  });

  it('exempted with the money kept: I may still object until the deadline, withdraw, and read what comes back (q1184-2)', async () => {
    const { client, discipline } = mockApi();
    const decided = discipline.violations[0]!;
    Object.assign(decided, {
      penalty: { kind: 'DEDUCTION', deduction_bp: 2_500, suspension_days: null },
      deduction_amount: 6_250,
      effective_amount: 6_250,
      deducted_amount: 6_250,
      deduction_status: 'DEDUCTED',
    });
    discipline.me = null;
    exemptMock(discipline, decided, { reason: 'A reason of the company.', taken_money: 'KEEP' });
    const { user, unmount } = renderScreen(<MyViolationPage id={decided.id} />, { client, locale: 'en' });
    expect(await screen.findByText('You were exempted from the penalty')).toBeInTheDocument();
    expect(screen.getByText(/You can file one written objection until/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'File an objection' }));
    const dialog = await screen.findByRole('dialog', { name: 'File an objection' });
    await user.type(within(dialog).getByLabelText(/^Objection text/), 'Please pay it back.');
    await user.click(within(dialog).getByRole('button', { name: 'Send objection' }));
    expect(await screen.findByRole('button', { name: 'Withdraw objection' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'File an objection' })).toBeNull();
    unmount();
    decideObjection(discipline, discipline.objections.find((o) => o.violation_id === decided.id)!, { outcome: 'AMENDED', amended_amount: 2_500, reason: 'Partly right.' });
    renderScreen(<MyViolationPage id={decided.id} />, { client, locale: 'en' });
    expect(await screen.findByText(/SAR 37\.50 will be refunded.*SAR 25\.00 was deducted before the exemption and stays deducted/)).toBeInTheDocument();
  });

  it('after an amended answer: the reasons, the refund line and the labour-court note (check 5)', async () => {
    const { client, discipline } = mockApi();
    const decided = discipline.violations[0]!;
    Object.assign(decided, {
      penalty: { kind: 'DEDUCTION', deduction_bp: 2_500, suspension_days: null },
      deduction_amount: 6_250,
      effective_amount: 6_250,
      deducted_amount: 6_250,
      deduction_status: 'DEDUCTED',
    });
    const objection = fileObjection(discipline, decided.id, 'اعتراض على المبلغ.');
    decideObjection(discipline, objection, { outcome: 'AMENDED', amended_amount: 2_500, reason: 'خُفّض الجزاء لثبوت العذر جزئياً.' });
    renderScreen(<MyViolationPage id={decided.id} />, { client });
    const answer = (await screen.findByRole('heading', { name: 'رد الشركة' })).parentElement!;
    expect(within(answer).getByText('خُفّض الجزاء لثبوت العذر جزئياً.')).toBeInTheDocument();
    expect(screen.getByText('سيُرد لك 37.50 ر.س في الراتب القادم')).toBeInTheDocument();
    expect(screen.getByText(/المحكمة العمالية خلال 30 يوماً/)).toBeInTheDocument();
    expect(screen.getByText('نهائي')).toBeInTheDocument();
  });

  it("someone else's case is a not-found page", async () => {
    const { client, discipline } = mockApi();
    renderScreen(<MyViolationPage id={discipline.violations[2]!.id} />, { client });
    expect(await screen.findByText('المخالفة غير موجودة')).toBeInTheDocument();
  });
});

function shiftDay(civil: string, days: number): string {
  return new Date(Date.parse(`${civil}T00:00:00Z`) + days * 86_400_000).toISOString().slice(0, 10);
}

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
    expect(within(nav).getByRole('link', { name: 'الرئيسية' })).toHaveAttribute('href', '/');
    await userEvent.setup().click(within(nav).getByRole('button', { name: 'صفحات الرئيسية' }));
    expect(within(nav).getByRole('link', { name: 'صفحتي' })).toHaveAttribute('href', '/me');
    expect(within(nav).getByRole('link', { name: 'الموظفون' })).toBeInTheDocument();
  });
});
