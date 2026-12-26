import { addDays, todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import * as XLSX from 'xlsx';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createScheduleDb, createScheduleHandlers } from '@/mocks/scheduleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { RosterPage } from './RosterPage';
import { MAX_ROSTER_FILE, draftedRange, fileRefusalOf, localRefusal, problemKeys, rejectedRows } from './rosterImportModel';
import type { RosterImportResult } from './scheduleTypes';

// The roster from one Excel file (T-0262 S2): template → choose → upload (drafts only) → rejected rows.
vi.setConfig({ testTimeout: 30_000 });

const TODAY = todayCivilDate();
const TOMORROW = addDays(TODAY, 1);
const ASSIGNER = [PERMISSION.employeeRead, PERMISSION.timeRosterRead, PERMISSION.timeRosterAssign, PERMISSION.timeShiftManage];
const OPEN = 'رفع من ملف إكسل';
const IMPORT = '*/v1/time/roster/import';

const failure = (code: string, details: Array<{ field: string; code: string }> = [], kind: ApiFailure['kind'] = 'error'): ApiFailure => ({
  kind,
  code,
  requestId: null,
  details,
});
const refusal = (status: number, code: string, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code, message: 'x', request_id: null, details } }, { status });

/** A real .xlsx with the template's headers and these rows. */
function xlsx(rows: unknown[][], headers: unknown[] = ['الرقم الوظيفي', 'التاريخ (مثل 2027-01-31)', 'النمط (الرمز أو الاسم، أو راحة)']): File {
  const book = XLSX.utils.book_new();
  XLSX.utils.book_append_sheet(book, XLSX.utils.aoa_to_sheet([headers, ...rows]), 'الجدول');
  return new File([XLSX.write(book, { type: 'array', bookType: 'xlsx' }) as ArrayBuffer], 'roster.xlsx');
}

function setup(extra: RequestHandler[] = [], { permissions = grantedPermissions([...ASSIGNER, PERMISSION.timeRosterPublish]), locale = 'ar' as 'ar' | 'en' } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createScheduleDb({ people });
  const client = createMockApiClient([...extra, ...createScheduleHandlers(db), ...createPeopleHandlers(people)]);
  const staff = db.employees.filter((employee) => employee.status === 'ACTIVE');
  return { db, staff, start: () => renderScreen(<RosterPage />, { client, permissions, locale }) };
}

