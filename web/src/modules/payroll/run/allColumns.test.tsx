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
import type { GroupedItems } from '../groupedTable';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import type { RunColumn } from '../payrollTypes';
import { DEFAULT_VIEW, loadView, viewKey } from '../tableView';
import { type CompanyItem, allItems } from './allItems';
import { customise, exportTable, saveView, toggleColumns } from './runPageTestKit';
import { WindowedRows } from './WindowedRows';

// Every pay item of the company is a column of the run, 0.00 where nobody has it (T-0278 S8).
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1' } } }),
}));

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.payrollRunExport]);
const EDITOR = grantedPermissions([...READ, PERMISSION.payrollRunEditAmounts]);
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
  db.entryNames.push(ownName('NAME_A', 'ADDITION', 'حافز المبيعات'), ownName('NAME_B', 'DEDUCTION', 'حافز المبيعات'), ownName('NAME_C', 'DEDUCTION', 'اسم موقوف', true));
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
  const names = within(heads!).getAllByRole('columnheader').map((head) => head.textContent!);
  let at = 0;
  return Object.fromEntries(
    within(bands!).getAllByRole('columnheader').map((band) => {
      const span = Number(band.getAttribute('colspan') ?? 1);
      at += span;
      return [band.textContent!, names.slice(at - span, at)];
    }),
  );
}
const ready = () => waitFor(() => expect(within(screen.getByRole('table', TABLE)).getAllByRole('columnheader', { name: 'حافز المبيعات' }).length).toBeGreaterThan(0));
const columnOf = (head: string) => within(within(screen.getByRole('table', TABLE)).getAllByRole('row')[1]!).getAllByRole('columnheader').findIndex((one) => one.textContent === head);

