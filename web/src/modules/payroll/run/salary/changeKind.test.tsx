import { todayCivilDate } from '@datropix/date-utils';
import { configure, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { changeSalary, salariesOf, salaryOn } from '@/mocks/salaryChangeMock';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { renderScreen } from '@/test/fakeApi';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { PayrollApprovalDetails } from '../../PayrollApprovalDetails';
import { PayrollRunPage } from '../../PayrollRunPage';

// What a salary change is, closed months that are left unpaid on purpose, and who approves the run reading of it (T-0280 S7).
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const SAVE = 'احفظ التعديل';
const WHY = 'اتُّفق معه على الصرف من هذا الشهر';
const LIST = '*/v1/payroll/runs/:run/raises-without-past-pay';
const PANEL = 'زيادات سُجّلت دون صرفها عن أشهر سابقة';
const LINE = /^زيادة واحدة يصرفها هذا المسير أول مرة/;
const plain = (text: string | null | undefined) => (text ?? '').replace(/[\u2066-\u2069\u200e\u200f]/g, '').replace(/\s+/g, ' ');

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  const closed = db.runs.find((one) => one.month === shiftMonth(run.month, -1) && one.legal_entity_id === run.legal_entity_id)!;
  const him = people.employees.find((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE')!;
  calculate(db, run);
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  return { db, run, closed, him, client, store: salariesOf(people) };
}
type Api = ReturnType<typeof setup>;

const show = (api: Api) =>
  renderScreen(
    <ThemeScopeProvider value="payroll">
      <PayrollRunPage runId={api.run.id} />
    </ThemeScopeProvider>,
    { client: api.client, permissions: HR },
  );

async function open(api: Api, from = api.run.period_start) {
  const { user } = show(api);
  const row = () => document.querySelector<HTMLElement>(`tr[data-employee="${api.him.id}"]`);
  await waitFor(() => expect(row()).not.toBeNull());
  await user.click(within(row()!).getByRole('button', { name: 'إجراءات أخرى' }));
  await user.click(within(await screen.findByRole('menu')).getByRole('menuitem', { name: 'تعديل الراتب' }));
  const form = within(await screen.findByRole('dialog', { name: 'تعديل الراتب' }));
  const basic = await form.findByLabelText(/^الراتب الأساسي/);
  if (from !== api.run.period_start) fireEvent.change(form.getByLabelText(/^يبدأ من/), { target: { value: from } });
  await user.clear(basic);
  await user.type(form.getByLabelText(/^الراتب الأساسي/), '9000');
  await user.type(form.getByLabelText(/^سبب التعديل/), 'زيادة سنوية');
  const choose = async (name: RegExp) => user.click(await form.findByRole('radio', { name }));
  const save = async () => {
    await waitFor(() => expect(form.getByRole('button', { name: SAVE })).toBeEnabled());
    await user.click(form.getByRole('button', { name: SAVE }));
  };
  return { user, form, choose, save };
}
const RAISE = /^زيادة أو تغيير في الراتب/;
const CORRECTION = /^تصحيح مبلغ أُدخل خطأ/;
const SKIP = /^لا تُصرف فروقها/;

/** The raise of the tests, recorded before the page is opened. */
function leftUnpaid(api: Api) {
  const now = salaryOn(api.db, api.him.id, api.run.period_start);
  changeSalary(api.db, api.him.id, {
    effective_from: api.run.period_start, basic_salary: 900_000, housing_allowance: now.housing_allowance, other_allowances: now.other_allowances,
    allowances: now.allowances.map(({ id, amount }) => ({ id, amount })), reason: 'زيادة سنوية', expected_version: now.version, keep_later_changes: true,
    kind: 'RAISE', past_not_paid: { agreed_from: api.closed.period_start, reason: WHY },
  });
}

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('the kind of a salary change', () => {
  it('nobody has to say it: then it is not sent', async () => {
    const api = setup();
    const { form, save } = await open(api);
    expect(form.getByRole('radio', { name: 'دون تحديد' })).toBeChecked();
    await save();
    await waitFor(() => expect(api.store.sent).toHaveLength(1));
    expect(api.store.sent[0]).not.toHaveProperty('kind');
    expect(api.store.sent[0]).not.toHaveProperty('past_not_paid');
  });

  it('a correction in the open month is sent as one', async () => {
    const api = setup();
    const { choose, save } = await open(api);
    await choose(CORRECTION);
    await save();
    await waitFor(() => expect(api.store.sent).toHaveLength(1));
    expect(api.store.sent[0]).toMatchObject({ kind: 'CORRECTION', effective_from: api.run.period_start });
  });

  it('a correction does not start in a closed month: said at the date, no choice to leave it unpaid, and nothing is sent', async () => {
    const api = setup();
    const { form, choose, save } = await open(api, api.closed.period_start);
    await form.findByRole('radio', { name: SKIP });
    await choose(CORRECTION);
    expect(form.queryByRole('radio', { name: SKIP })).toBeNull();
    await save();
    expect(await form.findByText(/^التصحيح لا يبدأ في شهر مقفل\./)).toBeInTheDocument();
    expect(api.store.sent).toHaveLength(0);
  });

  it('a correction after the open month: the server says no, and the form says why', async () => {
    const api = setup();
    const { form, choose, save } = await open(api, `${shiftMonth(api.run.month, 1)}-01`);
    await choose(CORRECTION);
    await save();
    expect(await form.findByText(/^التصحيح يبدأ في شهر الرواتب المفتوح، لا بعده\./)).toBeInTheDocument();
  });
});

describe('closed months that are not paid, on purpose', () => {
  it('the raise starts on the first open day, with the day it was agreed from and the reason', async () => {
    const api = setup();
    const { user, form, choose, save } = await open(api, api.closed.period_start);
    await choose(SKIP);
    expect(form.getByRole('radio', { name: RAISE })).toBeChecked();
    expect(form.getByLabelText(/^يبدأ من/)).toHaveValue(api.closed.period_start);
    await save();
    expect(await form.findByText('اكتب السبب من 10 أحرف إلى 300 حرف.')).toBeInTheDocument();
    expect(api.store.sent).toHaveLength(0);
    await user.type(form.getByLabelText(/^لماذا لا تُصرف؟/), WHY);
    await save();
    await waitFor(() => expect(api.store.sent).toHaveLength(1));
    expect(api.store.sent[0]).toMatchObject({ kind: 'RAISE', effective_from: api.run.period_start, basic_salary: 900_000, past_not_paid: { agreed_from: api.closed.period_start, reason: WHY } });
    expect(api.store.sent[0]!.check).toBeUndefined();
    expect(api.db.fixes).toHaveLength(0);
    // Whoever approves the run is told at once.
    expect(await screen.findByText(LINE)).toBeInTheDocument();
  });

  it('back to paying them: what they owe is shown before it is saved, and the reason is not sent', async () => {
    const api = setup();
    const { user, form, choose } = await open(api, api.closed.period_start);
    await choose(SKIP);
    await user.type(form.getByLabelText(/^لماذا لا تُصرف؟/), WHY);
    await choose(/^تُصرف فروقها/);
    expect(form.queryByLabelText(/^لماذا لا تُصرف؟/)).toBeNull();
    await waitFor(() => expect(form.getByRole('button', { name: 'احسب فرق الأشهر المقفلة' })).toBeEnabled());
    await user.click(form.getByRole('button', { name: 'احسب فرق الأشهر المقفلة' }));
    await waitFor(() => expect(document.querySelector('[data-past]')).not.toBeNull());
    await user.click(form.getByRole('button', { name: 'احفظ التعديل والفروق' }));
    await waitFor(() => expect(api.store.sent).toHaveLength(1));
    expect(api.store.sent[0]).toMatchObject({ effective_from: api.closed.period_start, kind: 'RAISE' });
    expect(api.store.sent[0]).not.toHaveProperty('past_not_paid');
  });

  it('a correction chosen after it pays them no more on purpose: the date is the one in its field again', async () => {
    const api = setup();
    const { form, choose, save } = await open(api, api.closed.period_start);
    await choose(SKIP);
    await choose(CORRECTION);
    await save();
    expect(await form.findByText(/^التصحيح لا يبدأ في شهر مقفل\./)).toBeInTheDocument();
    expect(api.store.sent).toHaveLength(0);
  });

  it('a month was closed meanwhile: nothing is saved, and the first open day is read again', async () => {
    const api = setup();
    const { user, form, choose, save } = await open(api, api.closed.period_start);
    await choose(SKIP);
    await user.type(form.getByLabelText(/^لماذا لا تُصرف؟/), WHY);
    await waitFor(() => expect(form.getByRole('button', { name: SAVE })).toBeEnabled());
    api.run.status = 'LOCKED';
    await save();
    expect(await form.findByText(/^تغيّرت الأشهر المقفلة بعد أن فتحت هذه النافذة/)).toBeInTheDocument();
    expect(api.db.people.events.get(api.him.id)?.some((one) => one.past_not_paid)).not.toBe(true);
    await save();
    await waitFor(() => expect(api.store.sent).toHaveLength(2));
    expect(api.store.sent[1]).toMatchObject({ effective_from: `${shiftMonth(api.run.month, 1)}-01`, past_not_paid: { agreed_from: api.closed.period_start } });
  });
});

describe('who approves the run reads of it', () => {
  async function panel(api: Api) {
    const { user } = show(api);
    await screen.findByText(LINE);
    await user.click(screen.getByRole('button', { name: 'اعرضها' }));
    return within(await screen.findByRole('dialog', { name: PANEL }));
  }

  it('who, from when it was agreed and paid, what moved, why, and what became of each month', async () => {
    const api = setup();
    leftUnpaid(api);
    const list = await panel(api);
    expect(await list.findByText(WHY)).toBeInTheDocument();
    const basic = list.getByRole('row', { name: /^الراتب الأساسي/ });
    expect(plain(basic.textContent)).toContain('9,000.00');
    expect(list.getByText(/مسيره مُرسل للموافقة أو مقفل، ويصرف دون الزيادة\./)).toBeInTheDocument();
    expect(list.getByText(/^تظهر هنا الأشهر التي له فيها مسير في النظام فقط/)).toBeInTheDocument();
    expect(list.getByRole('link', { name: 'افتح سجله الوظيفي' })).toHaveAttribute('href', PEOPLE_PATHS.employeeHistory(api.him.id));
  });

  it('a month that a later change pays in part says both amounts and never that it is paid', async () => {
    const api = setup();
    leftUnpaid(api);
    api.db.unpaidMonths = [
      { month: api.closed.month, state: 'PARTLY_PAID', agreed_amount: 1_100_000, paid_amount: 1_050_000 },
      { month: shiftMonth(api.closed.month, -1), state: 'SKIPPED', agreed_amount: null, paid_amount: null },
    ];
    await panel(api);
    await waitFor(() => expect(document.querySelectorAll('[data-month]')).toHaveLength(2));
    const [part, skipped] = [...document.querySelectorAll('[data-month]')].map((one) => plain(one.textContent));
    expect(part).toContain('يغطي تعديل لاحق جزءًا منه، والباقي لا يُصرف.');
    expect(part).toContain('11,000.00');
    expect(part).toContain('10,500.00');
    expect(skipped).toContain('تُخطّي');
    expect(skipped).not.toContain('المتفق عليه');
  });

  it('two for one day: the first says that another one is paid', async () => {
    const api = setup();
    leftUnpaid(api);
    const events = api.db.people.events.get(api.him.id)!;
    events.unshift({ ...events[0]!, id: '0f400000-0000-4000-8000-0000000000f1', created_at: '2099-01-01T00:00:00Z' });
    const { user } = show(api);
    await screen.findByText(/^زيادتان يصرفهما هذا المسير/);
    await user.click(screen.getByRole('button', { name: 'اعرضها' }));
    await waitFor(() => expect(document.querySelectorAll('[data-unpaid-raise]')).toHaveLength(2));
    expect(screen.getAllByText('سُجّل بعدها تعديل آخر لليوم نفسه، وهو الذي يُصرف.')).toHaveLength(1);
    // The other cannot know of an ordinary change for that day, and says so (q1132-4).
    expect(screen.getAllByText(/^المبالغ كما سُجّلت في هذه الزيادة/)).toHaveLength(1);
    expect(document.querySelectorAll('[data-unpaid-raise]')[1]!.textContent).toContain('سُجّل بعدها تعديل آخر');
  });

  it('a list that cannot be read is said, and read again on request; none at all says nothing', async () => {
    let fails = true;
    const api = setup([http.get(LIST, () => (fails ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))]);
    const { user } = show(api);
    const unread = await screen.findByText(/^لم نستطع معرفة هل في هذا المسير زيادات/);
    fails = false;
    await user.click(within(unread.closest('[data-run-line]') ?? unread.parentElement!).getByRole('button'));
    await waitFor(() => expect(screen.queryByText(/^لم نستطع معرفة هل في هذا المسير زيادات/)).toBeNull());
    expect(screen.queryByText(LINE)).toBeNull();
  });

  describe('on the request, where it is approved (q1132-1)', () => {
    function request(api: Api, sentWith = 'req-1') {
      Object.assign(api.run, { status: 'REVIEWED', approval_request_id: sentWith });
      const { month, employee_count, gross_total, deduction_total, net_total } = api.run;
      const facts = { legal_entity_name_ar: 'شركة', month, employee_count, gross_total, deduction_total, net_total };
      const sent = { id: 'req-1', request_type_code: 'payroll_run', entity_ref: api.run.id, status: 'IN_PROGRESS', facts } as unknown as ApprovalRequest;
      return renderScreen(<PayrollApprovalDetails request={sent} />, { client: api.client, permissions: HR });
    }

    it('the same line stands there and opens who, why and the months', async () => {
      const api = setup();
      leftUnpaid(api);
      const { user } = request(api);
      await screen.findByText(LINE);
      await user.click(screen.getByRole('button', { name: 'اعرضها' }));
      const list = within(await screen.findByRole('dialog', { name: PANEL }));
      expect(await list.findByText(WHY)).toBeInTheDocument();
      expect(list.getByText(/مسيره مُرسل للموافقة أو مقفل/)).toBeInTheDocument();
    });

    it.each([500, 403])('a list that cannot be read (%i) is said before he decides', async (status) => {
      const api = setup([http.get(LIST, () => HttpResponse.json({ error: { code: status === 403 ? 'FORBIDDEN' : 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status }))]);
      request(api);
      expect(await screen.findByText(/^لم نستطع معرفة هل في هذا المسير زيادات/)).toBeInTheDocument();
    });

    it('without such a raise nothing is said', async () => {
      request(setup());
      await screen.findByRole('link');
      // The line of a failed read or of a raise would stand by now.
      await new Promise((done) => setTimeout(done, 300));
      expect(document.querySelector('[data-run-line]')).toBeNull();
    });

    it('a run that was sent again with a newer request is not spoken of', async () => {
      const api = setup();
      leftUnpaid(api);
      request(api, 'req-2');
      await screen.findByRole('link');
      await new Promise((done) => setTimeout(done, 300));
      expect(screen.queryByText(LINE)).toBeNull();
    });
  });
});
