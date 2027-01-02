import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { putAnswer } from '@/mocks/loansConsent';
import { type LoansDb, approveLoan, seedLoanFor } from '@/mocks/loansHandlers';
import { renderScreen } from '@/test/fakeApi';
import { LoanPage, LoanRoutePage } from './LoanPage';
import { MyLoansPage } from './LoansPages';
import { MissingConsentPage } from './MissingConsent';
import { ALL, HR, mockApi } from './loans.testApi';
import type { Loan } from './loanTypes';
import { LOANS_PATHS } from './paths';

// The employee answers in the app whether he agrees to a loan deduction above the limit (T-0228, second part).
vi.setConfig({ testTimeout: 30_000 });

beforeEach(() => window.history.replaceState(null, '', '/'));

const EMPLOYEE = grantedPermissions([PERMISSION.loansRead, PERMISSION.loansRequest]);
const YES = 'نعم، أوافق';
const NO = 'لا، لا أوافق';

/** HR requested 3,000 in 2 installments for the employee, beside the 2,000 a month he repays. */
const requested = (db: LoansDb, approved = false) =>
  seedLoanFor(db, db.loans[0]!.employee_id, { kind: 'LOAN', principal: 300_000, installment_count: 2, first_month: db.loans[0]!.installments.at(-1)!.due_month, note: null }, approved);

function question(prepare: (db: LoansDb) => Loan = requested, extra: RequestHandler[] = []) {
  const sent: unknown[] = [];
  const spy = http.post('*/v1/loans/:id/consent', async ({ request }) => void sent.push(await request.clone().json()));
  const api = mockApi([spy, ...extra]);
  const loan = prepare(api.db);
  window.history.replaceState(null, '', LOANS_PATHS.consent(loan.id));
  const view = renderScreen(<LoanRoutePage />, { client: api.client, permissions: EMPLOYEE });
  const answer = async (name: string) => {
    await view.user.click(await screen.findByRole('button', { name }));
    const dialog = within(await screen.findByRole('dialog'));
    return { dialog, send: () => view.user.click(dialog.getByRole('button', { name })) };
  };
  return { ...api, ...view, loan, sent, answer };
}

