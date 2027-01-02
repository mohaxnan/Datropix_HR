import { addDays } from '@datropix/date-utils';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { seedLoanTypes } from '@/mocks/loanTypeHandlers';
import { createLoansDb, seedLoanFor } from '@/mocks/loansHandlers';
import { linkRunLoans } from '@/mocks/runLoans';
import { paidByColleague, trackRun } from '@/mocks/paymentsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS, readPaymentsPath } from '../paths';
import { PayrollRoutePage } from '../PayrollRoutePage';
import { PayrollRunsPage } from '../PayrollRunsPage';
import { formatSar } from '../payrollModel';
import { UnpaidSalaryHint } from './UnpaidSalaryHint';
import { type PayValues, payBody, refusedPeople, wholeRefusal } from './paymentsModel';
import { runAction, runActions } from '../run/runPageTestKit';

// Who was paid from a locked run, who is still due (T-0150 slice 1).
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([
  PERMISSION.employeeRead,
  PERMISSION.payrollRunRead,
  PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts,
  PERMISSION.payrollRunExport,
  PERMISSION.payrollReportRead,
]);
const RECORD = '*/v1/payroll/runs/:runId/payments/record';

/** Last month is locked with the active employees of the first entity; the mock user is the first of them. */
function setup({ tracked = true, extra = [] }: { tracked?: boolean; extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.status === 'LOCKED')!;
  if (tracked) trackRun(db, run);
  const slips = db.payslips.get(run.id)!;
  const nameOf = (index: number) => people.employees.find((one) => one.id === slips[index]!.employee_id)!.full_name_ar;
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  return { db, run, slips, nameOf, client };
}
type Setup = ReturnType<typeof setup>;

function open(api: Setup, path = PAYROLL_PATHS.payments(api.run.id, 'due'), permissions = HR) {
  window.history.replaceState(null, '', path);
  return renderScreen(<PayrollRoutePage />, { client: api.client, permissions });
}
/** The page with its rows and the names of the people. */
async function openList(api: Setup, path?: string) {
  const view = open(api, path);
  await screen.findByRole('checkbox', { name: `اختر ${api.nameOf(1)}` }, { timeout: 10_000 });
  return view;
}
const dialog = () => within(screen.getByRole('dialog'));
const tab = (name: RegExp) => within(screen.getByRole('group', { name: 'حالة الصرف' })).getByRole('button', { name });
const pick = (api: Setup, index: number) => screen.getByRole('checkbox', { name: `اختر ${api.nameOf(index)}` });

function setWidth(wide: boolean) {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: wide, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
}

