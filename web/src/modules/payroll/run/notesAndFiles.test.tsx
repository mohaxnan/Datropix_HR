import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { HttpResponse, type RequestHandler, http } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers, runSummaryOf } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { NOTE_WRITER, runNotesOf } from '@/mocks/runNotesMock';
import { leaveOut } from '@/mocks/salaryHoldsMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import { FilterDrawer } from './FilterDrawer';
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
    http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: NOTE_WRITER.id })),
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

describe('a note that is being written is never lost (q1041)', () => {
  const NOTES = '*/v1/payroll/runs/:run/employees/:employee/notes';
  const startNote = async (api: ReturnType<typeof setup>, text: string) => {
    const { user } = api.show();
    await table();
    await user.click(within(cellOf(api.slips()[0]!.employee_id, 'notes')).getByRole('button'));
    const drawer = within(await screen.findByRole('dialog', { name: 'ملاحظات' }));
    await user.click(await drawer.findByRole('button', { name: 'إضافة ملاحظة' }));
    const form = within(await screen.findByRole('dialog', { name: 'إضافة ملاحظة' }));
    await user.type(form.getByRole('textbox', { name: /الملاحظة/ }), text);
    return { user, drawer, form, save: () => user.click(form.getByRole('button', { name: 'حفظ' })) };
  };
  const stored = (api: ReturnType<typeof setup>) => (runNotesOf(api.db).notes.get(`${api.run.id} ${api.slips()[0]!.employee_id}`) ?? []).map(({ text }) => text);

  it('the run closes meanwhile: the text stays and the form says that nothing was saved (q1041-1)', async () => {
    let late = false;
    const api = setup([
      http.get(NOTES, async () => {
        if (late) await new Promise((resolve) => setTimeout(resolve, 300));
        return undefined;
      }),
    ]);
    const { form, save } = await startNote(api, 'نص طويل كتبته');
    api.run.status = 'APPROVED';
    late = true;
    const before = api.asked.filter(({ pathname }) => pathname.endsWith('/notes')).length;
    await save();
    expect(await form.findByRole('alert')).toHaveTextContent('لم يُحفظ شيء: لم يعد المسير مفتوحًا.');
    // The notes are read again because the run is another one now; during that and after it the form is there.
    await waitFor(() => expect(api.asked.filter(({ pathname }) => pathname.endsWith('/notes')).length).toBeGreaterThan(before + 1));
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(form.getByRole('textbox', { name: /الملاحظة/ })).toHaveValue('نص طويل كتبته');
    expect(form.getByRole('alert')).toBeVisible();
  });

  /** Saved, and the answer never arrives: once. */
  const losesAnswer = (api: () => ReturnType<typeof setup>, method: 'post' | 'patch') => {
    let lost = false;
    return http[method](method === 'post' ? NOTES : `${NOTES}/:note`, async ({ request }) => {
      if (lost) return undefined;
      lost = true;
      await fetchFrom(api(), request);
      return HttpResponse.error();
    });
  };
  const fetchFrom = async (api: ReturnType<typeof setup>, request: Request) => {
    const list = runNotesOf(api.db).notes;
    const key = `${api.run.id} ${api.slips()[0]!.employee_id}`;
    const { text } = (await request.clone().json()) as { text: string };
    const old = list.get(key) ?? [];
    if (request.method === 'PATCH') Object.assign(old[0]!, { text, version: old[0]!.version + 1 });
    else list.set(key, [{ id: 'b0000000-0000-4000-8000-0000000000f9', text, created_by: NOTE_WRITER, created_at: '2026-12-20T09:00:00Z', updated_by: null, updated_at: null, version: 1, may_change: true }, ...old]);
  };

  it('a lost answer is said, and saving again makes no second note (q1041-2)', async () => {
    const api: ReturnType<typeof setup> = setup([losesAnswer(() => api, 'post')]);
    const { drawer, form, save } = await startNote(api, 'مرة واحدة');
    await save();
    expect(await form.findByRole('alert')).toHaveTextContent('لا نعرف هل حُفظت الملاحظة');
    await save();
    expect(await drawer.findByText('أُضيفت الملاحظة.')).toBeVisible();
    expect(stored(api)).toEqual(['مرة واحدة']);
  });

  it('what is typed after a lost answer changes the saved note', async () => {
    const api: ReturnType<typeof setup> = setup([losesAnswer(() => api, 'post')]);
    const { user, form, save, drawer } = await startNote(api, 'الأول');
    await save();
    await form.findByRole('alert');
    await user.type(form.getByRole('textbox', { name: /الملاحظة/ }), ' والثاني');
    await save();
    expect(await drawer.findByText('الأول والثاني')).toBeVisible();
    expect(stored(api)).toEqual(['الأول والثاني']);
  });

  describe('two lost answers in a row (q1049-1)', () => {
    /** What becomes of each request in its turn: `saved` and `dropped` both get no answer. */
    const loses = (api: () => ReturnType<typeof setup>, ...turns: Array<'saved' | 'dropped'>) => {
      const answer = async ({ request }: { request: Request }) => {
        const turn = turns.shift();
        if (!turn) return undefined;
        if (turn === 'saved') await fetchFrom(api(), request);
        return HttpResponse.error();
      };
      return [http.post(NOTES, answer), http.patch(`${NOTES}/:note`, answer)];
    };
    it.each([
      ['both arrived', ['saved', 'saved']],
      ['the change after the saved note did not arrive', ['saved', 'dropped']],
      ['the first did not arrive', ['dropped', 'saved']],
      ['neither arrived', ['dropped', 'dropped']],
    ] as const)('%s: one note, with the last text', async (_, turns) => {
      const api: ReturnType<typeof setup> = setup(loses(() => api, ...turns));
      const { user, form, save, drawer } = await startNote(api, 'أ');
      const field = form.getByRole('textbox', { name: /الملاحظة/ });
      for (const more of [' ب', ' ج']) {
        await save();
        expect(await form.findByRole('alert')).toHaveTextContent('لا نعرف هل حُفظت الملاحظة');
        await user.type(field, more);
      }
      await save();
      expect(await drawer.findByText('أُضيفت الملاحظة.')).toBeVisible();
      expect(stored(api)).toEqual(['أ ب ج']);
    });
  });

  it('the same words of a colleague are not taken for the note that was sent (q1049-8)', async () => {
    let tries = 0;
    const api: ReturnType<typeof setup> = setup([
      http.post(NOTES, () => {
        tries += 1;
        if (tries > 1) return undefined;
        // The first try never arrives, and a colleague writes the same meanwhile.
        runNotesOf(api.db).notes.set(`${api.run.id} ${api.slips()[0]!.employee_id}`, [{ id: 'b0000000-0000-4000-8000-0000000000f7', text: 'راجعته', created_by: { ...NOTE_WRITER, id: 'colleague' }, created_at: '2026-12-20T09:00:00Z', updated_by: null, updated_at: null, version: 1, may_change: true }]);
        return HttpResponse.error();
      }),
    ]);
    const { user, form, save, drawer } = await startNote(api, 'راجعته');
    await save();
    await form.findByRole('alert');
    await user.type(form.getByRole('textbox', { name: /الملاحظة/ }), ' أمس');
    await save();
    expect(await drawer.findByText('أُضيفت الملاحظة.')).toBeVisible();
    expect(stored(api)).toEqual(['راجعته أمس', 'راجعته']);
  });

  it('a change whose answer was lost is not called the change of somebody else', async () => {
    const api: ReturnType<typeof setup> = setup([losesAnswer(() => api, 'patch')]);
    runNotesOf(api.db).notes.set(`${api.run.id} ${api.slips()[0]!.employee_id}`, [{ id: 'b0000000-0000-4000-8000-0000000000f1', text: 'قديم', created_by: null, created_at: '2026-12-20T09:00:00Z', updated_by: null, updated_at: null, version: 1, may_change: true }]);
    const { user } = api.show();
    await table();
    await user.click(within(cellOf(api.slips()[0]!.employee_id, 'notes')).getByRole('button'));
    const drawer = within(await screen.findByRole('dialog', { name: 'ملاحظات' }));
    await user.click(await drawer.findByRole('button', { name: /^تعديل/ }));
    const form = within(await screen.findByRole('dialog', { name: 'تعديل الملاحظة' }));
    await user.type(form.getByRole('textbox', { name: /الملاحظة/ }), ' وجديد');
    await user.click(form.getByRole('button', { name: 'حفظ' }));
    expect(await form.findByRole('alert')).toHaveTextContent('لا نعرف هل حُفظت الملاحظة');
    await user.click(form.getByRole('button', { name: 'حفظ' }));
    expect(await drawer.findByText('حُفظ التعديل.')).toBeVisible();
    expect(stored(api)).toEqual(['قديم وجديد']);
  });
});

