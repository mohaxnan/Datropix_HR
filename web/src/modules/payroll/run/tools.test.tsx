import { todayCivilDate } from '@datropix/date-utils';
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { calcSettingsOf } from '@/mocks/calcSettingsMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, calculate, createPayrollDb, createPayrollHandlers, runSummaryOf, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { leaveOut } from '@/mocks/salaryHoldsMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import type { RunComparison } from '../payrollTypes';
import { DEFAULT_VIEW, loadView, saveView as storeView } from '../tableView';
import { customise, exportChoices, exportTable, filterBy, findReport, loadReport, openFilters, openSummary, openUpload, saveView, toggleColumns } from './runPageTestKit';

// The tools of the run page (T-0278 S4): customise, filter, the differences, the files, the report, and what is never hidden.
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.payrollRunExport, PERMISSION.payrollReportRead]);
const TABLE = { name: /رواتب الموظفين في هذا المسير/ };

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
  window.history.replaceState(null, '', `/payroll/runs/${run.id}`);
  const client = createMockApiClient([...(extra?.(db) ?? []), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const slips = () => db.payslips.get(run.id)!;
  const show = (permissions = HR, locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale });
  return { db, people, run, slips, show, nameOf: (id: string) => people.employees.find((one) => one.id === id)!.full_name_ar };
}

const table = () => screen.findByRole('table', TABLE);
const shownPeople = () => [...document.querySelectorAll('tr[data-employee]')].map((row) => row.getAttribute('data-employee'));
const heads = () => within(screen.getByRole('table', TABLE)).getAllByRole('columnheader').map((head) => head.textContent);
const comparison = (over: (db: PayrollDb) => Partial<RunComparison>) => (db: PayrollDb) => [
  http.get('*/v1/payroll/runs/:runId/comparison', ({ params }) =>
    HttpResponse.json({ run_id: params.runId, previous_run_id: 'p', previous_month: '2026-11', previous_net_total: 0, current_net_total: 0, net_difference: 0, items: [], names: [], ...over(db) }),
  ),
];

let files: string[];
beforeEach(() => {
  window.localStorage.clear();
  setWidth(true);
  files = [];
  Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    if (this.download) files.push(this.download);
  });
});
afterEach(() => vi.restoreAllMocks());

describe('customise the view', () => {
  it('starts closed with its counters, hides items, says so, keeps their amounts in the totals, and resets', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    const standard = heads();
    expect(standard).toContain('بدل سكن');
    await user.click(screen.getByRole('button', { name: 'تخصيص العرض' }));
    const closed = within(await screen.findByRole('dialog', { name: 'تخصيص جدول الرواتب' }));
    expect(closed.queryByRole('checkbox')).toBeNull();
    // Of the facts only the name, of the summary only the net.
    expect(closed.getByRole('button', { name: /^بيانات الموظف 1\/10$/ })).toBeInTheDocument();
    expect(closed.getByRole('button', { name: /^ملخص.* 1\/3$/ })).toBeInTheDocument();
    expect(closed.getByRole('button', { name: 'حفظ التغييرات' })).toBeDisabled();
    await user.keyboard('{Escape}');

    const drawer = await customise(user);
    expect(drawer.getByRole('checkbox', { name: 'اسم الموظف' })).toBeDisabled();
    expect(drawer.getByRole('checkbox', { name: 'الراتب الصافي' })).toBeDisabled();
    await user.click(drawer.getByRole('checkbox', { name: 'بدل سكن' }));
    await user.click(drawer.getByRole('checkbox', { name: 'صفوف متقاربة' }));
    await saveView(user);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByRole('button', { name: 'تخصيص العرض تغييران' })).toHaveFocus();
    expect(heads()).toEqual(standard.filter((head) => head !== 'بدل سكن'));
    expect(screen.getByText(/^أخفيت بندًا واحدًا من الجدول، ومبلغه باقٍ/)).toBeInTheDocument();
    const slip = api.slips()[0]!;
    expect(document.querySelector(`tr[data-employee="${slip.employee_id}"]`)).toHaveTextContent(formatSar(slip.net_amount));
    expect(loadView('member-1')).toMatchObject({ hidden: ['EARNING:HOUSING'], dense: true });

    await user.click((await customise(user)).getByRole('button', { name: 'العودة للجدول الافتراضي' }));
    expect(heads()).toEqual(standard);
    expect(loadView('member-1')).toEqual(DEFAULT_VIEW);
  });

  it('cancel changes nothing; facts and the location are columns on request, and the file says that it has none of them', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    const standard = heads();
    const drawer = await customise(user);
    await user.click(drawer.getByRole('checkbox', { name: 'الموقع أو الفرع' }));
    await user.click(drawer.getByRole('button', { name: 'إلغاء' }));
    expect(heads()).toEqual(standard);

    await toggleColumns(user, 'الموقع أو الفرع', 'تاريخ الانضمام', 'نوع الوظيفة', 'الرقم الوظيفي');
    expect(heads()).toEqual(expect.arrayContaining(['الموقع أو الفرع', 'تاريخ الانضمام', 'نوع الوظيفة', 'الرقم الوظيفي', 'حصة المنشأة في التأمينات']));
    expect(screen.getAllByRole('cell', { name: 'المكتب الرئيسي' }).length).toBeGreaterThan(0);
    // The last row is the server's own sum of the share.
    const last = within(screen.getByRole('table', TABLE)).getAllByRole('row').at(-1)!;
    expect(last).toHaveTextContent(formatSar(runSummaryOf(api.db, api.run, api.slips()).totals.employer));
    // The file says what it cannot hold.
    await exportTable(user, /^ملف إكسل للمسير كله/);
    expect(await screen.findByText(/^لا يحمل الملف هذه الأعمدة: .*حصة المنشأة/)).toBeInTheDocument();
    expect(files).toEqual([`payroll-${api.run.month}-${api.slips().length}.xlsx`]);
  });

  it('works by the keyboard alone', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    act(() => screen.getByRole('button', { name: 'تخصيص العرض' }).focus());
    await user.keyboard('{Enter}');
    const drawer = within(await screen.findByRole('dialog', { name: 'تخصيص جدول الرواتب' }));
    act(() => drawer.getByRole('button', { name: /^الصفوف/ }).focus());
    await user.keyboard('{Enter}');
    act(() => drawer.getByRole('checkbox', { name: 'صفوف متقاربة' }).focus());
    await user.keyboard(' ');
    act(() => drawer.getByRole('button', { name: 'حفظ التغييرات' }).focus());
    await user.keyboard('{Enter}');
    expect(loadView('member-1').dense).toBe(true);
  });
});

