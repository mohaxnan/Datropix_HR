import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { HttpResponse, type RequestHandler, http } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers, runSummaryOf } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { runNotesOf } from '@/mocks/runNotesMock';
import { leaveOut } from '@/mocks/salaryHoldsMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import { exportChoices, exportTable, filterBy, openFilters } from './runPageTestKit';

// Notes on the people of a run, the table and the notes as files, the filter by bank and the figures' own filter (T-0280 S5, part 4).
vi.setConfig({ testTimeout: 40_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.payrollRunExport]);
const NO_FILES = grantedPermissions([PERMISSION.payrollRunRead]);

function setup(first: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  calculate(db, run);
  const asked: URL[] = [];
  const bodies: Array<{ path: string; body: unknown }> = [];
  const client = createMockApiClient([
    http.all('*', async ({ request }) => {
      const url = new URL(request.url);
      asked.push(url);
      if (/\/table\//.test(url.pathname)) bodies.push({ path: url.pathname, body: await request.clone().json() });
      return undefined;
    }),
    ...first,
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(db),
  ]);
  const slips = () => db.payslips.get(run.id)!;
  const person = (id: string) => people.employees.find((one) => one.id === id)!;
  return { db, people, run, slips, person, asked, bodies, show: (permissions = HR, locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }) };
}
const table = () => screen.findByRole('table', { name: /رواتب الموظفين في هذا المسير|Salaries of the employees/ });
const shownPeople = () => [...document.querySelectorAll('tr[data-employee]')].map((row) => row.getAttribute('data-employee')!);
const cellOf = (id: string, column: string) => {
  const heads = [...document.querySelectorAll('[data-column]')].map((head) => head.getAttribute('data-column'));
  return document.querySelector(`tr[data-employee="${id}"]`)!.children[heads.indexOf(column) + 1] as HTMLElement;
};
const refuse = (status: number, field: string, code: string) => () =>
  HttpResponse.json({ error: { code: status === 400 ? 'VALIDATION_FAILED' : status === 429 ? 'RATE_LIMITED' : 'CONFLICT', message: 'x', request_id: null, details: [{ field, code }] } }, { status });

