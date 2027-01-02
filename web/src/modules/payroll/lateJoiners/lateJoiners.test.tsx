import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { payrollApi } from '../payrollApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { lineSource } from '../lineSource';
import { type LateJoiner, byHandIn, lateRefusal, reasonFits, waits, wasDone } from './lateJoinersModel';

// The months somebody had joined in, whose runs were locked without him (T-0280 S7).
vi.setConfig({ testTimeout: 60_000 });
vi.useFakeTimers({ toFake: ['Date'], now: new Date('2026-12-15T09:00:00Z') });
afterAll(() => void vi.useRealTimers());
beforeEach(() => window.history.replaceState(null, '', '/'));
const WAIT = { timeout: 10_000 };

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const TITLE = 'أشهر الالتحاق التي لم تُصرف';

async function setup(change: Partial<LateJoiner> = {}, extra: (one: () => LateJoiner) => RequestHandler[] = () => []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find(({ month }) => month === '2026-12')!;
  const him = people.employees[0]!;
  const one: LateJoiner = {
    employee: { id: him.id, employee_code: him.employee_code, full_name_ar: him.full_name_ar, full_name_en: him.full_name_en },
    month: '2026-11',
    joined_on: '2026-11-16',
    left_on: null,
    closed_run_id: db.runs.find(({ month }) => month === '2026-11')?.id ?? run.id,
    employed_days: 15,
    attendance: 'NO_SHEET',
    insurable_wage: 500_000,
    items: [
      { code: 'BASIC', kind: 'EARNING', amount: 400_000, name_ar: 'الراتب الأساسي', name_en: 'Basic salary' },
      { code: 'LATE', kind: 'DEDUCTION', amount: 10_000, name_ar: 'خصم تأخير', name_en: 'Late arrival' },
    ],
    total: 390_000,
    check: 'as-shown',
    problem: null,
    decision: null,
    ...change,
  };
  const client = createMockApiClient([...extra(() => db.lateJoiners![0]!), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  await payrollApi.calculate(client, run.id);
  // After the calculation, so that no payslip has it yet.
  db.lateJoiners = [one];
  return { db, run, him, client, show: (permissions = HR) => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions }) };
}
type Api = Awaited<ReturnType<typeof setup>>;
const decided = (kind: 'PAY' | 'PAID_OTHERWISE' | 'IN_SETTLEMENT', more: object = {}) => ({
  id: '90000000-0000-4000-8000-0000000000aa', decision: kind, reason: null, decided_by: null, decided_at: '2026-12-10T08:00:00Z', paid_in_run_id: null, can_take_back: true, changed: false, ...more,
});
async function open(api: Api, button = 'راجع وقرّر') {
  const { user } = api.show();
  await user.click(await screen.findByRole('button', { name: button }, WAIT));
  const panel = within(await screen.findByRole('dialog', { name: TITLE }, WAIT));
  await panel.findByRole('heading', { name: new RegExp(api.him.full_name_ar) }, WAIT);
  return { user, panel };
}
const ask = async (user: Awaited<ReturnType<typeof open>>['user'], panel: Awaited<ReturnType<typeof open>>['panel'], what: RegExp) => {
  await user.click(panel.getByRole('button', { name: what }));
  return within(await screen.findByRole('dialog', { name: /نوفمبر 2026/ }, WAIT));
};
const refused = (code: string, field = 'decision') => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field, code }] } }, { status: 409 });
const DECISION = '*/v1/payroll/runs/:run/late-joiners/:employee/decision';