describe('filter', () => {
  it('several values of one fact, applied only by the button, over the whole run and not one page of it', async () => {
    const api = setup({ count: 120 });
    storeView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    const { user } = api.show();
    await table();
    const all = api.slips().length;
    expect(shownPeople()).toHaveLength(30);
    const drawer = await openFilters(user);
    const boxes = within(drawer.getByRole('group', { name: 'المسمى الوظيفي' })).getAllByRole('checkbox');
    expect(boxes.length).toBeGreaterThan(1);
    await user.click(boxes[0]!);
    await user.click(boxes[1]!);
    expect(screen.queryByText(/^يظهر \d+ من/)).not.toHaveTextContent(/الإجمالي في آخر الجدول/);
    await user.click(drawer.getByRole('button', { name: 'تطبيق' }));
    // Said to everybody: how many of the run, and whose totals stand where.
    const said = screen.getByText(/^يظهر \d+ من/).closest('p')!;
    expect(said).not.toHaveClass('sr-only');
    expect(said).toHaveTextContent('الإجمالي في آخر الجدول للظاهرين فقط. المبالغ في أعلى الصفحة للمسير كله.');
    const [shown, of] = said.textContent!.match(/\d+/g)!.map(Number);
    expect(of).toBe(all);
    const jobs = api.slips().map((slip) => api.people.employees.find((one) => one.id === slip.employee_id)!);
    expect(shown).toBeGreaterThan(0);
    expect(shown).toBeLessThan(all);
    expect(jobs).toHaveLength(all);
    expect(screen.getAllByRole('button', { name: /^أزل التصفية: المسمى الوظيفي/ })).toHaveLength(2);

    await user.click((await openFilters(user)).getByRole('button', { name: 'إزالة كل الفلاتر' }));
    expect(screen.queryByRole('button', { name: /^أزل التصفية/ })).toBeNull();
  });

  it('those with additions or deductions this month: social insurance alone is none', async () => {
    const api = setup();
    api.slips().forEach((slip) => (slip.lines = slip.lines.filter(({ code }) => ['BASIC', 'GOSI_EMPLOYEE', 'GOSI_EMPLOYER'].includes(code))));
    const him = api.slips()[2]!;
    him.lines.push({ code: 'LATE', kind: 'DEDUCTION', amount: 100, quantity: null, unit: null, rate_bp: null });
    const { user } = api.show();
    await table();
    await filterBy(user, 'لديهم إضافات أو خصومات هذا الشهر');
    expect(shownPeople()).toEqual([him.employee_id]);
  });
});