describe('the figures of some people (q1041)', () => {
  const choose = async (user: ReturnType<ReturnType<typeof setup>['show']>['user']) => {
    await user.click(await screen.findByRole('button', { name: /^تصفية الملخص/ }));
    const drawer = within(await screen.findByRole('dialog', { name: 'لمن تُحسب أرقام الملخص؟' }));
    await user.click(drawer.getByRole('checkbox', { name: 'غير السعوديين' }));
    await user.click(drawer.getByRole('button', { name: 'تطبيق' }));
    await screen.findByText(/^الأرقام لعدد/);
  };
  const withForeigners = (api: ReturnType<typeof setup>, n: number) => {
    const ids = api.slips().slice(0, n).map(({ employee_id: id }) => id);
    for (const one of api.people.employees) one.nationality = ids.includes(one.id) ? 'EGY' : 'SAU';
  };

  it('the cost under them is called the cost of that part (q1041-3)', async () => {
    const api = setup();
    withForeigners(api, 3);
    const { user } = api.show();
    await table();
    await choose(user);
    expect(screen.getByText(/^هذه تكلفة من تشملهم التصفية ويُصرف لهم في هذا المسير، وعددهم 3\./)).toBeVisible();
    expect(screen.queryByText(/^هذه تكلفة 3 موظفين يُصرف لهم/)).toBeNull();
  });

  it('of a newer calculation than the table offer to read it again (q1041-4)', async () => {
    const api = setup([
      http.get('*/v1/payroll/runs/:run/summary', ({ request }) => (new URL(request.url).search ? HttpResponse.json({ ...runSummaryOf(api.db, api.run, api.slips(), () => true), calculated_at: '2031-01-01T00:00:00Z' }) : undefined)),
    ]);
    withForeigners(api, 3);
    const { user } = api.show();
    await table();
    expect(screen.queryByText(/^تغيّر حساب المسير منذ فتحت الصفحة/)).toBeNull();
    await choose(user);
    expect(screen.getByText(/^تغيّر حساب المسير منذ فتحت الصفحة/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'حدّث الأرقام' })).toBeVisible();
  });
});