beforeEach(() => setWidth(true));
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('paying a locked run', () => {
  it('records two people at once; the others stay due, and the sums move with them', async () => {
    const api = setup();
    const { user } = await openList(api);
    const all = api.slips.filter((slip) => slip.net_amount > 0);
    expect(screen.getByText('سجّل هنا من دفعت لهم. النظام لا يحوّل أي مبلغ.')).toBeInTheDocument();
    expect(tab(/^لم يُصرف/)).toHaveTextContent(`(${all.length})`);
    // His own salary has no box, and says why.
    expect(screen.queryByRole('checkbox', { name: `اختر ${api.nameOf(0)}` })).toBeNull();
    expect(screen.getByText('راتبك أنت: يسجّله شخص آخر.')).toBeInTheDocument();

    await user.click(pick(api, 1));
    await user.click(pick(api, 2));
    const sum = formatSar(api.slips[1]!.net_amount + api.slips[2]!.net_amount);
    const bar = within(screen.getByRole('region', { name: 'الموظفون المحددون' }));
    await user.click(bar.getByRole('button', { name: 'سجّل الصرف' }));
    expect(dialog().getByText(/هذا تسجيل فقط، لا يحوّل النظام أي مبلغ/)).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: `سجّل صرف ${sum}` }));
    expect(dialog().getByText('اكتب رقم الحوالة أو الشيك.')).toBeInTheDocument();
    await user.type(dialog().getByLabelText(/^رقم الحوالة/), 'TRX-1');
    await user.click(dialog().getByRole('button', { name: `سجّل صرف ${sum}` }));
    expect(await screen.findByText(`سُجّل الصرف. العدد: 2. الباقون دون صرف: ${all.length - 2}.`)).toBeInTheDocument();
    expect(tab(/^لم يُصرف/)).toHaveTextContent(`(${all.length - 2})`);
    expect(screen.queryByRole('checkbox', { name: `اختر ${api.nameOf(1)}` })).toBeNull();
    await user.click(tab(/^صُرف/));
    expect(window.location.search).toBe('?tab=paid');
    expect(screen.getAllByText('TRX-1')).toHaveLength(2);
  });

  it('cash needs the reason why it was not the bank; a date before the lock is only a hint', async () => {
    const sent: unknown[] = [];
    const api = setup({
      extra: [
        http.post(RECORD, async ({ request }) => {
          sent.push(await request.clone().json());
          return undefined;
        }),
      ],
    });
    api.db.cashExempt = true;
    const { user } = await openList(api);
    await user.click(screen.getByRole('button', { name: `سجّل الصرف ${api.nameOf(1)}` }));
    const save = dialog().getByRole('button', { name: /^سجّل صرف/ });
    await user.type(dialog().getByLabelText(/^رقم الحوالة/), 'X');
    await user.click(dialog().getByRole('radio', { name: 'نقدًا' }));
    await user.clear(dialog().getByLabelText(/^رقم السند/));
    fireEvent.change(dialog().getByLabelText(/^تاريخ الصرف/), { target: { value: addDays(api.db.today, 1) } });
    await user.click(save);
    expect(dialog().getByText('سجّل الصرف بعد أن يتم، لا قبله.')).toBeInTheDocument();
    expect(dialog().getByText('اكتب لماذا لم يُصرف عن طريق البنك.')).toBeInTheDocument();
    fireEvent.change(dialog().getByLabelText(/^تاريخ الصرف/), { target: { value: api.run.period_start } });
    expect(dialog().getByText('هذا التاريخ قبل قفل المسير. تأكد منه.')).toBeInTheDocument();
    await user.type(dialog().getByLabelText(/^لماذا لم يُصرف/), 'حسابه البنكي مغلق الآن');
    await user.click(save);
    await screen.findByText(/^سُجّل الصرف\. العدد: 1/);
    expect(sent).toEqual([
      expect.objectContaining({ method: 'CASH', reference: null, method_reason: 'حسابه البنكي مغلق الآن', paid_on: api.run.period_start, payslips: [{ payslip_id: api.slips[1]!.id, expected_version: 0 }] }),
    ]);
  });

  // Half past midnight in Riyadh is still the day before in UTC.
  it.each([
    ['the first day of a month', '2027-02-01'],
    ['the second day', '2027-02-02'],
    ['the last day', '2027-02-28'],
    ['the first day of a year', '2027-01-01'],
  ])('cash can be recorded today on %s, and only an earlier date has the hint', async (_, today) => {
    vi.useFakeTimers({ toFake: ['Date'], now: new Date(`${today}T00:30:00+03:00`) });
    const sent: unknown[] = [];
    const api = setup({
      extra: [
        http.post(RECORD, async ({ request }) => {
          sent.push(await request.clone().json());
          return undefined;
        }),
      ],
    });
    api.db.cashExempt = true;
    const { user } = await openList(api);
    await user.click(screen.getByRole('button', { name: `سجّل الصرف ${api.nameOf(1)}` }));
    await user.click(dialog().getByRole('radio', { name: 'نقدًا' }));
    const date = dialog().getByLabelText(/^تاريخ الصرف/);
    expect(date).toHaveValue(today);
    expect(dialog().queryByText('هذا التاريخ قبل قفل المسير. تأكد منه.')).toBeNull();
    fireEvent.change(date, { target: { value: api.run.period_start } });
    expect(dialog().getByText('هذا التاريخ قبل قفل المسير. تأكد منه.')).toBeInTheDocument();
    fireEvent.change(date, { target: { value: today } });
    await user.type(dialog().getByLabelText(/^لماذا لم يُصرف/), 'حسابه البنكي مغلق الآن');
    await user.click(dialog().getByRole('button', { name: /^سجّل صرف/ }));
    await screen.findByText(/^سُجّل الصرف\. العدد: 1/);
    expect(sent).toEqual([expect.objectContaining({ method: 'CASH', paid_on: today })]);
  });

  it('without the recorded exemption only the bank is offered (T-0229)', async () => {
    const api = setup();
    const { user } = await openList(api);
    await user.click(screen.getByRole('button', { name: `سجّل الصرف ${api.nameOf(1)}` }));
    expect(dialog().getAllByRole('radio')).toHaveLength(1);
    expect(dialog().getByText(/يظهر خيار النقد بعد تسجيل رقم الإعفاء وتاريخه/)).toBeInTheDocument();
    expect(dialog().queryByText('شيك')).toBeNull();
  });

  it('the exemption was taken out of the settings meanwhile: nothing is saved, and the words say why', async () => {
    const api = setup();
    api.db.cashExempt = true;
    const { user } = await openList(api);
    await user.click(screen.getByRole('button', { name: `سجّل الصرف ${api.nameOf(1)}` }));
    await user.click(dialog().getByRole('radio', { name: 'نقدًا' }));
    await user.type(dialog().getByLabelText(/^لماذا لم يُصرف/), 'حسابه البنكي مغلق الآن');
    api.db.cashExempt = false;
    await user.click(dialog().getByRole('button', { name: /^سجّل صرف/ }));
    expect(await dialog().findByText(/رقم الإعفاء أو تاريخه غير مسجّل/)).toBeInTheDocument();
  });

  it('somebody else was first: says who and when, saves nothing, and records the others with one press', async () => {
    const api = setup();
    const { user } = await openList(api);
    await user.click(pick(api, 1));
    await user.click(pick(api, 2));
    paidByColleague(api.db, api.run, api.slips[1]!);
    await user.click(within(screen.getByRole('region', { name: 'الموظفون المحددون' })).getByRole('button', { name: 'سجّل الصرف' }));
    await user.type(dialog().getByLabelText(/^رقم الحوالة/), 'TRX-2');
    await user.click(dialog().getByRole('button', { name: /^سجّل صرف/ }));
    const alert = await dialog().findByRole('alert');
    expect(alert).toHaveTextContent('لم يُحفظ شيء.');
    expect(alert).toHaveTextContent(`صرف ${api.nameOf(1)} مسجّل بتاريخ`);
    expect(alert).toHaveTextContent('سجّله زميل الرواتب في');
    expect(api.db.places.get(api.slips[2]!.id)).toBeUndefined();
    // What was typed stays.
    expect(dialog().getByLabelText(/^رقم الحوالة/)).toHaveValue('TRX-2');
    await user.click(dialog().getByRole('button', { name: `سجّل الباقين (1): ${formatSar(api.slips[2]!.net_amount)}` }));
    await screen.findByText(/^سُجّل الصرف\. العدد: 1/);
    expect(api.db.places.get(api.slips[1]!.id)!.events).toHaveLength(1);
    expect(api.db.places.get(api.slips[2]!.id)!.open?.reference).toBe('TRX-2');
  });

  it('a lost answer: the second press sends the same key, and nothing is recorded twice', async () => {
    const keys: string[] = [];
    const api: Setup = setup({
      extra: [
        http.post(RECORD, async ({ request }) => {
          const body = (await request.clone().json()) as { idempotency_key: string };
          keys.push(body.idempotency_key);
          if (keys.length > 1) return undefined;
          await createMockApiClient(createPayrollHandlers(api.db)).POST('/v1/payroll/runs/{run_id}/payments/record', {
            params: { path: { run_id: api.run.id } },
            body: (await request.clone().json()) as never,
          });
          return HttpResponse.error();
        }),
      ],
    });
    const { user } = await openList(api);
    await user.click(screen.getByRole('button', { name: `سجّل الصرف ${api.nameOf(1)}` }));
    await user.type(dialog().getByLabelText(/^رقم الحوالة/), 'TRX-3');
    await user.click(dialog().getByRole('button', { name: /^سجّل صرف/ }));
    expect(await dialog().findByText(/لا نعرف هل حُفظ التسجيل/)).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: /^سجّل صرف/ }));
    await screen.findByText(/^سُجّل الصرف\. العدد: 1/);
    expect(new Set(keys).size).toBe(1);
    expect(api.db.places.get(api.slips[1]!.id)!.events).toHaveLength(1);
  });

  it('an undo needs a reason, makes the amount due again, and both steps stay in the history', async () => {
    const api = setup();
    paidByColleague(api.db, api.run, api.slips[1]!);
    const { user, unmount } = await openList(api, PAYROLL_PATHS.payments(api.run.id, 'paid'));
    await user.click(screen.getByRole('button', { name: `تراجع ${api.nameOf(1)}` }));
    expect(dialog().getByText(/هذا لا يعيد مالًا دُفع فعلًا/)).toBeInTheDocument();
    await user.type(dialog().getByLabelText(/^سبب التراجع/), 'خطأ');
    await user.click(dialog().getByRole('button', { name: 'تراجع عن التسجيل' }));
    expect(dialog().getByText('اكتب السبب في 10 أحرف على الأقل.')).toBeInTheDocument();
    await user.type(dialog().getByLabelText(/^سبب التراجع/), ' في اختيار الموظف');
    await user.click(dialog().getByRole('button', { name: 'تراجع عن التسجيل' }));
    await screen.findByText(/^أُلغي تسجيل الصرف/);
    unmount();

    open(api, PAYROLL_PATHS.payslip(api.run.id, api.slips[1]!.employee_id));
    const block = within(await screen.findByRole('region', { name: 'الصرف' }));
    expect(await block.findByText('لم يُصرف')).toBeInTheDocument();
    expect(block.getByText(/تراجع .* عن تسجيل الصرف/)).toBeInTheDocument();
    expect(block.getByText('سبب التراجع: خطأ في اختيار الموظف')).toBeInTheDocument();
    expect(block.getByText('سجّل زميل الرواتب الصرف مباشرة')).toBeInTheDocument();
    expect(block.getByRole('button', { name: 'سجّل الصرف' })).toBeInTheDocument();
  });

  it('the salary that pays a loan: recorded it is paid out, taken back it waits again, and not once it is repaid (T-0279 S5)', async () => {
    const api = setup();
    const loans = createLoansDb({ people: api.db.people });
    seedLoanTypes(loans, null);
    linkRunLoans(api.db, loans);
    const loan = seedLoanFor(loans, api.slips[1]!.employee_id, { kind: 'LOAN', principal: 360_000, installment_count: 12, first_month: api.run.month, note: null }, true);
    Object.assign(loan, { payout_way: 'IN_RUN', payout_run_id: api.run.id });
    const { user } = await openList(api);
    await user.click(screen.getByRole('button', { name: `سجّل الصرف ${api.nameOf(1)}` }));
    await user.type(dialog().getByLabelText(/^رقم الحوالة/), 'TRX-7');
    await user.click(dialog().getByRole('button', { name: /^سجّل صرف/ }));
    await screen.findByText(/^سُجّل الصرف\. العدد: 1/);
    expect(loan).toMatchObject({ stage: 'REPAYING', disbursement: { reference: 'TRX-7' } });
    expect(loan.installments.every((item) => item.due_month > api.run.month)).toBe(true);

    await user.click(tab(/^صُرف/));
    const undo = async () => {
      await user.click(await screen.findByRole('button', { name: `تراجع ${api.nameOf(1)}` }));
      expect(dialog().getByText(/وإن صُرفت مع الراتب سلفة عادت تنتظر الصرف/)).toBeInTheDocument();
      await user.type(dialog().getByLabelText(/^سبب التراجع/), 'خطأ في اختيار الموظف');
      await user.click(dialog().getByRole('button', { name: 'تراجع عن التسجيل' }));
    };
    loan.installments[0]!.status = 'DEDUCTED';
    await undo();
    expect(await screen.findByText(new RegExp(`^${api.nameOf(1)}: صُرفت مع هذا الراتب سلفة، وقد بدأ سدادها`))).toBeInTheDocument();
    expect(loan.disbursement).not.toBeNull();
    loan.installments[0]!.status = 'SCHEDULED';
    await user.keyboard('{Escape}');
    await undo();
    await screen.findByText(/^أُلغي تسجيل الصرف/);
    expect(loan).toMatchObject({ stage: 'AWAITING_PAYOUT', disbursement: null, payout_run_id: api.run.id });
  });

  it('a month that nobody followed calls nobody unpaid, and a run that is not locked records nothing', async () => {
    const old = setup({ tracked: false });
    const first = open(old);
    expect(await screen.findByText(/لا يعني هذا أن أحدًا لم يُدفع له/)).toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(screen.queryByText('لم يُصرف')).toBeNull();
    first.unmount();
    const draft = old.db.runs.find((one) => one.status === 'DRAFT')!;
    open(old, PAYROLL_PATHS.payments(draft.id));
    expect(await screen.findByText(/لا يُسجَّل الصرف قبل قفل المسير/)).toBeInTheDocument();
  });

  it('a reader sees everything and can change nothing; a phone gets cards', async () => {
    setWidth(false);
    const api = setup();
    api.client = createMockApiClient([
      http.get('*/v1/payroll/runs/:runId/payments', async () => {
        const full = await createMockApiClient(createPayrollHandlers(api.db)).GET('/v1/payroll/runs/{run_id}/payments', { params: { path: { run_id: api.run.id } } });
        return HttpResponse.json({ ...full.data!, items: full.data!.items.map((item) => ({ ...item, allowed_actions: [] })) });
      }),
      ...createPeopleHandlers(api.db.people),
      ...createPayrollHandlers(api.db),
    ]);
    open(api, undefined, grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]));
    const list = await screen.findByRole('list', { name: 'لم يُصرف' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(api.slips.length);
    expect(screen.queryByRole('table')).toBeNull();
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(within(list).queryByRole('button')).toBeNull();
  });
});