describe('a pay that may be wrong is never out of sight unsaid (q955-7)', () => {
  it('on another page, behind a search or a tab, one line says so and leads to him; hidden columns keep his sign', async () => {
    const api = setup({ count: 120 });
    storeView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    api.slips().forEach((slip) => (slip.warnings = []));
    const him = api.slips().at(-1)!;
    him.warnings = ['NET_NEGATIVE'];
    const { user } = api.show();
    await table();
    expect(shownPeople()).not.toContain(him.employee_id);
    expect(screen.getByText(/^موظف واحد قد يكون راتبه خطأ، ولا يظهر الآن/)).toBeInTheDocument();
    await user.type(screen.getByRole('searchbox'), 'لا أحد');
    await user.click(screen.getByRole('button', { name: 'أظهرهم' }));
    expect(shownPeople()).toEqual([him.employee_id]);
    expect(screen.queryByText(/ولا يظهر الآن/)).toBeNull();

    // Every item hidden: the sign beside the name does not go with a column.
    const drawer = await customise(user);
    for (const box of drawer.getAllByRole('checkbox', { checked: true }).filter((one) => (one as HTMLInputElement).name.match(/^column-(EARNING|DEDUCTION)/))) await user.click(box);
    await saveView(user);
    expect(document.querySelectorAll('[data-row-note="money"]')).toHaveLength(1);
  });
});

describe('what a tool cannot reach is said', () => {
  it('more people in doubt than a page holds: one press shows all of them (q974-5)', async () => {
    const api = setup({ count: 120 });
    storeView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    api.slips().forEach((slip, index) => (slip.warnings = index < 40 ? ['NET_NEGATIVE'] : []));
    const { user } = api.show();
    await table();
    await user.click(screen.getByRole('button', { name: 'أظهرهم' }));
    expect(shownPeople()).toHaveLength(40);
    expect(screen.queryByText(/ولا يظهرون الآن/)).toBeNull();
  });

  it('without the groups of the items nobody is picked out by additions, and it is said (q974-7)', async () => {
    const api = setup({
      extra: () => [http.get('*/v1/payroll/runs/:runId/columns', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 }))],
    });
    api.slips().forEach((slip) => (slip.lines = slip.lines.filter(({ code }) => ['BASIC', 'GOSI_EMPLOYEE', 'GOSI_EMPLOYER'].includes(code))));
    const him = api.slips()[2]!;
    him.lines.push({ code: 'BONUS', kind: 'EARNING', amount: 100, quantity: null, unit: null, rate_bp: null });
    const { user } = api.show();
    await table();
    const box = (await openFilters(user)).getByRole('checkbox', { name: /^لديهم إضافات أو خصومات هذا الشهر/ });
    expect(box).toBeDisabled();
    expect(box.closest('label')).toHaveTextContent('تعذّر تحميل أنواع البنود');
    // The rest of the filter still works, on the same people.
    await user.keyboard('{Escape}');
    expect(shownPeople()).toContain(him.employee_id);
  });
});