describe('months since joining that no run paid', () => {
  it('the run says it; the panel shows what the locked run would have paid and what is left to do by hand', async () => {
    const { panel } = await open(await setup());
    expect(screen.getByText(/^شهر واحد لم يُصرف لموظف منذ التحاقه/)).toBeInTheDocument();
    expect(panel.getByText('3,900.00', { exact: false })).toBeInTheDocument();
    expect(panel.getByText('لا كشف مؤكد فيه أيامه، فلم يُخصم شيء للحضور.')).toBeInTheDocument();
    expect(panel.getByText(/^العمل الإضافي والإضافات الأخرى لذلك الشهر ليست في المبلغ/)).toBeInTheDocument();
    expect(panel.getByText(/أبلغ عنه التأمينات بنفسك/)).toBeInTheDocument();
    expect(panel.getByRole('link', { name: 'مسير نوفمبر 2026 المقفل' })).toBeInTheDocument();
  });

  it('paid with this run: the amount that was shown is confirmed, and the calculation brings it in', async () => {
    const api = await setup();
    const { user, panel } = await open(api);
    const dialog = await ask(user, panel, /^اصرفه مع الرواتب/);
    await user.click(dialog.getByRole('button', { name: 'اصرفه مع الرواتب' }));
    expect(await panel.findByText(/^سُجّل القرار: يصرف نوفمبر 2026/, undefined, WAIT)).toBeInTheDocument();
    expect(await panel.findByText('لم يدخل قسيمة بعد. يدخل في أول مسير يُحسب ويكون الموظف فيه.', undefined, WAIT)).toBeInTheDocument();
    await payrollApi.calculate(api.client, api.run.id);
    const paid = api.db.payslips.get(api.run.id)!.find(({ employee_id }) => employee_id === api.him.id)!.lines.find(({ code }) => code === 'EARLIER_MONTH_PAY')!;
    expect(paid).toMatchObject({ amount: 390_000, earlier_month: { month: '2026-11' } });
    expect(lineSource(paid, [])).toBe('earlierMonth');
  });

  it('paid in another way needs a reason of ten characters; taken back, it waits again', async () => {
    const api = await setup();
    const { user, panel } = await open(api);
    let dialog = await ask(user, panel, /^صُرف بطريقة أخرى/);
    await user.type(dialog.getByRole('textbox'), 'نقدًا');
    await user.click(dialog.getByRole('button', { name: 'سجّل القرار' }));
    expect(await dialog.findByText('اكتب من 10 إلى 300 حرف.')).toBeInTheDocument();
    expect(api.db.lateJoiners![0]!.decision).toBeNull();
    await user.type(dialog.getByRole('textbox'), ' مع إيصال موقع');
    await user.click(dialog.getByRole('button', { name: 'سجّل القرار' }));
    expect(await panel.findByText('نقدًا مع إيصال موقع', undefined, WAIT)).toBeInTheDocument();
    dialog = await ask(user, panel, /^تراجع عن القرار/);
    await user.type(dialog.getByRole('textbox'), 'لم يكن مدفوعًا فعلًا');
    await user.click(dialog.getByRole('button', { name: 'تراجع عن القرار' }));
    expect(await panel.findByRole('button', { name: /^اصرفه مع الرواتب/ }, WAIT)).toBeInTheDocument();
  });

  it('what no run can pay says why, and is only recorded as paid in another way', async () => {
    const { panel } = await open(await setup({ problem: 'LEFT', check: null, items: [], total: 0, insurable_wage: null, attendance: null }));
    expect(panel.getByText(/مستحقه يخص مخالصته النهائية/)).toBeInTheDocument();
    expect(panel.queryByRole('button', { name: /^اصرفه مع الرواتب/ })).toBeNull();
    expect(panel.getByRole('button', { name: /^صُرف بطريقة أخرى/ })).toBeInTheDocument();
  });

  it('somebody who left: the overtime and additions of that month belong to the settlement, not to this run', async () => {
    const { panel } = await open(await setup({ problem: 'LEFT', check: null }));
    expect(panel.getByText(/تُدخل في مخالصته النهائية\.$/)).toBeInTheDocument();
    expect(panel.queryByText(/أدخلها في هذا المسير/)).toBeNull();
  });

  it('decided to be paid, and he left before a run took it: both sentences name the settlement', async () => {
    const { panel } = await open(await setup({ decision: decided('PAY'), left_on: '2026-11-30' }), 'عرض');
    expect(panel.getByText(/^لم يدخل قسيمة، وانتهت خدمته قبل شهر هذا المسير/)).toBeInTheDocument();
    expect(panel.getByText(/تُدخل في مخالصته النهائية\.$/)).toBeInTheDocument();
    expect(panel.queryByText(/أول مسير يُحسب|أدخلها في هذا المسير/)).toBeNull();
  });

  it('a decision whose facts changed waits again: only taking it back is offered', async () => {
    const { panel } = await open(await setup({ decision: decided('PAY', { changed: true }) }));
    expect(panel.getByText(/فلن يصرفه أي مسير/)).toBeInTheDocument();
    expect(panel.queryByText('لم يدخل قسيمة بعد. يدخل في أول مسير يُحسب ويكون الموظف فيه.')).toBeNull();
    expect(panel.getByRole('button', { name: /^تراجع عن القرار/ })).toBeInTheDocument();
  });

  it('what the final settlement pays cannot be changed here', async () => {
    const { panel } = await open(await setup({ decision: decided('IN_SETTLEMENT', { can_take_back: false }) }), 'عرض');
    expect(panel.getByText(/^القرار: تصرفه مخالصته النهائية/)).toBeInTheDocument();
    expect(panel.queryByRole('button', { name: /^تراجع عن القرار/ })).toBeNull();
  });

  it('the amount changed meanwhile: nothing is saved, and the new one is read', async () => {
    const api = await setup({}, (one) => [
      http.post(DECISION, () => {
        Object.assign(one(), { total: 200_000, check: 'another' });
        return refused('CHANGED', 'check');
      }),
    ]);
    const { user, panel } = await open(api);
    const dialog = await ask(user, panel, /^اصرفه مع الرواتب/);
    await user.click(dialog.getByRole('button', { name: 'اصرفه مع الرواتب' }));
    expect(await panel.findByText(/^تغيّر شيء منذ عُرض نوفمبر 2026/, undefined, WAIT)).toBeInTheDocument();
    expect(await panel.findByText('2,000.00', { exact: false }, WAIT)).toBeInTheDocument();
  });

  it('no answer, but it was saved: the list tells, and it is not sent twice', async () => {
    let sent = 0;
    const api = await setup({}, (one) => [
      http.post(DECISION, () => {
        sent += 1;
        Object.assign(one(), { decision: decided('PAY') });
        return HttpResponse.error();
      }),
    ]);
    const { user, panel } = await open(api);
    const dialog = await ask(user, panel, /^اصرفه مع الرواتب/);
    await user.click(dialog.getByRole('button', { name: 'اصرفه مع الرواتب' }));
    expect(await panel.findByText(/^سُجّل القرار: يصرف نوفمبر 2026/, undefined, WAIT)).toBeInTheDocument();
    expect(sent).toBe(1);
  });

  it('no answer and not saved: it says that it is not known, and can be tried again', async () => {
    const api = await setup({}, () => [http.post(DECISION, () => HttpResponse.error(), { once: true })]);
    const { user, panel } = await open(api);
    const dialog = await ask(user, panel, /^اصرفه مع الرواتب/);
    await user.click(dialog.getByRole('button', { name: 'اصرفه مع الرواتب' }));
    expect(await dialog.findByText(/^لم يصل رد الخادم، فلا نعرف/, undefined, WAIT)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'اصرفه مع الرواتب' }));
    expect(await panel.findByText(/^سُجّل القرار: يصرف نوفمبر 2026/, undefined, WAIT)).toBeInTheDocument();
  });

  it('who may not edit amounts sees it and decides nothing', async () => {
    const api = await setup();
    const { user } = api.show(grantedPermissions(READ));
    await user.click(await screen.findByRole('button', { name: 'راجع وقرّر' }, WAIT));
    const panel = within(await screen.findByRole('dialog', { name: TITLE }, WAIT));
    await panel.findByText('المستحق له', undefined, WAIT);
    expect(panel.queryByRole('button', { name: /^اصرفه مع الرواتب|^صُرف بطريقة أخرى/ })).toBeNull();
  });

  it('an unread list is said, and read again', async () => {
    const api = await setup({}, () => [http.get('*/v1/payroll/runs/:run/late-joiners', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 }), { once: true })]);
    const { user } = api.show();
    const line = (await screen.findByText('لم نستطع معرفة هل بقيت لأحد أشهر لم تُصرف منذ التحاقه.', undefined, WAIT)).closest<HTMLElement>('div')!;
    await user.click(within(line.parentElement!).getByRole('button', { name: 'حاول مرة أخرى' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'راجع وقرّر' })).toBeInTheDocument(), WAIT);
  });
});

