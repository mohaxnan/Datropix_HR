import { act, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, approveRun, calculate, createPayrollDb, createPayrollHandlers, runColumnsOf, runSummaryOf, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createAttendanceMock } from '@/mocks/runAttendanceMock';
import { leaveOut } from '@/mocks/salaryHoldsMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { todayCivilDate } from '@datropix/date-utils';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import { inPayOrder, percentChange } from './runPageModel';
import { closePanel, filterBy, openFilters, openNotes, openSheetState, openSummary, pickPeople, rowNote, runAction, runActions, showNet } from './runPageTestKit';

// The run page as approved for T-0278 S2: head, stages, figures, both looks of the table, tabs and pages.
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
/** What stands in the ⋮ menu for every reader of a calculated run. */
const OF_PAGE = ['الإضافات والخصومات والعمل الإضافي', 'اختيار موظفين', 'تفاصيل الحضور في المسير', 'فحص المسير قبل مُدد', 'ملاحظات المسير', 'عرض الموظفين المضافين حديثًا', 'سجل النشاط'];
const SWITCH = { name: 'جدول الرواتب الجديد' };

function setWidth(wide: boolean) {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: wide, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
}

function setup({ count = 8, extra }: { count?: number; extra?: (db: PayrollDb) => RequestHandler[] } = {}) {
  const people = createPeopleDb({ count });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  calculate(db, run);
  const client = createMockApiClient([...(extra?.(db) ?? []), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const slips = () => db.payslips.get(run.id)!;
  return { db, people, run, slips, totals: () => runColumnsOf(db, run.id, slips()).totals, show: (permissions = HR, locale: 'ar' | 'en' = 'ar') => renderScreen(<ThemeScopeProvider value="payroll"><PayrollRunPage runId={run.id} /></ThemeScopeProvider>, { client, permissions, locale }) };
}

const figures = () => screen.findByRole('region', { name: 'إجماليات المسير' });
const tile = async (key: string) => {
  const region = await figures();
  return waitFor(() => {
    const found = region.querySelector<HTMLElement>(`[data-tile="${key}"]`);
    if (!found) throw new Error(`no figure ${key}`);
    return found;
  });
};
const table = () => screen.findByRole('table', { name: /رواتب الموظفين/ });
const shownPeople = () => [...document.querySelectorAll('tr[data-employee]')].map((row) => row.getAttribute('data-employee'));
const footer = async () => within(await table()).getAllByRole('row').at(-1)!;

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  window.localStorage.clear();
  setWidth(true);
});
afterEach(() => vi.restoreAllMocks());

describe('the head and the stages', () => {
  it('the way here, the month with its days, and where the run stands', async () => {
    const api = setup();
    api.show();
    expect(await screen.findByRole('heading', { level: 1, name: /^مسير / })).toBeInTheDocument();
    const path = within(screen.getByRole('navigation', { name: 'مسار الصفحة' }));
    expect(path.getByRole('link', { name: 'مسير الرواتب' })).toHaveAttribute('href', expect.stringMatching(/^\/payroll\/runs\?month=\d{4}-\d{2}$/));
    // Then the group of the run, with its own runs.
    expect(path.getAllByRole('link')[1]).toHaveAttribute('href', expect.stringMatching(/^\/payroll\/runs\/groups\//));
    expect(path.getAllByRole('link')).toHaveLength(2);
    expect(screen.getByText(/^من 0?1 .* إلى \d+ /)).toBeInTheDocument();
    const stages = within(screen.getByRole('list', { name: 'مراحل المسير' })).getAllByRole('listitem');
    expect(stages.map((stage) => stage.textContent)).toEqual(['احتساب', 'مراجعة', 'دفع']);
    expect(stages.map((stage) => stage.getAttribute('aria-current'))).toEqual(['step', null, null]);
  });

  it('one main button for the next step, the rest in the menu, and the focus back on the menu after its dialog', async () => {
    const api = setup();
    const { user } = api.show();
    expect(await screen.findByRole('button', { name: 'إرسال المسير للموافقة' })).toBeInTheDocument();
    expect(await runActions(user)).toEqual(['أعد الحساب', ...OF_PAGE, 'تخطّي هذا الشهر', 'حذف المسير']);
    await runAction(user, 'حذف المسير');
    await screen.findByRole('dialog');
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.getByRole('button', { name: 'إجراءات أخرى على المسير' })).toHaveFocus());
  });

  it('a reader sees the run and changes nothing; a sent run is closed for everybody', async () => {
    const api = setup();
    const reader = api.show(grantedPermissions(READ));
    await table();
    expect(screen.queryByRole('button', { name: 'إرسال المسير للموافقة' })).toBeNull();
    // To look at, not to change.
    expect(await runActions(reader.user)).toEqual(OF_PAGE);
    expect(document.querySelector('[data-add]')).toBeNull();
    reader.unmount();

    const hr = api.show();
    await table();
    expect(document.querySelectorAll('[data-add]').length).toBeGreaterThan(0);
    hr.unmount();

    sendRun(api.db, api.run);
    const sent = api.show();
    await table();
    expect(document.querySelector('[data-add]')).toBeNull();
    expect(screen.queryByRole('button', { name: 'إرسال المسير للموافقة' })).toBeNull();
    expect(screen.getByRole('link', { name: 'افتح طلب الموافقة' })).toHaveAttribute('href', `/requests/${api.run.approval_request_id}`);
    expect(await runActions(sent.user)).toEqual(OF_PAGE);
  });

  it('approved: locking is the next step, for who may lock', async () => {
    const api = setup();
    approveRun(api.db, api.run.id);
    const hr = api.show();
    await table();
    expect(screen.queryByRole('button', { name: 'أقفل المسير' })).toBeNull();
    // The stages do not tell this state: the strip says it, and nothing under the title does.
    expect(document.querySelector('[data-run-state]')).toHaveTextContent('معتمد، بانتظار الإقفال');
    hr.unmount();
    api.show(grantedPermissions([...READ, PERMISSION.payrollRunLock]));
    expect(await screen.findByRole('button', { name: 'أقفل المسير' })).toBeInTheDocument();
  });

  it('attendance that cannot be read is said by its chip, and stops nothing else', async () => {
    const api = setup({ extra: () => [http.get('*/v1/payroll/runs/:runId/attendance', () => HttpResponse.json({}, { status: 500 }))] });
    api.show();
    await waitFor(() => expect(screen.getByRole('button', { name: /^كشف الحضور:/ })).toHaveAccessibleName(/تعذّر العرض$/));
    expect(await table()).toBeInTheDocument();
  });
});