describe('the question to the employee', () => {
  it('shows this loan, every loan of the heaviest month and their share, and pushes neither answer', async () => {
    question();
    expect(await screen.findByRole('heading', { level: 1, name: 'هل توافق على هذا الخصم؟' })).toBeInTheDocument();
    const loan = within(await screen.findByRole('region', { name: 'هذه السلفة' }));
    expect(loan.getByText('3,000.00')).toBeInTheDocument();
    expect(loan.getByText('1,500.00')).toBeInTheDocument();
    const month = within(screen.getByRole('region', { name: /^أعلى شهر خصمًا/ }));
    expect(month.getByText('سلفة أخرى جارية (سلفة)')).toBeInTheDocument();
    expect(month.getByText('2,000.00')).toBeInTheDocument();
    expect(month.getByText('3,500.00')).toBeInTheDocument();
    expect(month.getByText('10,000.00')).toBeInTheDocument();
    expect(month.getByText('35٪')).toBeInTheDocument();
    expect(screen.getByText(/لا تُصرف هذه السلفة، فلا يتجاوز الخصم بسببها 10٪ من أجرك/)).toBeInTheDocument();
    const [yes, no] = [screen.getByRole('button', { name: YES }), screen.getByRole('button', { name: NO })];
    expect(yes.className).toBe(no.className);
    expect(no).toHaveAccessibleDescription(/لا تُعتمد السلفة ولا تُصرف بهذه المبالغ/);
    expect(screen.queryByRole('radio')).toBeNull();
  });

  it('reads what "no" does before it is sent, with the figures he saw', async () => {
    const { answer, sent, db, loan } = question();
    const { dialog, send } = await answer(NO);
    expect(dialog.getByText(/فيلزم طلب جديد بقسط أقل/)).toBeInTheDocument();
    expect(dialog.getByText(/لا تغيّر جوابك ورقة تُرفق بعده/)).toBeInTheDocument();
    expect(sent).toEqual([]);
    await send();
    expect(await screen.findByText('سُجّل أنك لا توافق.')).toBeInTheDocument();
    expect(sent).toEqual([{ answer: 'REFUSED', installment: 150_000, together: 350_000, share_bp: 3500 }]);
    expect(db.answers.get(loan.id)).toHaveLength(1);
    expect(screen.queryByRole('button', { name: YES })).toBeNull();
    expect(await screen.findByText(/^أجبت بلا/)).toBeInTheDocument();
  });

  it('says yes; going back from the confirmation sends nothing', async () => {
    const { answer, sent, user, db, loan } = question();
    const first = await answer(YES);
    await user.click(first.dialog.getByRole('button', { name: 'رجوع إلى المبالغ' }));
    expect(sent).toEqual([]);
    await (await answer(YES)).send();
    expect(await screen.findByText('سُجّلت موافقتك.')).toBeInTheDocument();
    expect(db.answers.get(loan.id)![0]!.answer).toBe('AGREED');
  });

  it('a loan that already runs goes on whatever he answers, and the page says so', async () => {
    const { answer } = question((db) => db.loans[0]!);
    expect(await screen.findByText(/تستمر الأقساط الحالية كما هي أيًا كان جوابك/)).toBeInTheDocument();
    expect(screen.queryByText(/فلا يتجاوز الخصم بسببها/)).toBeNull();
    const { dialog } = await answer(NO);
    expect(dialog.getByText(/ولا تتوقف الأقساط الحالية من نفسها/)).toBeInTheDocument();
  });

  it('figures that changed meanwhile: nothing is saved, the new ones are shown, he answers again', async () => {
    const { answer, db, loan, sent } = question();
    const { send } = await answer(YES);
    const open = loan.installments.filter((item) => item.status === 'SCHEDULED');
    open[0]!.amount = 200_000;
    open[1]!.amount = 100_000;
    await send();
    expect(await screen.findByText(/^لم يُحفظ جوابك، لأن المبالغ تغيّرت/)).toBeInTheDocument();
    expect(db.answers.size).toBe(0);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByText('كان 1,500.00 ر.س')).toBeInTheDocument();
    expect(screen.getByText('كان 35٪')).toBeInTheDocument();
    await (await answer(YES)).send();
    expect(await screen.findByText('سُجّلت موافقتك.')).toBeInTheDocument();
    expect(sent.at(-1)).toEqual({ answer: 'AGREED', installment: 200_000, together: 400_000, share_bp: 4000 });
  });

  it('answered on another device, or not asked any more: each has its own sentence', async () => {
    const other = question();
    const first = await other.answer(YES);
    putAnswer(other.db, other.loan, 'REFUSED');
    await first.send();
    expect(await screen.findByText(/^أجبت عن هذا السؤال من قبل/)).toBeInTheDocument();
    expect(await screen.findByText(/^أجبت بلا/)).toBeInTheDocument();
    other.unmount();

    const gone = question();
    const second = await gone.answer(YES);
    Object.assign(gone.loan, { status: 'REJECTED' });
    await second.send();
    expect(await screen.findByText(/^لم يعد هذا السؤال ينتظر جوابًا منك/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: YES })).toBeNull();
  });

  it('too many answers on one loan: nothing is saved, and a signed paper is the way', async () => {
    const { answer, db, loan } = question((db) => {
      const one = requested(db);
      putAnswer(db, one, 'AGREED');
      const last = db.answers.get(one.id)![0]!;
      db.answers.set(one.id, Array.from({ length: 100 }, (_, n) => ({ ...last, answered_at: `2026-12-01T07:${String(n % 60).padStart(2, '0')}:${n < 60 ? '00' : '30'}Z`, figures: { ...last.figures, installment: 100 } })));
      return one;
    });
    await (await answer(YES)).send();
    expect(await screen.findByText(/فوقّع ورقة بذلك/)).toBeInTheDocument();
    expect(db.answers.get(loan.id)).toHaveLength(100);
  });

  it('a lost connection keeps the question open, and the same answer can be sent again', async () => {
    let lost = true;
    const { answer, db, loan } = question(requested, [http.post('*/v1/loans/:id/consent', () => (lost ? HttpResponse.error() : undefined))]);
    const { dialog, send } = await answer(YES);
    await send();
    expect(await dialog.findByRole('alert')).toBeInTheDocument();
    lost = false;
    await send();
    expect(await screen.findByText('سُجّلت موافقتك.')).toBeInTheDocument();
    expect(db.answers.get(loan.id)).toHaveLength(1);
  });

  it('whoever is not the employee sees the figures and no answer buttons', async () => {
    const { client, db } = mockApi([], HR);
    const loan = requested(db);
    window.history.replaceState(null, '', LOANS_PATHS.consent(loan.id));
    renderScreen(<LoanRoutePage />, { client, permissions: ALL });
    expect(await screen.findByText(/الجواب للموظف وحده/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: YES })).toBeNull();
    expect(screen.queryByRole('button', { name: NO })).toBeNull();
  });

  it('is found from his loans and from the loan', async () => {
    const { client, db } = mockApi();
    const loan = requested(db);
    const list = renderScreen(<MyLoansPage />, { client, permissions: EMPLOYEE });
    const box = within(await screen.findByRole('region', { name: 'سؤال ينتظر جوابك' }));
    expect(box.getByRole('link', { name: /3,000\.00/ })).toHaveAttribute('href', LOANS_PATHS.consent(loan.id));
    list.unmount();
    renderScreen(<LoanPage id={loan.id} />, { client, permissions: EMPLOYEE });
    expect(await screen.findByRole('link', { name: 'اقرأ المبالغ وأجب' })).toHaveAttribute('href', LOANS_PATHS.consent(loan.id));
    expect(screen.queryByRole('button', { name: /اسأل الموظف/ })).toBeNull();
  });
});