describe('what the server says about a person', () => {
  it('names everybody, also people whom the paged list of employees does not have', async () => {
    const api = setup({
      extra: [http.get('*/v1/people/employees', () => HttpResponse.json({ items: [], page: { has_more: false, next_cursor: null } }))],
    });
    const { user } = await openList(api);
    expect(screen.queryByText(/غير معروف/)).toBeNull();
    await user.type(screen.getByRole('searchbox'), api.nameOf(2));
    expect(screen.getByRole('link', { name: api.nameOf(2) })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: api.nameOf(1) })).toBeNull();
  });
});

describe('the bank file and the sheet', () => {
  it('for chosen people, and says who was left out because paid already', async () => {
    const bodies: string[] = [];
    Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
    const api = setup({
      extra: [
        http.post('*/v1/payroll/runs/:runId/wps-file', async ({ request }) => {
          bodies.push(await request.clone().text());
          return undefined;
        }),
      ],
    });
    const { user, unmount } = await openList(api);
    await user.click(pick(api, 1));
    // Paid in another window: the server leaves him out.
    paidByColleague(api.db, api.run, api.slips[1]!);
    await user.click(screen.getByRole('button', { name: 'ملف البنك للمحددين' }));
    expect(await screen.findByText(/فلم يُنزَّل ملف/)).toBeInTheDocument();
    expect(screen.getByText(/سُجّل صرف راتبه \(1\)/)).toHaveTextContent(api.slips[1]!.employee_code);
    expect(click).not.toHaveBeenCalled();
    expect(JSON.parse(bodies[0]!)).toEqual({ employee_ids: [api.slips[1]!.employee_id] });
    unmount();

    open(api, PAYROLL_PATHS.run(api.run.id));
    expect(await screen.findByRole('link', { name: 'الانتقال للدفع' })).toHaveAttribute('href', PAYROLL_PATHS.payments(api.run.id));
    expect(within(screen.getByRole('list', { name: 'مراحل المسير' })).getAllByRole('listitem').at(-1)).toHaveTextContent(/صُرف لبعضهم/);
    // From the run page: the bank file dialog, for everybody, with its choices (T-0244 S9a).
    await runAction(user, 'ملف البنك (حماية الأجور)');
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'جهّز ملف البنك' }));
    expect(await dialog.findByText(/سُجّل صرف راتبه \(1\)/)).toBeInTheDocument();
    expect(JSON.parse(bodies[1]!)).toEqual({ value_date: expect.any(String), wage_type: 'WAGES', language: 'AR' });
  });

  it('the sheet opens with the chosen people', async () => {
    const api = setup();
    const { user } = await openList(api);
    await user.click(pick(api, 2));
    await user.click(screen.getByRole('link', { name: 'كشف تسليم الرواتب' }));
    expect(window.location.pathname).toBe(PAYROLL_PATHS.handover(api.run.id));
    expect(await screen.findByRole('radio', { name: 'موظفون أختارهم' })).toBeChecked();
  });

  it('is not offered before the lock', async () => {
    const api = setup();
    const run = api.db.runs.find((one) => one.status === 'DRAFT')!;
    Object.assign(run, { status: 'APPROVED' });
    const { user } = open(api, PAYROLL_PATHS.run(run.id));
    await screen.findByRole('heading', { level: 1 });
    const offered = await runActions(user);
    expect(offered).toContain('كشف تسليم الرواتب');
    expect(offered).not.toContain('ملف البنك (حماية الأجور)');
    expect(screen.queryByRole('link', { name: 'الانتقال للدفع' })).toBeNull();
  });
});