let files: string[];
beforeEach(() => {
  window.localStorage.clear();
  window.history.replaceState(null, '', '/payroll/runs/x');
  files = [];
  Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    if (this.download) files.push(this.download);
  });
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('notes on a person of the run', () => {
  const openNotesOf = async (user: ReturnType<ReturnType<typeof setup>['show']>['user'], id: string) => {
    await user.click(within(cellOf(id, 'notes')).getByRole('button'));
    return within(await screen.findByRole('dialog', { name: 'ملاحظات' }));
  };

  it('is added, changed and deleted; the cell counts along', async () => {
    const api = setup();
    const [first] = api.slips();
    const { user } = api.show();
    await table();
    const drawer = await openNotesOf(user, first!.employee_id);
    await user.click(await drawer.findByRole('button', { name: 'إضافة ملاحظة' }));
    let form = within(await screen.findByRole('dialog', { name: 'إضافة ملاحظة' }));
    await user.click(form.getByRole('button', { name: 'حفظ' }));
    expect(form.getByText('اكتب الملاحظة.')).toBeVisible();
    await user.type(form.getByRole('textbox', { name: /الملاحظة/ }), 'ننتظر ورقة البنك');
    await user.click(form.getByRole('button', { name: 'حفظ' }));
    expect(await drawer.findByText('ننتظر ورقة البنك')).toBeVisible();
    expect(drawer.getByText('أُضيفت الملاحظة.')).toBeVisible();
    await waitFor(() => expect(cellOf(first!.employee_id, 'notes')).toHaveTextContent('ملاحظة واحدة'));

    await user.click(drawer.getByRole('button', { name: /^تعديل/ }));
    form = within(await screen.findByRole('dialog', { name: 'تعديل الملاحظة' }));
    await user.type(form.getByRole('textbox', { name: /الملاحظة/ }), ' الجديدة');
    await user.click(form.getByRole('button', { name: 'حفظ' }));
    expect(await drawer.findByText('ننتظر ورقة البنك الجديدة')).toBeVisible();
    expect(drawer.getByText(/^عدّلها/)).toBeVisible();

    await user.click(drawer.getByRole('button', { name: /^حذف/ }));
    await user.click(within(await screen.findByRole('dialog', { name: 'حذف الملاحظة؟' })).getByRole('button', { name: 'حذف' }));
    expect(await drawer.findByText('لا ملاحظات عليه في هذا المسير.')).toBeVisible();
    await waitFor(() => expect(within(cellOf(first!.employee_id, 'notes')).getByRole('button', { name: 'إضافة ملاحظة', hidden: true })).toBeInTheDocument());
  });

  it('of one person do not stand under the name of the next', async () => {
    const api = setup();
    const [first, second] = api.slips();
    const store = runNotesOf(api.db);
    store.notes.set(`${api.run.id} ${first!.employee_id}`, [{ id: 'b0000000-0000-4000-8000-0000000000f1', text: 'عن الأول', created_by: null, created_at: '2026-12-20T09:00:00Z', updated_by: null, updated_at: null, version: 1, may_change: true }]);
    const { user } = api.show();
    await table();
    const drawer = await openNotesOf(user, first!.employee_id);
    expect(await drawer.findByText('عن الأول')).toBeVisible();
    expect(drawer.getByText('مستخدم بلا ملف موظف')).toBeVisible();
    await user.click(drawer.getByRole('button', { name: 'الموظف التالي' }));
    expect(drawer.getByText(api.person(second!.employee_id).full_name_ar)).toBeVisible();
    expect(drawer.queryByText('عن الأول')).toBeNull();
  });

  it('changed by somebody else meanwhile: nothing is saved over it, and closing shows the text as it is', async () => {
    const api = setup();
    const [first] = api.slips();
    const note = { id: 'b0000000-0000-4000-8000-0000000000f1', text: 'قديم', created_by: null, created_at: '2026-12-20T09:00:00Z', updated_by: null, updated_at: null, version: 1, may_change: true };
    runNotesOf(api.db).notes.set(`${api.run.id} ${first!.employee_id}`, [note]);
    const { user } = api.show();
    await table();
    const drawer = await openNotesOf(user, first!.employee_id);
    await user.click(await drawer.findByRole('button', { name: /^تعديل/ }));
    Object.assign(note, { text: 'نص غيره', version: 2 });
    const form = within(await screen.findByRole('dialog', { name: 'تعديل الملاحظة' }));
    await user.type(form.getByRole('textbox', { name: /الملاحظة/ }), ' مني');
    await user.click(form.getByRole('button', { name: 'حفظ' }));
    expect(await form.findByRole('alert')).toHaveTextContent('غيّر شخص آخر هذه الملاحظة');
    expect(note.text).toBe('نص غيره');
  });

  it('in a closed run are read only, and a cell without any opens nothing', async () => {
    const api = setup();
    const [first, second] = api.slips();
    runNotesOf(api.db).notes.set(`${api.run.id} ${first!.employee_id}`, [{ id: 'b0000000-0000-4000-8000-0000000000f1', text: 'للقراءة', created_by: null, created_at: '2026-12-20T09:00:00Z', updated_by: null, updated_at: null, version: 1, may_change: true }]);
    api.run.status = 'APPROVED';
    const { user } = api.show();
    await table();
    expect(within(cellOf(second!.employee_id, 'notes')).queryByRole('button')).toBeNull();
    const drawer = await openNotesOf(user, first!.employee_id);
    expect(await drawer.findByText('للقراءة')).toBeVisible();
    expect(drawer.queryByRole('button', { name: 'إضافة ملاحظة' })).toBeNull();
    expect(drawer.queryByRole('button', { name: /^(تعديل|حذف)/ })).toBeNull();
  });

  it('on the reader himself are not shown to him', async () => {
    const api = setup();
    const [first] = api.slips();
    runNotesOf(api.db).own = first!.employee_id;
    const { user } = api.show();
    await table();
    const drawer = await openNotesOf(user, first!.employee_id);
    expect(await drawer.findByText('لا تظهر لك الملاحظات المكتوبة عنك.')).toBeVisible();
  });
});

