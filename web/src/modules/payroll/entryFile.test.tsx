import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_FILE_HEADER } from '@/mocks/entryFileHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from './PayrollRunPage';
import { payrollApi } from './payrollApi';
import { MAX_ENTRY_FILE } from './useEntryFile';
import { exportChoices, openEntries, openNotes, openUpload } from './run/runPageTestKit';

// The entries of a run from one Excel file (T-0170): template → check → save → calculate.
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]);
const FILE = '*/v1/payroll/runs/:runId/entries-excel';
const OPEN = 'رفع إضافات وخصومات';

const refusal = (status: number, code: string, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code, message: 'x', request_id: null, details } }, { status });

function setup(extra: RequestHandler[] = [], { calculated = false, permissions = HR, locale = 'ar' as 'ar' | 'en', count = 8 } = {}) {
  const people = createPeopleDb({ count });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  const paid = people.employees.filter((employee) => employee.legal_entity_id === run.legal_entity_id && employee.status === 'ACTIVE');
  const start = async () => {
    if (calculated) await payrollApi.calculate(client, run.id);
    return renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale });
  };
  /** A file whose rows start with the number of an employee of the run. */
  const file = (...rows: Array<[number | string, string]>) =>
    new File([[MOCK_FILE_HEADER, ...rows.map(([who, rest]) => `${typeof who === 'number' ? paid[who]!.employee_code : who},,${rest}`)].join('\n')], 'items.xlsx');
  return { db, run, paid, start, file };
}

type User = Awaited<ReturnType<ReturnType<typeof setup>['start']>>['user'];
const dialog = () => within(screen.getByRole('dialog'));
const pick = (user: User, file: File) => user.upload(screen.getByRole('dialog').querySelector<HTMLInputElement>('input[type="file"]')!, file);
async function openDialog(user: User) {
  await openUpload(user);
}

let files: string[];
beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  files = [];
  Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    files.push(this.download);
  });
});
afterEach(() => vi.restoreAllMocks());

