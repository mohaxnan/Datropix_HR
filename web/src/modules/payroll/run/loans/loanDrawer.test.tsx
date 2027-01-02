import { payrollResources } from '@datropix/i18n/payroll';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type LoansDb, createLoansHandlers } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, calculate, sendRun } from '@/mocks/payrollHandlers';
import { loansApi } from '@/modules/loans/loansApi';
import type { Loan } from '@/modules/loans/loanTypes';
import { actOnLoan, sumOf } from '@/mocks/loansRules';
import type { Payslip, PayslipSource } from '../../payrollTypes';
import { READ, EVERY, NOW, at, label, setup, type Api, drawer, openLoans, card, openSchedule, rowOf, read, choose, setAmount, openRows } from './loanTestKit';
import { putOff } from './runLoans';

// The loans of a person inside the run (T-0279 S2), against the mock of the server's own rules.
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
});
afterEach(() => vi.restoreAllMocks());

describe('the loans of a person', () => {
  it('the total, and a card for each loan with the figures of the server', async () => {
    const api = await setup();
    const { user } = api.show();
    const panel = await openLoans(api, user);
    expect(panel.getByRole('button', { name: 'عودة' })).toBeVisible();
    expect(panel.getByText('قيمة خصومات القروض').parentElement).toHaveTextContent('-900.00');
    expect(card(api).getByText('عدد الأشهر المتبقية').parentElement).toHaveTextContent('18 شهرًا');
    expect(card(api).getByText('المبلغ المتبقي').parentElement).toHaveTextContent('9,000.00');
    expect(card(api).getByText('القسط الشهري').parentElement).toHaveTextContent('500.00');
    expect(card(api).getByText('أثر رجعي').parentElement).toHaveTextContent('لا');
    expect(card(api, api.advance.id).getByText('القسط الشهري').parentElement).toHaveTextContent('400.00');
    // The loan that is repaid opens for reading only.
    await user.click(panel.getByRole('button', { name: 'سلفة مسددة' }));
    await user.click(panel.getByRole('button', { name: /سلفة · مسددة/ }));
    const closed = await drawer('تفاصيل السلفة');
    await user.click(closed.getByRole('tab', { name: 'جدولة السلفة' }));
    expect(closed.getAllByText('تم خصمها')).toHaveLength(3);
    expect(closed.queryByRole('button', { name: /^إجراءات قسط/ })).toBeNull();
  });

  it('a forgiven loan is over too, and is not called repaid (T-0279 S4)', async () => {
    const api = await setup({ prepare: ({ loans, payroll }) => {
      actOnLoan(loans, loans.loans.find((one) => one.principal === 80_000)!, 'post /forgive', { reason: 'The family lost its home.', schedule_version: 1 }, '');
      calculate(payroll, payroll.runs.find((one) => one.month === NOW)!);
    } });
    const { user } = api.show();
    const panel = await openLoans(api, user);
    await user.click(panel.getByRole('button', { name: 'سلفتان مسددتان أو معفى عنهما' }));
    await user.click(panel.getByRole('button', { name: /معفى عنها/ }));
    const closed = await drawer('تفاصيل السلفة');
    expect(closed.getByText('معفى عنه').parentElement).toHaveTextContent('800.00');
    await user.click(closed.getByRole('tab', { name: 'جدولة السلفة' }));
    expect(closed.getAllByText('معفى عنه')).toHaveLength(2);
  });

  it('an earlier month that the run takes too is retroactive', async () => {
    const api = await setup({
      prepare: ({ loans, payroll }) => {
        const loan = loans.loans.find((one) => one.note === 'تجهيز المنزل')!;
        Object.assign(loan.installments.find((item) => item.due_month === at(-1))!, { status: 'SCHEDULED', payroll_run_id: null, closed_at: null });
        calculate(payroll, payroll.runs.find((one) => one.month === NOW)!);
      },
    });
    const { user } = api.show();
    await openLoans(api, user);
    expect(card(api).getByText('أثر رجعي').parentElement).toHaveTextContent(`نعم، من ${label(at(-1))}`);
    expect(card(api).getByText('القسط الشهري').parentElement).toHaveTextContent('1,000.00');
  });

  it('who asked and the papers by name; a reader without their right sees only their number', async () => {
    const api = await setup();
    const { user, unmount } = api.show();
    await openLoans(api, user);
    await user.click(card(api).getByRole('button', { name: 'الطلب الأصلي والمرفقات' }));
    // The mock has no approval request behind it: what is not known is said, never invented.
    expect(await card(api).findByText(/لا تملك صلاحية الاطلاع على الطلب/)).toBeInTheDocument();
    expect(await card(api).findByRole('button', { name: 'agreement.pdf' })).toBeEnabled();
    unmount();
    const reader = api.show(grantedPermissions([...READ, PERMISSION.loansRead]));
    await openLoans(api, reader.user);
    await reader.user.click(card(api).getByRole('button', { name: 'الطلب الأصلي والمرفقات' }));
    expect(await card(api).findByText(/^مرفق واحد/)).toBeInTheDocument();
    expect(card(api).queryByRole('button', { name: 'agreement.pdf' })).toBeNull();
  });

  it('without the right to loans the amount opens as it did before', async () => {
    const api = await setup();
    const { user } = api.show(grantedPermissions(READ));
    await user.click((await api.row()).getByRole('button', { name: /\(سلفة،/ }));
    const panel = await drawer('سلفة');
    expect(panel.queryByRole('button', { name: 'السلف' })).toBeNull();
    expect(screen.queryByRole('dialog', { name: 'خصومات القروض' })).toBeNull();
  });

  it('a failed read is said, and tried again', async () => {
    let fail = true;
    const api = await setup({ extra: () => [http.get('*/v1/loans', () => (fail ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r-1', details: [] } }, { status: 500 }) : undefined))] });
    const { user } = api.show();
    await user.click((await api.row()).getByRole('button', { name: /\(سلفة،/ }));
    const panel = await drawer('خصومات القروض');
    fail = false;
    await user.click(await panel.findByRole('button', { name: /أعد المحاولة|حاول مرة أخرى|إعادة المحاولة/ }));
    await waitFor(() => expect(card(api).getByText('المبلغ المتبقي')).toBeInTheDocument());
  });

  it('a skipped month is 0.00 after the calculation, and still leads to the loans', async () => {
    const api = await setup();
    await loansApi.skipMonth(api.client, api.long.id, { installment_seq: 7, schedule_version: 1, reason: null });
    calculate(api.payroll, api.run);
    const { user } = api.show();
    await openLoans(api, user);
    expect(card(api).getByText('تم تخطيها')).toBeInTheDocument();
    await user.click(await card(api).findByRole('button', { name: 'إلغاء تخطّي هذا الشهر' }));
    const panel = await drawer('تعديل السلفة');
    expect(read(NOW)[0]).toBe('500.00');
    await user.click(panel.getByRole('button', { name: 'حفظ التغيير' }));
    await waitFor(() => expect(api.long.skipped_months).toEqual([]));
    expect(api.run.needs_recalculation).toBe(true);
  });
});

describe('the schedule while the run is open', () => {
  it('shows every month across the years, and the sum is the loan', async () => {
    const api = await setup();
    const { user } = api.show();
    const panel = await openSchedule(api, user);
    expect(document.querySelectorAll('tr[data-month]')).toHaveLength(24);
    expect(read(at(-1))[3]).toBe('تم خصمها');
    expect(read(NOW)[3]).toContain('قيد الانتظار');
    expect(within(rowOf(at(-1))).queryByRole('button')).toBeNull();
    expect(panel.getByRole('row', { name: /المجموع يساوي مبلغ السلفة/ })).toHaveTextContent('12,000.00');
    // The last month has nothing after it to take a difference.
    await user.click(within(rowOf(at(17))).getByRole('button'));
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual(['تخطّي']);
  });

  it('several skips and an amount are seen before they are saved, then saved together', async () => {
    const api = await setup();
    const { user } = api.show();
    const panel = await openSchedule(api, user);
    await choose(user, NOW, 'تخطّي');
    await choose(user, at(1), 'تخطّي');
    await choose(user, at(4), 'تخطّي');
    const dialog = await setAmount(user, at(2), '350,5');
    await user.click(dialog.getByRole('button', { name: 'موافق' }));
    expect(await dialog.findByText(/اكتب مبلغًا صحيحًا/)).toBeInTheDocument();
    await user.clear(dialog.getByRole('textbox'));
    await user.type(dialog.getByRole('textbox'), '350.5');
    expect(dialog.getByRole('status')).toHaveTextContent(`يصبح القسط 350.50 ر.س. ويصبح قسط آخر شهر (${label(at(20))}) 649.50 ر.س.`);
    await user.click(dialog.getByRole('button', { name: 'موافق' }));
    expect(read(NOW)[0]).toBe('0.00');
    expect(read(at(1))[0]).toBe('0.00');
    expect(read(at(2))).toEqual(['350.50', expect.any(String), at(2).slice(0, 4), 'قيد الانتظاركان 500.00']);
    expect(read(at(20))[0]).toBe('649.50');
    expect(panel.getByRole('row', { name: /المجموع/ })).toHaveTextContent('12,000.00');
    // Nothing is saved yet.
    expect(api.long.schedule_version).toBe(1);
    const shown = [...document.querySelectorAll<HTMLTableRowElement>('tr[data-state="open"]')].map((row) => [row.dataset.month, row.cells[0]!.textContent!.replace(',', '').trim()]);
    await user.type(panel.getByRole('textbox', { name: /السبب/ }), 'اتفقنا مع الموظف');
    await user.click(panel.getByRole('button', { name: 'حفظ 4 تغييرات' }));
    await waitFor(() => expect(panel.queryByText(/لم تُحفظ/)).toBeNull());
    // What was shown is what the server has.
    expect(openRows(api).map(([month, amount]) => [month, ((amount as number) / 100).toFixed(2)])).toEqual(shown);
    expect(sumOf(api.long.installments.filter((item) => item.status !== 'CANCELLED'))).toBe(1_200_000);
    expect(api.long.schedule_version).toBe(5);
    expect(api.run.needs_recalculation).toBe(true);
    expect(await panel.findByText(/يدخل في المسير حين تعيد حسابه/)).toBeInTheDocument();
    expect(await panel.findByText(new RegExp(`^تُخطّي ${label(NOW)}: انتقل قسطه`))).toHaveTextContent(`تُخطّي ${label(NOW)}: انتقل قسطه 500.00 ر.س إلى ${label(at(18))}.`);
    expect(panel.getAllByText('السبب: اتفقنا مع الموظف')).toHaveLength(4);
  });

  it('one of the unsaved changes is taken away; one that another depends on stays', async () => {
    const api = await setup();
    const { user } = api.show();
    const panel = await openSchedule(api, user);
    await choose(user, NOW, 'تخطّي');
    await choose(user, at(18), 'تخطّي');
    await user.click(panel.getByRole('button', { name: `إزالة: تخطّي ${label(NOW)}` }));
    expect(await panel.findByText(/أزل ذاك أولًا/)).toBeInTheDocument();
    await choose(user, at(18), 'إلغاء التخطّي');
    await choose(user, NOW, 'إلغاء التخطّي');
    expect(panel.queryByRole('button', { name: /^حفظ/ })).toBeNull();
    expect(document.querySelectorAll('tr[data-unsaved]')).toHaveLength(0);
  });

  it('an amount that cannot be is refused where it is typed', async () => {
    const api = await setup();
    const { user } = api.show();
    await openSchedule(api, user);
    const dialog = await setAmount(user, NOW, '0');
    await user.click(dialog.getByRole('button', { name: 'موافق' }));
    expect(await dialog.findByText(/تخطَّ الشهر بدلًا من ذلك/)).toBeInTheDocument();
    await user.clear(dialog.getByRole('textbox'));
    await user.type(dialog.getByRole('textbox'), '1000');
    expect(await dialog.findByText(/لا يبقى للشهر الأخير شيء/)).toBeInTheDocument();
    await user.clear(dialog.getByRole('textbox'));
    await user.type(dialog.getByRole('textbox'), '9,000.01');
    expect(await dialog.findByText('المبلغ أكبر من المتبقي على السلفة.')).toBeInTheDocument();
  });

  it('of two installments in one month, the menu changes the one it stands beside, also after other changes were saved', async () => {
    const api = await setup({
      prepare: ({ loans }) => {
        const { installments } = loans.loans.find((one) => one.note === 'تجهيز المنزل')!;
        const [last, before] = [installments.at(-1)!, installments.at(-2)!];
        Object.assign(last, { due_month: at(3), amount: 20_000 });
        before.amount += 30_000;
      },
    });
    const { user } = api.show();
    const panel = await openSchedule(api, user);
    const both = () => [...document.querySelectorAll<HTMLTableRowElement>(`tr[data-month="${at(3)}"]`)];
    expect(both().map((row) => row.cells[0]!.textContent!.trim())).toEqual(['500.00', '200.00']);
    await choose(user, at(1), 'تخطّي');
    await user.click(within(both()[1]!).getByRole('button'));
    await user.click(await screen.findByRole('menuitem', { name: 'تغيير مبلغ الخصم' }));
    const dialog = await drawer('تغيير مبلغ الخصم');
    expect(dialog.getByRole('textbox')).toHaveValue('200.00');
    await user.clear(dialog.getByRole('textbox'));
    await user.type(dialog.getByRole('textbox'), '150');
    await user.click(dialog.getByRole('button', { name: 'موافق' }));
    await user.click(panel.getByRole('button', { name: 'حفظ التغييرين' }));
    await waitFor(() => expect(panel.queryByText(/لم يُحفظا/)).toBeNull());
    expect(panel.queryByRole('alert')).toBeNull();
    expect(openRows(api).filter(([month]) => month === at(3)).map(([, amount]) => amount)).toEqual([50_000, 15_000]);
  });

  describe('a month before this one, which the run takes too', () => {
    const late = (status: 'LOCKED' | 'CALCULATED') => ({ loans, payroll }: { loans: LoansDb; payroll: PayrollDb }) => {
      const loan = loans.loans.find((one) => one.note === 'تجهيز المنزل')!;
      Object.assign(loan.installments.find((item) => item.due_month === at(-1))!, { status: 'SCHEDULED', payroll_run_id: null, closed_at: null });
      const run = payroll.runs.find((one) => one.month === NOW)!;
      calculate(payroll, run);
      const own = payroll.runs.find((one) => one.month === at(-1) && one.legal_entity_id === run.legal_entity_id);
      if (own) own.status = status;
      else payroll.runs.push({ ...run, id: '90000000-0000-4000-8000-0000000000aa', month: at(-1), status });
    };

    it('its own payroll is closed: no change is offered, and it says why', async () => {
      const api = await setup({ prepare: late('LOCKED') });
      const { user } = api.show();
      await openSchedule(api, user);
      await waitFor(() => expect(read(at(-1))[3]).toContain('ورواتب شهره مغلقة'));
      expect(within(rowOf(at(-1))).queryByRole('button')).toBeNull();
      expect(within(rowOf(NOW)).getByRole('button')).toBeEnabled();
    });

    it('its own payroll is open: it is changed like the others', async () => {
      const api = await setup({ prepare: late('CALCULATED') });
      const { user } = api.show();
      await openSchedule(api, user);
      await waitFor(() => expect(within(rowOf(at(-1))).getByRole('button')).toBeEnabled());
    });

    it('when that cannot be read, the refusal of the server is said', async () => {
      const api = await setup({
        prepare: late('LOCKED'),
        extra: () => [http.get('*/v1/payroll/runs', ({ request }) => (new URL(request.url).searchParams.get('month') ? HttpResponse.error() : undefined))],
      });
      const { user } = api.show();
      const panel = await openSchedule(api, user);
      await waitFor(() => expect(within(rowOf(at(-1))).getByRole('button')).toBeEnabled());
      await choose(user, at(-1), 'تخطّي');
      await user.click(panel.getByRole('button', { name: 'حفظ التغيير' }));
      expect(await panel.findByRole('alert')).toHaveTextContent('أُرسلت رواتب هذا الشهر أو اعتُمدت أو أُقفلت');
    });
  });

  it('closing with unsaved changes asks first', async () => {
    const api = await setup();
    const { user } = api.show();
    await openLoans(api, user);
    await user.click(await card(api).findByRole('button', { name: 'تخطّي قسط هذا الشهر' }));
    const panel = await drawer('تعديل السلفة');
    expect(read(NOW)[3]).toBe('تم تخطيهالم يُحفظ بعد');
    await user.click(panel.getByRole('button', { name: 'عودة' }));
    const ask = await drawer('إغلاق دون حفظ؟');
    await user.click(ask.getByRole('button', { name: 'متابعة التعديل' }));
    expect(panel.getByRole('button', { name: 'حفظ التغيير' })).toBeInTheDocument();
    await user.click(panel.getByRole('button', { name: 'عودة' }));
    await user.click((await drawer('إغلاق دون حفظ؟')).getByRole('button', { name: 'إغلاق دون حفظ' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'تعديل السلفة' })).toBeNull());
    expect(api.long.schedule_version).toBe(1);
  });
});

describe('what is not saved is never claimed', () => {
  const refuse = (status: number, code: string, details: Array<{ field: string; code: string }>) => HttpResponse.json({ error: { code, message: 'x', request_id: null, details } }, { status });
  /** Two skips and an amount, ready to be saved. */
  async function three(api: Api) {
    const { user } = api.show();
    const panel = await openSchedule(api, user);
    await choose(user, NOW, 'تخطّي');
    await choose(user, at(2), 'تخطّي');
    await user.click((await setAmount(user, at(1), '300')).getByRole('button', { name: 'موافق' }));
    return { user, panel };
  }
  const lists = (alert: HTMLElement) => [...alert.querySelectorAll('ul')].map((list) => [list.previousElementSibling!.textContent, ...[...list.children].map((item) => item.textContent)]);

  it('somebody else changed the loan: his name, the new schedule, and nothing of mine is sent on it', async () => {
    const api = await setup();
    const { user, panel } = await three(api);
    const other = api.people.employees[3]!;
    api.loans.meEmployeeId = other.id;
    await loansApi.skipMonth(api.client, api.long.id, { installment_seq: 9, schedule_version: 1, reason: null });
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    const alert = await panel.findByRole('alert');
    expect(alert).toHaveTextContent(`غيّر ${other.full_name_ar} جدول السلفة بعد أن فتحته`);
    expect(lists(alert)).toEqual([['لم يُحفظ:', `تخطّي ${label(NOW)}`, `تخطّي ${label(at(2))}`, `قسط ${label(at(1))} يصبح 300.00 ر.س`]]);
    expect(read(at(2))).toEqual(['0.00', expect.any(String), expect.any(String), 'تم تخطيها']);
    expect(read(NOW)[0]).toBe('500.00');
    expect(panel.queryByRole('button', { name: /^حفظ/ })).toBeNull();
    expect(api.long.schedule_version).toBe(2);
  });

  it('one is refused in the middle: what was saved, what was not, and the rest can be saved again', async () => {
    let calls = 0;
    const api = await setup({ extra: () => [http.post('*/v1/loans/:id/skipped-months', () => (++calls === 2 ? refuse(409, 'CONFLICT', [{ field: 'month', code: 'PAYROLL_BUSY' }]) : undefined))] });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    const alert = await panel.findByRole('alert');
    expect(alert).toHaveTextContent('انتظر لحظة ثم حاول مرة أخرى');
    expect(lists(alert)).toEqual([
      ['حُفظ:', `تخطّي ${label(NOW)}`],
      ['لم يُحفظ:', `تخطّي ${label(at(2))}`, `قسط ${label(at(1))} يصبح 300.00 ر.س`],
    ]);
    expect(api.long.skipped_months!.map(({ month }) => month)).toEqual([NOW]);
    expect(rowOf(NOW).dataset.unsaved).toBeUndefined();
    expect(rowOf(at(2)).dataset.unsaved).toBe('true');
    await user.click(panel.getByRole('button', { name: 'حفظ التغييرين' }));
    await waitFor(() => expect(panel.queryByRole('alert')).toBeNull());
    expect(api.long.skipped_months!.map(({ month }) => month)).toEqual([NOW, at(2)]);
    expect(api.long.schedule_version).toBe(4);
  });

  it('a lost answer is looked up in the loan: it was saved, and is not sent twice', async () => {
    let lost = false;
    const api = await setup({
      extra: ({ loans }) => [
        http.post('*/v1/loans/:id/change-amount', async ({ request }) => {
          if (lost) return undefined;
          lost = true;
          const client = createMockApiClient(createLoansHandlers(loans));
          await loansApi.changeAmount(client, new URL(request.url).pathname.split('/')[3]!, (await request.json()) as never);
          return HttpResponse.error();
        }),
      ],
    });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    await waitFor(() => expect(panel.queryByText(/لم تُحفظ/)).toBeNull());
    expect(panel.queryByRole('alert')).toBeNull();
    expect(api.long.schedule_version).toBe(4);
    expect(read(at(1))[0]).toBe('300.00');
  });

  it('no answer, and the loan cannot be read: not known is said, and nothing can be chosen until it is read again', async () => {
    let dead = false;
    const api = await setup({
      extra: () => [
        http.post('*/v1/loans/:id/change-amount', () => ((dead = true), HttpResponse.error())),
        http.get('*/v1/loans/:id', () => (dead ? HttpResponse.error() : undefined)),
      ],
    });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    const alert = await panel.findByRole('alert');
    expect(lists(alert)).toEqual([
      ['حُفظ:', `تخطّي ${label(NOW)}`, `تخطّي ${label(at(2))}`],
      ['لا يُعرف هل حُفظ:', `قسط ${label(at(1))} يصبح 300.00 ر.س`],
    ]);
    expect(panel.queryByRole('button', { name: /^إجراءات قسط/ })).toBeNull();
    dead = false;
    await user.click(panel.getByRole('button', { name: 'تحميل السلفة من جديد' }));
    await waitFor(() => expect(panel.queryByRole('alert')).toBeNull());
    expect(read(at(1))[0]).toBe('500.00');
    expect(within(rowOf(at(1))).getByRole('button')).toBeEnabled();
  });

  it('no answer, and the loan is still as it was: it may be saved later, so not known is said', async () => {
    const api = await setup({ extra: () => [http.post('*/v1/loans/:id/change-amount', () => HttpResponse.error())] });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    const alert = await panel.findByRole('alert');
    expect(alert).toHaveTextContent('حمّل السلفة من جديد');
    expect(lists(alert).at(-1)).toEqual(['لا يُعرف هل حُفظ:', `قسط ${label(at(1))} يصبح 300.00 ر.س`]);
    expect(alert).not.toHaveTextContent('لم يُحفظ:');
    expect(panel.queryByRole('button', { name: /^إجراءات قسط|^حفظ/ })).toBeNull();
    await user.click(panel.getByRole('button', { name: 'تحميل السلفة من جديد' }));
    await waitFor(() => expect(panel.queryByRole('alert')).toBeNull());
    expect(panel.getAllByRole('button', { name: /^إجراءات قسط/ }).length).toBeGreaterThan(0);
  });

  it('no answer, and the loan has another schedule now: not known is said, never "not saved"', async () => {
    const api = await setup({
      extra: ({ loans }) => [
        http.post('*/v1/loans/:id/change-amount', async ({ params }) => {
          await loansApi.skipMonth(createMockApiClient(createLoansHandlers(loans)), String(params.id), { installment_seq: 12, schedule_version: 3, reason: null });
          return HttpResponse.error();
        }),
      ],
    });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    const alert = await panel.findByRole('alert');
    expect(lists(alert).map(([title]) => title)).toEqual(['حُفظ:', 'لا يُعرف هل حُفظ:']);
    expect(alert).not.toHaveTextContent('لم يُحفظ:');
  });

  it('the server itself says that it failed: not saved, and it can be saved again', async () => {
    const api = await setup({ extra: () => [http.post('*/v1/loans/:id/change-amount', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r-9', details: [] } }, { status: 500 }))] });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    expect(lists(await panel.findByRole('alert')).at(-1)![0]).toBe('لم يُحفظ:');
    expect(panel.getByRole('button', { name: 'حفظ التغيير' })).toBeEnabled();
  });

  it.each([
    ['a page of a gateway, also with a request id', () => new HttpResponse('<html>504</html>', { status: 504, headers: { 'content-type': 'text/html', 'x-request-id': 'gw-1' } })],
    ['JSON of a gateway', () => HttpResponse.json({ message: 'upstream timed out' }, { status: 502, headers: { 'x-request-id': 'gw-2' } })],
    ['a refusal of a gateway', () => new HttpResponse('Forbidden', { status: 403, headers: { 'x-request-id': 'gw-3' } })],
  ])('%s is no answer of the server: not known is said', async (_case, answer) => {
    const api = await setup({ extra: () => [http.post('*/v1/loans/:id/change-amount', answer)] });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    const alert = await panel.findByRole('alert');
    expect(lists(alert).map(([title]) => title)).toEqual(['حُفظ:', 'لا يُعرف هل حُفظ:']);
  });

  it('the lists name the month a change is seen in, also after an earlier one was taken away', async () => {
    let calls = 0;
    const api = await setup({ extra: () => [http.post('*/v1/loans/:id/skipped-months', () => (++calls === 2 ? refuse(409, 'CONFLICT', [{ field: 'month', code: 'PAYROLL_BUSY' }]) : undefined))] });
    const { user } = api.show();
    const panel = await openSchedule(api, user);
    await choose(user, NOW, 'تخطّي');
    await choose(user, at(2), 'تخطّي');
    // The month added for the second skip; without the first one it stands a month earlier.
    await choose(user, at(19), 'تخطّي');
    await user.click(panel.getByRole('button', { name: `إزالة: تخطّي ${label(NOW)}` }));
    expect(read(at(18))[0]).toBe('0.00');
    expect(panel.getByRole('button', { name: `إزالة: تخطّي ${label(at(18))}` })).toBeInTheDocument();
    await user.click(panel.getByRole('button', { name: 'حفظ التغييرين' }));
    expect(lists(await panel.findByRole('alert'))).toEqual([['حُفظ:', `تخطّي ${label(at(2))}`], ['لم يُحفظ:', `تخطّي ${label(at(18))}`]]);
  });

  it.each([
    ['a 404 without details', 404, 'NOT_FOUND'],
    ['a 409 without details', 409, 'CONFLICT'],
    ['a 429', 429, 'RATE_LIMITED'],
  ])('%s of our server is a refusal: not saved is said, also when the loan cannot be read then (q975-1)', async (_case, status, code) => {
    let refusing = false;
    const api = await setup({
      extra: () => [http.post('*/v1/loans/:id/change-amount', () => ((refusing = true), refuse(status, code, []))), http.get('*/v1/loans/:id', () => (refusing ? refuse(404, 'NOT_FOUND', []) : undefined))],
    });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    const alert = await panel.findByRole('alert');
    expect(alert).toHaveTextContent('لم تعد هذه السلفة متاحة لك');
    expect(lists(alert).map(([title]) => title)).toEqual(['حُفظ:', 'لم يُحفظ:']);
    expect(panel.queryByRole('button', { name: 'تحميل السلفة من جديد' })).toBeNull();
  });

  it.each([500, 503])('a %i of our server, and the loan cannot be read: not known; a failed "load again" is said (q975-1)', async (status) => {
    let dead = false;
    const api = await setup({
      extra: () => [http.post('*/v1/loans/:id/change-amount', () => ((dead = true), refuse(status, 'INTERNAL', []))), http.get('*/v1/loans/:id', () => (dead ? HttpResponse.error() : undefined))],
    });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    const alert = await panel.findByRole('alert');
    expect(lists(alert).at(-1)![0]).toBe('لا يُعرف هل حُفظ:');
    await user.click(panel.getByRole('button', { name: 'تحميل السلفة من جديد' }));
    expect(await panel.findByText('تعذّر تحميل السلفة من جديد. حاول مرة أخرى.')).toBeInTheDocument();
    dead = false;
    await user.click(panel.getByRole('button', { name: 'تحميل السلفة من جديد' }));
    await waitFor(() => expect(panel.queryByRole('alert')).toBeNull());
  });

  describe('when the drawer closes by itself, the page keeps saying it (q974-13)', () => {
    /** While the second change is sent somebody else calculates the run again: `then` = what the page finds. */
    async function closing(then: 'he is not in the run' | 'the payslips cannot be read') {
      let failing = false;
      let calls = 0;
      const api = await setup({
        extra: ({ payroll }) => [
          http.get('*/v1/payroll/runs/:id/payslips', () => (failing ? HttpResponse.json({}, { status: 500 }) : undefined)),
          http.post('*/v1/loans/:id/skipped-months', () => {
            if (++calls !== 2) return undefined;
            const run = payroll.runs.find((one) => one.month === NOW)!;
            calculate(payroll, run);
            run.calculated_at = '2031-01-01T00:00:00Z';
            if (then === 'he is not in the run') payroll.payslips.set(run.id, payroll.payslips.get(run.id)!.filter((one) => one.employee_id !== api.person.id));
            else failing = true;
            return refuse(409, 'CONFLICT', [{ field: 'month', code: 'PAYROLL_BUSY' }]);
          }),
        ],
      });
      const { user, panel } = await three(api);
      await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
      return { api, user, message: await waitFor(() => (expect(document.querySelector('[data-unread]')).not.toBeNull(), document.querySelector<HTMLElement>('[data-unread]')!)) };
    }

    it.each(['he is not in the run', 'the payslips cannot be read'] as const)('%s', async (then) => {
      const { api, user, message } = await closing(then);
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
      expect(message).toHaveTextContent(`سلفة ${api.person.full_name_ar}: لم تُحفظ كل التغييرات`);
      expect(message).toHaveTextContent('انتظر لحظة ثم حاول مرة أخرى');
      expect(lists(message)).toEqual([
        ['حُفظ:', `تخطّي ${label(NOW)}`],
        ['لم يُحفظ:', `تخطّي ${label(at(2))}`, `قسط ${label(at(1))} يصبح 300.00 ر.س`],
      ]);
      expect(message).toHaveTextContent('افتح صفحة السلفة لترى جدولها الآن');
      expect(within(message).getByRole('link', { name: 'افتح صفحة السلفة' })).toHaveAttribute('href', expect.stringContaining(api.long.id));
      await waitFor(() => expect(message).toHaveFocus());
      // Until it is read, and not a moment longer.
      await user.click(within(message).getByRole('button', { name: 'قرأتها' }));
      expect(document.querySelector('[data-unread]')).toBeNull();
    });
  });

  /** He leaves the run with an answer that never comes, or for a loan that is gone. */
  async function leaving(answer: () => Response, only = false) {
    let sent = false;
    const api = await setup({
      extra: ({ payroll }) => [
        http.get('*/v1/loans/:id', () => (sent ? (only ? HttpResponse.error() : refuse(404, 'NOT_FOUND', [])) : undefined)),
        http.post('*/v1/loans/:id/change-amount', () => {
          const run = payroll.runs.find((one) => one.month === NOW)!;
          run.calculated_at = '2031-01-01T00:00:00Z';
          payroll.payslips.set(run.id, payroll.payslips.get(run.id)!.filter((one) => one.employee_id !== api.person.id));
          sent = true;
          return answer();
        }),
      ],
    });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    return waitFor(() => (expect(document.querySelector('[data-unread]')).not.toBeNull(), document.querySelector<HTMLElement>('[data-unread]')!));
  }

  it('a lost answer: the title does not say more than is known (q977-2)', async () => {
    const message = await leaving(() => HttpResponse.error(), true);
    expect(message).toHaveTextContent('لا يُعرف هل حُفظت كل التغييرات');
    expect(message).not.toHaveTextContent('لم تُحفظ كل التغييرات');
  });

  it('a loan that is gone: nobody is sent to its page (q977-3)', async () => {
    const message = await leaving(() => refuse(404, 'NOT_FOUND', []));
    expect(message).toHaveTextContent('لم تعد هذه السلفة متاحة لك');
    expect(message).toHaveTextContent('اسأل من يدير السلف');
    expect(within(message).queryByRole('link')).toBeNull();
  });

  it('read in the drawer and closed by hand: the page does not repeat it', async () => {
    const api = await setup({ extra: () => [http.post('*/v1/loans/:id/change-amount', () => refuse(409, 'CONFLICT', [{ field: 'month', code: 'PAYROLL_BUSY' }]))] });
    const { user, panel } = await three(api);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    await panel.findByRole('alert');
    await user.click(panel.getByRole('button', { name: 'عودة' }));
    await user.click((await drawer('إغلاق دون حفظ؟')).getByRole('button', { name: 'إغلاق دون حفظ' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'تعديل السلفة' })).toBeNull());
    expect(document.querySelector('[data-unread]')).toBeNull();
  });

  it('the run is sent meanwhile: the buttons go, and what was chosen is said to be not saved', async () => {
    const api = await setup();
    const { user, panel } = await three(api);
    sendRun(api.payroll, api.run);
    await user.click(panel.getByRole('button', { name: 'حفظ 3 تغييرات' }));
    const alert = await (await drawer('تفاصيل السلفة')).findByRole('alert');
    expect(alert).toHaveTextContent('أُرسلت رواتب هذا الشهر');
    expect(lists(alert)[0]).toHaveLength(4);
    // Nobody is told to save again what can no longer be saved here (F6).
    expect(alert).toHaveTextContent('لا يمكن حفظ الباقي من هنا الآن');
    expect(alert).not.toHaveTextContent('احفظ مرة أخرى');
    expect(screen.queryByRole('button', { name: /^إجراءات قسط/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /^حفظ/ })).toBeNull();
    expect(api.long.schedule_version).toBe(1);
  });
});

describe('found on the real server (T-0279 S2d)', () => {
  it('a missing consent after a saved change: the sentence is of this change, not of all (F1)', async () => {
    const api = await setup({ extra: () => [http.post('*/v1/loans/:id/change-amount', () => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'consent', code: 'CONSENT_REFUSED' }] } }, { status: 409 }))] });
    const { user } = api.show();
    const panel = await openSchedule(api, user);
    await choose(user, NOW, 'تخطّي');
    await user.click((await setAmount(user, at(1), '300')).getByRole('button', { name: 'موافق' }));
    await user.click(panel.getByRole('button', { name: 'حفظ التغييرين' }));
    const alert = await panel.findByRole('alert');
    expect(alert).toHaveTextContent('حُفظ:');
    expect(alert).toHaveTextContent('فلم يُحفظ هذا التغيير');
    // The loan is being repaid, so nobody is told to cancel it.
    expect(alert).not.toHaveTextContent('تُلغى السلفة');
    expect(alert).toHaveTextContent('احفظ مرة أخرى');
  });

  it('an installment that the half-wage limit put off is explained on its card (F7)', async () => {
    const api = await setup({
      prepare: ({ loans, payroll }) => {
        const run = payroll.runs.find((one) => one.month === NOW)!;
        const loan = loans.loans.find((one) => one.note === 'تجهيز المنزل')!;
        for (const item of loan.installments) if (item.payroll_run_id === run.id) item.payroll_run_id = null;
        const slip = payroll.payslips.get(run.id)!.find((one) => one.employee_id === loan.employee_id)!;
        slip.facts.carried_forward = [{ code: 'LOAN_INSTALLMENT', amount: 50_000, reason: 'ART_93_HALF_WAGE_CAP' }];
      },
    });
    const { user } = api.show();
    await openLoans(api, user);
    expect(card(api).getByText(/^لم يُخصم قسط هذا الشهر.*المادة 93/)).toBeInTheDocument();
    expect(card(api, api.advance.id).queryByText(/المادة 93/)).toBeNull();
  });

  it('a trial holds no installment: only the loan it did not take is said to wait (q979-1)', () => {
    const loan = (id: string, ...amounts: number[]) => ({ id, installments: amounts.map((amount, at) => ({ seq: at + 1, due_month: NOW, amount, status: 'SCHEDULED', payroll_run_id: null })) as unknown as Loan['installments'] });
    const run = { id: 'r-1', month: NOW, needs_recalculation: false, is_trial: true };
    const source = (record_id: string, amount: number | null, record_kind = 'LOAN') => ({ code: 'LOAN_INSTALLMENT', record_kind, record_id, amount }) as PayslipSource;
    const slip = (...sources: PayslipSource[]) => ({ facts: { carried_forward: [{ code: 'LOAN_INSTALLMENT', amount: 1, reason: 'ART_93_HALF_WAGE_CAP' }], sources }, lines: [] }) as unknown as Payslip;
    const taken = slip(source('a', 50_000), source('b', 9, 'VIOLATION'));
    expect(putOff(loan('a', 50_000), run, taken)).toBeNull();
    expect(putOff(loan('b', 20_000), run, taken)).toBe('all');
    expect(putOff(loan('a', 50_000, 30_000), run, taken)).toBe('part');
    // Not known: the part of the loan is not said, or another run holds the installment by now.
    expect(putOff(loan('a', 50_000), run, slip(source('a', null)))).toBeNull();
    const held = loan('b', 20_000);
    held.installments[0]!.payroll_run_id = 'r-2';
    expect(putOff(held, run, taken)).toBeNull();
    // A loan was deducted and the payslip does not say which one (q979-7); without a deduction nothing was taken.
    const unnamed = (amount: number, code = 'LOAN_INSTALLMENT') => ({ ...slip(), lines: [{ kind: 'DEDUCTION', code, amount }] }) as unknown as Payslip;
    expect(putOff(loan('b', 20_000), run, unnamed(20_000))).toBeNull();
    expect(putOff(loan('b', 20_000), run, unnamed(0))).toBe('all');
    expect(putOff(loan('b', 20_000), run, unnamed(20_000, 'ABSENCE'))).toBe('all');
    // The installments changed after the trial: what it took is not the sum of the first ones any more.
    expect(putOff(loan('a', 70_000), run, taken)).toBeNull();
    expect(putOff(loan('a', 30_000, 50_000), run, taken)).toBeNull();
    expect(putOff(loan('a', 20_000), run, taken)).toBeNull();
    expect(putOff(loan('a', 20_000, 30_000, 10_000), run, taken)).toBe('part');
    // The first ones by month, however the list is ordered.
    const late = loan('a', 30_000, 50_000);
    late.installments[1]!.due_month = '2020-01';
    expect(putOff(late, run, taken)).toBe('part');
  });

  it('the sentence of a loan that waits is true of a small one behind a large one too (q979-3)', () => {
    for (const locale of ['ar', 'en'] as const) for (const key of ['putOff', 'putOffPart'] as const) expect(payrollResources[locale].runLoans[key]).toMatch(/بالترتيب حتى نصف الأجر.*وما بعده|in order up to half the wage.*every one after it/);
  });

  it('a missing consent: true when he has not answered, and when he said no (q979-2)', async () => {
    const api = await setup({ extra: () => [http.post('*/v1/loans/:id/change-amount', () => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'consent', code: 'CONSENT_REQUIRED' }] } }, { status: 409 }))] });
    const { user } = api.show();
    const panel = await openSchedule(api, user);
    await user.click((await setAmount(user, at(1), '300')).getByRole('button', { name: 'موافق' }));
    await user.click(panel.getByRole('button', { name: 'حفظ التغيير' }));
    const alert = await panel.findByRole('alert');
    expect(alert).toHaveTextContent('إن لم يجب الموظف بعد، فأرفق ورقة');
    expect(alert).toHaveTextContent('وإن كان قد رفض، فلا تغيّر الورقة ذلك');
  });

  it('two loans of one kind are told apart by the amount, and by the month when that is the same (F11)', async () => {
    const twin = (api: { loans: Api['loans'] }, principal?: number) => {
      const loan = api.loans.loans.find((one) => one.note === 'تجهيز المنزل')!;
      const copy = structuredClone(loan);
      // Its schedule starts three months ago; the month that was asked for is another one, and is not said.
      copy.installments = copy.installments.filter((item) => item.due_month >= at(-3));
      api.loans.loans.push({ ...copy, id: '00000000-0000-4000-8000-00000000aaaa', note: 'x', principal: principal ?? loan.principal });
    };
    const api = await setup({ prepare: (dbs) => twin(dbs) });
    const { user } = api.show();
    const panel = await openLoans(api, user);
    const heads = panel.getAllByRole('heading', { level: 3 }).map((head) => head.textContent);
    expect(new Set(heads).size).toBe(heads.length);
    expect(heads).toContainEqual(expect.stringContaining(label(at(-3))));
    // The only advance keeps its plain name.
    expect(heads).toContain('سلفة على الراتب');
  });

  it('a change by a user without an employee record says so in the history (F3)', async () => {
    const api = await setup({
      extra: () => [http.get('*/v1/loans/:id/timeline', () => HttpResponse.json({ items: [{ at: '2026-12-29T10:00:00Z', kind: 'AMOUNT_CHANGED', month: NOW, to_month: null, amount: 30_000, amount_before: 50_000, count: null, reason: null, change_request_id: null }] }))],
    });
    const { user } = api.show();
    const panel = await openSchedule(api, user);
    expect(await panel.findByText('مستخدم ليس له سجل موظف')).toBeInTheDocument();
  });
});