describe('the table and the notes as files', () => {
  it('the PDF has the same people and columns as the Excel file', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    await exportTable(user, /^ملف إكسل للمسير كله/);
    await waitFor(() => expect(files).toHaveLength(1));
    await exportTable(user, /^ملف PDF للمسير كله/);
    await waitFor(() => expect(files).toHaveLength(2));
    expect(files[1]).toBe(files[0]!.replace('.xlsx', '.pdf'));
    expect(api.bodies.map(({ path }) => path.split('/').at(-1))).toEqual(['xlsx', 'pdf']);
    expect(api.bodies[1]!.body).toEqual(api.bodies[0]!.body);
  });

  it.each([
    ['too large for a PDF', 400, 'columns', 'TOO_MANY_TO_PRINT', /نزّل ملف إكسل/],
    ['another file is being made', 429, 'employee_ids', 'BUSY', /يُجهَّز ملف آخر للشركة/],
  ])('%s: it is said, and no file comes', async (_, status, field, code, words) => {
    const api = setup([http.post('*/v1/payroll/runs/:run/table/pdf', refuse(status, field, code))]);
    const { user } = api.show();
    await table();
    await exportTable(user, /^ملف PDF للمسير كله/);
    expect(await screen.findByText(words)).toBeVisible();
    expect(files).toEqual([]);
  });

  it('the notes come as Excel and PDF, and too many of them are said', async () => {
    const api = setup([http.get('*/v1/payroll/runs/:run/notes/pdf', refuse(409, 'notes', 'TOO_MANY'))]);
    const { user } = api.show();
    await table();
    await exportTable(user, /^ملف إكسل بالملاحظات/);
    expect(await screen.findByText('نُزّل ملف الملاحظات.')).toBeVisible();
    expect(files).toEqual([`payroll-notes-${api.run.month}.xlsx`]);
    await exportTable(user, /^ملف PDF بالملاحظات/);
    expect(await screen.findByText(/الملاحظات أكثر مما يتسع له/)).toBeVisible();
    expect(files).toHaveLength(1);
  });

  it('a server without notes has neither the column nor their files', async () => {
    const api = setup([
      http.get('*/v1/payroll/runs/:run/columns', async ({ request }) => {
        const answer = await createMockApiClient(createPayrollHandlers(api.db)).GET('/v1/payroll/runs/{run_id}/columns', { params: { path: { run_id: new URL(request.url).pathname.split('/').at(-2)! } } });
        return HttpResponse.json({ ...answer.data!, rows: answer.data!.rows!.map((row) => ({ ...row, note_count: undefined })) });
      }),
    ]);
    const { user } = api.show();
    await table();
    expect(document.querySelector('[data-column="notes"]')).toBeNull();
    expect(await exportChoices(user)).not.toContain('تصدير الملاحظات');
  });
});

describe('the filter by bank', () => {
  it('shows who is paid to the bank; who has none known is a choice of his own', async () => {
    const api = setup();
    const [first, second, ...rest] = api.slips().map((slip) => api.person(slip.employee_id));
    first!.iban = 'SA0380000000608010167519';
    second!.iban = 'SA4420000001234567891234';
    for (const one of rest) one.iban = null;
    const { user } = api.show();
    await table();
    await filterBy(user, 'مصرف الراجحي');
    await waitFor(() => expect(shownPeople()).toEqual([first!.id]));
    const drawer = await openFilters(user);
    await user.click(drawer.getByRole('checkbox', { name: 'مصرف الراجحي' }));
    await user.click(drawer.getByRole('checkbox', { name: 'بلا بنك معروف' }));
    await user.click(drawer.getByRole('button', { name: 'تطبيق' }));
    await waitFor(() => expect(shownPeople().sort()).toEqual(rest.map(({ id }) => id).sort()));
    // No number was asked for because of it.
    expect(api.asked.some((url) => url.searchParams.get('with_bank') === 'true')).toBe(true);
  });

  it('is neither asked for nor offered without the right to read the people', async () => {
    const api = setup();
    const { user } = api.show(NO_FILES);
    await table();
    const drawer = await openFilters(user);
    expect(drawer.queryByRole('group', { name: 'البنك' })).toBeNull();
    expect(api.asked.some((url) => url.searchParams.has('with_bank'))).toBe(false);
  });
});