describe('still due across the months', () => {
  it('stands in the list of runs with the sum and the way there', async () => {
    const api = setup();
    paidByColleague(api.db, api.run, api.slips[1]!);
    window.history.replaceState(null, '', PAYROLL_PATHS.monthRuns({ month: api.run.month, view: 'list' }));
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const due = api.run.payment!.due;
    const table = within(await screen.findByRole('table'));
    const links = table.getAllByRole('link', { name: new RegExp(`باقٍ ${due.people}`) });
    expect(links[0]).toHaveTextContent(formatSar(due.amount));
    expect(links[0]).toHaveAttribute('href', PAYROLL_PATHS.payments(api.run.id));
  });

  it('warns whoever enters the pay of an earlier month by hand', async () => {
    const api = setup();
    const view = renderScreen(<UnpaidSalaryHint employeeId={api.slips[1]!.employee_id} />, { client: api.client, permissions: HR });
    expect(await screen.findByText(/حتى لا يُدفع مرتين/)).toBeInTheDocument();
    expect(screen.getByRole('listitem')).toHaveTextContent(formatSar(api.slips[1]!.net_amount));
    view.unmount();
    paidByColleague(api.db, api.run, api.slips[1]!);
    renderScreen(<UnpaidSalaryHint employeeId={api.slips[1]!.employee_id} />, { client: api.client, permissions: HR });
    await waitFor(() => expect(screen.queryByText(/مرتين/)).toBeNull());
  });
});