describe('who may change it, and when', () => {
  const nothingToPress = () => {
    expect(screen.queryByRole('button', { name: 'تخطّي قسط هذا الشهر' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'تعديل السلفة' })).toBeNull();
  };

  it('once the run is sent the buttons are gone, and the schedule is read', async () => {
    const api = await setup({ prepare: ({ payroll }) => sendRun(payroll, payroll.runs.find((one) => one.month === NOW)!) });
    const { user } = api.show();
    await openLoans(api, user);
    nothingToPress();
    await user.click(card(api).getByRole('button', { name: 'جدول السلفة كاملًا' }));
    const panel = await drawer('تفاصيل السلفة');
    expect(document.querySelectorAll('tr[data-month]')).toHaveLength(24);
    expect(panel.queryByRole('button', { name: /^إجراءات قسط/ })).toBeNull();
  });

  it('who only reads loans has no buttons', async () => {
    const api = await setup();
    const { user } = api.show(grantedPermissions(EVERY.filter((code) => code !== PERMISSION.loansManage)));
    const panel = await openLoans(api, user);
    nothingToPress();
    expect(panel.getByText(/^لا تملك صلاحية إدارة السلف/)).toBeInTheDocument();
  });

  it('nobody changes his own loan', async () => {
    const api = await setup();
    const { user } = api.show();
    const me = api.people.employees[0]!.id;
    await user.click((await api.row(me)).getByRole('button', { name: /\(سلفة،/ }));
    expect(await (await drawer('خصومات القروض')).findByText(/هذه سلفتك أنت/)).toBeInTheDocument();
    nothingToPress();
  });

  it('from the details of a person, also when nothing is deducted from him', async () => {
    const api = await setup();
    const { user } = api.show();
    const other = api.people.employees.find((one, index) => index > 2 && api.payroll.payslips.get(api.run.id)!.some((slip) => slip.employee_id === one.id && !slip.facts.sources))!;
    await user.click((await api.row(other.id)).getByRole('button', { name: 'إجراءات أخرى' }));
    await user.click(await screen.findByRole('menuitem', { name: 'تفاصيل' }));
    const details = await drawer(other.full_name_ar);
    await user.click(details.getByText('المزيد عن راتبه هذا الشهر'));
    await user.click(details.getByRole('button', { name: 'السلف' }));
    expect(await (await drawer('خصومات القروض')).findByText('لا توجد سلف قيد السداد')).toBeInTheDocument();
  });
});
