import { todayCivilDate } from '@datropix/date-utils';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createAttendanceMock } from '@/mocks/runAttendanceMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { allByHand, unitOf } from './correctionModel';
import { CorrectPayslipPage } from './CorrectPayslipPage';
import { EntryDialog } from './EntryDialog';
import { AttendanceFacts } from './AttendanceFacts';
import { lineSource } from './lineSource';
import { OutsideApart, OutsideRunSection } from './OutsideRun';
import { overtimeMinutes } from './overtimeHours';
import { paidBeside } from './runAttendance';
import { formatSar } from './payrollModel';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';
import { payrollApi } from './payrollApi';
import type { Payslip, PayslipCorrectionPreview, RunEntryInput } from './payrollTypes';
import { DifferenceItem } from './waiting/OpenDifferences';
import type { OpenDifference } from './waiting/waitingModel';

// Overtime paid by hand outside the run (T-0280 S3o): chosen where the hours are entered, shown with its hours beside the pay,
// in none of its figures.
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });
vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const IN = /^داخل مسير الرواتب/;
const OUT = /^صرف يدوي خارج المسير/;
type Ways = { payment_way: 'IN_RUN' | 'OUTSIDE_RUN' | 'BOTH'; default_payment_way?: 'IN_RUN' | 'OUTSIDE_RUN' };
const down = () => HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 });

