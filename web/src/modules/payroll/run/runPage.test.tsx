import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, approveRun, calculate, createPayrollDb, createPayrollHandlers, runColumnsOf, runSummaryOf, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { leaveOut } from '@/mocks/salaryHoldsMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { todayCivilDate } from '@datropix/date-utils';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import { openSummary, runAction, runActions } from './runPageTestKit';

// The run page as approved for T-0278 S2: head, stages, figures, both looks of the table, tabs and pages.
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1' } } }),
}));

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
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
  return { db, people, run, slips, totals: () => runColumnsOf(db, run.id, slips()).totals, show: (permissions = HR, locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }) };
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
    expect(path.getByRole('link', { name: 'مسير الرواتب' })).toHaveAttribute('href', PAYROLL_PATHS.runs);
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
    expect(await runActions(user)).toEqual(['أعد الحساب', 'تخطّي هذا الشهر', 'حذف المسير']);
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
    expect(await runActions(reader.user)).toEqual([]);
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
    expect(await runActions(sent.user)).toEqual([]);
  });

  it('approved: locking is the next step, for who may lock', async () => {
    const api = setup();
    approveRun(api.db, api.run.id);
    const hr = api.show();
    await table();
    expect(screen.queryByRole('button', { name: 'أقفل المسير' })).toBeNull();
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

describe('the figures', () => {
  it('are the server\'s, with the change from the last run in percent, and each opens into what it is made of', async () => {
    const api = setup();
    const { user } = api.show();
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
    const items = runColumnsOf(api.db, api.run.id, api.slips()).columns.filter((item) => item.group === 'FIXED_PAY' && item.amount !== 0);
    expect(parts().getAllByRole('listitem').map((one) => one.textContent)).toEqual(items.map((item) => `${formatSar(item.amount)}${item.name_ar}`));
  });

  it('hold the amounts of the left-out people too, and say so; without them nothing is said', async () => {
    const api = setup();
    const first = api.show();
    await tile('net');
    expect(await screen.findByRole('group', { name: 'مَن يظهر في الجدول' })).toBeInTheDocument();
    expect(screen.queryByText(/^هذه المبالغ للمسير كله/)).toBeNull();
    first.unmount();

    leaveOut(api.db, api.run.id, api.slips()[1]!.employee_id, 'NO_CONTRACT');
    api.show();
    expect(await screen.findByText('هذه المبالغ للمسير كله، ومعها مبالغ موظف مستبعد واحد لا يُصرف له.')).toBeInTheDocument();
    expect(await tile('net')).toHaveTextContent(formatSar(api.totals().net));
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
    expect(await tile('net')).toHaveTextContent(total);
    const people = shownPeople();
    expect(await screen.findByRole('switch', SWITCH)).toBeChecked();
    await openSummary(user);
    await user.keyboard('{Escape}');

    await user.click(screen.getByRole('switch', SWITCH));
    expect(await tile('net')).toHaveTextContent(total);
    // Four cards: nothing to press in them.
    expect((await tile('net')).tagName).not.toBe('BUTTON');
    expect(shownPeople()).toEqual(people);
    expect(await footer()).toHaveTextContent(total);
    await user.click(screen.getByRole('button', { name: 'ملخص المسير' }));
    expect(await screen.findByRole('dialog', { name: 'ملخص المسير' })).toBeInTheDocument();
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
    expect(shownPeople()).toHaveLength(count);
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
    expect(shownPeople()).toHaveLength(count);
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
    await tile('net');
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
    expect(await tile('net')).toHaveTextContent(formatSar(api.totals().net));
    expect(await screen.findByRole('button', { name: 'إرسال المسير للموافقة' })).toBeInTheDocument();
    expect(await runActions(user)).toContain('حذف المسير');
    expect((await table()).querySelector('[data-bands]')).toBeNull();
  });
});