describe('what the page says, and where (T-0278 S2)', () => {
  it('a calculation is said once in a short message, not in the page', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    await runAction(user, 'أعد الحساب');
    const said = await screen.findByText('حُسب المسير. راجع الأرقام.');
    expect(said.closest('[data-run-toast]')).not.toBeNull();
    // A screen reader hears it.
    await waitFor(() => expect([...document.querySelectorAll('[role="status"]')].some((one) => one.textContent?.includes('حُسب المسير. راجع الأرقام.'))).toBe(true));
    await user.click(screen.getByRole('button', { name: 'إغلاق الرسالة' }));
    await waitFor(() => expect(document.querySelector('[data-run-toast]')).toBeNull());
  });

  it('while the figures of a new calculation are read, the table, its bands, tabs and figures stay in place (q955-3)', async () => {
    let hold = false;
    let release: () => void = () => {};
    const api = setup({
      extra: () => ['columns', 'payslips', 'exclusions'].map((what) =>
        http.get(`*/v1/payroll/runs/:runId/${what}`, async () => {
          if (hold) await new Promise<void>((resolve) => { const before = release; release = () => { before(); resolve(); }; });
          return undefined;
        }),
      ),
    });
    const { user } = api.show();
    const before = await table();
    const tabs = await screen.findByRole('group', { name: 'مَن يظهر في الجدول' });
    const bands = before.querySelector('[data-bands]')!.textContent;
    await showNet(user);
    const net = (await tile('net')).textContent;
    hold = true;
    await runAction(user, 'أعد الحساب');
    await screen.findByText('حُسب المسير. راجع الأرقام.');
    expect(await table()).toBe(before);
    expect(tabs).toBeInTheDocument();
    expect(before.querySelector('[data-bands]')).toHaveTextContent(bands!);
    expect((await tile('net')).textContent).toBe(net);
    // The old figures are on their way out: nobody is asked to read them again.
    expect(screen.queryByRole('button', { name: 'حدّث الأرقام' })).toBeNull();
    hold = false;
    release();
    await waitFor(async () => expect(await tile('net')).toHaveTextContent(formatSar(api.totals().net)));
    expect(await table()).toBe(before);
  });

  it('the left-out button stands in both views with its number, zero too, and opens the panel', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    const button = { name: 'الموظفون المستبعدون (0)' };
    expect(await screen.findByRole('button', button)).toBeVisible();
    await user.click(screen.getByRole('switch', SWITCH));
    await user.click(screen.getByRole('button', button));
    expect(within(await screen.findByRole('dialog')).getByText('لا يوجد مستبعدون من هذا المسير.')).toBeVisible();
  });

  it('the reason why a run cannot be deleted is reached with the arrow keys, and does nothing (q955-4)', async () => {
    const api = setup();
    Object.assign(api.run, { reviewed_at: '2026-12-01T00:00:00Z' });
    const { user } = api.show();
    await table();
    screen.getByRole('button', { name: 'إجراءات أخرى على المسير' }).focus();
    await user.keyboard('{Enter}');
    const item = within(await screen.findByRole('menu')).getAllByRole('menuitem').at(-1)!;
    expect(item).toHaveTextContent(/^حذف المسير، .*أُرسل/);
    expect(item).toHaveAttribute('aria-disabled', 'true');
    await user.keyboard('{ArrowUp}');
    for (let step = 0; step < 12 && document.activeElement !== item; step += 1) await user.keyboard('{ArrowDown}');
    expect(item).toHaveFocus();
    await user.keyboard('{Enter}');
    expect(screen.getByRole('menu')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('a reader without the right to the summary has no button for it (q955-5)', async () => {
    let asked = 0;
    const refused = () => [http.get('*/v1/payroll/runs/:runId/summary', () => { asked += 1; return HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: 'r', details: [] } }, { status: 403 }); })];
    const api = setup({ extra: refused });
    const view = api.show(grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunExport]));
    await table();
    expect(screen.queryByRole('button', { name: 'عرض تقرير الرواتب' })).toBeNull();
    await waitFor(() => expect(asked).toBeGreaterThan(0));
    await waitFor(() => expect(screen.queryByRole('button', { name: 'عرض تقرير الرواتب' })).toBeNull());
    view.unmount();

    // Asked to approve the run: only the answer tells that he may read it.
    setup().show(grantedPermissions([PERMISSION.employeeRead]));
    expect(await screen.findByRole('button', { name: 'عرض تقرير الرواتب' })).toBeVisible();
  });

  it('a waiting sheet: its own title, what to do in its true order, and one button', async () => {
    const api = setup();
    api.db.attendance = createAttendanceMock({ source: 'CONFIRMED_SHEET', sheet: () => null });
    const { user } = api.show(grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.timeAttendanceRead]));
    const said = await openSheetState(user);
    expect(await said.findByText('كشف الحضور ينتظر التأكيد')).toBeVisible();
    // Confirming calculates nothing by itself (attendance/src/sheet/confirm.rs): somebody calculates the run.
    expect(said.getByText('أكّده ثم أعد حساب المسير قبل إرساله، ليدخل الحضور في الرواتب.')).toBeVisible();
    expect(said.getAllByRole('link').map((link) => link.textContent)).toEqual(['عرض كشف الحضور']);
    expect(said.queryAllByRole('button')).toEqual([]);
  });

  it('before sending: how many people have warnings of their own; the month\'s own warning counts for nobody', async () => {
    const api = setup();
    api.slips().forEach((slip) => (slip.warnings = ['NO_ATTENDANCE_RECORDED']));
    api.slips()[1]!.warnings.push('NO_IBAN');
    api.run.warning_count = api.slips().length;
    const { user } = api.show();
    await table();
    await user.click(await screen.findByRole('button', { name: 'إرسال المسير للموافقة' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByText(/^في المسير موظف واحد لديه تنبيهات/)).toBeVisible();
    expect(dialog.getByText(/سجل حضور|الحضور/)).toBeVisible();
  });
});

