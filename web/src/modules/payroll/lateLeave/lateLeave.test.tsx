import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createLateLeaveHandlers, exampleLateLeave } from '@/mocks/lateLeaveMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunsPage } from '../PayrollRunsPage';
import { PAYROLL_PATHS } from '../paths';
import { LateLeavePage } from './LateLeavePage';
import { MonthLateLeave } from './LateLeaveParts';
import { type LateLeave, rangesOf } from './lateLeaveModel';

// Salaries that took another unpaid leave than is right now (T-0294): HR corrects the payslip or leaves it with a reason.
vi.setConfig({ testTimeout: 30_000 });

const P = PERMISSION;
const READER = grantedPermissions([P.payrollRunRead, P.employeeRead]);
const HR = grantedPermissions([P.payrollRunRead, P.employeeRead, P.payrollRunManage, P.payrollRunEditAmounts]);
const LEFT = '*/v1/payroll/late-unpaid-leave/:run/:employee/left';
const WHY = 'اتفقنا مع الموظف على تركها';
const refusal = (status: number, code: string, details: Array<{ field: string; code: string }> = []) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r', details } }, { status });

beforeEach(() => window.history.replaceState(null, '', PAYROLL_PATHS.lateUnpaidLeave()));

function setup({ rows, extra = [] }: { rows?: (all: LateLeave[]) => LateLeave[]; extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 16 });
  const db = createPayrollDb({ people });
  db.runs[0]!.status = 'LOCKED';
  const all = exampleLateLeave(db);
  db.lateLeave = rows ? rows(all) : all;
  const client = createMockApiClient([...extra, ...createLateLeaveHandlers(db), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  return { client, db, all };
}
const rowOf = async ({ employee }: LateLeave) => within((await screen.findByText(employee.employee_code)).closest('li')!);
const open = (api: ReturnType<typeof setup>, permissions = HR) => renderScreen(<LateLeavePage />, { client: api.client, permissions });

describe('the list', () => {
  it('says the days, what the salary took and what is right, and for whom the amount is', async () => {
    const api = setup();
    const [taken, back, unknown] = api.all as [LateLeave, LateLeave, LateLeave];
    open(api, READER);
    const first = await rowOf(taken);
    expect(first.getByText(/^على الموظف/)).toHaveTextContent('500.00');
    expect(first.getByText(/^على الموظف/)).not.toHaveTextContent('-');
    // Two days in a row, then a half day of its own.
    expect(within(first.getByRole('list', { name: 'الأيام' })).getAllByRole('listitem')).toHaveLength(2);
    expect(first.getByText('خصم الراتب عن كل يوم منها للإجازة بدون راتب: لا شيء. والصحيح: يوم كامل.')).toBeInTheDocument();
    expect(first.getByText('خصم الراتب عنه للإجازة بدون راتب: لا شيء. والصحيح: نصف يوم.')).toBeInTheDocument();
    expect(first.getByText('بعد تصحيح القسيمة يدخل الفرق في مسير قادم.')).toBeInTheDocument();
    const second = await rowOf(back);
    expect(second.getByText(/^للموظف/)).toHaveTextContent('200.00');
    expect(second.getByText(/مخالصته النهائية/)).toBeInTheDocument();
    expect((await rowOf(unknown)).getByText('المبلغ غير معروف: راجع القسيمة يدويًا.')).toBeInTheDocument();
    // A reader opens the payslip and answers nothing.
    expect(first.getByRole('link', { name: /^افتح القسيمة/ })).toHaveAttribute('href', PAYROLL_PATHS.payslip(taken.run_id, taken.employee.id));
    expect(screen.queryByRole('link', { name: /^صحّح القسيمة/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /^اتركها/ })).toBeNull();
  });

  it('a salary whose correction changes no amount: nothing is said to be owed, to be taken or to come (q1161-1)', async () => {
    const api = setup();
    const { user } = open(api);
    const row = await rowOf(api.all[3]!);
    expect(row.getByText('لا فرق في المبلغ: لا شيء للموظف ولا عليه')).toBeInTheDocument();
    expect(row.getByText(/^التصحيح لا يغيّر الصافي/)).toBeInTheDocument();
    expect(row.queryByText(/^على الموظف|0\.00|مسير قادم/)).toBeNull();
    expect(screen.getByText('بلا فرق في المبلغ').parentElement).toHaveTextContent(/1$/);
    await user.click(row.getByRole('button', { name: /^اتركها كما صُرفت/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText('لا يتغيّر أي مبلغ بتركه ولا بتصحيحه.')).toBeInTheDocument();
    expect(dialog.queryByText(/0\.00/)).toBeNull();
  });

  it('changed paid or sick leave: both ways it can be wrong, with or without an amount (T-0153)', async () => {
    const api = setup();
    open(api);
    const owed = await rowOf(api.all[4]!);
    expect(owed.getByText(/^للموظف/)).toHaveTextContent('400.00');
    expect(within(owed.getByRole('list', { name: 'الأيام' })).getAllByRole('listitem')).toHaveLength(1);
    expect(owed.getByText('إجازة مدفوعة أو مرضية، لكل يوم منها. عند القفل: لا شيء. والآن: يوم كامل. إن كان الراتب خصم ذلك غيابًا، فقد يبقى للموظف أجر. وإن كانت إجازة مرضية بأجر أقل، فقد يكون صُرف له أكثر مما يستحق.')).toBeInTheDocument();
    const byHand = await rowOf(api.all[5]!);
    expect(byHand.getByText('المبلغ غير معروف: راجع القسيمة يدويًا.')).toBeInTheDocument();
    expect(byHand.getByText(/والآن: لا شيء\. إن لم يعمل الموظف فيه، فقد يكون صُرف له أكثر مما يستحق\. وإن عمل .*فقد يبقى له أجر\.$/)).toBeInTheDocument();
    expect(byHand.getByText(/تغيّر نوع الإجازة/)).toBeInTheDocument();
    expect(byHand.queryByText(/0\.00/)).toBeNull();
    expect(screen.getByText('تُراجع يدويًا').parentElement).toHaveTextContent(/2$/);
  });

  it('an added day without an amount can be owed or paid too much: no side is taken (q1187-1)', async () => {
    const api = setup({ rows: (all) => [{ ...all[4]!, amount: null }] });
    open(api);
    const row = await rowOf(api.all[4]!);
    expect(row.getByText('المبلغ غير معروف: راجع القسيمة يدويًا.')).toBeInTheDocument();
    expect(row.getByText(/والآن: يوم كامل\. .*فقد يبقى للموظف أجر\. .*إجازة مرضية بأجر أقل، فقد يكون صُرف له أكثر مما يستحق\.$/)).toBeInTheDocument();
    expect(row.queryByText(/^للموظف|^على الموظف/)).toBeNull();
  });

  it('with rows to check by hand alone there is no sum of 0 (T-0153)', async () => {
    const api = setup({ rows: (all) => [all[5]!] });
    open(api);
    await rowOf(api.all[5]!);
    expect(screen.getByText('تُراجع يدويًا').parentElement).toHaveTextContent(/1$/);
    expect(screen.queryByText(/0\.00/)).toBeNull();
  });

  it('asks the server for the person, the legal entity and the month of the address', async () => {
    const asked: string[] = [];
    const api = setup({ extra: [http.get('*/v1/payroll/late-unpaid-leave', ({ request }) => void asked.push(new URL(request.url).search))] });
    const [one] = api.all as [LateLeave];
    window.history.replaceState(null, '', `${PAYROLL_PATHS.lateUnpaidLeave({ entity: one.legal_entity_id, employee: one.employee.id })}&month=${one.month}`);
    open(api);
    await rowOf(one);
    const query = new URLSearchParams(asked[0]);
    expect([query.get('legal_entity_id'), query.get('employee_id'), query.get('month'), query.get('state')]).toEqual([one.legal_entity_id, one.employee.id, one.month, null]);
    expect(screen.getByText(new RegExp(`^تظهر رواتب .*${one.employee.full_name_ar}`))).toBeInTheDocument();
  });

  it('says when nothing waits and when it cannot be read; without the right there is no page', async () => {
    const none = open(setup({ rows: () => [] }));
    expect(await screen.findByText('لا رواتب تنتظر قرارًا')).toBeInTheDocument();
    none.unmount();
    const down = open(setup({ extra: [http.get('*/v1/payroll/late-unpaid-leave', () => refusal(503, 'SERVICE_UNAVAILABLE'))] }));
    expect(await screen.findByRole('button', { name: 'إعادة المحاولة' })).toBeInTheDocument();
    down.unmount();
    open(setup(), grantedPermissions([P.employeeRead]));
    expect(screen.queryByText('إجازات تغيّرت بعد قفل المسير')).toBeNull();
  });
});

describe('the answers', () => {
  async function leave(api: ReturnType<typeof setup>, reason = WHY) {
    const { user } = open(api);
    const row = await rowOf(api.all[0]!);
    await user.click(row.getByRole('button', { name: /^اتركها كما صُرفت/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByRole('textbox', { name: /السبب/ }), reason);
    await user.click(dialog.getByRole('button', { name: 'اتركها كما صُرفت' }));
    return { user, dialog };
  }

  it('leads to the correction of the payslip', async () => {
    const api = setup();
    open(api);
    const [one] = api.all as [LateLeave];
    expect((await rowOf(one)).getByRole('link', { name: /^صحّح القسيمة/ })).toHaveAttribute('href', PAYROLL_PATHS.correct(one.run_id, one.employee.id));
  });

  it('leaves a salary with a reason, shows it among those, and takes it back', async () => {
    const api = setup();
    const [one] = api.all as [LateLeave];
    const { user } = await leave(api);
    const said = await screen.findByText(/^تُرك راتب/);
    await waitFor(() => expect(said.closest('[role="status"]')).toHaveFocus());
    await waitFor(() => expect(screen.queryByText(one.employee.employee_code)).toBeNull());
    await user.click(screen.getByRole('button', { name: 'تُركت كما صُرفت' }));
    const row = await rowOf(one);
    expect(new URLSearchParams(window.location.search).get('state')).toBe('LEFT');
    expect(row.getByText(WHY)).toBeInTheDocument();
    expect(row.queryByRole('link', { name: /^صحّح القسيمة/ })).toBeNull();
    await user.click(row.getByRole('button', { name: /^تراجع/ }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'أعده إلى القائمة' }));
    expect(await screen.findByText(/^عاد راتب/)).toBeInTheDocument();
    expect(api.db.lateLeave![0]).toMatchObject({ state: 'OPEN', left: null });
  });

  it('asks for a reason of ten characters', async () => {
    const api = setup();
    const { dialog } = await leave(api, 'قصير');
    expect(dialog.getByRole('textbox', { name: /السبب/ })).toHaveAttribute('aria-invalid', 'true');
    expect(api.db.lateLeave![0]!.state).toBe('OPEN');
  });

  it('his own salary is answered by a colleague', async () => {
    const api = setup({ rows: (all) => all.map((row, index) => ({ ...row, own_record: index === 0 })) });
    open(api);
    const row = await rowOf(api.all[0]!);
    expect(row.getByText('هذا راتبك أنت، فيقرّر فيه زميل آخر.')).toBeInTheDocument();
    expect(row.queryByRole('button')).toBeNull();
    expect(row.queryByRole('link', { name: /^صحّح القسيمة/ })).toBeNull();
  });

  it.each([
    ['changed', 409, 'CONFLICT', [{ field: 'check', code: 'CHANGED' }], /^تغيّرت الأيام أو المبلغ/],
    ['left by somebody else', 409, 'CONFLICT', [{ field: 'state', code: 'LEFT' }], /^ترك شخص آخر هذا الراتب قبلك/],
    ['gone', 404, 'NOT_FOUND', [], /^لم يعد هذا الراتب هنا كما كان/],
  ] as const)('a row that %s meanwhile is said and read again', async (_what, status, code, details, text) => {
    const api = setup({ extra: [http.put(LEFT, () => refusal(status, code, [...details]))] });
    await leave(api);
    expect(await screen.findByText(text)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    await rowOf(api.all[0]!);
  });

  it('a lost answer that was stored counts as done; one that was not stays open to try again', async () => {
    let stored = true;
    const api = setup({
      extra: [
        http.put(LEFT, async ({ request }) => {
          if (stored) Object.assign(api.db.lateLeave![0]!, { state: 'LEFT', left: { reason: ((await request.json()) as { reason: string }).reason, by: null, at: '2026-12-01T09:00:00Z' } });
          return HttpResponse.error();
        }),
      ],
    });
    const first = await leave(api);
    expect(await screen.findByText(/^تُرك راتب/)).toBeInTheDocument();
    Object.assign(api.db.lateLeave![0]!, { state: 'OPEN', left: null });
    stored = false;
    await first.user.click(screen.getByRole('button', { name: 'تُركت كما صُرفت' }));
    await first.user.click(screen.getByRole('button', { name: 'تنتظر قرارًا' }));
    await first.user.click((await rowOf(api.all[0]!)).getByRole('button', { name: /^اتركها كما صُرفت/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await first.user.type(dialog.getByRole('textbox', { name: /السبب/ }), WHY);
    await first.user.click(dialog.getByRole('button', { name: 'اتركها كما صُرفت' }));
    expect(await dialog.findByRole('alert')).toBeInTheDocument();
  });
});

describe('where it is pointed at', () => {
  it('a line on the payroll page only while something waits; a failed count is not hidden', async () => {
    const some = renderScreen(<PayrollRunsPage />, { client: setup().client, permissions: READER });
    expect(await screen.findByRole('link', { name: /^6 رواتب مقفلة تغيّرت إجازاتها بعد القفل/ })).toHaveAttribute('href', PAYROLL_PATHS.lateUnpaidLeave());
    some.unmount();
    const none = renderScreen(<PayrollRunsPage />, { client: setup({ rows: () => [] }).client, permissions: READER });
    await screen.findByRole('region', { name: /^الجدول الزمني/ });
    expect(screen.queryByText(/تغيّرت إجازات/)).toBeNull();
    none.unmount();
    renderScreen(<PayrollRunsPage />, { client: setup({ extra: [http.get('*/v1/payroll/late-unpaid-leave', () => refusal(500, 'INTERNAL'))] }).client, permissions: READER });
    expect(await screen.findByRole('link', { name: /تعذّر عدّها$/ })).toBeInTheDocument();
  });

  it('the check of a month says both sides and leads to those of the legal entity', () => {
    const { client, all } = setup();
    const entity = all[0]!.legal_entity_id;
    renderScreen(<MonthLateLeave entity={entity} sum={{ count: 4, to_pay: 20_000, to_take: -50_000, without_amount: 1, without_effect: 1 }} />, { client, permissions: READER });
    expect(screen.getByText(/لا توقف هذا المسير/)).toBeInTheDocument();
    expect(screen.getByText('200.00')).toBeInTheDocument();
    expect(screen.getByText('500.00')).toBeInTheDocument();
    expect(screen.getByRole('link')).toHaveAttribute('href', PAYROLL_PATHS.lateUnpaidLeave({ entity }));
  });
});

it('days make one range only while they follow each other and are alike', () => {
  const day = (date: string, taken_x100: number, right_x100: number) => ({ date, taken_x100, right_x100 });
  expect(rangesOf([day('2026-02-28', 0, 100), day('2026-03-01', 0, 100), day('2026-03-02', 0, 50), day('2026-03-04', 0, 50)])).toEqual([
    { from: '2026-02-28', to: '2026-03-01', taken: 0, due: 100 },
    { from: '2026-03-02', to: '2026-03-02', taken: 0, due: 50 },
    { from: '2026-03-04', to: '2026-03-04', taken: 0, due: 50 },
  ]);
});
