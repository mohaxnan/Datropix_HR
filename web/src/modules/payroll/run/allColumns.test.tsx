import { todayCivilDate } from '@datropix/date-utils';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, calculate, createPayrollDb, createPayrollHandlers, runColumnsOf } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { type GroupedItems, groupedColumns } from '../groupedTable';
import { PayrollRunPage } from '../PayrollRunPage';
import { ENTRY_TYPES, type RunItem, formatSar } from '../payrollModel';
import type { RunColumn } from '../payrollTypes';
import { DEFAULT_VIEW, loadView, viewKey } from '../tableView';
import { allItems } from './allItems';
import { customise, exportTable, headText, saveView, toggleColumns } from './runPageTestKit';
import { WindowedRows } from './WindowedRows';

// Every pay item of the company is a column of the run, 0.00 where nobody has it (T-0278 S8).
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.payrollRunExport]);
const READER = grantedPermissions(READ);
const TABLE = { name: /^(رواتب الموظفين في هذا المسير|Employee pay in this run)/ };
const OLD_LOOK = { name: 'جدول الرواتب الجديد' };

beforeEach(() => {
  window.localStorage.clear();
  Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

const ownName = (code: string, kind: 'ADDITION' | 'DEDUCTION', name_ar: string, stopped = false) => ({ code, kind, name_ar, name_en: null, listed: false, ...(stopped ? { stopped_at: '2026-01-01T00:00:00Z' } : {}) });

function setup(extra?: (db: PayrollDb) => RequestHandler[]) {
  const people = createPeopleDb({ count: 5 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  db.entryNames.push(ownName('NAME_A', 'ADDITION', 'حوافز المبيعات'), ownName('NAME_B', 'DEDUCTION', 'حوافز المبيعات'), ownName('NAME_C', 'DEDUCTION', 'اسم موقوف', true));
  calculate(db, run);
  window.history.replaceState(null, '', `/payroll/runs/${run.id}`);
  const client = createMockApiClient([...(extra?.(db) ?? []), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const slips = () => db.payslips.get(run.id)!;
  return { db, run, slips, show: (permissions = HR, locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }) };
}

const table = () => screen.findByRole('table', TABLE);
/** The heads under each band, as a person reads them. */
function groups() {
  const [bands, heads] = within(screen.getByRole('table', TABLE)).getAllByRole('row');
  const names = within(heads!).getAllByRole('columnheader').map(headText);
  let at = 0;
  return Object.fromEntries(
    within(bands!).getAllByRole('columnheader').map((band) => {
      const span = Number(band.getAttribute('colspan') ?? 1);
      at += span;
      return [band.textContent!, names.slice(at - span, at)];
    }),
  );
}
const ready = () => waitFor(() => expect(within(screen.getByRole('table', TABLE)).getAllByRole('columnheader', { name: 'حوافز المبيعات' }).length).toBeGreaterThan(0));
const columnOf = (head: string) => within(within(screen.getByRole('table', TABLE)).getAllByRole('row')[1]!).getAllByRole('columnheader').findIndex((one) => headText(one) === head);

describe('every item is a column', () => {
  it('new look: each group in its order, items nobody has too, and the summary at the end', async () => {
    setup().show();
    await table();
    await ready();
    const all = groups();
    expect(Object.keys(all)).toEqual(['بيانات الموظف', 'الراتب', 'البدلات', 'الإضافات', 'الخصومات', 'السلف', 'التأمينات', 'معلومات الدفع', 'أخرى', 'ملخص الرواتب']);
    expect(all['الإضافات']).toEqual(expect.arrayContaining(['عمولة', 'مكافأة', 'حوافز المبيعات', 'وقت إضافي', 'إجمالي الإضافات']));
    expect(all['الخصومات']).toEqual(expect.arrayContaining(['غياب', 'تأخير', 'خروج مبكر', 'خصم نقص الساعات', 'خصومات الإجازات المرضية', 'حوافز المبيعات (2)', 'مخالفة مرورية', 'فاتورة هاتف']));
    expect(all['السلف']!.length).toBeGreaterThan(0);
    // The words of the screen: no «حسم» among our own.
    expect(Object.values(all).flat().filter((head) => /حسم/.test(head))).toEqual([]);
    expect(all['بيانات الموظف']).toEqual(['اسم الموظف']);
    expect(all['ملخص الرواتب']).toEqual(['الراتب الصافي']);
    // A stopped name that nobody has in this run is not a column.
    expect(Object.values(all).flat()).not.toContain('اسم موقوف');
  });

  it('old look: three money groups, each with its total last, and the net alone under its own words', async () => {
    // Every item, also those nobody has: he showed them (they are hidden there by default, emptyColumns.test.tsx).
    window.localStorage.setItem(viewKey('member-1'), JSON.stringify({ ...DEFAULT_VIEW, since: 13, hideEmptyOld: false }));
    const { user } = setup().show();
    await table();
    await user.click(screen.getByRole('switch', OLD_LOOK));
    await ready();
    const all = groups();
    expect(all['الراتب والبدلات']!.at(-1)).toBe('إجمالي الراتب');
    expect(all['الإضافات']!.at(-1)).toBe('إجمالي الإضافات');
    expect(all['الخصومات']!.at(-1)).toBe('إجمالي الخصومات');
    expect(all['الخصومات']).toEqual(expect.arrayContaining(['غياب', 'حوافز المبيعات (2)']));
    expect(Object.values(all).flat().at(-1)).toBe('صافي الراتب');
    // Added is green, taken is red, in the head and in every row.
    const [, heads, row] = within(screen.getByRole('table', TABLE)).getAllByRole('row');
    for (const line of [heads!, row!]) {
      expect(line.children[columnOf('عمولة')]).toHaveClass('bg-success-bg');
      expect(line.children[columnOf('غياب')]).toHaveClass('bg-danger-bg');
    }
  });

  it('an item nobody has is 0.00 in every row and in the last one; the totals stay the server\'s', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    await ready();
    await toggleColumns(user, 'الراتب الإجمالي', 'التكلفة');
    expect(groups()['ملخص الرواتب']).toEqual(['الراتب الإجمالي', 'الراتب الصافي', 'التكلفة']);
    const at = columnOf('عمولة');
    const rows = within(screen.getByRole('table', TABLE)).getAllByRole('row').slice(2);
    expect(rows).toHaveLength(api.slips().length + 1);
    rows.forEach((row) => expect(row.children[at]).toHaveTextContent('0.00'));
    const { totals } = runColumnsOf(api.db, api.run.id, api.slips());
    expect(rows.at(-1)!.children[columnOf('التكلفة')]).toHaveTextContent(formatSar(totals.net + totals.employer));
    // Every row has one cell per head.
    expect(new Set(rows.map((row) => row.children.length))).toEqual(new Set([Object.values(groups()).flat().length]));
  });

  it('what was not sent is never 0.00: a payslip without its lines, and a run without the groups', async () => {
    const api = setup((db) => [
      http.get('*/v1/payroll/runs/:runId/payslips', ({ params }) => {
        const items = db.payslips.get(String(params.runId))!.map((slip, index) => (index === 0 ? { ...slip, lines: [] } : slip));
        return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
      }),
    ]);
    const first = api.show();
    await table();
    await ready();
    const row = document.querySelector(`tr[data-employee="${api.slips()[0]!.employee_id}"]`)!;
    expect(row.children[columnOf('عمولة')]).not.toHaveTextContent('0.00');
    // The total is the server's own, so it is known without them.
    const { rows } = runColumnsOf(api.db, api.run.id, api.slips());
    expect(row.children[columnOf('إجمالي البدلات')]).toHaveTextContent(formatSar(rows[0]!.totals.allowances));
    first.unmount();

    const broken = setup(() => [http.get('*/v1/payroll/runs/:runId/columns', () => HttpResponse.error())]);
    broken.show();
    await table();
    // It is said what is missing, not only the names.
    expect(await screen.findByText(/^تعذّر تحميل أعمدة المسير\. ينقص الجدول الأعمدة التي لا مبلغ لها، وبعض المجموعات، وإجماليات/)).toBeInTheDocument();
    // Nothing is claimed about items that are not in the payslips.
    expect(columnOf('عمولة')).toBe(-1);
    expect(columnOf('التكلفة')).toBe(-1);
  });

  it('two items with one name stay two columns, each in its group', () => {
    const none: GroupedItems = { earnings: [], deductions: [], split: { fixedPay: [], additions: [] } } as unknown as GroupedItems;
    const names = ['NAME_1', 'NAME_2'].map((code) => ({ code, kind: 'DEDUCTION', group: 'DEDUCTION', name_ar: 'قسط', name_en: 'قسط', amount: 0, employee_count: 0 })) as RunColumn[];
    const codes = allItems(none, [], names, 'new').deductions.map(({ code }) => code);
    expect(codes.filter((code) => code.startsWith('NAME_'))).toEqual(['NAME_1', 'NAME_2']);
    expect(new Set(codes).size).toBe(codes.length);
    // A ready type the company turned off is not among them, so it has no column; what the system writes itself has.
    expect(codes).not.toContain('TRAFFIC_FINE');
    expect(codes).toEqual(expect.arrayContaining(['ABSENCE', 'ADVANCE_RECOVERY', 'GOSI_EMPLOYEE']));
    expect(allItems(none, [], undefined, 'new').deductions.map(({ code }) => code)).toContain('TRAFFIC_FINE');
  });

  it('a stopped name with an amount is a column; an own allowance takes the place of the usual one', () => {
    const found = {
      earnings: [],
      deductions: [{ code: 'NAME_OLD', kind: 'DEDUCTION' }],
      split: { fixedPay: [{ code: 'BASIC', kind: 'EARNING' }, { code: 'MOVE', kind: 'EARNING' }], additions: [] },
    } as unknown as GroupedItems;
    const printed = [{ code: 'MOVE', kind: 'EARNING', name_ar: 'بدل النقل', name_en: 'Transport allowance' }] as RunColumn[];
    const all = allItems(found, printed, undefined, 'old');
    expect(all.deductions.map(({ code }) => code)).toContain('NAME_OLD');
    const fixed = all.split!.fixedPay.map(({ code }) => code);
    expect(fixed).toContain('MOVE');
    expect(fixed).not.toContain('TRANSPORT');
    expect(fixed).toEqual(expect.arrayContaining(['BASIC', 'HOUSING', 'PHONE', 'OTHER']));
    // Without the server's groups nothing is added.
    const plain = { ...found, split: null } as GroupedItems;
    expect(allItems(plain, printed, undefined, 'old')).toBe(plain);
  });
});

describe('one kind and code has one column, where the server put it', () => {
  const EARNINGS = [...ENTRY_TYPES.ADDITION, 'BASIC', 'HOUSING', 'TRANSPORT', 'PHONE', 'OTHER', 'OVERTIME', 'WORK_DAYS_ADDED', 'NAME_1', 'MOVE'];
  const DEDUCTIONS = [...ENTRY_TYPES.DEDUCTION, 'ABSENCE', 'GOSI_EMPLOYEE', 'LOAN_INSTALLMENT', 'NAME_1', 'BONUS', 'HOUSING'];
  /** What nobody has, as the server lists it: without the item that is in the run. */
  const nobodyHas = (inRun: RunItem) =>
    [...ENTRY_TYPES.ADDITION.map((code) => ['ADDITION', code]), ['ADDITION', 'NAME_1'], ...ENTRY_TYPES.DEDUCTION.map((code) => ['DEDUCTION', code]), ['DEDUCTION', 'NAME_1']]
      .map(([group, code]) => ({ code, group, kind: group === 'DEDUCTION' ? 'DEDUCTION' : 'EARNING', name_ar: 'اسم', name_en: 'Name' }) as RunColumn)
      .filter((one) => one.code !== inRun.code || one.kind !== inRun.kind);

  it.each([
    ...EARNINGS.flatMap((code) => [[code, 'FIXED_PAY'], [code, 'ADDITION']]),
    ...DEDUCTIONS.map((code) => [code, 'DEDUCTION']),
  ])('%s in %s', (code, group) => {
    const item = { code, kind: group === 'DEDUCTION' ? 'DEDUCTION' : 'EARNING' } as RunItem;
    const at = (name: string) => (group === name ? [item] : []);
    const found = { earnings: item.kind === 'EARNING' ? [item] : [], deductions: at('DEDUCTION'), split: { fixedPay: at('FIXED_PAY'), additions: at('ADDITION') } } as GroupedItems;
    const printed = [{ ...item, group, name_ar: 'اسم', name_en: 'Name' }] as unknown as RunColumn[];
    for (const design of ['new', 'old'] as const) {
      const all = allItems(found, printed, nobodyHas(item), design);
      const keys = (items: readonly RunItem[]) => items.map((one) => `${one.kind}:${one.code}`);
      const everywhere = [...keys(all.split!.fixedPay), ...keys(all.split!.additions), ...keys(all.deductions)];
      expect(new Set(everywhere).size).toBe(everywhere.length);
      const own = { FIXED_PAY: all.split!.fixedPay, ADDITION: all.split!.additions, DEDUCTION: all.deductions }[group]!;
      expect(keys(own)).toContain(`${item.kind}:${code}`);
      const columns = groupedColumns(all, [], [], design).flatMap((band) => band.columns);
      expect(new Set(columns).size).toBe(columns.length);
    }
  });

  it('a monthly allowance with the code of a listed addition: once in the row and in the last row, and no "+"', async () => {
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    const api = setup();
    const slip = api.slips()[0]!;
    slip.lines.push({ ...slip.lines[0]!, code: 'BONUS', amount: 77_700 });
    slip.gross_amount += 77_700;
    slip.net_amount += 77_700;
    api.db.components.push({ ...api.db.components[0]!, id: 'c-bonus', employee_id: slip.employee_id, code: 'BONUS', name_ar: 'مكافأة', name_en: 'Bonus', amount: 77_700 });
    api.show();
    await table();
    await ready();
    const all = groups();
    expect(all['البدلات']).toContain('مكافأة');
    expect(all['الإضافات']).not.toContain('مكافأة');
    const row = document.querySelector(`tr[data-employee="${slip.employee_id}"]`)!;
    const last = within(screen.getByRole('table', TABLE)).getAllByRole('row').at(-1)!;
    for (const line of [row, last]) {
      expect([...line.children].filter((cell) => cell.textContent!.startsWith('777.00'))).toHaveLength(1);
      expect(line.children[columnOf('إجمالي الإضافات')]).toHaveTextContent('0.00');
    }
    expect(row.children[columnOf('مكافأة')]!.querySelector('[data-add]')).toBeNull();
    expect(errors.mock.calls.filter(([text]) => /same key/.test(String(text)))).toEqual([]);
  });
});

describe('working in the columns', () => {
  it('"+" on a column nobody has adds that item, and says so in its cell', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    await ready();
    const row = document.querySelector<HTMLElement>(`tr[data-employee="${api.slips()[0]!.employee_id}"]`)!;
    await user.click(within(row.children[columnOf('عمولة')] as HTMLElement).getByRole('button', { name: /^أضف: عمولة/ }));
    const dialog = within(await screen.findByRole('dialog', { name: /عمولة/ }));
    await user.type(dialog.getByLabelText(/المبلغ/), '120');
    const why = dialog.queryByRole('textbox', { name: /السبب/ });
    if (why) await user.type(why, 'مبيعات الشهر');
    await user.click(dialog.getByRole('button', { name: 'إضافة إلى المسير' }));
    await waitFor(() => expect(row.children[columnOf('عمولة')]).toHaveTextContent('+120.00'));
    expect(api.db.entries.at(-1)).toMatchObject({ kind: 'ADDITION', code: 'COMMISSION', amount: 12_000 });
    // Once: the total has no second mark for it.
    expect(row.children[columnOf('إجمالي الإضافات')]).not.toHaveTextContent('+120.00');
  });

  it('an approved run and a reader without the right have the columns and no "+"', async () => {
    const api = setup();
    const first = api.show(READER);
    await table();
    await waitFor(() => expect(columnOf('عمولة')).toBeGreaterThan(0));
    expect(document.querySelector('[data-add]')).toBeNull();
    // The server lists the company's items for every reader of the run.
    expect(columnOf('حوافز المبيعات')).toBeGreaterThan(0);
    first.unmount();

    api.run.status = 'APPROVED';
    api.show();
    await table();
    await ready();
    expect(document.querySelector('[data-add]')).toBeNull();
  });

  it('sorting: who has nothing of an item is 0.00, below zero and above it; an unknown amount is last both ways', async () => {
    const api = setup((db) => [
      http.get('*/v1/payroll/runs/:runId/payslips', ({ params }) => {
        const items = db.payslips.get(String(params.runId))!.map((slip, index) => {
          if (index === 0) return { ...slip, lines: [] };
          const amount = index === 1 ? 5_000 : index === 2 ? -3_000 : null;
          return amount === null ? slip : { ...slip, lines: [...slip.lines, { ...slip.lines[0]!, code: 'COMMISSION', amount }] };
        });
        return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
      }),
      http.get('*/v1/payroll/runs/:runId/columns', ({ params }) => {
        const real = runColumnsOf(db, String(params.runId), db.payslips.get(String(params.runId))!);
        return HttpResponse.json({ ...real, columns: [...real.columns, { ...real.columns[0]!, code: 'COMMISSION', group: 'ADDITION', name_ar: 'عمولة', name_en: 'Commission', amount: 2_000 }] });
      }),
    ]);
    const { user } = api.show();
    await table();
    await ready();
    const ids = api.slips().map((slip) => slip.employee_id);
    const order = () => [...document.querySelectorAll('tr[data-employee]')].map((row) => ids.indexOf(row.getAttribute('data-employee')!));
    const head = within(screen.getByRole('columnheader', { name: 'عمولة' })).getByRole('button');
    await user.click(head);
    const one = order();
    await user.click(head);
    const other = order();
    const [up, down] = one[0] === 2 ? [one, other] : [other, one];
    expect(up).toEqual([2, ...ids.keys()].filter((id, at) => at === 0 || id > 2).concat([1, 0]));
    expect(down[0]).toBe(1);
    expect(down.slice(-2)).toEqual([2, 0]);
  });

  it('"hide empty columns" is off at first, is remembered, and leaves what somebody has', async () => {
    const page = setup().show();
    await table();
    await ready();
    const before = Object.values(groups()).flat().length;
    const drawer = await customise(page.user);
    const box = drawer.getByRole('checkbox', { name: /^إخفاء الأعمدة الفارغة/ });
    expect(box).not.toBeChecked();
    await page.user.click(box);
    await saveView(page.user);
    expect(columnOf('عمولة')).toBe(-1);
    expect(columnOf('حوافز المبيعات')).toBe(-1);
    expect(columnOf('الراتب الأساسي')).toBeGreaterThan(0);
    expect(columnOf('إجمالي الإضافات')).toBeGreaterThan(0);
    expect(Object.values(groups()).flat().length).toBeLessThan(before);
    expect(loadView('member-1').hideEmpty).toBe(true);
    await page.user.click((await customise(page.user)).getByRole('button', { name: 'العودة للجدول الافتراضي' }));
    expect(Object.values(groups()).flat()).toHaveLength(before);
  });

  it('a view kept before these columns works, and gets them too', async () => {
    window.localStorage.setItem(viewKey('member-1'), JSON.stringify({ design: 'new', layout: 'grouped', columns: DEFAULT_VIEW.columns, extra: ['department'], hidden: ['EARNING:HOUSING'], dense: true, sort: null }));
    setup().show();
    await table();
    await ready();
    const all = Object.values(groups()).flat();
    expect(all).toEqual(expect.arrayContaining(['القسم', 'عمولة', 'طريقة الدفع', 'قسائم الراتب']));
    // What he hid stays hidden, and what is off by default is not given to him.
    for (const name of ['بدل سكن', 'الجنسية', 'المسمى الوظيفي', 'الراتب الإجمالي', 'التكلفة']) expect(all).not.toContain(name);
  });

  it('the Excel file is asked for the items of the run only, and the page says it', async () => {
    let asked: unknown;
    const { user } = setup(() => [
      http.post('*/v1/payroll/runs/:runId/table/xlsx', async ({ request }) => {
        asked = await request.json();
        return new HttpResponse(new Blob(['x']));
      }),
    ]).show();
    await table();
    await ready();
    await user.click(screen.getByRole('button', { name: /^(تصدير|رفع وتصدير)$/ }));
    await screen.findByRole('menu');
    for (const part of screen.queryAllByRole('menuitem', { expanded: false })) {
      if (!screen.queryByText(/لا تدخل الملف/)) await user.click(part);
    }
    expect(screen.getByText(/البنود التي لا مبلغ لها في هذا المسير لا تدخل الملف/)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
    await exportTable(user, /^ملف إكسل للمسير كله/);
    await waitFor(() => expect(asked).toBeDefined());
    expect(JSON.stringify(asked)).toContain('"BASIC"');
    expect(JSON.stringify(asked)).not.toMatch(/COMMISSION|NAME_|payslip/);
  });

  it('English: the same groups and items', async () => {
    setup().show(HR, 'en');
    await table();
    await waitFor(() => expect(groups()['Additions']).toEqual(expect.arrayContaining(['Commission', 'Total additions'])));
    const all = groups();
    expect(Object.keys(all)).toEqual(['Employee details', 'Salary', 'Allowances', 'Additions', 'Deductions', 'Loans', 'Social insurance', 'Payment details', 'Other', 'Pay summary']);
    expect(all['Pay summary']).toEqual(['Net pay']);
  });
});

describe('a long run', () => {
  const people = Array.from({ length: 200 }, (_, index) => ({ id: `p${index}` }));
  const rowsOf = () => [...document.querySelectorAll<HTMLElement>('tr[data-row]')].map((row) => row.dataset.row);

  function frame() {
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(500);
    vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(50);
    render(
      <div data-bounded="" data-testid="frame">
        <table>
          <thead><tr><th>x</th></tr></thead>
          <WindowedRows rows={people} idOf={({ id }) => id} start={-1} headRows={1} columnKey="a">
            {(row, place) => <tr {...place}><td><button type="button">{row.id}</button></td></tr>}
          </WindowedRows>
        </table>
      </div>,
    );
    const box = screen.getByTestId('frame');
    const scrollTo = (top: number) => {
      box.scrollTop = top;
      fireEvent.scroll(box);
    };
    return scrollTo;
  }

  it('only the rows near the ones in view are made; each says its place; paper has all of them', () => {
    const scrollTo = frame();
    expect(rowsOf()).toContain('p0');
    expect(rowsOf().length).toBeLessThan(60);
    scrollTo(5_000);
    expect(rowsOf()).toEqual(expect.arrayContaining(['p100', 'p109']));
    expect(rowsOf()).not.toContain('p0');
    expect(document.querySelector('tr[data-row="p100"]')).toHaveAttribute('aria-rowindex', '102');
    scrollTo(10_000);
    expect(rowsOf()).toContain('p199');
    act(() => void window.dispatchEvent(new Event('beforeprint')));
    expect(screen.getAllByRole('button')).toHaveLength(200);
    act(() => void window.dispatchEvent(new Event('afterprint')));
    expect(screen.getAllByRole('button').length).toBeLessThan(60);
  });

  it('the row that has the focus stays while the others go', () => {
    const scrollTo = frame();
    const first = screen.getByRole('button', { name: 'p1' });
    act(() => first.focus());
    scrollTo(8_000);
    expect(rowsOf()).toContain('p1');
    expect(rowsOf()).not.toContain('p2');
    expect(first).toHaveFocus();
  });
});