describe('the differences from the month before', () => {
  const open = async (user: ReturnType<ReturnType<typeof setup>['show']>['user']) => {
    await user.click(await screen.findByRole('button', { name: 'خيارات أخرى للجدول' }));
    await user.click(await screen.findByRole('menuitem', { name: 'عرض فروقات الرواتب' }));
    return within(await screen.findByRole('dialog'));
  };
  const item = (id: string, change: string, by: number, codes: string[] = []) => ({ employee_id: id, employee_code: `E-${change}`, change, previous_net: 1, current_net: 1, net_difference: by, previous_gross: 1, current_gross: 1, changed_codes: codes });

  it('who, what changed and by how much, as the server says; a leaver without a name stands with his number', async () => {
    const api = setup({
      extra: comparison((db) => {
        const [a, b, c] = [...db.payslips.values()].at(-1)!;
        return {
          net_difference: 12_345,
          items: [item(a!.employee_id, 'CHANGED', -50_000, ['HOUSING']), item(b!.employee_id, 'NEW', 90_000), item('gone', 'REMOVED', -70_000), item(c!.employee_id, 'SAME', 0)] as RunComparison['items'],
          names: [{ code: 'HOUSING', name_ar: 'بدل سكن', name_en: 'Housing' }] as RunComparison['names'],
        };
      }),
    });
    storeView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    const { user } = api.show();
    await table();
    const drawer = await open(user);
    expect(screen.getByRole('dialog', { name: /^فروقات الرواتب عن نوفمبر 2026$/ })).toBeInTheDocument();
    const rows = drawer.getAllByRole('row').slice(1);
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent('بدل سكن');
    expect(rows[0]).toHaveTextContent(formatSar(-50_000, { signed: true }));
    expect(rows[0]).toHaveTextContent('نقص');
    expect(rows[2]).toHaveTextContent('E-REMOVED');
    expect(rows[2]).toHaveTextContent('ليس في هذا المسير');
    expect(drawer.getByText(/^الفرق في الصافي عن/)).toHaveTextContent('123.45');
    await user.click(drawer.getByRole('button', { name: 'إغلاق' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'خيارات أخرى للجدول' })).toHaveFocus());
  });

  it('says when there is no month before, and offers a retry when it cannot be read', async () => {
    const none = setup({ extra: comparison(() => ({ previous_run_id: null })) });
    storeView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    const first = none.show();
    await table();
    expect((await open(first.user)).getByText(/^لا يوجد مسير لشهر/)).toBeInTheDocument();
    first.unmount();

    const broken = setup({ extra: () => [http.get('*/v1/payroll/runs/:runId/comparison', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 }))] });
    const second = broken.show();
    await table();
    expect((await open(second.user)).getByRole('button', { name: /حاول|أعد/ })).toBeInTheDocument();
  });
});

describe('upload and export', () => {
  it('while the run is open: the upload and its template first; the parts open in place', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    const choices = await exportChoices(user);
    expect(choices.slice(0, 3)).toEqual(['رفع إضافات وخصومات', 'تنزيل قالب الإدخال', 'تصدير جدول الرواتب']);
    expect(choices).toContain('تقرير للطباعة أو PDF');
    // Not locked: there are no transfers yet.
    expect(choices).not.toContain('تصدير بيانات التحويلات');
    await exportTable(user, 'تنزيل قالب الإدخال');
    expect(await screen.findByText(/^نُزّل القالب/)).toBeInTheDocument();
    expect(files).toEqual([`payroll-items-${api.run.month}-template.xlsx`]);
  });

  it('after the run is sent the upload is gone and the export stays; a locked one has its transfers', async () => {
    const api = setup();
    sendRun(api.db, api.run);
    const first = api.show();
    await table();
    const sent = await exportChoices(first.user);
    expect(sent).not.toContain('رفع إضافات وخصومات');
    expect(sent).not.toContain('تنزيل قالب الإدخال');
    expect(sent.some((name) => name.startsWith('ملف إكسل للمسير كله'))).toBe(true);
    first.unmount();
    Object.assign(api.run, { status: 'LOCKED' });
    const locked = api.show();
    await table();
    const choices = await exportChoices(locked.user);
    expect(choices).toEqual(expect.arrayContaining(['تصدير بيانات التحويلات']));
    await exportTable(locked.user, /WPS|حماية الأجور|ملف التحويل/);
    expect(await screen.findByRole('dialog')).toBeInTheDocument();
  });

  it('a reader is offered no more than before: no upload, no transfers; the report opens, as by its button, and is no file', async () => {
    const api = setup();
    Object.assign(api.run, { status: 'LOCKED' });
    const { user } = api.show(grantedPermissions(READ));
    await table();
    const choices = await exportChoices(user);
    expect(choices.map((name) => name.replace(/ \(\d+\)$/, ''))).toEqual(['تصدير جدول الرواتب', 'تصدير الملاحظات', 'طباعة كل قسائم المسير', 'ملف إكسل للمسير كله', 'ملف PDF للمسير كله', 'عرض تقرير الرواتب', 'ملف إكسل بالملاحظات', 'ملف PDF بالملاحظات']);
  });

  it('filtered: the shown people or the whole run, each with its number, and the answer says which', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    await filterBy(user, 'تحويل بنكي');
    const some = shownPeople().length;
    expect(some).toBeLessThan(api.slips().length);
    await exportTable(user, `ملف إكسل للظاهرين فقط (${some})`);
    expect(await screen.findByText(/الملف للظاهرين فقط، لا للمسير كله/)).toBeInTheDocument();
    await exportTable(user, `ملف إكسل للمسير كله (${api.slips().length})`);
    expect(await screen.findByText(/الملف للمسير كله، لا للظاهرين فقط/)).toBeInTheDocument();
    expect(files).toEqual([`payroll-${api.run.month}-${some}.xlsx`, `payroll-${api.run.month}-${api.slips().length}.xlsx`]);
  });

  it('a file dropped on its place is checked; another kind is refused before it is sent', async () => {
    let sent = 0;
    const api = setup({ extra: () => [http.post('*/v1/payroll/runs/:runId/entries-excel*', () => { sent += 1; return undefined; })] });
    const { user } = api.show();
    await table();
    await openUpload(user);
    const place = within(await screen.findByRole('dialog')).getByRole('button', { name: /^اضغط لاختيار الملف أو اسحبه هنا/ });
    fireEvent.drop(place, { dataTransfer: { files: [new File(['x'], 'photo.png')] } });
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(sent).toBe(0);
  });
});

