import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { linkLoanPapers } from '@/mocks/loansHandlers';
import { renderScreen } from '@/test/fakeApi';
import { LoanPage } from './LoanPage';
import { LOAN_PAPER_OWNER_TYPE } from './LoanPapers';
import { LoansPage, MyLoansPage } from './LoansPages';
import { MissingConsentPage } from './MissingConsent';
import { ALL, HR, mockApi } from './loans.testApi';
import { LOANS_PATHS } from './paths';

// A deduction above the limit needs the employee's own consent (T-0228). The wage of the mock is 10,000, the limit 10 %.
vi.setConfig({ testTimeout: 30_000 });

beforeEach(() => window.history.replaceState(null, '', '/'));

const TICK = 'أوافق على أن تُخصم هذه المبالغ من راتبي.';

async function ask(amount: string, installments: string, extra: RequestHandler[] = []) {
  const sent: unknown[] = [];
  const spy = http.post('*/v1/loans', async ({ request }) => void sent.push(await request.clone().json()));
  const api = mockApi([spy, ...extra]);
  const view = renderScreen(<MyLoansPage />, { client: api.client, permissions: ALL });
  await view.user.click(await screen.findByRole('button', { name: 'طلب سلفة' }));
  const dialog = within(await screen.findByRole('dialog'));
  await view.user.type(dialog.getByLabelText(/المبلغ بالريال/), amount);
  await view.user.type(dialog.getByLabelText(/عدد الأقساط/), installments);
  const send = () => view.user.click(dialog.getByRole('button', { name: 'أرسل الطلب' }));
  return { ...api, ...view, dialog, send, sent };
}

describe('the employee asks', () => {
  it('reads what is taken each month, agrees himself, and only then the consent is sent', async () => {
    const { user, dialog, send, sent, db } = await ask('3000', '3');
    // 1,000 a month beside the 2,000 of his running loan.
    expect(await dialog.findByRole('heading', { name: 'هذا الخصم يحتاج إلى موافقتك' })).toBeInTheDocument();
    expect(dialog.getByText(/هذه السلفة: حتى 1,000\.00 ر\.س كل شهر/)).toBeInTheDocument();
    expect(dialog.getByText('سلفة أخرى مفتوحة (سلفة): 2,000.00 ر.س في الشهر.')).toBeInTheDocument();
    expect(dialog.getByText(/30٪ من أجرك الشهري\. تُطلب موافقتك فوق 10٪/)).toBeInTheDocument();
    expect(dialog.getByRole('checkbox', { name: TICK })).not.toBeChecked();
    await user.click(dialog.getByRole('checkbox', { name: TICK }));
    await send();
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]).toMatchObject({ principal: 300_000, consent: true });
    expect(db.consents.size).toBe(1);
  });

  it.each([
    ['1,250', 125_000],
    ['12,500.50', 1_250_050],
    ['١٢٫٥٠', 1_250],
    ['١٬٢٥٠', 125_000],
    ['12,50', null],
    ['1,2500', null],
    [',50', null],
  ])('an amount typed as %s is read right, or refused with how to write it (S3 review, B1)', async (typed, halalas) => {
    const { user, dialog, send, sent } = await ask(typed, '1');
    if (halalas !== null) await user.click(await dialog.findByRole('checkbox', { name: TICK }));
    await send();
    if (halalas === null) {
      expect(await dialog.findByText(/مثل 1,250\.50 أو 12\.50\.$/)).toBeInTheDocument();
      expect(sent).toHaveLength(0);
    } else {
      await waitFor(() => expect(sent).toHaveLength(1));
      expect(sent[0]).toMatchObject({ principal: halalas });
    }
  });

  it('the consent belongs to the amounts he read: another amount starts without it', async () => {
    const { user, dialog, send, sent } = await ask('3000', '3');
    await user.click(await dialog.findByRole('checkbox', { name: TICK }));
    await user.type(dialog.getByLabelText(/المبلغ بالريال/), '0');
    expect(await dialog.findByText(/حتى 10,000\.00 ر\.س كل شهر/)).toBeInTheDocument();
    expect(dialog.getByRole('checkbox', { name: TICK })).not.toBeChecked();
    // He may send it without: the request is kept, the loan waits for a paper.
    expect(dialog.getByText(/القرار لك/)).toBeInTheDocument();
    await send();
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]).not.toHaveProperty('consent');
  });

  it('sent quickly, it stops at the question first; a small loan asks nothing', async () => {
    const quick = await ask('3000', '3');
    await quick.send();
    expect(await quick.dialog.findByRole('checkbox', { name: TICK })).toBeInTheDocument();
    expect(quick.sent).toEqual([]);
    quick.unmount();

    const small = mockApi();
    small.db.loans.splice(0);
    const { user } = renderScreen(<MyLoansPage />, { client: small.client, permissions: ALL });
    await user.click((await screen.findAllByRole('button', { name: 'طلب سلفة' }))[0]!);
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/المبلغ بالريال/), '3000');
    await user.type(dialog.getByLabelText(/عدد الأقساط/), '3');
    await user.click(dialog.getByRole('button', { name: 'أرسل الطلب' }));
    await waitFor(() => expect(small.db.loans).toHaveLength(1));
    expect(screen.queryByRole('checkbox')).toBeNull();
  });

  it('a new plan that takes more is his consent, so he has to say it', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LoanPage id={db.loans[0]!.id} />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'اطلب تغييرًا' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('radio', { name: 'إعادة جدولة المتبقي' }));
    await user.type(dialog.getByLabelText(/^عدد الأقساط الجديد/), '2');
    await user.click(dialog.getByRole('button', { name: 'اعرض الخطة الجديدة' }));
    const tick = await dialog.findByRole('checkbox', { name: 'أوافق على أن تُخصم من راتبي أقساط هذه الخطة.' });
    await user.click(dialog.getByRole('button', { name: 'أرسل الطلب' }));
    expect(dialog.getByText(/ضع العلامة إن كنت موافقًا/)).toBeInTheDocument();
    expect(db.changes).toEqual([]);
    await user.click(tick);
    await user.click(dialog.getByRole('button', { name: 'أرسل الطلب' }));
    await waitFor(() => expect(db.changes).toHaveLength(1));
  });
});