type User = ReturnType<ReturnType<typeof setup>['start']>['user'];
const dialog = () => within(screen.getByRole('dialog'));
const pick = (user: User, file: File) => user.upload(screen.getByRole('dialog').querySelector<HTMLInputElement>('input[type="file"]')!, file);
async function openDialog(user: User) {
  await user.click(await screen.findByRole('button', { name: OPEN }));
  return screen.findByRole('dialog', { name: 'رفع الجدول من ملف إكسل' });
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

describe('roster import model', () => {
  it('reads the refusal of the file as a whole, and leaves the rest to the common message', () => {
    expect(fileRefusalOf(failure('UNSUPPORTED_MEDIA_TYPE', [{ field: 'file', code: 'MACROS_NOT_ALLOWED' }]))).toEqual({ code: 'MACROS_NOT_ALLOWED', columns: [] });
    expect(fileRefusalOf(failure('PAYLOAD_TOO_LARGE'))).toEqual({ code: 'TOO_LARGE', columns: [] });
    expect(fileRefusalOf(failure('UNSUPPORTED_MEDIA_TYPE'))).toEqual({ code: 'NOT_XLSX', columns: [] });
    expect(
      fileRefusalOf(failure('VALIDATION_FAILED', [{ field: 'file', code: 'MISSING_COLUMNS' }, { field: 'date', code: 'MISSING_COLUMN' }, { field: 'pattern', code: 'MISSING_COLUMN' }])),
    ).toEqual({ code: 'MISSING_COLUMNS', columns: ['date', 'pattern'] });
    // An unknown code of the file still gets a sentence.
    expect(fileRefusalOf(failure('VALIDATION_FAILED', [{ field: 'file', code: 'SOMETHING_NEW' }]))?.code).toBe('NOT_XLSX');
    expect(fileRefusalOf(failure('FORBIDDEN', [], 'denied'))).toBeNull();
    expect(fileRefusalOf(failure('NETWORK'))).toBeNull();
  });

  it('refuses a file over 2 MiB before it is sent', () => {
    expect(localRefusal(MAX_ROSTER_FILE)).toBeNull();
    expect(localRefusal(MAX_ROSTER_FILE + 1)).toEqual({ code: 'TOO_LARGE', columns: [] });
  });

  it('finds the drafted days and the rejected rows', () => {
    const row = (n: number, status: 'DRAFTED' | 'REJECTED', date: string | null) => ({
      row: n,
      status,
      employee_code: 'E1',
      employee_id: null,
      date,
      shift_id: null,
      rest_day: false,
      assignment_id: null,
      problems: status === 'REJECTED' ? [{ field: 'date', code: 'PAST_DATE' }] : [],
    });
    const result: RosterImportResult = { drafted: 2, rejected: 1, replaced: 0, rows: [row(2, 'DRAFTED', '2027-02-03'), row(3, 'REJECTED', null), row(4, 'DRAFTED', '2027-01-31')] };
    expect(draftedRange(result)).toEqual({ from: '2027-01-31', to: '2027-02-03' });
    expect(rejectedRows(result).map((one) => one.row)).toEqual([3]);
    expect(draftedRange({ ...result, rows: [row(3, 'REJECTED', null)] })).toBeNull();
    expect(problemKeys({ field: 'date', code: 'PAST_DATE' })[0]).toBe('rosterImport.problem.date.PAST_DATE');
  });
});

describe('roster from one Excel file', () => {
  it('goes from the template to drafts on the roster, publishes nothing, and gives the rejected rows as a file', async () => {
    const { db, staff, start } = setup();
    const published = db.assignments.filter((item) => item.status === 'PUBLISHED').length;
    const drafted = db.assignments.filter((item) => item.status === 'DRAFT').length;
    const { user } = start();
    const found = await openDialog(user);
    expect(within(found).getByText(/الأيام الماضية تُرفض/)).toBeInTheDocument();
    expect(within(found).getByText(/ولا يُنشر شيء من هنا/)).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: 'نزّل النموذج' }));
    expect(await dialog().findByText('نُزّل النموذج. املأه ثم اختره هنا.')).toBeInTheDocument();
    expect(files).toEqual(['roster-template.xlsx']);

    await pick(
      user,
      xlsx([
        [staff[0]!.employee_code, TOMORROW, 'OFFICE'],
        [staff[1]!.employee_code, TOMORROW.replaceAll('-', '/'), 'راحة'],
        [staff[2]!.employee_code, addDays(TODAY, -1), 'OFFICE'],
        ['X-999', TOMORROW, 'OFFICE'],
        [staff[3]!.employee_code, TOMORROW, 'NO-SUCH'],
      ]),
    );
    expect(dialog().getByText('roster.xlsx')).toBeInTheDocument();
    // Choosing writes nothing: only the upload button does.
    expect(db.assignments.filter((item) => item.status === 'DRAFT')).toHaveLength(drafted);
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف' }));

    expect(await dialog().findByText('كُتبت مسودتان في الجدول.')).toBeInTheDocument();
    expect(dialog().getByText('لم يُنشر شيء.')).toBeInTheDocument();
    expect(dialog().getByText(/راجعها في الجدول ثم انشرها من «مراجعة ونشر»/)).toBeInTheDocument();
    const rejected = within(dialog().getByRole('region', { name: '3 صفوف مرفوضة' }));
    expect(rejected.getByText('صف 4')).toBeInTheDocument();
    expect(rejected.getByText('التاريخ مضى. الملف لليوم وما بعده فقط.')).toBeInTheDocument();
    expect(rejected.getByText('X-999')).toBeInTheDocument();
    expect(rejected.getByText('لا يوجد موظف بهذا الرقم ضمن صلاحيتك.')).toBeInTheDocument();
    expect(rejected.getByText('لا يوجد نمط فعّال بهذا الرمز أو الاسم.')).toBeInTheDocument();

    const drafts = db.assignments.filter((item) => item.status === 'DRAFT' && item.effective_from === TOMORROW && item.effective_to === TOMORROW);
    expect(drafts.map((item) => item.rest_day).sort()).toEqual([false, true]);
    expect(db.assignments.filter((item) => item.status === 'PUBLISHED')).toHaveLength(published);

    await user.click(rejected.getByRole('button', { name: 'نزّل الصفوف المرفوضة' }));
    expect(await dialog().findByText(/نُزّل ملف الصفوف المرفوضة/)).toBeInTheDocument();
    expect(files).toEqual(['roster-template.xlsx', 'roster-rejected.xlsx']);

    await user.click(dialog().getByRole('button', { name: 'اعرض المسودات في الجدول' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(await screen.findByText('مسودات الملف في الجدول الآن. لا تُطبَّق حتى تُنشر.')).toBeInTheDocument();
  });

  it('replaces its own one-day drafts when the same file is uploaded again', async () => {
    const { db, staff, start } = setup();
    const { user } = start();
    await openDialog(user);
    const file = xlsx([[staff[0]!.employee_code, TOMORROW, 'OFFICE']]);
    await pick(user, file);
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف' }));
    expect(await dialog().findByText('كُتبت مسودة واحدة في الجدول.')).toBeInTheDocument();
    await user.click(dialog().getByRole('button', { name: 'ارفع ملفاً آخر' }));
    await pick(user, file);
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف' }));
    expect(await dialog().findByText('منها مسودة واحدة حلّت محل مسودة سابقة لليوم نفسه.')).toBeInTheDocument();
    expect(db.assignments.filter((item) => item.employee_id === staff[0]!.id && item.status === 'DRAFT' && item.effective_from === TOMORROW)).toHaveLength(1);
  });

  it.each([
    [415, 'UNSUPPORTED_MEDIA_TYPE', 'NOT_XLSX', /هذا الملف ليس ملف إكسل \(\.xlsx\)، مهما كان اسمه/],
    [415, 'UNSUPPORTED_MEDIA_TYPE', 'MACROS_NOT_ALLOWED', /في الملف وحدات ماكرو أو كائنات مضمّنة، فلا يُقبل/],
    [413, 'PAYLOAD_TOO_LARGE', 'TOO_LARGE', /الملف أكبر من المسموح \(2 ميجابايت\)/],
  ])('says in words why a %i %s file is refused', async (status, code, detail, words) => {
    const { db, staff, start } = setup([http.post(IMPORT, () => refusal(status, code, [{ field: 'file', code: detail }]))]);
    const drafted = db.assignments.filter((item) => item.status === 'DRAFT').length;
    const { user } = start();
    await openDialog(user);
    await pick(user, xlsx([[staff[0]!.employee_code, TOMORROW, 'OFFICE']]));
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف' }));
    expect(await dialog().findByRole('alert')).toHaveTextContent(words);
    expect(db.assignments.filter((item) => item.status === 'DRAFT')).toHaveLength(drafted);
  });

  it('says plainly when the account may not upload (403)', async () => {
    const { staff, start } = setup([http.post(IMPORT, () => refusal(403, 'FORBIDDEN'))]);
    const { user } = start();
    await openDialog(user);
    await pick(user, xlsx([[staff[0]!.employee_code, TOMORROW, 'OFFICE']]));
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف' }));
    expect(await dialog().findByRole('alert')).toHaveTextContent('ليست لديك صلاحية رفع الجدول من ملف.');
  });

  it('refuses, like the server, a file that is not a workbook and one without the columns', async () => {
    const { start } = setup();
    const { user } = start();
    await openDialog(user);
    await pick(user, new File(['employee,date,pattern\nE1,2027-01-31,OFFICE'], 'roster.xlsx'));
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف' }));
    expect(await dialog().findByRole('alert')).toHaveTextContent(/ليس ملف إكسل/);
    await pick(user, xlsx([['E1', TOMORROW]], ['الموظف', 'something']));
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف' }));
    expect(await dialog().findByRole('alert')).toHaveTextContent('ينقص الملف أعمدة: التاريخ، النمط. استخدم النموذج.');
  });

  it('refuses, like the server, a workbook with a macro part', async () => {
    const { start } = setup();
    const { user } = start();
    await openDialog(user);
    const book = XLSX.utils.book_new();
    XLSX.utils.book_append_sheet(book, XLSX.utils.aoa_to_sheet([['x']]), 'S');
    book.vbaraw = new Uint8Array([0xd0, 0xcf, 0x11, 0xe0]);
    const bytes = XLSX.write(book, { type: 'array', bookType: 'xlsm', bookVBA: true }) as ArrayBuffer;
    await pick(user, new File([bytes], 'roster.xlsx'));
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف' }));
    expect(await dialog().findByRole('alert')).toHaveTextContent(/وحدات ماكرو/);
  });

  it('asks to upload the same file again when no answer came, which is safe', async () => {
    const { staff, start } = setup([http.post(IMPORT, () => HttpResponse.error(), { once: true })]);
    const { user } = start();
    await openDialog(user);
    await pick(user, xlsx([[staff[0]!.employee_code, TOMORROW, 'OFFICE']]));
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف' }));
    expect(await dialog().findByRole('alert')).toHaveTextContent(/كل صف يحلّ محل مسودة يومه ولا يكررها/);
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف نفسه مرة أخرى' }));
    expect(await dialog().findByText('كُتبت مسودة واحدة في الجدول.')).toBeInTheDocument();
  });

  it('is offered only to who may assign schedules, and says who publishes when he may not', async () => {
    const reader = setup([], { permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.timeRosterRead]) });
    const view = reader.start();
    await screen.findByRole('heading', { name: 'جدول الدوام' });
    expect(screen.queryByRole('button', { name: OPEN })).toBeNull();
    view.unmount();

    const assigner = setup([], { permissions: grantedPermissions(ASSIGNER) });
    const { user } = assigner.start();
    await openDialog(user);
    await pick(user, xlsx([[assigner.staff[0]!.employee_code, TOMORROW, 'OFFICE']]));
    await user.click(dialog().getByRole('button', { name: 'ارفع الملف' }));
    expect(await dialog().findByText(/حتى ينشرها من له صلاحية نشر الجدول/)).toBeInTheDocument();
  });

  it('reads in English', async () => {
    const { staff, start } = setup([], { locale: 'en' });
    const { user } = start();
    await user.click(await screen.findByRole('button', { name: 'Upload from Excel' }));
    const found = await screen.findByRole('dialog', { name: 'Upload the roster from Excel' });
    expect(within(found).getByText(/Past days are rejected/)).toBeInTheDocument();
    await pick(user, xlsx([[staff[0]!.employee_code, addDays(TODAY, -2), 'OFFICE']]));
    await user.click(dialog().getByRole('button', { name: 'Upload the file' }));
    expect(await dialog().findByText('No draft was written from this file.')).toBeInTheDocument();
    expect(dialog().getByRole('region', { name: '1 rejected row' })).toHaveTextContent('The date has passed. The file is for today onwards only.');
  });
});