describe('the refusals of a file', () => {
  it('several files dropped at once: none is taken, and it is said (q974-12)', async () => {
    let sent = 0;
    const api = setup({ extra: () => [http.post('*/v1/payroll/runs/:runId/entries-excel*', () => { sent += 1; return undefined; })] });
    const { user } = api.show();
    await table();
    await openUpload(user);
    const place = within(await screen.findByRole('dialog')).getByRole('button', { name: /^اضغط لاختيار الملف أو اسحبه هنا/ });
    fireEvent.drop(place, { dataTransfer: { files: [new File(['x'], 'a.xlsx'), new File(['x'], 'b.xlsx')] } });
    expect(await screen.findByRole('alert')).toHaveTextContent(/^يؤخذ ملف واحد في كل مرة/);
    expect(sent).toBe(0);
  });

  it('the run was sent elsewhere: it is read again, and the upload goes (q974-8)', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    sendRun(api.db, api.run);
    await exportTable(user, 'تنزيل قالب الإدخال');
    expect(await screen.findByText(/^لم يعد المسير مفتوحًا/)).toBeInTheDocument();
    expect(await screen.findByRole('button', { name: 'تصدير' })).toBeInTheDocument();
    expect(await exportChoices(user)).not.toContain('رفع إضافات وخصومات');
    expect(files).toEqual([]);
  });

  it('with a filter on, the template of an open run says it holds everybody (q974-6)', async () => {
    const { user } = setup().show();
    await table();
    await filterBy(user, 'تحويل بنكي');
    expect(await exportChoices(user)).toContain('تنزيل قالب الإدخال (للمسير كله)');
  });

  it('with a filter on, every choice says whose it is (q974-6)', async () => {
    const api = setup();
    Object.assign(api.run, { status: 'LOCKED' });
    const { user } = api.show();
    await table();
    await filterBy(user, 'تحويل بنكي');
    const parts = ['تصدير جدول الرواتب', 'تصدير الملاحظات', 'تصدير بيانات التحويلات'];
    const choices = (await exportChoices(user)).filter((name) => !parts.includes(name));
    expect(choices.length).toBeGreaterThan(5);
    for (const name of choices) expect(name).toMatch(/للمسير كله|كل قسائم المسير|الظاهرين|للظاهرين فقط/);
  });
});