describe('the rules of the answer', () => {
  it('a reason is counted in characters after trimming', () => {
    expect(reasonFits(`  ${'س'.repeat(9)}  `)).toBe(false);
    expect(reasonFits('س'.repeat(10))).toBe(true);
    expect(reasonFits('س'.repeat(301))).toBe(false);
  });
  it('refusals have words of their own; another failure stays what it is', () => {
    const failure = (code: string, detail?: string) => ({ kind: 'error', code, details: detail ? [{ field: 'x', code: detail }] : [] }) as unknown as ApiFailure;
    expect(lateRefusal(failure('CONFLICT', 'IN_SETTLEMENT'))).toBe('settlement');
    expect(lateRefusal(failure('CONFLICT', 'TRIAL_RUN'))).toBe('closed');
    expect(lateRefusal(failure('NOT_FOUND'))).toBe('notHis');
    expect(lateRefusal(failure('CONFLICT', 'PAYROLL_BUSY'))).toBeNull();
  });
  it('undecided or changed waits, decided does not', () => {
    expect(waits({ decision: null } as LateJoiner)).toBe(true);
    expect(waits({ decision: decided('PAY') } as LateJoiner)).toBe(false);
  });
  it('what is entered by hand: in the run while it is open and can pay the month, in the settlement of a leaver, else nowhere', () => {
    const one = (problem: LateJoiner['problem'], decision: LateJoiner['decision'] = null, left_on: string | null = null) => ({ problem, decision, left_on });
    const [open, locked] = [{ status: 'CALCULATED', month: '2026-12' }, { status: 'LOCKED', month: '2026-12' }] as const;
    expect(byHandIn(one(null), open)).toBe('run');
    expect(byHandIn(one(null, decided('PAY')), open)).toBe('run');
    expect(byHandIn(one(null, decided('PAY')), locked)).toBe('nowhere');
    expect(byHandIn(one(null), locked)).toBeNull();
    expect(byHandIn(one(null, decided('PAID_OTHERWISE')), open)).toBeNull();
    expect(byHandIn(one('OTHER_LEGAL_ENTITY'), open)).toBeNull();
    expect(byHandIn(one('LEFT'), open)).toBe('settlement');
    expect(byHandIn(one('LEFT', decided('PAID_OTHERWISE')), open)).toBeNull();
    expect(byHandIn(one(null, decided('IN_SETTLEMENT')), locked)).toBe('settlement');
    // He left before the month of this run, or inside it, or an earlier run has it: this one does not take him (q1126-3).
    expect(byHandIn(one(null, decided('PAY'), '2026-11-30'), open)).toBe('settlement');
    expect(byHandIn(one(null, decided('PAY'), '2026-12-10'), open)).toBe('run');
    expect(byHandIn(one(null, decided('PAY', { paid_in_run_id: 'r' }), '2026-11-30'), open)).toBe('nowhere');
  });
  it('a lost answer: a month that left the list is not taken for one whose decision was taken back', () => {
    const item = { employee: { id: 'a' }, month: '2026-11', decision: decided('PAY') } as LateJoiner;
    expect(wasDone([], item, 'TAKE_BACK', 'x')).toBe(false);
    expect(wasDone([{ ...item, decision: null }], item, 'TAKE_BACK', 'x')).toBe(true);
    expect(wasDone([item], item, 'PAY', '')).toBe(true);
    expect(wasDone([item], item, 'PAID_OTHERWISE', 'x')).toBe(false);
  });
});