function setup({ sheet, extra = [] }: { /** Accepted minutes of the first employee on a confirmed sheet. */ sheet?: number; extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  const person = people.employees.filter((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE')[0]!;
  if (sheet !== undefined) {
    db.attendance = createAttendanceMock({ source: 'CONFIRMED_SHEET', sheet: () => ({ version_no: 1, confirmed_at: '2026-12-31T08:00:00Z', confirmed_by: null }), overtime: new Map([[person.id, sheet]]) });
  }
  const sent: Record<string, unknown>[] = [];
  const spy = http.all('*/entries*', async ({ request }) => {
    if (request.method !== 'GET') sent.push((await request.clone().json()) as Record<string, unknown>);
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  return {
    db,
    run,
    person,
    client,
    sent,
    ways: (body: Ways) => client.PUT('/v1/payroll/attendance-items/{code}', { params: { path: { code: 'OVERTIME' } }, body: { expected_version: db.payItems.attendance.get('OVERTIME')?.get('')?.version ?? 0, base: null, ...body } }),
    add: async (minutes: number, body: Partial<RunEntryInput> = {}) => {
      const answer = await payrollApi.addEntry(client, run.id, { employee_id: person.id, kind: 'OVERTIME', overtime_minutes: minutes, ...body });
      expect(answer.error).toBeUndefined();
      sent.length = 0;
      return answer.data!;
    },
    calculate: () => payrollApi.calculate(client, run.id),
    slip: () => db.payslips.get(run.id)!.find((one) => one.employee_id === person.id)!,
    show: () => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR }),
  };
}
type Api = ReturnType<typeof setup>;
const row = (api: Api) => within(document.querySelector<HTMLElement>(`tr[data-employee="${api.person.id}"]`)!);
const plain = (text: string | null | undefined) => (text ?? '').replace(/[\u2066-\u2069]/g, '');

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('the way in the form of hours', () => {
  async function openHours(api: Api) {
    const { user } = api.show();
    await user.click((await screen.findAllByRole('button', { name: `أضف: ساعات (${api.person.full_name_ar})` }))[0]!);
    const form = within(await screen.findByRole('dialog'));
    await user.type(await form.findByLabelText(/^ساعات العمل الإضافي/), '2:00');
    return { user, form };
  }

  it('with the usual way only nothing is asked', async () => {
    const api = setup();
    const { form } = await openHours(api);
    expect(await form.findByText(/سيُضاف العمل الإضافي .* إلى راتب/)).toBeInTheDocument();
    expect(form.queryByRole('radio')).toBeNull();
  });

  it('with both the default is chosen first, and what is said and sent follows the choice', async () => {
    const api = setup();
    await api.ways({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    const { user, form } = await openHours(api);
    expect(await form.findByRole('radio', { name: OUT })).toBeChecked();
    expect(form.getByText(/سيُسجَّل العمل الإضافي .* للصرف يدويًا خارج المسير/)).toBeInTheDocument();
    await user.click(form.getByRole('radio', { name: IN }));
    expect(form.getByText(/سيُضاف العمل الإضافي .* إلى راتب/)).toBeInTheDocument();
    await user.click(form.getByRole('radio', { name: OUT }));
    await user.type(form.getByLabelText(/^السبب/), 'طلب الإدارة');
    await user.click(form.getByRole('button', { name: /^(إضافة|حفظ|احفظ)/ }));
    await waitFor(() => expect(api.sent).toHaveLength(1));
    expect(api.sent[0]).toMatchObject({ kind: 'OVERTIME', overtime_minutes: 120, payment_way: 'OUTSIDE_RUN' });
  });

  it('somebody with rights in one pay group only chooses too: the items of the company are not asked for (s3o-9)', async () => {
    const api = setup({ extra: [http.get('*/v1/payroll/attendance-items', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: 'r', details: [] } }, { status: 403 }))] });
    await api.ways({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    const { form } = await openHours(api);
    expect(await form.findByRole('radio', { name: OUT })).toBeChecked();
    expect(form.queryByText(/بطريقة الدفع الافتراضية/)).toBeNull();
  });

  it('while the ways cannot be read no way is sent, and nothing is promised of the salary', async () => {
    const api = setup({ extra: [http.get('*/v1/payroll/entry-names', down)] });
    const { user, form } = await openHours(api);
    expect(await form.findByText(/بطريقة الدفع الافتراضية للعمل الإضافي/)).toBeInTheDocument();
    await user.type(form.getByLabelText(/^السبب/), 'طلب الإدارة');
    await user.click(form.getByRole('button', { name: /^(إضافة|حفظ|احفظ)/ }));
    await waitFor(() => expect(api.sent).toHaveLength(1));
    expect(api.sent[0]).not.toHaveProperty('payment_way');
  });

  it('the drawer of the table says it as well (q1063-1)', async () => {
    const api = setup({ extra: [http.get('*/v1/payroll/entry-names', down)] });
    const entry = await api.add(120);
    const { user } = renderScreen(
      <EntryDialog drawer item={{ code: 'OVERTIME', label: 'العمل الإضافي', whose: null }} run={api.run} employeeId={api.person.id} existing={[]} editing={entry} fixedKind source="TABLE_CELL" name="x" title={() => 'تعديل'} submitLabel={() => 'احفظ'} onClose={() => {}} />,
      { client: api.client, permissions: HR },
    );
    const hours = await screen.findByLabelText(/^ساعات العمل الإضافي/);
    await user.clear(hours);
    await user.type(hours, '3:00');
    expect(await screen.findByText(/وتبقى طريقة دفعه كما هي: داخل مسير الرواتب/)).toBeInTheDocument();
  });

  it('while the ways are on their way nothing is said of the net (q1063-5)', async () => {
    let answer: (() => void) | undefined;
    const api = setup({ extra: [http.get('*/v1/payroll/entry-names', () => new Promise<undefined>((done) => (answer = () => done(undefined))))] });
    const { form } = await openHours(api);
    await waitFor(() => expect(answer).toBeDefined());
    expect(screen.getByRole('dialog').textContent).not.toMatch(/صافي|إلى راتب/);
    answer!();
    expect(await form.findByText(/سيُضاف العمل الإضافي .* إلى راتب/)).toBeInTheDocument();
  });
});

describe('hours paid by hand, beside the run', () => {
  async function calculated() {
    const api = setup({ sheet: 90 });
    await api.calculate();
    const usual = api.slip();
    await api.ways({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    await api.add(60, { payment_way: 'IN_RUN' });
    await api.add(30, { payment_way: 'OUTSIDE_RUN' });
    await api.calculate();
    return { ...api, usual };
  }

  it('the run has the hours paid with the salary alone; the others open his details with how they were worked out', async () => {
    const api = await calculated();
    const slip = api.slip();
    const line = slip.lines.find(({ code }) => code === 'OVERTIME')!;
    const hand = slip.facts.outside_run!.find(({ code }) => code === 'OVERTIME')!;
    expect([line.quantity, hand.minutes]).toEqual([60, 120]);
    const { user } = api.show();
    await screen.findByRole('columnheader', { name: 'يُصرف يدويًا خارج المسير' });
    await user.click(row(api).getByRole('button', { name: new RegExp(`^${formatSar(hand.amount)} .*يُصرف يدويًا خارج المسير`) }));
    const panel = within(await screen.findByRole('dialog', { name: api.person.full_name_ar }));
    const outside = within(panel.getByRole('region', { name: 'يُصرف يدويًا خارج المسير' }));
    expect(outside.getByText(/^2:00/)).toBeInTheDocument();
    expect(outside.getByText('كيف حُسب العمل الإضافي')).toBeInTheDocument();
    expect(plain(outside.getAllByRole('listitem').at(-1)!.textContent)).toContain(`الساعات 2:00`);
  });

  it('the amount of overtime says what is beside it', async () => {
    const api = await calculated();
    const line = api.slip().lines.find(({ code }) => code === 'OVERTIME')!;
    const { user } = api.show();
    await screen.findByRole('columnheader', { name: 'يُصرف يدويًا خارج المسير' });
    await user.click(row(api).getAllByRole('button', { name: new RegExp(`^${formatSar(line.amount)} .*العمل الإضافي|^${formatSar(line.amount)} .*عمل إضافي`) })[0]!);
    const drawer = within(await screen.findByRole('dialog'));
    expect(drawer.getByText(/^له أيضًا عمل إضافي/)).toHaveTextContent('2:00');
  });

  it('the payslip page counts all hours and says which are paid by hand', async () => {
    const api = await calculated();
    renderScreen(<PayslipPage runId={api.run.id} employeeId={api.person.id} />, { client: api.client, permissions: HR });
    expect(await screen.findByText(/منها تُصرف يدويًا خارج المسير/)).toHaveTextContent('2:00');
    expect(screen.getByRole('region', { name: 'يُصرف يدويًا خارج المسير' })).toBeInTheDocument();
  });

  it('"may be paid twice" names the part outside', async () => {
    const api = await calculated();
    const [found] = paidBeside([api.slip()]);
    expect(found!.overtime).toMatchObject({ sheet: 90, entered: 90 });
    expect(found!.overtime!.byHand).toBe(api.slip().facts.outside_run![0]!.amount);
  });
});

describe('rules of the hours', () => {
  const facts = (over: object) => ({ overtime_minutes: 0, ...over }) as unknown as Payslip['facts'];
  const line = { code: 'OVERTIME', kind: 'EARNING', name_ar: undefined } as const;

  it.each([
    ['nothing by hand', { overtime_minutes: 30, attendance: { overtime_minutes: 60 } }, { sheet: 60, entered: 30, byHand: 0 }, 'sheetAndEntered'],
    ['the sheet by hand', { overtime_minutes: 30, attendance: { overtime_minutes: 60, rates: { overtime_by_hand: true } }, outside_run: [{ code: 'OVERTIME', minutes: 60, amount: 1 }] }, { sheet: 0, entered: 30, byHand: 60 }, 'entered'],
    ['what was entered by hand', { overtime_minutes: 30, attendance: { overtime_minutes: 60 }, outside_run: [{ code: 'OVERTIME', minutes: 30, amount: 1 }] }, { sheet: 60, entered: 0, byHand: 30 }, 'sheet'],
  ])('%s', (_, given, minutes, source) => {
    expect(overtimeMinutes(facts(given))).toEqual(minutes);
    expect(lineSource(line, [], facts(given))).toBe(source);
  });

  it('a whole formula stands there with the sentence that it is of all hours, and no price of an hour', () => {
    const item = {
      code: 'OVERTIME', name_ar: 'العمل الإضافي', name_en: 'Overtime', amount: 4_000, minutes: 60,
      overtime: { whole_formula: true, hour_amount: 12_345 },
      formula: { sentence: { ar: 'عدد الساعات × 20', en: 'Hours × 20' }, values: [] },
    };
    renderScreen(<OutsideRunSection facts={facts({ overtime_minutes: 120, outside_run: [item] })} />, { client: createMockApiClient([]), permissions: HR });
    expect(screen.getByText('عدد الساعات × 20')).toBeInTheDocument();
    expect(screen.getByText(/^المعادلة وقيمها لساعات الشهر كلها/)).toBeInTheDocument();
    expect(document.body.textContent).not.toContain('123.45');
  });

  it('below zero is said in words and apart: it lowers no total', () => {
    const late = { code: 'ATTENDANCE_DIFFERENCE_2026_11', name_ar: 'فرق حضور', name_en: 'Difference', amount: -4_000 };
    const view = renderScreen(<OutsideRunSection facts={facts({ outside_run: [late] })} />, { client: createMockApiClient([]), permissions: HR });
    expect(screen.getByText(/^سُجّل له يدويًا أكثر من المستحق/)).toBeInTheDocument();
    view.unmount();
    const { unmount } = renderScreen(<OutsideRunSection facts={facts({ outside_run: [late, { code: 'BONUS', name_ar: 'مكافأة', name_en: 'Bonus', amount: 30_000 }] })} />, { client: createMockApiClient([]), permissions: HR });
    // 300.00 is due, not 260.00 (s3m4-1).
    expect(screen.getByText('المجموع').nextElementSibling).toHaveTextContent('300.00');
    expect(document.querySelector('[data-by-hand-excess]')).toHaveTextContent(/زيادة على المستحق: 40\.00/);
    unmount();
    renderScreen(<OutsideApart total={30_000} excess={4_000} items={[{ ...late, amount: 0, employee_count: 0, excess: 4_000, excess_employee_count: 1 }, { code: 'BONUS', name_ar: 'مكافأة', name_en: 'Bonus', amount: 30_000, employee_count: 1, excess: 0, excess_employee_count: 0 }]} leftOut={0} />, { client: createMockApiClient([]), permissions: HR });
    const apart = document.querySelector('[data-outside-apart]')!;
    expect(apart).toHaveTextContent(/مكافأة 300\.00.*زيادة على المستحق: 40\.00/);
    expect(apart).not.toHaveTextContent('فرق حضور');
  });
});

describe('a later change of hours paid by hand', () => {
  it('in the salary that takes it: not "no effect", but by hand', () => {
    const attendance = { source: 'LIVE', sheets: [], left_out: false, excused_days: 0, excused_minutes: 0, overtime_minutes: 0, overtime_waiting_minutes: 0, differences: [{ month: '2026-11', amount: 0, by_hand: 4_000, difference_ids: [] }], waiting: [], not_priced: [] };
    renderScreen(<AttendanceFacts payslip={{ facts: { overtime_minutes: 0, attendance } as unknown as Payslip['facts'] }} />, { client: createMockApiClient([]), permissions: HR });
    expect(screen.getByText(/عمل إضافي يُصرف يدويًا خارج المسير، فلا يدخل في مبلغ هذا الراتب/)).toBeInTheDocument();
    expect(screen.queryByText(/ولا أثر له على المبلغ/)).toBeNull();
  });

  it.each([
    [0, 4_000, 'ويُصرف يدويًا خارج المسير:'],
    [0, -4_000, 'وسُجّل له يدويًا أكثر من المستحق بمبلغ:'],
  ])('in the open differences: %s in the run, %s by hand', (amount, by_hand, words) => {
    const item = { difference_id: 'd', employee: { id: 'e', employee_code: 'E1', full_name_ar: 'موظف', full_name_en: 'Somebody' }, legal_entity_id: 'l', month: '2026-11', work_date: '2026-11-03', salary_month: '2026-12', run_month: null, run_id: null, state: 'NOT_IN_RUN', amount, by_hand, overtime_waiting_minutes: 0, days_waiting: 2, left_on: null } as unknown as OpenDifference;
    renderScreen(<DifferenceItem item={item} />, { client: createMockApiClient([]), permissions: HR });
    expect(screen.getByText('لا مبلغ له داخل المسير')).toBeInTheDocument();
    expect(document.querySelector('[data-by-hand]')).toHaveTextContent(`${words} 40.00`);
  });
});

describe('correcting a payslip with hours paid by hand', () => {
  async function locked(minutes: { inRun: number; byHand: number }) {
    const api = setup();
    const run = api.db.runs.find(({ status }) => status === 'LOCKED')!;
    const person = api.db.payslips.get(run.id)![0]!.employee_id;
    const entry = (overtime_minutes: number, payment_way: 'IN_RUN' | 'OUTSIDE_RUN', n: number) => ({ id: `94000000-0000-4000-8000-00000000000${n}`, run_id: run.id, employee_id: person, kind: 'OVERTIME' as const, code: 'OVERTIME', payment_way, amount: null, overtime_minutes, note: null, file_count: 0, version: 1, created_at: '2026-01-01T00:00:00Z' });
    if (minutes.inRun) api.db.entries.push(entry(minutes.inRun, 'IN_RUN', 1));
    if (minutes.byHand) api.db.entries.push(entry(minutes.byHand, 'OUTSIDE_RUN', 2));
    const kept = { ...run };
    calculate(api.db, run);
    Object.assign(run, kept);
    const view = renderScreen(<CorrectPayslipPage runId={run.id} employeeId={person} />, { client: api.client, permissions: HR });
    await screen.findByText(/^عمل إضافي يُصرف يدويًا خارج المسير/);
    return { ...api, ...view, locked: run, person };
  }

  it('all of it by hand: shown, and hours cannot be added', async () => {
    const { user } = await locked({ inRun: 0, byHand: 120 });
    expect(screen.getByText(/^عمل إضافي يُصرف يدويًا خارج المسير/)).toHaveTextContent('2:00');
    expect(screen.queryByText(/فاكتب ما دُفع مع الراتب فقط/)).toBeNull();
    await user.click(screen.getByRole('button', { name: 'أضف بندًا ليس في القسيمة' }));
    const options = within(await screen.findByRole('dialog')).getAllByRole('option').map((one) => one.getAttribute('value'));
    expect(options).toContain('BONUS');
    expect(options).not.toContain('OVERTIME');
  });

  it('a part of it by hand: only the hours paid with the salary are typed', async () => {
    await locked({ inRun: 60, byHand: 120 });
    expect(screen.getByText(/فاكتب ما دُفع مع الراتب فقط/)).toBeInTheDocument();
    expect(document.querySelector('button[aria-label^="اكتب الصحيح"][aria-label*="إضافي"]')).not.toBeNull();
  });

  it('other hours by the data of today: said, and that this correction does not settle it', async () => {
    const api = await locked({ inRun: 0, byHand: 120 });
    api.db.entries.find(({ kind, run_id }) => kind === 'OVERTIME' && run_id === api.locked.id)!.overtime_minutes = 180;
    api.unmount();
    renderScreen(<CorrectPayslipPage runId={api.locked.id} employeeId={api.person} />, { client: api.client, permissions: HR });
    expect(await screen.findByText(/لا يسوّي هذا التصحيح ذلك الفرق/)).toBeInTheDocument();
  });

  it('the rule: none of it was paid with the salary', () => {
    const preview = (lines: object[], hand: object | null) => ({ overtime_by_hand: hand, figures: { lines } }) as unknown as PayslipCorrectionPreview;
    expect(allByHand(preview([], { amount: 1 }))).toBe(true);
    expect(allByHand(preview([], null))).toBe(false);
    expect(allByHand(preview([{ code: 'OVERTIME', wrong_amount: 5, wrong_quantity: 60 }], { amount: 1 }))).toBe(false);
    // Only the data of today have it: it was not on the payslip.
    expect(allByHand(preview([{ code: 'OVERTIME', wrong_amount: 0, wrong_quantity: null }], { amount: 1 }))).toBe(true);
    expect(unitOf('OVERTIME', { start: 'DATA', fromSheet: false, overtimeByHand: true })).toBeNull();
  });
});