describe('entries from one Excel file', () => {
  it('goes from the template to a calculated run, and says at every step what is saved', async () => {
    const { db, run, paid, start, file } = setup();
    const { user } = await start();
    await openDialog(user);
    expect(dialog().getByText(/لا يُحفظ شيء قبل أن تضغط زر الحفظ/)).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: 'تنزيل القالب' }));
    expect(await dialog().findByText(/نُزّل القالب\. املأه/)).toBeInTheDocument();
    expect(files).toEqual([`payroll-items-${run.month}-template.xlsx`]);

    await pick(user, file([0, 'إضافة,مكافأة نجاح,500,,'], [1, 'خصم,عجز الصندوق,150.5,,'], [2, 'وقت إضافي,,,90,'], ['X99', 'إضافة,مكافأة نجاح,1.234,,']));
    const ready = within(await dialog().findByRole('region', { name: '3 صفوف جاهزة للحفظ' }));
    expect(ready.getByText(/^إضافات:/).parentElement).toHaveTextContent('إضافات: 500.00 ر.س · خصومات: 150.50 ر.س · عمل إضافي: 1:30 ساعة');
    expect(ready.getByText(paid[0]!.full_name_ar)).toBeInTheDocument();
    expect(ready.getAllByText(/اسم جديد/)).toHaveLength(2);
    const refused = within(dialog().getByRole('region', { name: 'صف واحد مرفوض' }));
    expect(refused.getByText('صف 5')).toBeInTheDocument();
    expect(refused.getByText('الرقم الوظيفي X99')).toBeInTheDocument();
    expect(refused.getByText('لا يوجد في هذا المسير موظف بهذا الرقم.')).toBeInTheDocument();
    expect(refused.getByText(/أكثر من خانتين/)).toBeInTheDocument();
    expect(dialog().getByText('لم يُحفظ شيء بعد.')).toBeInTheDocument();
    expect(dialog().getByRole('button', { name: 'أغلق دون حفظ' })).toBeInTheDocument();
    expect(db.entries).toHaveLength(0);

    await user.click(dialog().getByRole('button', { name: 'احفظ 3 صفوف جاهزة' }));
    expect(await dialog().findByText('حُفظت 3 بنود في المسير.')).toBeInTheDocument();
    expect(dialog().getByText(/الخطوة التالية: احسب المسير/)).toBeInTheDocument();
    expect(dialog().getByText('بقي صف واحد مرفوض لم يُحفظ.')).toBeInTheDocument();
    expect(dialog().queryByRole('button', { name: /^احفظ/ })).toBeNull();
    expect(db.entries).toHaveLength(3);
    await user.click(dialog().getByRole('button', { name: 'احسب المسير' }));
    await waitFor(() => expect(run.status).toBe('CALCULATED'));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('takes overtime in hours, and says in words what is wrong with a time (T-0226)', async () => {
    const { start, file } = setup();
    const { user } = await start();
    await openDialog(user);
    // Columns: kind, name, amount, minutes, note, hours.
    await pick(
      user,
      file([0, 'عمل إضافي,,,,,2:30'], [1, 'عمل إضافي,,,,,2.5'], [2, 'عمل إضافي,,,90,,1:30'], [0, 'خصم,عجز الصندوق,10,,,2'], [1, 'عمل إضافي,,,,,صباحًا'], [2, 'عمل إضافي,,,,,400']),
    );
    const ready = within(await dialog().findByRole('region', { name: 'صف واحد جاهز للحفظ' }));
    expect(ready.getByText(/عمل إضافي: 2:30 ساعة/)).toBeInTheDocument();
    for (const words of [/لا تكتب الساعات بالكسور/, /ساعات ودقائق معًا/, /الساعات للنوع/, /المدة غير مقروءة/, /أطول من المسموح/]) {
      expect(dialog().getByText(words)).toBeInTheDocument();
    }
  });

  it('is not inside a tab, and only for who may change an open run', async () => {
    const open = setup();
    const view = await open.start();
    expect(await screen.findByRole('button', { name: OPEN })).toBeInTheDocument();
    await openEntries(view.user);
    expect(screen.getByRole('button', { name: OPEN })).toBeInTheDocument();
    view.unmount();

    // Calculated, it stands in the table's menu, whose button says so.
    const calculated = await setup([], { calculated: true }).start();
    await screen.findByRole('button', { name: 'رفع وتصدير' });
    expect((await exportChoices(calculated.user))[0]).toBe(OPEN);
    calculated.unmount();

    const reader = await setup([], { calculated: true, permissions: READER }).start();
    await screen.findByRole('button', { name: 'تصدير' });
    expect(await exportChoices(reader.user)).not.toContain(OPEN);
    reader.unmount();

    const locked = setup([], { calculated: true });
    locked.run.status = 'LOCKED';
    const closed = renderScreen(<PayrollRunPage runId={locked.run.id} />, {
      client: createMockApiClient([...createPeopleHandlers(locked.db.people), ...createPayrollHandlers(locked.db)]),
      permissions: HR,
    });
    expect((await openNotes(closed.user)).getByText('لا يمكن تغيير شيء في هذا المسير الآن.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: OPEN })).toBeNull();
  });

  it('sends the bytes that were chosen at every step, and takes the corrected file after the save', async () => {
    const sent: string[] = [];
    const note = (path: string) =>
      http.post(path, async ({ request }) => {
        sent.push(await request.clone().text());
      });
    const { db, run, start, file } = setup([note(`${FILE}/check`), note(FILE), note(`${FILE}/refused`)], { calculated: true });
    const { user } = await start();
    await openDialog(user);
    const first = file([0, 'إضافة,مكافأة نجاح,500,,'], [1, 'إضافة,مكافأة نجاح,,,']);
    await pick(user, first);
    await user.click(await dialog().findByRole('button', { name: 'نزّل الصفوف المرفوضة' }));
    expect(await dialog().findByText('نُزّل ملف الصفوف المرفوضة.')).toBeInTheDocument();
    expect(files).toEqual([`payroll-items-${run.month}-refused.xlsx`]);
    await user.click(dialog().getByRole('button', { name: 'احفظ الصف الجاهز' }));
    await dialog().findByText('حُفظ بند واحد في المسير.');
    expect(sent).toHaveLength(3);
    expect(new Set(sent).size).toBe(1);
    expect(dialog().getByText(/أعد حساب المسير\. الصافي/)).toBeInTheDocument();

    // The whole file again, corrected: the saved row is not added twice.
    await pick(user, file([0, 'إضافة,مكافأة نجاح,500,,'], [1, 'إضافة,مكافأة نجاح,200,,']));
    expect(await dialog().findByRole('region', { name: 'صف واحد محفوظ من قبل' })).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: 'احفظ الصف الجاهز' }));
    await dialog().findByText('حُفظ بند واحد في المسير.');
    expect(db.entries).toHaveLength(2);
    // Closed without calculating: the page counts both files and the bar says what is missing.
    await user.click(dialog().getAllByRole('button', { name: 'إغلاق' })[0]!);
    expect(await screen.findByText('حُفظ بندان في المسير.')).toBeInTheDocument();
    expect(await screen.findByText('لم يُحسب بعد: بندان جديدان')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'رفع وتصدير' })).toHaveFocus();
  });

  it('has nothing to save when the whole file is in the run already, and warns about a second item of the same name', async () => {
    const { db, start, file } = setup();
    const { user } = await start();
    await openDialog(user);
    const same = () => file([0, 'إضافة,مكافأة نجاح,500,,']);
    await pick(user, same());
    await user.click(await dialog().findByRole('button', { name: 'احفظ الصف الجاهز' }));
    await dialog().findByText('حُفظ بند واحد في المسير.');
    await pick(user, same());
    expect(await dialog().findByText(/كل صفوف هذا الملف محفوظة في المسير من قبل/)).toBeInTheDocument();
    expect(dialog().queryByText('لم يُحفظ شيء بعد.')).toBeNull();
    expect(dialog().queryByRole('button', { name: /^احفظ/ })).toBeNull();
    await pick(user, file([0, 'إضافة,مكافأة نجاح,700,,']));
    expect(await dialog().findByText(/سيُضاف هذا بندًا آخر ولن يحل محله/)).toBeInTheDocument();
    expect(db.entries).toHaveLength(1);
  });

  it('warns at a row the system may take by itself as well, and saves it all the same (q1036-2)', async () => {
    const { db, start, file } = setup();
    const { user } = await start();
    await openDialog(user);
    await pick(user, file([0, 'خصم,غياب,50,,'], [1, 'خصم,خصم جزائي,20,,'], [2, 'خصم,عجز الصندوق,5,,'], ['X99', 'خصم,غياب,5,,']));
    await dialog().findByRole('region', { name: '3 صفوف جاهزة للحفظ' });
    // Each once: not at the plain row, and not at the one that is refused.
    expect(dialog().getAllByText(/^قد يخصم النظام الغياب بنفسه/)).toHaveLength(1);
    expect(dialog().getAllByText(/^قد يخصم النظام جزاء المخالفة المسجّلة بنفسه/)).toHaveLength(1);
    await user.click(dialog().getByRole('button', { name: 'احفظ 3 صفوف جاهزة' }));
    await dialog().findByText('حُفظت 3 بنود في المسير.');
    expect(db.entries).toHaveLength(3);
  });

  it('shows the rows again when the run changed after the check, and saves nothing', async () => {
    const { db, run, paid, start, file } = setup();
    const { user } = await start();
    await openDialog(user);
    await pick(user, file([0, 'إضافة,مكافأة نجاح,500,,'], [1, 'إضافة,مكافأة نجاح,200,,']));
    await dialog().findByRole('button', { name: 'احفظ الصفين الجاهزين' });
    // Somebody else enters the first one meanwhile.
    await payrollApi.addEntry(createMockApiClient(createPayrollHandlers(db)), run.id, { employee_id: paid[0]!.id, kind: 'ADDITION', name_ar: 'مكافأة نجاح', amount: 50_000 });
    await user.click(dialog().getByRole('button', { name: 'احفظ الصفين الجاهزين' }));
    expect(await dialog().findByText(/تغيّر المسير بعد فحص الملف، فلم تحفظ هذه المحاولة شيئًا/)).toBeInTheDocument();
    expect(db.entries).toHaveLength(1);
    await user.click(dialog().getByRole('button', { name: 'احفظ الصف الجاهز' }));
    await dialog().findByText('حُفظ بند واحد في المسير.');
    expect(db.entries).toHaveLength(2);
  });

  it('does not say whether a save without an answer went through, and never saves twice', async () => {
    let lose = true;
    const page = setup([
      http.post(FILE, async ({ request }) => {
        if (!lose) return undefined;
        lose = false;
        await payrollApi.saveEntryFile(
          createMockApiClient(createPayrollHandlers(page.db)),
          page.run.id,
          new URL(request.url).searchParams.get('check')!,
          await request.clone().arrayBuffer(),
        );
        return HttpResponse.error();
      }),
    ]);
    const { user } = await page.start();
    await openDialog(user);
    await pick(user, page.file([0, 'إضافة,مكافأة نجاح,500,,']));
    await user.click(await dialog().findByRole('button', { name: 'احفظ الصف الجاهز' }));
    expect(await dialog().findByText(/لا نعرف هل حُفظت البنود/)).toBeInTheDocument();
    expect(dialog().queryByText('لم يُحفظ شيء بعد.')).toBeNull();
    expect(dialog().queryByRole('button', { name: 'أغلق دون حفظ' })).toBeNull();
    await user.click(dialog().getByRole('button', { name: 'احفظ الصف الجاهز' }));
    expect(await dialog().findByText('بنود هذا الملف محفوظة في المسير، ولم يتكرر منها شيء.')).toBeInTheDocument();
    expect(page.db.entries).toHaveLength(1);
    // Leaving reads the items again: the page did not hear of them.
    await user.keyboard('{Escape}');
    expect(await screen.findByText('لم يُحسب بعد: بند جديد واحد')).toBeInTheDocument();
  });

  it('a lost save and then a changed run: says that the first try may have saved, and shows what it saved', async () => {
    let lose = true;
    const page = setup([
      http.post(FILE, async ({ request }) => {
        if (!lose) return undefined;
        lose = false;
        await payrollApi.saveEntryFile(
          createMockApiClient(createPayrollHandlers(page.db)),
          page.run.id,
          new URL(request.url).searchParams.get('check')!,
          await request.clone().arrayBuffer(),
        );
        // One of the two is deleted by somebody else before the second press.
        page.db.entries.pop();
        return HttpResponse.error();
      }),
    ]);
    const { user } = await page.start();
    await openDialog(user);
    await pick(user, page.file([0, 'إضافة,مكافأة نجاح,500,,'], [1, 'إضافة,مكافأة نجاح,200,,']));
    const save = await dialog().findByRole('button', { name: 'احفظ الصفين الجاهزين' });
    await user.click(save);
    await dialog().findByText(/لا نعرف هل حُفظت البنود/);
    await user.click(save);
    expect(await dialog().findByText(/لم يصل رد على محاولة الحفظ الأولى، وقد تكون حفظت بنودًا/)).toBeInTheDocument();
    expect(dialog().queryByText(/فلم تحفظ هذه المحاولة شيئًا/)).toBeNull();
    expect(dialog().getByRole('region', { name: 'صف واحد محفوظ من قبل' })).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: 'احفظ الصف الجاهز' }));
    await dialog().findByText('حُفظ بند واحد في المسير.');
    expect(page.db.entries).toHaveLength(2);
  });

  it('says how to write a deduction when the amount is negative, and a second equal item', async () => {
    const { start, file } = setup();
    const { user } = await start();
    await openDialog(user);
    await pick(user, file([0, 'إضافة,مكافأة نجاح,500,,'], [1, 'خصم,عجز الصندوق,-50,,']));
    expect(await dialog().findByText(/الخصم يُكتب بمبلغ موجب والنوع «خصم»/)).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: 'احفظ الصف الجاهز' }));
    await dialog().findByText('حُفظ بند واحد في المسير.');
    await pick(user, file([0, 'إضافة,مكافأة نجاح,500,,']));
    expect(await dialog().findByText(/فاكتب له ملاحظة مختلفة في الملف/)).toBeInTheDocument();
  });

  it('says what became of the file when the run closes meanwhile', async () => {
    const { db, run, start, file } = setup([], { calculated: true });
    const { user } = await start();
    await openDialog(user);
    await pick(user, file([0, 'إضافة,مكافأة نجاح,500,,']));
    const save = await dialog().findByRole('button', { name: 'احفظ الصف الجاهز' });
    run.status = 'REVIEWED';
    await user.click(save);
    expect(await dialog().findByText(/لم يُحفظ شيء من الملف/)).toBeInTheDocument();
    expect(dialog().queryByRole('button', { name: /احفظ|اختر/ })).toBeNull();
    await user.keyboard('{Escape}');
    // The page read the run again: nothing can be added any more.
    expect(await screen.findByRole('button', { name: 'تصدير' })).toHaveFocus();
    expect(screen.queryByRole('button', { name: OPEN })).toBeNull();
    expect(db.entries).toHaveLength(0);
  });

  it('keeps what was saved when the run closes after the save', async () => {
    const { run, start, file } = setup([], { calculated: true });
    const { user } = await start();
    await openDialog(user);
    await pick(user, file([0, 'إضافة,مكافأة نجاح,500,,'], [1, 'إضافة,مكافأة نجاح,,,']));
    await user.click(await dialog().findByRole('button', { name: 'احفظ الصف الجاهز' }));
    await dialog().findByText('حُفظ بند واحد في المسير.');
    run.status = 'REVIEWED';
    await user.click(dialog().getByRole('button', { name: 'نزّل الصفوف المرفوضة' }));
    expect(await dialog().findByText(/ما حُفظ قبل ذلك باقٍ فيه/)).toBeInTheDocument();
    expect(dialog().queryByText(/لم يُحفظ شيء/)).toBeNull();
  });

  it.each([
    ['not an Excel file', 'hello', /هذا ليس ملف إكسل/],
    ['an empty template', MOCK_FILE_HEADER, /لا يوجد في الملف صف مملوء/],
    ['missing columns', 'الرقم الوظيفي,اسم البند\n1,x', /أعمدة ناقصة: النوع، المبلغ\./],
    ['a column twice', `${MOCK_FILE_HEADER},ملاحظة\n1,,إضافة,x,5,,,`, /أعمدة مكررة: ملاحظة\./],
    ['too many rows', [MOCK_FILE_HEADER, ...Array.from({ length: 1001 }, () => '1,,إضافة,x,5,,')].join('\n'), /أكثر من 1000 صف/],
  ])('refuses the whole file: %s', async (_, content, text) => {
    const { start, file } = setup();
    const { user } = await start();
    await openDialog(user);
    await pick(user, new File([content], 'items.xlsx'));
    expect(await dialog().findByRole('alert')).toHaveTextContent(text);
    // Another file can be chosen at once.
    await pick(user, file([0, 'إضافة,مكافأة نجاح,500,,']));
    expect(await dialog().findByRole('region', { name: 'صف واحد جاهز للحفظ' })).toBeInTheDocument();
    expect(dialog().queryByRole('alert')).toBeNull();
  });

  it('does not send a file that is too large or cannot be read', async () => {
    const check = vi.fn(() => undefined);
    const { start } = setup([http.post(`${FILE}/check`, check)]);
    const { user } = await start();
    await openDialog(user);
    await pick(user, new File([new Uint8Array(MAX_ENTRY_FILE + 1)], 'items.xlsx'));
    expect(await dialog().findByRole('alert')).toHaveTextContent('حجم الملف أكبر من المسموح');
    const locked = new File(['x'], 'items.xlsx');
    locked.arrayBuffer = () => Promise.reject(new DOMException('locked', 'NotReadableError'));
    await pick(user, locked);
    await waitFor(() => expect(dialog().getByRole('alert')).toHaveTextContent('أغلقه في إكسل'));
    expect(check).not.toHaveBeenCalled();
  });

  it('checks the same file again after a lost answer, and says when the right is missing', async () => {
    let answers = 0;
    const { start, file } = setup([
      http.post(`${FILE}/check`, () => (++answers === 1 ? HttpResponse.error() : undefined)),
      http.get(`${FILE}/template`, () => refusal(403, 'FORBIDDEN')),
    ]);
    const { user } = await start();
    await openDialog(user);
    await user.click(dialog().getByRole('button', { name: 'تنزيل القالب' }));
    expect(await dialog().findByText(/صلاحية/)).toBeInTheDocument();
    expect(files).toEqual([]);
    await pick(user, file([0, 'إضافة,مكافأة نجاح,500,,']));
    await user.click(await dialog().findByRole('button', { name: 'افحص الملف مرة أخرى' }));
    expect(await dialog().findByRole('region', { name: 'صف واحد جاهز للحفظ' })).toBeInTheDocument();
  });

  it('opens a long list on demand, and speaks English', async () => {
    const { start, file } = setup([], { locale: 'en' });
    const { user } = await start();
    await openDialog(user);
    await pick(user, file(...Array.from({ length: 25 }, (_, n): [number, string] => [0, `addition,Success bonus,${n + 1},,`]), [1, 'addition,,5,,']));
    const ready = within(await dialog().findByRole('region', { name: '25 rows ready to save' }));
    expect(ready.getAllByRole('listitem')).toHaveLength(20);
    await user.click(ready.getByRole('button', { name: 'Show all rows (25)' }));
    expect(ready.getAllByRole('listitem')).toHaveLength(25);
    expect(dialog().getByText('Enter the item name.')).toBeInTheDocument();
    expect(dialog().getByRole('button', { name: 'Save 25 rows' })).toBeInTheDocument();
  });
});