describe("the figures' own filter", () => {
  const open = async (user: ReturnType<ReturnType<typeof setup>['show']>['user']) => {
    await user.click(await screen.findByRole('button', { name: /^تصفية الملخص/ }));
    return within(await screen.findByRole('dialog', { name: 'لمن تُحسب أرقام الملخص؟' }));
  };
  const tile = (key: string) => document.querySelector(`[data-tile="${key}"]`);

  it('asks the server for the sums of these people, says whom they are of, and leaves the table alone', async () => {
    const api = setup();
    const saudis = new Set(api.slips().filter((_, n) => n < 3).map(({ employee_id: id }) => id));
    for (const one of api.people.employees) one.nationality = saudis.has(one.id) ? 'SAU' : 'EGY';
    const { user } = api.show();
    await table();
    const whole = tile('cost')!.textContent;
    const rows = shownPeople();
    const drawer = await open(user);
    await user.click(drawer.getByRole('checkbox', { name: 'غير السعوديين' }));
    await user.click(drawer.getByRole('button', { name: 'تطبيق' }));
    const wanted = runSummaryOf(api.db, api.run, api.slips(), ({ employee_id: id }) => !saudis.has(id));
    expect(await screen.findByText(`الأرقام لعدد ${api.slips().length - 3} من أصل ${api.slips().length} في المسير.`)).toBeVisible();
    expect(tile('cost')).toHaveTextContent(formatSar(wanted.net_plus_employer!));
    expect(tile('cost')!.textContent).not.toBe(whole);
    expect(api.asked.filter((url) => url.pathname.endsWith('/summary')).at(-1)!.search).toBe('?nationality=NON_SAUDI');
    expect(shownPeople()).toEqual(rows);
    // The sums of a part are no sign that the run was calculated again.
    expect(screen.queryByText(/^تغيّر حساب المسير/)).toBeNull();

    await user.click(screen.getByRole('button', { name: 'أرقام المسير كله' }));
    await waitFor(() => expect(tile('cost')!.textContent).toBe(whole));
    expect(screen.getByRole('button', { name: 'تصفية الملخص' })).toHaveFocus();
  });

  it('asks for departments by their ids, and everything chosen counts together', async () => {
    const api = setup();
    const [first] = api.slips();
    const his = api.person(first!.employee_id);
    const unit = api.people.orgUnits.find(({ id }) => id === his.org_unit_id)!;
    const { user } = api.show();
    await table();
    const drawer = await open(user);
    await user.click(within(drawer.getByRole('group', { name: 'القسم' })).getByRole('checkbox', { name: unit.name_ar }));
    await user.click(within(drawer.getByRole('group', { name: 'طريقة الدفع' })).getAllByRole('checkbox')[0]!);
    await user.click(drawer.getByRole('button', { name: 'تطبيق' }));
    await screen.findByText(/^الأرقام لعدد/);
    const asked = api.asked.filter((url) => url.pathname.endsWith('/summary')).at(-1)!.searchParams;
    expect(asked.get('department_id')).toBe(unit.id);
    expect(asked.get('payment')).toMatch(/^(BANK_TRANSFER|NO_BANK_ACCOUNT|CASH)$/);
    expect(screen.getByText(new RegExp(unit.name_ar), { selector: '[data-figures-filter] *' })).toBeVisible();
  });

  it('says who of them is left out', async () => {
    const api = setup();
    for (const one of api.people.employees) one.nationality = 'EGY';
    leaveOut(api.db, api.run.id, api.slips()[1]!.employee_id, 'NO_CONTRACT');
    const { user } = api.show();
    await table();
    const drawer = await open(user);
    await user.click(drawer.getByRole('checkbox', { name: 'غير السعوديين' }));
    await user.click(drawer.getByRole('button', { name: 'تطبيق' }));
    await screen.findByText(/^الأرقام لعدد/);
    await user.click(screen.getByRole('button', { name: 'صافي الرواتب', pressed: false }));
    expect(screen.getByText('ضمن هذه الأرقام مبالغ من استُبعد منهم ولا يُصرف له، وعددهم 1.')).toBeVisible();
  });

  it('an answer that fails shows no figure of the whole run in its place', async () => {
    const api = setup([http.get('*/v1/payroll/runs/:run/summary', ({ request }) => (new URL(request.url).search ? refuse(500, 'x', 'INTERNAL')() : undefined))]);
    const { user } = api.show();
    await table();
    const drawer = await open(user);
    await user.click(within(drawer.getByRole('group', { name: 'طريقة الدفع' })).getAllByRole('checkbox')[0]!);
    await user.click(drawer.getByRole('button', { name: 'تطبيق' }));
    expect(await screen.findByText('تعذّر تحميل أرقام هؤلاء الموظفين.')).toBeVisible();
    expect(tile('cost')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'أرقام المسير كله' }));
    await waitFor(() => expect(tile('cost')).not.toBeNull());
  });

  it('is not offered to who may read only the totals', async () => {
    const api = setup([
      http.get('*/v1/payroll/runs/:run/summary', () => HttpResponse.json({ ...runSummaryOf(api.db, api.run, api.slips()), breakdown_withheld: true, by_item: [], by_payment_method: [], in_run: null, net_plus_employer: null, previous: null, change: null })),
    ]);
    api.show();
    await table();
    expect(screen.queryByRole('button', { name: /^تصفية الملخص/ })).toBeNull();
  });
});