describe('every item is a column', () => {
  it('new look: each group in its order, items nobody has too, and the summary at the end', async () => {
    setup().show();
    await table();
    await ready();
    const all = groups();
    expect(Object.keys(all)).toEqual(['بيانات الموظف', 'الراتب', 'البدلات', 'الإضافات', 'الخصومات', 'السلف', 'التأمينات', 'معلومات الدفع', 'أخرى', 'ملخص الرواتب']);
    expect(all['الإضافات']).toEqual(expect.arrayContaining(['عمولة', 'مكافأة', 'حافز المبيعات', 'العمل الإضافي', 'إجمالي الإضافات']));
    expect(all['الخصومات']).toEqual(expect.arrayContaining(['خصم الغياب', 'خصم التأخير', 'خصم الخروج المبكر', 'خصم نقص الساعات', 'خصم الإجازة المرضية', 'حافز المبيعات (2)', 'مخالفة مرورية', 'فاتورة هاتف']));
    expect(all['السلف']!.length).toBeGreaterThan(0);
    // The words of the screen: no «حسم» among our own.
    expect(Object.values(all).flat().filter((head) => /حسم/.test(head))).toEqual([]);
    expect(all['بيانات الموظف']).toEqual(['اسم الموظف']);
    expect(all['ملخص الرواتب']).toEqual(['الراتب الصافي']);
    // A stopped name that nobody has in this run is not a column.
    expect(Object.values(all).flat()).not.toContain('اسم موقوف');
  });

  it('old look: three money groups, each with its total last, and the net alone under its own words', async () => {
    const { user } = setup().show();
    await table();
    await user.click(screen.getByRole('switch', OLD_LOOK));
    await ready();
    const all = groups();
    expect(all['الراتب والبدلات']!.at(-1)).toBe('إجمالي الراتب');
    expect(all['الإضافات']!.at(-1)).toBe('إجمالي الإضافات');
    expect(all['الخصومات']!.at(-1)).toBe('إجمالي الخصومات');
    expect(all['الخصومات']).toEqual(expect.arrayContaining(['خصم الغياب', 'حافز المبيعات (2)']));
    expect(Object.values(all).flat().at(-1)).toBe('صافي الراتب');
    // Added is green, taken is red, in the head and in every row.
    const [, heads, row] = within(screen.getByRole('table', TABLE)).getAllByRole('row');
    for (const line of [heads!, row!]) {
      expect(line.children[columnOf('عمولة')]).toHaveClass('bg-success-bg');
      expect(line.children[columnOf('خصم الغياب')]).toHaveClass('bg-danger-bg');
    }
  });

  it('an item nobody has is 0.00 in every row and in the last one; the totals stay the server\'s', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    await ready();
    await toggleColumns(user, 'الراتب الإجمالي', 'التكلفة على المنشأة');
    expect(groups()['ملخص الرواتب']).toEqual(['الراتب الإجمالي', 'الراتب الصافي', 'التكلفة على المنشأة']);
    const at = columnOf('عمولة');
    const rows = within(screen.getByRole('table', TABLE)).getAllByRole('row').slice(2);
    expect(rows).toHaveLength(api.slips().length + 1);
    rows.forEach((row) => expect(row.children[at]).toHaveTextContent('0.00'));
    const { totals } = runColumnsOf(api.db, api.run.id, api.slips());
    expect(rows.at(-1)!.children[columnOf('التكلفة على المنشأة')]).toHaveTextContent(formatSar(totals.net + totals.employer));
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
    expect(row.children[columnOf('إجمالي البدلات')]).toHaveTextContent('—');
    first.unmount();

    const broken = setup(() => [http.get('*/v1/payroll/runs/:runId/columns', () => HttpResponse.error())]);
    broken.show();
    await table();
    await screen.findByRole('button', { name: /حمّل الأسماء|الأسماء/ });
    // Nothing is claimed about items that are not in the payslips.
    expect(columnOf('عمولة')).toBe(-1);
    expect(columnOf('التكلفة على المنشأة')).toBe(-1);
  });

  it('two items with one name stay two columns, each in its group', () => {
    const none: GroupedItems = { earnings: [], deductions: [], split: { fixedPay: [], additions: [] } } as unknown as GroupedItems;
    const names: CompanyItem[] = [
      { code: 'NAME_1', kind: 'DEDUCTION', name_ar: 'قسط', name_en: null },
      { code: 'NAME_2', kind: 'DEDUCTION', name_ar: 'قسط', name_en: null },
    ] as CompanyItem[];
    const codes = allItems(none, [], names, 'new').deductions.map(({ code }) => code);
    expect(codes.filter((code) => code.startsWith('NAME_'))).toEqual(['NAME_1', 'NAME_2']);
    expect(new Set(codes).size).toBe(codes.length);
  });

  it('a stopped name with an amount is a column; an own allowance takes the place of the usual one', () => {
    const found = {
      earnings: [],
      deductions: [{ code: 'NAME_OLD', kind: 'DEDUCTION' }],
      split: { fixedPay: [{ code: 'BASIC', kind: 'EARNING' }, { code: 'MOVE', kind: 'EARNING' }], additions: [] },
    } as unknown as GroupedItems;
    const printed = [{ code: 'MOVE', kind: 'EARNING', name_ar: 'بدل النقل', name_en: 'Transport allowance' }] as RunColumn[];
    const all = allItems(found, printed, [], 'old');
    expect(all.deductions.map(({ code }) => code)).toContain('NAME_OLD');
    const fixed = all.split!.fixedPay.map(({ code }) => code);
    expect(fixed).toContain('MOVE');
    expect(fixed).not.toContain('TRANSPORT');
    expect(fixed).toEqual(expect.arrayContaining(['BASIC', 'HOUSING', 'PHONE', 'OTHER']));
    // Without the server's groups nothing is added.
    const plain = { ...found, split: null } as GroupedItems;
    expect(allItems(plain, printed, [], 'old')).toBe(plain);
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
    // The names of the company are not for this reader: the drawer says that there may be more.
    expect(columnOf('حافز المبيعات')).toBe(-1);
    const drawer = await customise(first.user);
    expect(drawer.getByText(/^قد تكون لدى المنشأة بنود أخرى/)).toBeInTheDocument();
    first.unmount();

    api.run.status = 'APPROVED';
    api.show();
    await table();
    await ready();
    expect(document.querySelector('[data-add]')).toBeNull();
  });

  it('who may add amounts gets the names offered to him', async () => {
    const { user } = setup().show(EDITOR);
    await table();
    await ready();
    const drawer = await customise(user);
    expect(drawer.queryByText(/^قد تكون لدى المنشأة بنود أخرى/)).toBeNull();
  });

  it('the company\'s names could not be read: it is said, the rest stays, and a second try brings them', async () => {
    let broken = true;
    const { user } = setup(() => [http.get('*/v1/payroll/company-entry-names', () => (broken ? HttpResponse.error() : undefined))]).show();
    await table();
    const line = await screen.findByText(/^تعذّر تحميل أسماء البنود التي أضافتها المنشأة/);
    expect(columnOf('عمولة')).toBeGreaterThan(0);
    broken = false;
    await user.click(within(line.closest('[role]') ?? line.parentElement!).getByRole('button'));
    await ready();
    expect(screen.queryByText(/^تعذّر تحميل أسماء البنود التي أضافتها المنشأة/)).toBeNull();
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
    expect(columnOf('حافز المبيعات')).toBe(-1);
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
    for (const name of ['بدل السكن', 'الجنسية', 'المسمى الوظيفي', 'الراتب الإجمالي', 'التكلفة على المنشأة']) expect(all).not.toContain(name);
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