describe('a postponement that would take too much in one month', () => {
  it('approved but not carried out: says why, and what helps', async () => {
    const { client, db } = mockApi();
    db.changes.push({
      id: 'a2000000-0000-4000-8000-000000000001',
      loan_id: db.loans[0]!.id,
      kind: 'POSTPONE',
      status: 'NOT_APPLIED',
      outcome_code: 'CONSENT_REQUIRED',
      installment_seqs: [4],
      installment_count: null,
      monthly_amount: null,
      from_month: null,
      amount: null,
      effect: null,
      intended_on: null,
      reason: null,
      approval_request_id: 'a3000000-0000-4000-8000-000000000001',
      created_at: '2026-12-10T07:00:00Z',
      decided_at: '2026-12-11T07:00:00Z',
    });
    renderScreen(<LoanPage id={db.loans[0]!.id} />, { client, permissions: ALL });
    expect(await screen.findByText(/^لم يتغير الجدول: كان سيُخصم في أحد الأشهر أكثر من قبل/)).toBeInTheDocument();
  });

  it('HR reads the same refusal with the way to the paper', async () => {
    const refuse = http.post('*/v1/loans/:id/postpone', () =>
      HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'consent', code: 'CONSENT_REQUIRED' }] } }, { status: 409 }),
    );
    const { client, db } = mockApi([refuse], HR);
    const { user } = renderScreen(<LoanPage id={db.loans[0]!.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Postpone installments' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getAllByRole('checkbox')[0]!);
    await user.type(dialog.getByLabelText(/^Reason/), 'Asked for by the employee');
    await user.click(dialog.getByRole('button', { name: 'Postpone the chosen installments' }));
    expect(await dialog.findByText(/consent to this deduction is missing/)).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: 'To the signed paper' })).toBeInTheDocument();
  });
});