describe('the report', () => {
  it('is an address of its own: Back closes it and the page is as it was; the focus returns', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    await filterBy(user, 'تحويل بنكي');
    const people = shownPeople();
    await openSummary(user);
    expect(window.location.search).toBe('?payment=BANK_TRANSFER&report');
    await user.click(screen.getByRole('button', { name: 'الخروج' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(window.location.search).toBe('?payment=BANK_TRANSFER');
    expect(shownPeople()).toEqual(people);
    expect(screen.getByRole('button', { name: 'عرض تقرير الرواتب' })).toHaveFocus();
  });

  it('opened by its link it is there at once, and closes to the run', async () => {
    const api = setup();
    window.history.replaceState(null, '', `/payroll/runs/${api.run.id}?report`);
    await loadReport();
    const { user } = api.show();
    expect(await findReport()).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(window.location.search).toBe('');
  });

  it('with somebody left out: how many are paid, and that the parts are of the whole run', async () => {
    const api = setup();
    leaveOut(api.db, api.run.id, api.slips()[1]!.employee_id, 'NO_CONTRACT');
    const { user } = api.show();
    await table();
    const report = await openSummary(user);
    expect(document.querySelector('[data-report-count="paid"]')).toHaveTextContent(String(api.slips().length - 1));
    expect(document.querySelector('[data-report-count="left_out"]')).toHaveTextContent('مستبعد واحد');
    // The last rows of every table name both, each with the server's own sum; the second is the figure on top.
    const { totals, in_run: paid, counts } = runSummaryOf(api.db, api.run, api.slips());
    expect(paid!.net).not.toBe(totals.net);
    for (const name of ['طريقة الدفع', 'نوع التوظيف', 'جهات صرف الرواتب']) {
      const place = within(report.getByRole('region', { name }));
      expect(place.getByRole('row', { name: /^المسير كله، ومعه المستبعدون/ })).toHaveTextContent(`${counts.included}${formatSar(totals.net)}`);
      expect(place.getByRole('row', { name: /^منهم من يُصرف لهم/ })).toHaveTextContent(`${counts.included - 1}${formatSar(paid!.net)}`);
      expect(place.queryByRole('row', { name: /^الإجمالي/ })).toBeNull();
    }
    expect(document.querySelector('[data-report-figure="net"]')).toHaveTextContent(formatSar(paid!.net));
    expect(report.getByText(/^المقارنة للمسير كله/)).toBeInTheDocument();
    expect(report.getByText(/^الأقسام التالية للمسير كله، ومعها مبالغ موظف مستبعد واحد/)).toBeInTheDocument();
  });

  it('names the legal entity with its recorded numbers; nothing for who may not read it', async () => {
    const api = setup();
    const shown = api.show(grantedPermissions([...READ, PERMISSION.companyRead]));
    await table();
    await openSummary(shown.user);
    const line = document.querySelector('[data-report-company]')!;
    // The title has the name already.
    expect(line.textContent).not.toContain('شركة المثال للتجارة');
    expect(line).toHaveTextContent('السجل التجاري: 1010000001 · رقم المنشأة: 1-1000001');
  });

  it('the file at the head and at the end, the approved titles, and the symbol of the riyal (q974-3, q974-4)', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    const report = await openSummary(user);
    expect(await report.findAllByRole('button', { name: 'تحميل التقرير' })).toHaveLength(2);
    expect(report.getByRole('region', { name: 'الاستقطاعات' })).toBeInTheDocument();
    const head = within(report.getByRole('region', { name: 'طريقة الدفع' })).getByRole('columnheader', { name: /^صافي/ });
    expect(head.querySelector('[data-slot="riyal"]')).toBeInTheDocument();
  });

  it('its link before the calculation says why there is none, and it does not open by itself later (q974-9)', async () => {
    const api = setup();
    Object.assign(api.run, { status: 'DRAFT', calculated_at: null });
    window.history.replaceState(null, '', `/payroll/runs/${api.run.id}?report`);
    const { user } = api.show();
    expect(await screen.findByText(/^لا يوجد تقرير لهذا المسير بعد/)).toBeInTheDocument();
    expect(window.location.search).toBe('');
    await user.click(await screen.findByRole('button', { name: 'احسب المسير' }));
    await table();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByText(/^لا يوجد تقرير لهذا المسير بعد/)).toBeNull();
  });

  it('without the export right there is no file to download; in English it reads the same', async () => {
    const api = setup();
    const { user } = api.show(grantedPermissions(READ), 'en');
    await screen.findByRole('table', { name: 'Employee pay in this run (SAR)' });
    const report = await openSummary(user);
    expect(report.queryByRole('button', { name: 'Download the report' })).toBeNull();
    expect(report.getByRole('button', { name: 'Exit' })).toBeInTheDocument();
    expect(report.getByText('Cost to the company')).toBeInTheDocument();
  });
});

describe('on a phone', () => {
  it('filters, files and differences are there; there are no columns to choose', async () => {
    setWidth(false);
    const api = setup();
    storeView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    const { user } = api.show();
    await table();
    await user.click(screen.getByRole('button', { name: 'خيارات أخرى للجدول' }));
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual(['عرض فروقات الرواتب']);
    await user.keyboard('{Escape}');
    await filterBy(user, 'تحويل بنكي');
    expect(shownPeople().length).toBeLessThan(api.slips().length);
  });
});