describe('the rules of the form', () => {
  const values: PayValues = { paid_on: '2026-12-01', method: 'BANK_TRANSFER', reference: 'A', method_reason: 'typed before', note: '' };
  const at = { items: [], today: '2026-12-10', periodStart: '2026-11-01', key: 'k' };

  it('sends no hidden reason, and refuses what the server refuses', () => {
    expect(payBody(values, at).body).toMatchObject({ method_reason: null, reference: 'A', note: null });
    expect(payBody({ ...values, paid_on: '2026-10-31' }, at).errors).toEqual({ paid_on: 'payments.error.DATE_BEFORE_MONTH' });
    expect(payBody({ ...values, method: 'CHEQUE', reference: ' ', method_reason: 'short' }, at).errors).toEqual({
      reference: 'payments.error.REFERENCE_REQUIRED',
      method_reason: 'payments.error.reasonShort',
    });
  });

  it('reads refusals by their place in the list that was sent', () => {
    const items = [{ payslip_id: 'a' }, { payslip_id: 'b' }] as unknown as Parameters<typeof refusedPeople>[1];
    expect([...refusedPeople([{ field: 'payslips[1]', code: 'STALE' }, { field: 'payslips[7]', code: 'STALE' }], items)]).toEqual([['b', 'STALE']]);
    expect(wholeRefusal([{ field: 'payslips', code: 'ALREADY_PAID' }])).toBe('payments.refused.someone');
    expect(wholeRefusal([{ field: 'status', code: 'NOT_TRACKED' }])).toBe('payments.refused.NOT_TRACKED');
    expect(wholeRefusal([{ field: 'reference', code: 'TOO_LONG' }])).toBeNull();
    expect(readPaymentsPath('/payroll/runs/x/payments')).toBeNull();
  });
});