describe('HR', () => {
  it('asks for an employee: reads that he must agree himself, and has nothing to tick', async () => {
    const { client, people } = mockApi([], HR);
    const employee = people.employees[0]!;
    window.history.replaceState(null, '', LOANS_PATHS.manageFor(employee.id));
    const { user } = renderScreen(<LoansPage />, { client, permissions: ALL });
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/المبلغ بالريال/), '3000');
    await user.type(dialog.getByLabelText(/عدد الأقساط/), '3');
    expect(await dialog.findByText(/لا يوافق أحد عن الموظف/)).toBeInTheDocument();
    expect(dialog.queryByRole('checkbox')).toBeNull();
  });

  it('reads on the loan what is missing; a signed paper settles it', async () => {
    const files = createFilesDb({ checks: 0 });
    const { client, db } = mockApi(createFilesHandlers(files), HR);
    linkLoanPapers(db, files);
    const loan = db.loans[0]!;
    const first = renderScreen(<LoanPage id={loan.id} />, { client, permissions: ALL });
    expect(await screen.findByText('موافقة الموظف ناقصة')).toBeInTheDocument();
    expect(screen.getByText(/2,000\.00 ر\.س في .*، أي 20٪ من أجره الشهري اليوم/)).toBeInTheDocument();
    expect(screen.getByText(/تستمر الأقساط كما هي/)).toBeInTheDocument();
    await first.user.click(screen.getByRole('button', { name: 'إلى الورقة الموقّعة' }));
    await waitFor(() => expect(screen.getByRole('region', { name: 'الورقة الموقّعة' })).toHaveFocus());
    first.unmount();
    seedFile(files, LOAN_PAPER_OWNER_TYPE, loan.id, { name: 'signed.pdf' });
    renderScreen(<LoanPage id={loan.id} />, { client, permissions: ALL });
    expect(await screen.findByText('على السلفة ورقة موقّعة')).toBeInTheDocument();
    expect(screen.getByText(/لا يقرأ النظام ما فيها/)).toBeInTheDocument();
  });

  it('a payout without the consent says what is missing and leads to the paper', async () => {
    const refuse = http.post('*/v1/loans/:id/disburse', () =>
      HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'consent', code: 'CONSENT_REQUIRED' }] } }, { status: 409 }),
    );
    const { client, db } = mockApi([refuse], HR);
    const { user } = renderScreen(<LoanPage id={db.loans[3]!.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Record payout' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Payment date|^Paid on/), db.today);
    await user.selectOptions(dialog.getByLabelText(/^Method|^Payment method/), 'CASH');
    await user.click(dialog.getAllByRole('button', { name: /payout/i }).at(-1)!);
    expect(await dialog.findByText(/consent to this deduction is missing/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'To the signed paper' }));
    await waitFor(() => expect(screen.getByRole('region', { name: 'Signed paper' })).toHaveFocus());
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('cannot save a heavier plan without the consent', async () => {
    const { client, db } = mockApi([], HR);
    const { user } = renderScreen(<LoanPage id={db.loans[0]!.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Reschedule' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^New number of installments/), '2');
    await user.click(dialog.getByRole('button', { name: 'Show the new plan' }));
    expect(await dialog.findByText(/^This plan takes more of the employee's salary/)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: 'Save the new plan' })).toBeNull();
  });
});

describe('the list of loans without a consent', () => {
  it('stands on the list of loans, names each with what it takes, and leads to the paper', async () => {
    const { client, db, people } = mockApi([], HR);
    const list = renderScreen(<LoansPage />, { client, permissions: ALL });
    expect(await screen.findByRole('link', { name: 'سلفة واحدة تحتاج إلى موافقة الموظف ولا نجدها' })).toHaveAttribute('href', '/loans/missing-consent');
    list.unmount();
    renderScreen(<MissingConsentPage />, { client, permissions: ALL });
    const name = people.employees[0]!.full_name_ar;
    expect(await screen.findByRole('link', { name })).toHaveAttribute('href', LOANS_PATHS.loan(db.loans[0]!.id));
    expect(screen.getByText('المتبقي من هذه السلفة: 6,000.00 ر.س')).toBeInTheDocument();
    expect(screen.getByText(/لا يتغيّر شيء من نفسه/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: `إلى الورقة الموقّعة (${name})` })).toHaveAttribute('href', `${LOANS_PATHS.loan(db.loans[0]!.id)}#papers`);
  });

  it('is closed to whoever may not read all loans, and the list of loans says nothing then', async () => {
    const closed = http.get('*/v1/loans/missing-consent', () =>
      HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
    );
    const { client } = mockApi([closed], HR);
    const list = renderScreen(<LoansPage />, { client, permissions: grantedPermissions([PERMISSION.loansRead]) });
    await screen.findByRole('table');
    expect(screen.queryByText(/موافقة الموظف/)).toBeNull();
    list.unmount();
    renderScreen(<MissingConsentPage />, { client });
    expect(await screen.findByRole('heading', { level: 2 })).toBeInTheDocument();
    expect(screen.queryByRole('listitem')).toBeNull();
  });
});