it('a part of the filter with more than twelve choices has its own search', async () => {
  const many = Array.from({ length: 13 }, (_, n) => ({ value: `d${n}`, label: `قسم ${n}` }));
  const jobs = many.slice(0, 12).map(({ value }) => ({ value, label: `وظيفة ${value}` }));
  const { user } = renderScreen(<FilterDrawer filters={{}} options={{ department: many, jobTitle: jobs }} onFilters={() => {}} onClose={() => {}} />, { client: createMockApiClient([]) });
  await user.type(screen.getByRole('searchbox'), '12');
  expect(screen.getAllByRole('checkbox').filter((box) => (box as HTMLInputElement).name === 'filter-department')).toHaveLength(1);
  expect(screen.getAllByRole('checkbox').filter((box) => (box as HTMLInputElement).name === 'filter-jobTitle')).toHaveLength(12);
});

it('a long part shows its first ten, and whatever was chosen further down, until all are asked for', async () => {
  const many = Array.from({ length: 13 }, (_, n) => ({ value: `d${n}`, label: `قسم ${n}` }));
  const { user } = renderScreen(<FilterDrawer filters={{ department: ['d12'] }} options={{ department: many }} onFilters={() => {}} onClose={() => {}} />, { client: createMockApiClient([]) });
  expect(screen.getAllByRole('checkbox')).toHaveLength(11);
  expect(screen.getByRole('checkbox', { name: 'قسم 12' })).toBeChecked();
  await user.click(screen.getByRole('button', { name: 'عرض الكل (13)' }));
  expect(screen.getAllByRole('checkbox')).toHaveLength(13);
  // Ticked now and not yet applied, it counts as well, so it stays in sight (q1110-1).
  await user.click(screen.getByRole('checkbox', { name: 'قسم 11' }));
  await user.click(screen.getByRole('button', { name: 'عرض أول 10 فقط' }));
  expect(screen.getAllByRole('checkbox')).toHaveLength(12);
  expect(screen.getByRole('checkbox', { name: 'قسم 11' })).toBeChecked();
});

describe('the filter drawer with a limit (q1041-5)', () => {
  it('a choice that no longer fits is off, and it is said why', async () => {
    const onFilters = vi.fn();
    const departments = [{ value: 'a,b', label: 'قسمان باسم واحد' }, { value: 'c', label: 'ج' }, { value: 'd', label: 'د' }];
    const { user } = renderScreen(<FilterDrawer filters={{}} options={{ department: departments }} limit={3} onFilters={onFilters} onClose={() => {}} />, { client: createMockApiClient([]) });
    await user.click(screen.getByRole('checkbox', { name: 'قسمان باسم واحد' }));
    expect(screen.queryByText(/^بلغت الحد/)).toBeNull();
    await user.click(screen.getByRole('checkbox', { name: 'ج' }));
    expect(screen.getByText(/^بلغت الحد: 3/)).toBeVisible();
    expect(screen.getByRole('checkbox', { name: 'د' })).toBeDisabled();
    await user.click(screen.getByRole('checkbox', { name: 'ج' }));
    expect(screen.getByRole('checkbox', { name: 'د' })).toBeEnabled();
    await user.click(screen.getByRole('button', { name: 'تطبيق' }));
    expect(onFilters).toHaveBeenCalledWith({ department: ['a,b'] });
  });
});