describe('how differences are shown, for the whole pay group (T-0280 S7)', () => {
  const OFFICER = grantedPermissions([...READ, PERMISSION.payrollComponentManage]);
  const FOLD = { name: /إعدادات الفروق/ };
  const DROPPED = 'لم تُحفظ إعدادات الفروق التي اخترتها، وبقيت كما هي للمجموعة.';
  const LAYOUT = 'شكل الجدول';
  type Drawer = Awaited<ReturnType<typeof customise>>;
  const joinerIn = async (drawer: Drawer) => within(await drawer.findByRole('group', { name: 'الأيام قبل المباشرة' }));
  const leaveIn = async (drawer: Drawer) => within(await drawer.findByRole('group', { name: 'أيام الإجازة السنوية' }));
  const drawerOf = async (user: Parameters<typeof customise>[0]) => customise(user);

  it('is chosen in the drawer, keeps what else the group states, and holds for the runs created from now on', async () => {
    const api = setup();
    const group = api.run.pay_group_id!;
    const store = calcSettingsOf(api.db);
    store.groups.set(group, { day_basis: 'DAYS_30', proration: null, joiner_difference: null });
    const { user } = api.show(OFFICER);
    await table();
    const drawer = await drawerOf(user);
    expect(await (await joinerIn(drawer)).findByRole('radio', { name: 'ضمن الراتب الأساسي والبدلات' })).toBeChecked();
    expect((await joinerIn(drawer)).getByText(/يسري على المسيرات التي تُنشأ من الآن/)).toBeVisible();
    await user.click((await joinerIn(drawer)).getByRole('radio', { name: 'في عمود مستقل' }));
    await user.click(drawer.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await screen.findByText('حُفظت إعدادات الفروق للمجموعة، وتسري على المسيرات التي تُنشأ من الآن.')).toBeVisible();
    expect(store.saved).toEqual([{ pay_group_id: group, input: { day_basis: 'DAYS_30', proration: null, joiner_difference: 'OWN_LINES', paid_leave_difference: null, salary_change_in_month: null, expected_version: 0 } }]);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('the days of annual leave are chosen apart from those before joining (S7 b)', async () => {
    const api = setup();
    const store = calcSettingsOf(api.db);
    const { user } = api.show(OFFICER);
    await table();
    const drawer = await drawerOf(user);
    await user.click((await leaveIn(drawer)).getByRole('radio', { name: 'في عمود مستقل' }));
    expect((await joinerIn(drawer)).getByRole('radio', { name: 'ضمن الراتب الأساسي والبدلات' })).toBeChecked();
    await user.click(drawer.getByRole('button', { name: 'حفظ التغييرات' }));
    await waitFor(() => expect(store.saved.map(({ input }) => input)).toEqual([{ day_basis: null, proration: null, joiner_difference: null, paid_leave_difference: 'OWN_LINES', salary_change_in_month: null, expected_version: 0 }]));
  });

  it('what a raise inside the month pays is chosen beside them, and says that it changes the pay (S7 c)', async () => {
    const api = setup();
    const store = calcSettingsOf(api.db);
    const { user } = api.show(OFFICER);
    await table();
    const drawer = await drawerOf(user);
    const raise = within(await drawer.findByRole('group', { name: 'تغيير الراتب خلال الشهر' }));
    expect(raise.getByRole('radio', { name: 'الشهر كله بالراتب الجديد' })).toBeChecked();
    expect(raise.getByText(/هذا الاختيار يغيّر ما يُدفع/)).toBeVisible();
    expect((await joinerIn(drawer)).getByText('لا يغيّر الإجمالي ولا الخصومات ولا الصافي.')).toBeVisible();
    await user.click(raise.getByRole('radio', { name: 'من يوم التغيير' }));
    await user.click(drawer.getByRole('button', { name: 'حفظ التغييرات' }));
    await waitFor(() => expect(store.saved.map(({ input }) => input.salary_change_in_month)).toEqual(['FROM_ITS_DAY']));
  });

  it('the standard table does not touch the setting of the group, and says that the choice was not saved', async () => {
    const api = setup();
    const { user } = api.show(OFFICER);
    await table();
    const drawer = await drawerOf(user);
    await user.click(await (await joinerIn(drawer)).findByRole('radio', { name: 'في عمود مستقل' }));
    await user.click(drawer.getByRole('button', { name: 'العودة للجدول الافتراضي' }));
    expect(await screen.findByText(DROPPED)).toBeVisible();
    expect(calcSettingsOf(api.db).saved).toEqual([]);
  });

  it('a choice whose part is hidden by the short table is not saved with it, and that is said', async () => {
    const api = setup();
    const { user } = api.show(OFFICER);
    await table();
    const drawer = await drawerOf(user);
    await user.click(await (await joinerIn(drawer)).findByRole('radio', { name: 'في عمود مستقل' }));
    await user.click(within(drawer.getByRole('group', { name: LAYOUT })).getAllByRole('radio')[1]!);
    expect(drawer.queryByRole('radio', { name: 'في عمود مستقل' })).toBeNull();
    await user.click(drawer.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await screen.findByText(DROPPED)).toBeVisible();
    expect(calcSettingsOf(api.db).saved).toEqual([]);
  });

  it('when the settings cannot be read before the save, nothing is sent and that is said', async () => {
    let fail = false;
    const api = setup({ extra: () => [http.get('*/v1/payroll/pay-groups/:id/calculation-settings', () => (fail ? HttpResponse.error() : undefined))] });
    const { user } = api.show(OFFICER);
    await table();
    const drawer = await drawerOf(user);
    await user.click(await (await joinerIn(drawer)).findByRole('radio', { name: 'في عمود مستقل' }));
    fail = true;
    await user.click(drawer.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await drawer.findByText(/^لم يُحفظ شيء: تعذّرت قراءة الإعدادات/)).toBeVisible();
    expect(calcSettingsOf(api.db).saved).toEqual([]);
  });

  it('a save without an answer keeps the drawer and says that it is not known', async () => {
    const api = setup({ extra: () => [http.put('*/v1/payroll/pay-groups/:id/calculation-settings', () => HttpResponse.error())] });
    const { user } = api.show(OFFICER);
    await table();
    const drawer = await drawerOf(user);
    await user.click(await (await joinerIn(drawer)).findByRole('radio', { name: 'في عمود مستقل' }));
    await user.click(drawer.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await drawer.findByText(/لا نعرف هل حُفظت إعدادات الفروق/)).toBeVisible();
    expect((await joinerIn(drawer)).getByRole('radio', { name: 'في عمود مستقل' })).toBeChecked();
    // Leaving it there does not turn "not known" into "not saved" (q1051-7).
    await user.click(drawer.getByRole('button', { name: 'العودة للجدول الافتراضي' }));
    expect(await screen.findByText(/^لم يصل رد على حفظ إعدادات الفروق، فلا نعرف هل حُفظت/)).toBeVisible();
    expect(screen.queryByText(DROPPED)).toBeNull();
  });

  it('after a lost answer every way out says so, and the old value can be saved (q1066-2)', async () => {
    let lose = true;
    const api = setup({
      extra: () => [
        http.put('*/v1/payroll/pay-groups/:id/calculation-settings', async ({ request, params }) => {
          if (!lose) return undefined;
          // Saved, and the answer is lost.
          calcSettingsOf(api.db).groups.set(String(params.id), { day_basis: null, proration: null, joiner_difference: null, ...((await request.clone().json()) as object) });
          return HttpResponse.error();
        }),
      ],
    });
    const NOT_KNOWN = /^لم يصل رد على حفظ إعدادات الفروق، فلا نعرف هل حُفظت/;
    const { user } = api.show(OFFICER);
    await table();
    const drawer = await drawerOf(user);
    await user.click(await (await joinerIn(drawer)).findByRole('radio', { name: 'في عمود مستقل' }));
    await user.click(drawer.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await drawer.findByText(/لا نعرف هل حُفظت إعدادات الفروق/)).toBeVisible();
    await user.click(drawer.getByRole('button', { name: 'إلغاء' }));
    expect(await screen.findByText(NOT_KNOWN)).toBeVisible();

    // The group has the new value now; lost once more on the way back, then the old one is sent and answered.
    const again = await drawerOf(user);
    await user.click(await (await joinerIn(again)).findByRole('radio', { name: 'ضمن الراتب الأساسي والبدلات' }));
    await user.click(again.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await again.findByText(/لا نعرف هل حُفظت إعدادات الفروق/)).toBeVisible();
    await waitFor(() => expect(again.getByRole('button', { name: 'حفظ التغييرات' })).toBeEnabled());
    lose = false;
    await user.click(again.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await screen.findByText(/^حُفظت إعدادات الفروق للمجموعة/)).toBeVisible();
    expect(screen.queryByText(NOT_KNOWN)).toBeNull();
    expect(calcSettingsOf(api.db).saved.map(({ input }) => input.joiner_difference)).toEqual(['IN_PAY']);
  });

  it('is not there for who may not change the settings of the group, and nothing is asked', async () => {
    let asked = 0;
    const api = setup({ extra: () => [http.get('*/v1/payroll/pay-groups/:id/calculation-settings', () => { asked += 1; return undefined; })] });
    const { user } = api.show(grantedPermissions(READ));
    await table();
    const drawer = await drawerOf(user);
    expect(drawer.queryByRole('button', FOLD)).toBeNull();
    expect(asked).toBe(0);
  });
});