describe('sending right after a new calculation (q955-6)', () => {
  /** The payslips of the next readings are held back or refused, as the test says. */
  function slowly() {
    const next: { hold: boolean; fail: boolean; release: () => void } = { hold: false, fail: false, release: () => {} };
    const api = setup({
      extra: () => [
        http.get('*/v1/payroll/runs/:runId/payslips', async () => {
          if (next.hold) await new Promise<void>((resolve) => { const before = next.release; next.release = () => { before(); resolve(); }; });
          return next.fail ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined;
        }),
        // A new calculation that finds a day which may be deducted twice.
        http.post('*/v1/payroll/runs/:runId/calculate', () => {
          calculate(api.db, api.run);
          api.run.calculated_at = '2099-01-01T00:00:00Z';
          api.slips()[1]!.warnings.push('DEDUCTED_DAYS_MAY_REPEAT');
          api.run.warning_count = 1;
          return HttpResponse.json(api.run);
        }),
      ],
    });
    return { api, next };
  }
  const CONFIRM = { name: 'نعم، أرسل للموافقة' };

  it('waits for the warnings of that calculation before it can be confirmed', async () => {
    const { api, next } = slowly();
    const { user } = api.show();
    await table();
    next.hold = true;
    await runAction(user, 'أعد الحساب');
    await screen.findByText('حُسب المسير. راجع الأرقام.');
    await user.click(await screen.findByRole('button', { name: 'إرسال المسير للموافقة' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/^نتحقق من التنبيهات/)).toBeVisible();
    expect(dialog.getByRole('button', CONFIRM)).toBeDisabled();
    next.hold = false;
    next.release();
    expect(await dialog.findByText(/قد يُخصم اليوم نفسه مرتين/)).toBeVisible();
    expect(dialog.getByRole('button', CONFIRM)).toBeEnabled();
  });

  it('that cannot be read: says so, offers to try again, and cannot be confirmed meanwhile', async () => {
    const { api, next } = slowly();
    const { user } = api.show();
    await table();
    next.fail = true;
    await runAction(user, 'أعد الحساب');
    await screen.findByText('حُسب المسير. راجع الأرقام.');
    await user.click(await screen.findByRole('button', { name: 'إرسال المسير للموافقة' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByRole('alert')).toHaveTextContent(/^تعذّر التحقق من التنبيهات/);
    expect(dialog.getByRole('button', CONFIRM)).toBeDisabled();
    next.fail = false;
    await user.click(within(dialog.getByRole('alert')).getByRole('button', { name: 'حاول مرة أخرى' }));
    expect(await dialog.findByText(/قد يُخصم اليوم نفسه مرتين/)).toBeVisible();
    expect(dialog.getByRole('button', CONFIRM)).toBeEnabled();
  });
});

describe('the rows (T-0278 S2)', () => {
  it('one sign beside the name says everything about the pay: at the focus, at a tap, and in the panel', async () => {
    const api = setup();
    api.slips().forEach((slip) => (slip.warnings = ['NO_ATTENDANCE_RECORDED']));
    const [first, second] = api.slips();
    second!.warnings.push('NO_IBAN');
    const { user } = api.show();
    await table();
    const row = (id: string) => document.querySelector<HTMLElement>(`tr[data-employee="${id}"]`)!;
    // The month has a warning, he has none.
    expect(within(row(first!.employee_id)).queryByRole('button', { name: /تنبيه/ })).toBeNull();
    const signs = within(row(second!.employee_id)).getAllByRole('button', { name: /تنبيه/ });
    expect(signs).toHaveLength(1);
    act(() => signs[0]!.focus());
    expect(await screen.findByRole('tooltip')).toHaveTextContent(/آيبان|بنك/);
    expect(signs[0]).toHaveAccessibleDescription(/آيبان|بنك/);
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('tooltip')).toBeNull());
    expect(await rowNote(user, row(second!.employee_id))).toHaveTextContent(/آيبان|بنك/);
  });

  it('no sign for attendance that was only not deducted; unpaid overtime, any other warning and an unknown one keep it (q957-1)', async () => {
    const api = setup();
    const [quiet, owed, unknown, left, both] = api.slips();
    api.slips().forEach((slip) => (slip.warnings = []));
    const unpriced = (slip: typeof quiet, not_priced: ('SHORT_HOURS' | 'OVERTIME')[]) => {
      slip!.warnings = ['ATTENDANCE_NOT_PRICED'];
      Object.assign(slip!.facts, { short_minutes: 45, attendance: { ...slip!.facts.attendance, overtime_waiting_minutes: 60, differences: [], waiting: [], not_priced } });
    };
    unpriced(quiet, ['SHORT_HOURS']);
    unpriced(owed, ['SHORT_HOURS', 'OVERTIME']);
    unpriced(both, ['SHORT_HOURS']);
    both!.warnings.push('NO_IBAN');
    unknown!.warnings = ['A_NEW_WARNING'];
    left!.warnings = ['ATTENDANCE_LEFT_OUT'];
    const { user } = api.show();
    await table();
    const signs = ({ employee_id }: { employee_id: string }) => within(document.querySelector<HTMLElement>(`tr[data-employee="${employee_id}"]`)!).queryAllByRole('button', { name: /تنبيه/ });
    expect(signs(quiet!)).toEqual([]);
    for (const one of [owed!, unknown!, left!, both!]) expect(signs(one)).toHaveLength(1);
    // It is still said before sending.
    await user.click(await screen.findByRole('button', { name: 'إرسال المسير للموافقة' }));
    expect(await within(await screen.findByRole('dialog')).findByText(/في الحضور ما لم يغيّر الرواتب/)).toBeVisible();
  });

  it('the run notes lead to the people whose attendance changed no pay, and his panel says why (q957-1)', async () => {
    const api = setup();
    api.slips().forEach((slip) => (slip.warnings = []));
    const quiet = api.slips()[2]!;
    quiet.warnings = ['ATTENDANCE_NOT_PRICED'];
    Object.assign(quiet.facts, { short_minutes: 45, attendance: null });
    window.history.replaceState(null, '', `${window.location.pathname}?payment=CASH`);
    const { user } = api.show();
    await table();
    // A filter and a search that would hide him.
    await user.type(screen.getByRole('searchbox'), 'zzz');
    await waitFor(() => expect(shownPeople()).toEqual([]));
    await user.click((await openNotes(user)).getByRole('button', { name: 'عرض الموظفين' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await waitFor(() => expect(shownPeople()).toEqual([quiet.employee_id]));
    // The filter that did it is the usual one, and can be turned off there.
    const filters = await openFilters(user);
    expect(filters.getByRole('checkbox', { name: 'مَن لديهم تنبيهات فقط' })).toBeChecked();
    await user.keyboard('{Escape}');
    const row = document.querySelector<HTMLElement>(`tr[data-employee="${quiet.employee_id}"]`)!;
    await user.click(within(row).getAllByRole('button')[0]!);
    expect(await within(await screen.findByRole('dialog')).findByText(/في الحضور ما لم يغيّر الراتب.*45/)).toBeVisible();
    await user.keyboard('{Escape}');
    await filterBy(user, 'مَن لديهم تنبيهات فقط');
    await waitFor(() => expect(shownPeople()).toHaveLength(api.slips().length));
  });

  it('an item somebody does not have is 0.00; amounts that were withheld are never shown as nothing', async () => {
    const api = setup();
    const [first, second] = api.slips();
    first!.lines = first!.lines.filter((line) => line.code !== 'HOUSING');
    second!.lines = [];
    api.show();
    const grid = await table();
    const housing = within(within(grid).getAllByRole('row')[1]!).getAllByRole('columnheader').findIndex((head) => head.textContent === 'بدل سكن');
    const cell = (id: string) => grid.querySelectorAll(`tr[data-employee="${id}"] > *`)[housing]!;
    expect(cell(first!.employee_id)).toHaveTextContent(/^0\.00 \(بدل سكن، /);
    expect(cell(second!.employee_id)).toHaveTextContent(/^—$/);
  });

  it('boxes only while people are chosen; leaving clears the choice', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    expect(screen.queryAllByRole('checkbox')).toEqual([]);
    await pickPeople(user);
    expect(screen.getByText('اختر من الجدول الموظفين الذين تريد العمل عليهم.')).toBeVisible();
    await user.click(screen.getAllByRole('checkbox')[1]!);
    expect(screen.getAllByRole('checkbox')[1]).toBeChecked();
    await user.click(screen.getByRole('button', { name: 'إنهاء الاختيار' }));
    expect(screen.queryAllByRole('checkbox')).toEqual([]);
    await pickPeople(user);
    for (const box of screen.getAllByRole('checkbox')) expect(box).not.toBeChecked();
  });

  // Ten on a page and a few more: each look for a box or a button reads every cell of the table (30 on a page took 40 s under load).
  it('with pages, the chosen people on another page are not on screen (q955-1)', async () => {
    const api = setup({ count: 18 });
    const { user } = api.show();
    await table();
    await user.click(screen.getByRole('switch', SWITCH));
    await user.click(screen.getByRole('button', { name: /^عدد الموظفين في الصفحة/ }));
    await user.click(await screen.findByRole('menuitemradio', { name: '10' }));
    expect(shownPeople()).toHaveLength(10);
    await pickPeople(user);
    const boxes = [...document.querySelectorAll<HTMLElement>('tr[data-employee] input[type="checkbox"]')];
    await user.click(boxes[0]!);
    await user.click(boxes[1]!);
    const bar = screen.getByRole('region', { name: 'الموظفون المحددون' });
    const pages = within(screen.getByRole('navigation', { name: 'صفحات الجدول' }));
    expect(bar).not.toHaveTextContent(/الجدول الظاهر/);
    await user.click(pages.getByRole('button', { name: 'الصفحة التالية' }));
    expect(bar).toHaveTextContent('منهم اثنان ليسا في الجدول الظاهر أمامك، ويشملهما ما تفعله هنا.');
    await user.click(pages.getByRole('button', { name: 'الصفحة السابقة' }));
    expect(bar).not.toHaveTextContent(/الجدول الظاهر/);
  });
});

describe('the figures', () => {
  it('are the server\'s, with the change from the last run in percent, and each opens into what it is made of', async () => {
    const api = setup();
    const { user } = api.show();
    await showNet(user);
    const totals = api.totals();
    expect(await tile('earnings')).toHaveTextContent(formatSar(totals.fixed_pay));
    expect(await tile('additions')).toHaveTextContent(formatSar(totals.additions));
    expect(await tile('deductions')).toHaveTextContent(formatSar(totals.deductions));
    expect(await tile('net')).toHaveTextContent(formatSar(totals.net));
    // The raise of one employee since the last locked run.
    const before = runSummaryOf(api.db, api.run, api.slips()).previous!.totals.net;
    expect(totals.net).toBeGreaterThan(before);
    await waitFor(async () => expect(await tile('net')).toHaveTextContent(`+${(((totals.net - before) / before) * 100).toFixed(1)}%`));

    // The net is open first; its parts are the other three figures.
    expect(await tile('net')).toHaveAttribute('aria-pressed', 'true');
    const parts = () => within(document.querySelector<HTMLElement>('[data-breakdown]')!);
    expect(parts().getAllByRole('listitem')[0]).toHaveTextContent(formatSar(totals.fixed_pay));
    await user.click(await tile('earnings'));
    expect(await tile('net')).toHaveAttribute('aria-pressed', 'false');
    const items = inPayOrder(runColumnsOf(api.db, api.run.id, api.slips()).columns).filter((item) => item.group === 'FIXED_PAY' && item.amount !== 0);
    expect(parts().getAllByRole('listitem').map((one) => one.textContent)).toEqual(items.map((item) => `${formatSar(item.amount)}${item.name_ar}`));
  });

  it('hold the amounts of the left-out people too, and say so; without them nothing is said', async () => {
    const api = setup();
    const first = api.show();
    await showNet(first.user);
    expect(await screen.findByRole('group', { name: 'مَن يظهر في الجدول' })).toBeInTheDocument();
    expect(screen.queryByText(/^هذه المبالغ للمسير كله/)).toBeNull();
    first.unmount();

    leaveOut(api.db, api.run.id, api.slips()[1]!.employee_id, 'NO_CONTRACT');
    const { user } = api.show();
    await showNet(user);
    expect(await screen.findByText('هذه المبالغ للمسير كله، ومعها مبالغ موظف مستبعد واحد لا يُصرف له.')).toBeInTheDocument();
    expect(await tile('net')).toHaveTextContent(formatSar(api.totals().net));
  });

  describe('the cost for the company (T-0278 S3)', () => {
    const listed = () => within(document.querySelector<HTMLElement>('[data-breakdown]')!).queryAllByRole('listitem').map((one) => one.textContent);
    const summaryOf = (api: ReturnType<typeof setup>) => runSummaryOf(api.db, api.run, api.slips());

    it('leads the new view: the server\'s sums of the people the run pays, each against the same sum of the last run', async () => {
      const api = setup();
      const { user } = api.show();
      const { in_run: paid, net_plus_employer: cost, previous } = summaryOf(api);
      expect(await tile('cost')).toHaveTextContent(formatSar(cost!));
      expect(await tile('cost')).toHaveTextContent(`+${(((cost! - previous!.net_plus_employer!) / previous!.net_plus_employer!) * 100).toFixed(1)}%`);
      expect(await tile('employer')).toHaveTextContent(formatSar(paid!.employer));
      expect((await figures()).querySelector('[data-tile="net"]')).toBeNull();
      expect(screen.getByText(new RegExp(`^هذه تكلفة ${api.slips().length} موظف`))).toBeInTheDocument();
      expect(listed()).toHaveLength([paid!.fixed_pay, paid!.additions, paid!.deductions, paid!.employer].filter((amount) => amount !== 0).length);
      await user.click(await tile('employer'));
      expect(listed()).toHaveLength(summaryOf(api).by_item.filter(({ group, amount }) => group === 'EMPLOYER' && amount !== 0).length);
      await showNet(user);
      expect(await tile('net')).toHaveAttribute('aria-pressed', 'true');
      expect((await figures()).querySelector('[data-tile="employer"]')).toBeNull();
    });

    describe('with loans in the run (T-0280)', () => {
      /** A loan paid out with this salary and an installment taken back from it, as the calculation writes them. */
      const lend = (api: ReturnType<typeof setup>, runId: string, at: number, paidOut: number, takenBack: number, code = 'LOAN_INSTALLMENT') => {
        const run = api.db.runs.find(({ id }) => id === runId)!;
        const slip = api.db.payslips.get(runId)![at]!;
        const line = { quantity: null, unit: null, rate_bp: null };
        slip.lines.push({ ...line, code: 'LOAN_PAYOUT', kind: 'EARNING', amount: paidOut }, { ...line, code, kind: 'DEDUCTION', amount: takenBack });
        slip.gross_amount += paidOut;
        slip.deduction_amount += takenBack;
        slip.net_amount += paidOut - takenBack;
        run.gross_total += paidOut;
        run.deduction_total += takenBack;
        run.net_total += paidOut - takenBack;
      };
      const halalasOf = (element: HTMLElement) => Math.round(Number(/[\d,]+\.\d{2}(?!%)/.exec(element.textContent!)![0].replaceAll(',', '')) * 100);
      const apart = () => document.querySelector<HTMLElement>('[data-loans-apart]');

      it('the shown parts add up to the shown cost, now and in the last run; the loans stand in a line of their own', async () => {
        const api = setup();
        const without = summaryOf(api);
        lend(api, api.run.id, 0, 300_000, 70_000);
        lend(api, api.run.id, 1, 0, 5_000, 'ADVANCE_RECOVERY');
        lend(api, without.previous!.run_id, 2, 900_000, 20_000);
        const { user } = api.show();
        const now = summaryOf(api);
        // Nothing of it is cost: the same as without the loans, in both months.
        expect([now.net_plus_employer, now.previous!.net_plus_employer]).toEqual([without.net_plus_employer, without.previous!.net_plus_employer]);
        expect(await tile('cost')).toHaveTextContent(formatSar(without.net_plus_employer!));
        const shown = async (key: string) => halalasOf(await tile(key));
        expect(await shown('additions')).toBe(without.in_run!.additions);
        expect(await shown('deductions')).toBe(without.in_run!.deductions);
        expect((await shown('earnings')) + (await shown('additions')) - (await shown('deductions')) + (await shown('employer'))).toBe(await shown('cost'));
        // Each percentage is against the same sum of the last run, without its loans.
        for (const [key, sum] of [['additions', 'additions'], ['deductions', 'deductions'], ['cost', 'cost']] as const) {
          const change = percentChange(without.in_run![sum]!, without.previous!.in_run![sum]);
          if (change) expect(await tile(key)).toHaveTextContent(change);
          else expect(await tile(key)).not.toHaveTextContent(/\d%/);
        }
        expect(apart()).toHaveTextContent(`سلف مصروفة ${formatSar(300_000)}`);
        expect(apart()).toHaveTextContent(`أقساط سلف مخصومة ${formatSar(75_000)}`);
        // The items of the cost are without them, those of the net are not.
        await user.click(await tile('deductions'));
        const ofCost = listed();
        expect(ofCost).toHaveLength(without.by_item.filter(({ group, amount }) => group === 'DEDUCTION' && amount !== 0).length);
        await showNet(user);
        expect(apart()).toBeNull();
        expect(await shown('additions')).toBe(now.totals.additions);
        expect(await shown('deductions')).toBe(now.totals.deductions);
        await user.click(await tile('deductions'));
        expect(listed()).toHaveLength(ofCost.length + 2);
      });

      it('the report names them under its cost too', async () => {
        const api = setup();
        lend(api, api.run.id, 0, 300_000, 70_000);
        const { user } = api.show();
        await tile('cost');
        const report = await openSummary(user);
        await report.findByText('التكلفة على المنشأة');
        expect(report.getByText('سلف مصروفة', { exact: false, selector: '[data-loans=paidOut]' })).toHaveTextContent(formatSar(300_000));
        expect(report.getByText('أقساط سلف مخصومة', { exact: false, selector: '[data-loans=takenBack]' })).toHaveTextContent(formatSar(70_000));
      });

      /** One more line of his payslip, and its sums. */
      const give = (api: ReturnType<typeof setup>, at: number, kind: 'EARNING' | 'DEDUCTION', code: string, amount: number) => {
        const slip = api.slips()[at]!;
        slip.lines.push({ quantity: null, unit: null, rate_bp: null, code, kind, amount });
        slip[kind === 'EARNING' ? 'gross_amount' : 'deduction_amount'] += amount;
        slip.net_amount += kind === 'EARNING' ? amount : -amount;
        api.run[kind === 'EARNING' ? 'gross_total' : 'deduction_total'] += amount;
        api.run.net_total += kind === 'EARNING' ? amount : -amount;
      };
      const addsUp = async () => {
        const shown = async (key: string) => halalasOf(await tile(key));
        expect((await shown('earnings')) + (await shown('additions')) - (await shown('deductions')) + (await shown('employer'))).toBe(await shown('cost'));
      };

      it('left out with a loan payout as his only addition: the additions of the cost are all of the paid people, so their items are shown (q1010-7)', async () => {
        const api = setup();
        const out = api.slips()[1]!;
        expect(runColumnsOf(api.db, api.run.id, [out]).totals.additions).toBe(0);
        give(api, 0, 'EARNING', 'BONUS', 40_000);
        give(api, 1, 'EARNING', 'LOAN_PAYOUT', 300_000);
        leaveOut(api.db, api.run.id, out.employee_id, 'NO_CONTRACT');
        const { user } = api.show();
        await user.click(await tile('additions'));
        await addsUp();
        const { by_item, in_run: paid } = summaryOf(api);
        const items = by_item.filter(({ group, code, amount }) => group === 'ADDITION' && code !== 'LOAN_PAYOUT' && amount !== 0);
        expect(items.reduce((sum, { amount }) => sum + amount, 0)).toBe(paid!.additions);
        expect(listed()).toHaveLength(items.length);
        // His loan is not paid out by this run.
        expect(apart()).toBeNull();
      });

      it('left out with an installment and an absence: the items hold his absence, so they are not shown (q1010-7)', async () => {
        const api = setup();
        // Nothing else is taken from him: the absence alone makes the difference.
        const out = api.slips()[1]!;
        for (const line of out.lines.filter(({ kind }) => kind === 'DEDUCTION')) give(api, 1, 'DEDUCTION', line.code, -line.amount);
        give(api, 1, 'DEDUCTION', 'LOAN_INSTALLMENT', 70_000);
        give(api, 1, 'DEDUCTION', 'ABSENCE', 25_000);
        leaveOut(api.db, api.run.id, out.employee_id, 'NO_CONTRACT');
        const { user } = api.show();
        await user.click(await tile('deductions'));
        await addsUp();
        expect(listed()).toEqual([]);
        expect(screen.getByText(/^بنود هذا الجزء معروفة للمسير كله/)).toBeInTheDocument();
        expect(apart()).toBeNull();
      });

      it('only the sum that is not zero is named, and no line without loans', async () => {
        const api = setup();
        lend(api, api.run.id, 0, 0, 70_000);
        const first = api.show();
        await tile('cost');
        expect(apart()!.querySelector('[data-loans="paidOut"]')).toBeNull();
        expect(apart()!.querySelector('[data-loans="takenBack"]')).not.toBeNull();
        first.unmount();
        setup().show();
        await tile('cost');
        expect(apart()).toBeNull();
      });
    });

    it('is without the left-out people, and says that the items are not known without them', async () => {
      const api = setup();
      const out = api.slips()[1]!;
      leaveOut(api.db, api.run.id, out.employee_id, 'NO_CONTRACT');
      const { user } = api.show();
      const { in_run: paid, totals } = summaryOf(api);
      expect(paid!.fixed_pay).toBeLessThan(totals.fixed_pay);
      expect(await tile('earnings')).toHaveTextContent(formatSar(paid!.fixed_pay));
      expect(screen.getByText(new RegExp(`^هذه تكلفة ${api.slips().length - 1} موظف`))).toBeInTheDocument();
      expect(screen.queryByText(/^هذه المبالغ للمسير كله/)).toBeNull();
      await user.click(await tile('earnings'));
      expect(listed()).toEqual([]);
      expect(screen.getByText(/^بنود هذا الجزء معروفة للمسير كله/)).toBeInTheDocument();
    });

    it.each([
      ['withheld', () => ({ breakdown_withheld: true, in_run: null, net_plus_employer: null, previous: null, change: null })],
      ['of a server without it', () => ({ in_run: undefined, net_plus_employer: undefined })],
    ])('%s: only the net, and no switch', async (_, over) => {
      const api = setup({
        extra: (db) => [http.get('*/v1/payroll/runs/:runId/summary', ({ params }) => {
          const run = db.runs.find(({ id }) => id === params.runId)!;
          return HttpResponse.json({ ...runSummaryOf(db, run, db.payslips.get(run.id)!), ...over() });
        })],
      });
      api.show();
      expect(await tile('net')).toHaveTextContent(formatSar(api.totals().net));
      expect(screen.queryByRole('group', { name: 'ما يعرضه الملخص' })).toBeNull();
    });

    it('of another calculation than the table: the page says so', async () => {
      const api = setup({
        extra: (db) => [http.get('*/v1/payroll/runs/:runId/summary', ({ params }) => {
          const run = db.runs.find(({ id }) => id === params.runId)!;
          return HttpResponse.json({ ...runSummaryOf(db, run, db.payslips.get(run.id)!), calculated_at: '2026-01-01T00:00:00Z' });
        })],
      });
      api.show();
      expect(await screen.findByText(/^تغيّر حساب المسير منذ فتحت الصفحة/)).toBeInTheDocument();
    });

    it('is not in the old view', async () => {
      const api = setup();
      const { user } = api.show();
      await tile('cost');
      await user.click(await screen.findByRole('switch', SWITCH));
      expect(await tile('net')).toBeInTheDocument();
      expect((await figures()).querySelector('[data-tile="cost"]')).toBeNull();
      expect(screen.queryByRole('group', { name: 'ما يعرضه الملخص' })).toBeNull();
    });
  });

  it('calculated again elsewhere: the page says that its figures are of two calculations, and reads them again', async () => {
    // The run is read just before the calculation of somebody else, its figures just after it.
    let early = true;
    const api = setup({
      extra: (db) => [
        http.get('*/v1/payroll/runs/:runId', ({ params }) => {
          if (!early) return undefined;
          early = false;
          const run = db.runs.find((one) => one.id === params.runId)!;
          return HttpResponse.json({ ...run, net_total: run.net_total - 100, calculated_at: '2026-01-01T00:00:00Z' });
        }),
      ],
    });
    const { user } = api.show();
    expect(await screen.findByText(/^تغيّر حساب المسير منذ فتحت الصفحة/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'حدّث الأرقام' }));
    await waitFor(() => expect(screen.queryByText(/^تغيّر حساب المسير منذ فتحت الصفحة/)).toBeNull());
  });
});

describe('the two looks of the page', () => {
  it('the switch keeps the figures and the people, and is remembered; the summary opens from both', async () => {
    const api = setup();
    const { user, unmount } = api.show();
    await table();
    const total = formatSar(api.totals().net);
    await showNet(user);
    expect(await tile('net')).toHaveTextContent(total);
    const people = shownPeople();
    expect(await screen.findByRole('switch', SWITCH)).toBeChecked();
    await openSummary(user);
    await closePanel(user);

    await user.click(screen.getByRole('switch', SWITCH));
    expect(await tile('net')).toHaveTextContent(total);
    // Four cards: nothing to press in them.
    expect((await tile('net')).tagName).not.toBe('BUTTON');
    expect(shownPeople()).toEqual(people);
    expect(await footer()).toHaveTextContent(total);
    await user.click(screen.getByRole('button', { name: 'ملخص المسير' }));
    expect(await screen.findByRole('dialog', { name: / — / })).toBeInTheDocument();
    await closePanel(user);
    unmount();

    api.show();
    expect(await screen.findByRole('switch', SWITCH)).not.toBeChecked();
  });

  it('pages in the old look only: thirty people, a size to choose, and the total of the whole run on every page', async () => {
    const api = setup({ count: 120 });
    const { user } = api.show();
    await table();
    const count = api.slips().length;
    expect(count).toBeGreaterThan(40);
    // All of them in one table; a long one makes only the rows near the ones in view, and says how many it has.
    expect(await table()).toHaveAttribute('aria-rowcount', String(count + 3));
    expect(shownPeople().length).toBeLessThan(count);
    expect(screen.queryByRole('navigation', { name: 'صفحات الجدول' })).toBeNull();

    await user.click(screen.getByRole('switch', SWITCH));
    expect(shownPeople()).toHaveLength(30);
    const total = formatSar(api.totals().net);
    expect(await footer()).toHaveTextContent(total);
    const pages = within(screen.getByRole('navigation', { name: 'صفحات الجدول' }));
    expect(pages.getByRole('button', { name: 'الصفحة السابقة' })).toHaveAttribute('aria-disabled', 'true');
    await user.click(pages.getByRole('button', { name: 'الصفحة التالية' }));
    expect(shownPeople()).toHaveLength(Math.min(30, count - 30));
    expect(shownPeople()[0]).toBe(api.slips()[30]!.employee_id);
    expect(pages.getByRole('button', { name: 'الصفحة 2' })).toHaveAttribute('aria-current', 'page');
    expect(await footer()).toHaveTextContent(total);

    // A search starts at its first page.
    await user.type(screen.getByRole('searchbox'), api.slips()[0]!.employee_code);
    expect(shownPeople()).toEqual([api.slips()[0]!.employee_id]);
    await user.clear(screen.getByRole('searchbox'));

    await user.click(screen.getByRole('button', { name: 'عدد الموظفين في الصفحة: 30' }));
    expect((await screen.findAllByRole('menuitemradio')).map((one) => one.textContent)).toEqual(['10', '20', '30', '40', '50', 'الكل']);
    await user.click(screen.getByRole('menuitemradio', { name: 'الكل' }));
    expect(await table()).toHaveAttribute('aria-rowcount', String(count + 3));
    expect(screen.queryByRole('navigation', { name: 'صفحات الجدول' })).toBeNull();
  });
});

describe('who the table shows', () => {
  it('everybody, those in the run, those left out: their numbers, the chip, and a total that stays the run\'s', async () => {
    const api = setup();
    const out = api.slips()[1]!.employee_id;
    leaveOut(api.db, api.run.id, out, 'NO_CONTRACT');
    const { user } = api.show();
    await table();
    const tabs = within(await screen.findByRole('group', { name: 'مَن يظهر في الجدول' }));
    const count = api.slips().length;
    expect(tabs.getAllByRole('button').map((one) => one.textContent)).toEqual([`كل الموظفين ${count}`, `في المسير ${count - 1}`, 'مستبعدون 1']);
    expect(document.querySelector(`tr[data-employee="${out}"]`)).toHaveTextContent('مستبعد');
    const total = formatSar(api.totals().net);
    await user.click(tabs.getByRole('button', { name: /^في المسير/ }));
    expect(shownPeople()).toHaveLength(count - 1);
    expect(shownPeople()).not.toContain(out);
    expect(await footer()).toHaveTextContent(total);
    expect(await footer()).toHaveTextContent('للمسير كله، ومنهم مستبعد واحد');
    await user.click(tabs.getByRole('button', { name: /^مستبعدون/ }));
    expect(shownPeople()).toEqual([out]);
    expect(await footer()).toHaveTextContent(total);
  });

  it('without the list of the left-out people there are no tabs, and nobody is said to be in or out', async () => {
    const api = setup({
      extra: () => [http.get('*/v1/payroll/runs/:runId/exclusions', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }))],
    });
    leaveOut(api.db, api.run.id, api.slips()[1]!.employee_id, 'NO_CONTRACT');
    api.show();
    await table();
    await tile('cost');
    expect(screen.queryByRole('group', { name: 'مَن يظهر في الجدول' })).toBeNull();
    expect(shownPeople()).toHaveLength(api.slips().length);
    expect(screen.queryByText('مستبعد')).toBeNull();
  });
});

describe('in English, and on a phone', () => {
  it('reads left to right with English names', async () => {
    const api = setup();
    api.show(HR, 'en');
    expect(await screen.findByRole('switch', { name: 'New salary table' })).toBeChecked();
    expect(within(screen.getByRole('list', { name: 'Run stages' })).getAllByRole('listitem').map((one) => one.textContent)).toEqual(['Calculate', 'Review', 'Pay']);
    expect(document.documentElement.dir).toBe('ltr');
  });

  it('a phone has the same figures and actions over the short list', async () => {
    setWidth(false);
    const api = setup();
    const { user } = api.show();
    await showNet(user);
    expect(await tile('net')).toHaveTextContent(formatSar(api.totals().net));
    expect(await screen.findByRole('button', { name: 'إرسال المسير للموافقة' })).toBeInTheDocument();
    expect(await runActions(user)).toContain('حذف المسير');
    expect((await table()).querySelector('[data-bands]')).toBeNull();
  });
});
