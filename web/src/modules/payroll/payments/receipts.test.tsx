import { addDays } from '@datropix/date-utils';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { employeeAnswers, paidByColleague, trackRun } from '@/mocks/paymentsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRoutePage } from '../PayrollRoutePage';
import { PayrollRunsPage } from '../PayrollRunsPage';
import { payrollApi } from '../payrollApi';
import { formatSar } from '../payrollModel';
import type { PayslipCorrection } from '../payrollTypes';
import { earliestSheet, inTab, owedBack, receiptProblem, type RunPaymentItem } from './paymentsModel';

// The receipt of a salary: the employee's answer and the signed sheet (T-0150 slice 2).
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.payrollReportRead]);
const NOTE = 'راجعت البنك ولم يصل شيء';

/** Last month is locked; three of its people are paid by a colleague, two days ago. */
function setup() {
  const people = createPeopleDb({ count: 10 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.status === 'LOCKED')!;
  trackRun(db, run);
  const slips = db.payslips.get(run.id)!;
  const paidOn = addDays(db.today, -2);
  for (const slip of slips.slice(1, 4)) paidByColleague(db, run, slip, paidOn);
  const nameOf = (index: number) => people.employees.find((one) => one.id === slips[index]!.employee_id)!.full_name_ar;
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const open = (tab?: string) => {
    window.history.replaceState(null, '', PAYROLL_PATHS.payments(run.id, tab));
    return renderScreen(<PayrollRoutePage />, { client, permissions: HR });
  };
  return { db, run, slips, paidOn, nameOf, client, open, receiptOf: (index: number) => db.places.get(slips[index]!.id)?.receipt ?? null };
}
const dialog = () => within(screen.getByRole('dialog'));
const signed = (value: string) => fireEvent.change(dialog().getByLabelText(/^تاريخ التوقيع على الكشف/), { target: { value } });

beforeEach(() => {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('who says that nothing arrived', () => {
  it('stands before everything else with his words, his own sum and what HR can do', async () => {
    const api = setup();
    employeeAnswers(api.db, api.run, api.slips[1]!, 'NOT_RECEIVED', NOTE);
    const { user } = api.open();
    const top = within(await screen.findByRole('region', { name: /^موظف يقول إنه لم يستلم راتبه/ }, { timeout: 10_000 }));
    expect(top.getByText(api.nameOf(1))).toBeInTheDocument();
    expect(top.getByText(NOTE)).toBeInTheDocument();
    // q518-1: the three sums are together what is to pay.
    const { due, paid, not_received, to_pay } = api.run.payment!;
    expect(due.amount + paid.amount + not_received!.amount).toBe(to_pay.amount);
    expect(screen.getByRole('button', { name: /^يقولون: لم نستلم [\d,.]+ ر\.س/ })).toBeInTheDocument();

    await user.click(top.getByRole('button', { name: 'راجعهم الآن' }));
    expect(window.location.search).toBe('?tab=denied');
    expect(screen.getByText(/رجعت الحوالة: تراجع عن تسجيل الصرف/)).toBeInTheDocument();
    const row = within(screen.getByRole('row', { name: new RegExp(api.nameOf(1)) }));
    expect(row.getByRole('button', { name: /^سجّل كشفًا موقّعًا جديدًا/ })).toBeInTheDocument();
    expect(row.getByRole('button', { name: /^تراجع عن تسجيل الصرف/ })).toBeInTheDocument();
  });

  it('is named in the list of runs also when nobody is due (q518-2)', async () => {
    const api = setup();
    for (const slip of api.slips.filter((one, index) => (index === 0 || index > 3) && one.net_amount > 0)) paidByColleague(api.db, api.run, slip, api.paidOn);
    employeeAnswers(api.db, api.run, api.slips[1]!, 'NOT_RECEIVED');
    window.history.replaceState(null, '', PAYROLL_PATHS.runs);
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    // Once in the column, once under the month for a phone.
    expect(await screen.findAllByText(/^يقولون: لم نستلم \(1\)/)).not.toHaveLength(0);
    expect(screen.queryByText(/^باقٍ 0/)).toBeNull();
  });

  it('a sheet older than his objection is refused, a new one settles it, and taking it back brings the objection back', async () => {
    const api = setup();
    employeeAnswers(api.db, api.run, api.slips[1]!, 'NOT_RECEIVED', NOTE);
    const { user } = api.open('denied');
    await user.click(await screen.findByRole('button', { name: /^سجّل كشفًا موقّعًا جديدًا/ }, { timeout: 10_000 }));
    expect(dialog().getByText(/هؤلاء قالوا إنهم لم يستلموا/)).toBeInTheDocument();
    signed(api.paidOn);
    await user.click(dialog().getByRole('button', { name: 'سجّل الاستلام' }));
    expect(dialog().getByText(/هذا التاريخ قبل الصرف أو قبل الاعتراض/)).toBeInTheDocument();
    expect(api.receiptOf(1)).toMatchObject({ status: 'NOT_RECEIVED' });
    signed(api.db.today);
    await user.click(dialog().getByRole('button', { name: 'سجّل الاستلام' }));
    expect(await screen.findByText('سُجّل الكشف الموقّع. العدد: 1.')).toBeInTheDocument();
    expect(await screen.findByText('لا أحد يقول إنه لم يستلم راتب هذا الشهر.')).toBeInTheDocument();
    expect(api.receiptOf(1)).toMatchObject({ status: 'RECEIVED', via: 'SIGNED_SHEET', received_on: api.db.today });

    await user.click(screen.getByRole('button', { name: /^صُرف \(/ }));
    await user.click(screen.getByRole('button', { name: new RegExp(`^تراجع عن تسجيل الكشف ${api.nameOf(1)}`) }));
    await user.type(dialog().getByLabelText(/^سبب التراجع/), 'سُجّل الكشف لموظف آخر');
    await user.click(dialog().getByRole('button', { name: 'تراجع عن الكشف' }));
    expect(await screen.findByRole('region', { name: /^موظف يقول إنه لم يستلم راتبه/ })).toBeInTheDocument();
    expect(api.receiptOf(1)).toMatchObject({ status: 'NOT_RECEIVED', note: NOTE });
  });
});

describe('the signed sheet', () => {
  it('is recorded for chosen people on one day; who confirmed himself has nothing to undo', async () => {
    const api = setup();
    employeeAnswers(api.db, api.run, api.slips[3]!, 'RECEIVED');
    api.db.withoutLogin = new Set([api.slips[2]!.employee_id]);
    const { user } = api.open('paid');
    await user.click(await screen.findByRole('checkbox', { name: `اختر ${api.nameOf(1)}` }, { timeout: 10_000 }));
    await user.click(screen.getByRole('checkbox', { name: `اختر ${api.nameOf(2)}` }));
    expect(screen.queryByRole('checkbox', { name: `اختر ${api.nameOf(3)}` })).toBeNull();
    expect(screen.getByText(/^أكّده الموظف في/)).toBeInTheDocument();
    expect(screen.getByText('لا حساب له في النظام: سجّل الكشف الموقّع')).toBeInTheDocument();
    expect(screen.getByText('بانتظار تأكيد موظفَين')).toBeInTheDocument();

    const bar = within(screen.getByRole('region', { name: 'الموظفون المحددون' }));
    await user.click(bar.getByRole('button', { name: 'سجّل الكشف الموقّع' }));
    await user.click(dialog().getByRole('button', { name: 'سجّل الاستلام' }));
    expect(await screen.findByText('سُجّل الكشف الموقّع. العدد: 2.')).toBeInTheDocument();
    expect([api.receiptOf(1)?.via, api.receiptOf(2)?.via]).toEqual(['SIGNED_SHEET', 'SIGNED_SHEET']);
  });

  it('he answered meanwhile: nothing is saved, and the sentence says why (q518-3)', async () => {
    const api = setup();
    const { user } = api.open('paid');
    await user.click(await screen.findByRole('button', { name: new RegExp(`^تراجع ${api.nameOf(1)}`) }, { timeout: 10_000 }));
    employeeAnswers(api.db, api.run, api.slips[1]!, 'RECEIVED');
    await user.type(dialog().getByLabelText(/^سبب التراجع/), 'سُجّل لموظف آخر بالخطأ');
    await user.click(dialog().getByRole('button', { name: 'تراجع عن التسجيل' }));
    expect(await dialog().findByText(new RegExp(`^أكّد ${api.nameOf(1)} الاستلام بنفسه في`))).toBeInTheDocument();
    expect(api.db.places.get(api.slips[1]!.id)!.open).not.toBeNull();
  });

  it('on the payslip: his words, the steps and the history', async () => {
    const api = setup();
    employeeAnswers(api.db, api.run, api.slips[1]!, 'NOT_RECEIVED', NOTE);
    window.history.replaceState(null, '', PAYROLL_PATHS.payslip(api.run.id, api.slips[1]!.employee_id));
    const { user } = renderScreen(<PayrollRoutePage />, { client: api.client, permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'سجّل كشفًا موقّعًا جديدًا' }, { timeout: 10_000 }));
    await user.click(dialog().getByRole('button', { name: 'سجّل الاستلام' }));
    expect(await screen.findByText('سُجّل الكشف الموقّع.')).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole('button', { name: 'تراجع عن تسجيل الكشف' })).toBeInTheDocument());
    expect(screen.getByText(`كتب: ${NOTE}`)).toBeInTheDocument();
    expect(screen.getByText(/كشفًا وقّعه الموظف بتاريخ/)).toBeInTheDocument();
  });
});

describe('a correction against him while the month is unpaid (spec 16 §6.2)', () => {
  it('stands on his row, also that no run deducts it once he left; the amount does not change', async () => {
    const api = setup();
    const slip = api.slips[4]!;
    const draft = { start_from: 'PAID' as const, keep: [], lines: [{ code: 'WORK_DAYS_DEDUCTED', days: 1 }] };
    const preview = await payrollApi.previewCorrection(api.client, api.run.id, slip.employee_id, draft);
    await payrollApi.createCorrection(api.client, api.run.id, slip.employee_id, { draft, check: preview.data!.check, reason: 'يوم غياب لم يُحسم', consent_on: api.db.today });
    const owed = formatSar(-preview.data!.figures.net_difference);
    const view = api.open();
    const row = within(await screen.findByRole('row', { name: new RegExp(api.nameOf(4)) }, { timeout: 10_000 }));
    expect(await row.findByText(`لهذه القسيمة تصحيح بمبلغ ${owed} ر.س على الموظف، ويُحسم في مسير لاحق. المبلغ هنا لم يتغير.`)).toBeInTheDocument();
    expect(row.getByText(formatSar(slip.net_amount))).toBeInTheDocument();
    expect(screen.getAllByText(/تصحيح بمبلغ/)).toHaveLength(1);
    view.unmount();

    api.db.people.employees.find(({ id }) => id === slip.employee_id)!.status = 'INACTIVE';
    api.open();
    expect(await screen.findByText(/وقد انتهت خدمته فلن يحسمه مسير قادم/, {}, { timeout: 10_000 })).toBeInTheDocument();
  });

  it('corrections of one payslip are added up, others are left out', () => {
    const one = (id: string, run: string, difference: number) =>
      ({ run_id: run, employee: { id }, figures: { net_difference: difference }, still_owed: Math.abs(difference), waits_for: 'NEXT_RUN' }) as unknown as PayslipCorrection;
    const found = owedBack('r', [one('a', 'r', -500), one('a', 'r', 200), one('b', 'r', 300), one('c', 'x', -900)]);
    expect([...found]).toEqual([['a', { amount: 300, gone: false }]]);
  });
});

it('the first day a sheet can have', () => {
  const paid = { status: 'HANDED_OVER', payment: { paid_on: '2026-12-01' }, receipt: null } as unknown as RunPaymentItem;
  const denied = { ...paid, status: 'NOT_RECEIVED', receipt: { at: '2026-12-04T22:30:00Z' } } as unknown as RunPaymentItem;
  expect(earliestSheet([paid])).toBe('2026-12-01');
  // 22:30 UTC is the next day in Saudi Arabia.
  expect(earliestSheet([paid, denied])).toBe('2026-12-05');
  expect(receiptProblem('2026-12-04', [denied], '2026-12-10')).toBe('payments.error.SHEET_EARLY');
  expect(receiptProblem('2026-12-05', [denied], '2026-12-10')).toBeUndefined();
  expect(receiptProblem('2026-12-11', [paid], '2026-12-10')).toBe('payments.error.SHEET_FUTURE');
  expect([inTab(denied, 'denied'), inTab(denied, 'paid'), inTab(denied, 'all')]).toEqual([true, false, true]);
});