describe('HR', () => {
  it('asks him from the loan, and cannot answer for him', async () => {
    const { client, db } = mockApi([], HR);
    const loan = requested(db);
    const { user } = renderScreen(<LoanPage id={loan.id} />, { client, permissions: ALL });
    expect(await screen.findByText(/^لا جواب من الموظف حتى الآن/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /^اسأل الموظف/ }));
    expect(await screen.findByText(/^السؤال عند الموظف/)).toBeInTheDocument();
    expect(db.asked.size).toBe(1);
    expect(screen.queryByRole('button', { name: YES })).toBeNull();
    expect(screen.queryByRole('link', { name: 'اقرأ المبالغ وأجب' })).toBeNull();
  });

  it('an employee without an account signs a paper', async () => {
    const { client, db } = mockApi([], HR);
    const loan = requested(db);
    db.withoutAccount.add(loan.employee_id);
    const { user } = renderScreen(<LoanPage id={loan.id} />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: /^اسأل الموظف/ }));
    expect(await screen.findByText(/^ليس لهذا الموظف حساب في النظام/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'إلى الورقة الموقّعة' })).toBeInTheDocument();
  });

  it('who may not request for others is not offered to ask', async () => {
    const { client, db } = mockApi([], HR);
    const loan = requested(db);
    renderScreen(<LoanPage id={loan.id} />, { client, permissions: grantedPermissions([PERMISSION.loansRead, PERMISSION.loansManage]) });
    expect(await screen.findByText('موافقة الموظف ناقصة')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^اسأل الموظف/ })).toBeNull();
  });

  it('after a no: reads it with its figures and what is needed; the payout is refused in words', async () => {
    const { client, db } = mockApi([], HR);
    const loan = requested(db);
    putAnswer(db, loan, 'REFUSED');
    const waiting = renderScreen(<LoanPage id={loan.id} />, { client, permissions: ALL });
    expect(await screen.findByText('لا يوافق الموظف على هذا الخصم')).toBeInTheDocument();
    expect(screen.getByText(/هذا الطلب لا يتعدّل: يُرفض، ثم يُقدَّم طلب جديد بقسط أقل/)).toBeInTheDocument();
    expect(await screen.findByText(/^أجاب بلا/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^اسأل الموظف/ })).toBeNull();
    waiting.unmount();

    approveLoan(db, loan.id);
    const paying = renderScreen(<LoanPage id={loan.id} />, { client, permissions: ALL });
    expect(await screen.findByText(/تُلغى السلفة، ثم يُقدَّم طلب جديد/)).toBeInTheDocument();
    expect(screen.queryByText(/ادفع المبلغ للموظف/)).toBeNull();
    paying.unmount();
    const { user } = renderScreen(<LoanPage id={loan.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Record payout' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Payment date|^Paid on/), db.today);
    await user.selectOptions(dialog.getByLabelText(/^Method|^Payment method/), 'CASH');
    await user.click(dialog.getAllByRole('button', { name: /payout/i }).at(-1)!);
    expect(await dialog.findByText(/The employee said no to this deduction/)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: 'To the signed paper' })).toBeNull();
    expect(loan.disbursement).toBeNull();
  });

  it('the list tells a no from a missing answer, and asks from there', async () => {
    const { client, db } = mockApi([], HR);
    const loan = requested(db, true);
    putAnswer(db, loan, 'REFUSED');
    const { user } = renderScreen(<MissingConsentPage />, { client, permissions: ALL });
    await screen.findByText('قال لا');
    const cards = screen.getAllByRole('heading', { level: 2 }).map((title) => within(title.closest('li')!));
    expect(cards).toHaveLength(2);
    const no = cards.find((card) => card.queryByText('قال لا'))!;
    const open = cards.find((card) => card.queryByText('لا جواب بعد'))!;
    expect(no.queryByRole('button')).toBeNull();
    expect(no.getByText(/تُلغى السلفة، ثم يُقدَّم طلب جديد/)).toBeInTheDocument();
    await user.click(await open.findByRole('button', { name: /^اسأل الموظف/ }));
    await waitFor(() => expect(open.getByText(/^السؤال عند الموظف/)).toBeInTheDocument());
  });
});

describe('the rules the mock plays', () => {
  it('his yes holds for the figures he saw; more, or a no, is another matter', async () => {
    const { client, db } = mockApi();
    const loan = requested(db);
    const state = async () => (await client.GET('/v1/loans/{loan_id}/consent', { params: { path: { loan_id: loan.id } } })).data!;
    expect((await state()).can_answer).toBe(true);
    putAnswer(db, loan, 'AGREED');
    expect((await state()).check!.state).toBe('GIVEN');
    loan.installments[0]!.amount += 100;
    expect((await state()).check!.state).toBe('MISSING');
    putAnswer(db, loan, 'REFUSED');
    expect((await state()).check!.state).toBe('REFUSED');
    loan.installments[0]!.amount -= 200;
    expect((await state()).check!.state).toBe('MISSING');
    expect((await state()).answers).toHaveLength(2);
  });
});
