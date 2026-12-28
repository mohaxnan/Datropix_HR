import { act, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import * as XLSX from 'xlsx';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { syntheticIban } from '@/mocks/synthetic';
import { renderScreen } from '@/test/fakeApi';
import { EmployeesPage } from '../EmployeesPage';
import { FileUpdatePage } from './FileUpdatePage';
import { type FileUpdateColumn, type FileUpdateRow, offeredColumns } from './fileUpdateModel';

// Many employee files from one Excel file (T-0151 S2): export → fill in → check → save → rejected rows.
vi.setConfig({ testTimeout: 30_000 });

const P = PERMISSION;
const ALL = [P.employeeRead, P.employeeWrite, P.personalRead, P.personalWrite];
const PATH = '*/v1/people/employees/file-update';
const NEW_IBAN = syntheticIban('000000999910167519');

let blobs: Array<{ name: string; blob: Blob }>;
beforeEach(() => {
  window.history.replaceState(null, '', '/people/file-update');
  window.localStorage.clear();
  window.sessionStorage.clear();
  blobs = [];
  let last: Blob;
  Object.assign(URL, { createObjectURL: vi.fn((blob: Blob) => ((last = blob), 'blob:x')), revokeObjectURL: vi.fn() });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    if (this.download) blobs.push({ name: this.download, blob: last });
  });
});
afterEach(() => vi.restoreAllMocks());

function setup({ extra = [], codes = ALL, locale = 'en' }: { extra?: RequestHandler[]; codes?: string[]; locale?: 'ar' | 'en' } = {}) {
  const db = createPeopleDb({ count: 8 });
  const seen: URL[] = [];
  const spy = http.get(`${PATH}/export`, ({ request }) => void seen.push(new URL(request.url)));
  const client = createMockApiClient([spy, ...extra, ...createPeopleHandlers(db)]);
  const start = () => renderScreen(<FileUpdatePage />, { client, permissions: grantedPermissions(codes as Parameters<typeof grantedPermissions>[0]), locale });
  /** The exported file with some cells typed over: `{ E1001: { MOBILE: '…' } }`; only those rows are kept. */
  async function filled(columns: FileUpdateColumn[], typed: Record<string, Partial<Record<FileUpdateColumn, string>>>): Promise<File> {
    const answer = await client.GET('/v1/people/employees/file-update/export', { params: { query: { columns: columns.join(',') } }, parseAs: 'arrayBuffer' });
    const [header, ...rows] = cells(answer.data as unknown as ArrayBuffer);
    const kept = rows.filter((row) => typed[row[0]!]);
    // The file keeps its own order of columns: the test names them in that order.
    for (const row of kept) columns.forEach((code, index) => (row[index + 2] = typed[row[0]!]![code] ?? ''));
    return workbook([header!, ...kept]);
  }
  return { db, client, seen, start, filled };
}

const cells = (bytes: ArrayBuffer) => {
  const book = XLSX.read(bytes, { type: 'array' });
  return XLSX.utils.sheet_to_json<string[]>(book.Sheets[book.SheetNames[0]!]!, { header: 1, defval: '' });
};
function workbook(rows: unknown[][]): File {
  const book = XLSX.utils.book_new();
  XLSX.utils.book_append_sheet(book, XLSX.utils.aoa_to_sheet(rows), 'تحديث الملفات');
  return new File([XLSX.write(book, { type: 'array', bookType: 'xlsx' }) as ArrayBuffer], 'filled.xlsx');
}
type User = ReturnType<ReturnType<typeof setup>['start']>['user'];
async function check(user: User, file: File, button = 'Check the file') {
  await user.upload(document.querySelector<HTMLInputElement>('input[type="file"]')!, file);
  await user.click(await screen.findByRole('button', { name: button }));
}

describe('the columns offered', () => {
  it('are those the person may both see and change', () => {
    const none = { personalRead: false, personalWrite: false, employeeWrite: false, companyWide: false };
    expect(offeredColumns(none)).toEqual([]);
    expect(offeredColumns({ ...none, employeeWrite: true })).toEqual(['WORK_EMAIL', 'WORK_PHONE', 'WORK_PHONE_EXTENSION']);
    expect(offeredColumns({ ...none, employeeWrite: true, personalRead: true })).toContain('MOBILE');
    expect(offeredColumns({ ...none, employeeWrite: true, personalRead: true })).not.toContain('PERSONAL_EMAIL');
    expect(offeredColumns({ ...none, personalWrite: true })).toEqual([]);
    expect(offeredColumns({ ...none, employeeWrite: true, companyWide: true })).toContain('IBAN');
    expect(offeredColumns({ personalRead: true, personalWrite: true, employeeWrite: true, companyWide: true })).toHaveLength(21);
  });
});

describe('step 1: the file to fill in', () => {
  it('is reached from the list with its filters, and asks for the chosen columns and only the gaps', async () => {
    window.history.replaceState(null, '', '/people/employees?payment_details=MISSING');
    const { client, seen, start } = setup();
    const list = renderScreen(<EmployeesPage />, { client, permissions: grantedPermissions([P.employeeRead, P.employeeWrite]), locale: 'en' });
    expect(await screen.findByRole('link', { name: 'Update files from Excel' })).toHaveAttribute('href', '/people/file-update?payment_details=MISSING');
    list.unmount();

    window.history.replaceState(null, '', '/people/file-update?payment_details=MISSING');
    const { user } = start();
    expect(await screen.findByRole('radio', { name: 'The employee the filtered list shows (1 employee)' })).toBeChecked();
    await user.click(screen.getByRole('button', { name: 'Clear all: Work contact' }));
    await user.click(screen.getByRole('button', { name: 'Download the file' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Choose at least one column.');
    expect(seen).toHaveLength(0);

    await user.click(screen.getByRole('checkbox', { name: 'IBAN' }));
    await user.click(screen.getByRole('button', { name: 'Download the file' }));
    expect(await screen.findByText(/The file was downloaded/)).toBeInTheDocument();
    expect(Object.fromEntries(seen[0]!.searchParams)).toEqual({ payment_details: 'MISSING', columns: 'IBAN', lacking_only: 'true' });
    expect(blobs[0]!.name).toMatch(/^employee-file-update-.*\.xlsx$/);

    await user.click(screen.getByRole('radio', { name: 'All employees' }));
    await user.click(screen.getByRole('radio', { name: 'All of them, complete or not' }));
    await user.click(screen.getByRole('button', { name: 'Download the file' }));
    await waitFor(() => expect(seen).toHaveLength(2));
    expect(Object.fromEntries(seen[1]!.searchParams)).toEqual({ columns: 'IBAN', lacking_only: 'false' });
  });

  it('offers no pay column to a reader of only some employees, and words the refusals of the server', async () => {
    let answer: Response;
    const refuse = http.get(`${PATH}/export`, () => answer.clone());
    const { db, start } = setup({ extra: [refuse] });
    db.list.limited = true;
    const { user } = start();
    expect(await screen.findByRole('checkbox', { name: 'Mobile' })).toBeInTheDocument();
    expect(screen.queryByRole('checkbox', { name: 'IBAN' })).toBeNull();
    const body = (code: string, details: unknown) => ({ error: { code, message: 'x', request_id: null, details } });
    answer = HttpResponse.json(body('FORBIDDEN', [{ field: 'columns.WORK_EMAIL', code: 'NOT_ALLOWED' }]), { status: 403 });
    await user.click(screen.getByRole('button', { name: 'Download the file' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('You are not allowed to see these columns: Work email.');
    answer = HttpResponse.json(body('VALIDATION_FAILED', [{ field: 'file', code: 'TOO_MANY_ROWS' }]), { status: 400 });
    await user.click(screen.getByRole('button', { name: 'Download the file' }));
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('There are more than 1,000 employees'));
  });

  it('is denied without a right to change files', async () => {
    setup({ codes: [P.employeeRead, P.personalRead] }).start();
    expect(await screen.findByText("You don't have access to this page")).toBeInTheDocument();
  });
});

describe('steps 2 to 4: check, save, rejected rows', () => {
  it('shows old and new with pay apart, saves after the confirmation, and gives the rejected rows (Arabic)', async () => {
    const { db, start, filled } = setup({ locale: 'ar' });
    const [one, two, three, four] = db.employees;
    const before = { mobile: one!.mobile, iban: three!.iban };
    const file = await filled(['WORK_EMAIL', 'MOBILE', 'IBAN'], {
      [one!.employee_code]: { WORK_EMAIL: '-' },
      [two!.employee_code]: { MOBILE: '0555000111', IBAN: NEW_IBAN },
      [three!.employee_code]: { IBAN: 'SA0000000000000000000000' },
      [four!.employee_code]: {},
    });
    const { user } = start();
    expect(screen.getByText('الخلية الفارغة تُبقي القيمة كما هي، ولا تمسحها.')).toBeInTheDocument();
    expect(screen.getByText(/احذفها عند الانتهاء\.$/)).toBeInTheDocument();
    await check(user, file, 'افحص الملف');

    expect(await screen.findByText('ملفان سيتغيّران')).toBeInTheDocument();
    expect(screen.getByText('صف واحد بلا تغيير · صف واحد مرفوض')).toBeInTheDocument();
    const pay = screen.getByRole('region', { name: 'تغييرات صرف الراتب' });
    expect(within(pay).getAllByRole('listitem')).toHaveLength(1);
    expect(pay).toHaveTextContent(NEW_IBAN.slice(-4));
    expect(pay).not.toHaveTextContent(NEW_IBAN);
    expect(pay).not.toHaveTextContent('0555000111');
    const other = screen.getByRole('region', { name: 'تغييرات أخرى' });
    expect(within(other).getAllByRole('listitem')).toHaveLength(2);
    expect(other).toHaveTextContent('بعد الحفظ: يُمسح');
    expect(await within(other).findByText(two!.full_name_ar)).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'الصفوف المرفوضة' })).toHaveTextContent('الآيبان: الصيغة غير صحيحة.');
    expect(two!.mobile).not.toBe('0555000111');

    await user.click(screen.getByRole('button', { name: 'احفظ التغييرات في ملفين' }));
    const dialog = await screen.findByRole('dialog', { name: 'تغيير ملفي موظفين؟' });
    expect(dialog).toHaveTextContent('منها ملف واحد يتغيّر فيه أين يُصرف الراتب.');
    expect(dialog).toHaveTextContent('صف واحد مرفوض لن يُحفظ.');
    expect(dialog).toHaveTextContent('تُمسح قيمة واحدة.');
    expect(dialog).not.toHaveTextContent('من بيانات صرف الراتب');
    expect(two!.mobile).not.toBe('0555000111');
    await user.click(within(dialog).getByRole('button', { name: 'نعم، احفظ' }));

    expect(await screen.findByText('حُفظت التغييرات في ملفين.')).toBeInTheDocument();
    expect(two).toMatchObject({ mobile: '0555000111', iban: NEW_IBAN });
    expect({ mobile: one!.mobile, iban: three!.iban }).toEqual(before);
    expect(db.file.contacts.get(one!.id)?.work_email).toBeNull();
    expect(screen.queryByRole('button', { name: /احفظ التغييرات/ })).toBeNull();

    await user.click(screen.getByRole('button', { name: 'نزّل الصفوف المرفوضة' }));
    await screen.findByText(/^نُزّلت الصفوف المرفوضة\./);
    const rejected = cells(await blobs[0]!.blob.arrayBuffer());
    expect(rejected).toHaveLength(2);
    expect(rejected[1]![0]).toBe(three!.employee_code);

    // The same file again: nothing is written twice.
    await user.click(screen.getByRole('button', { name: 'أعد فحص الملف' }));
    expect(await screen.findByText('ليس في الملف تغيير يُحفظ.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /احفظ التغييرات/ })).toBeNull();
    // Nothing of the file is left in the browser.
    expect(JSON.stringify([{ ...window.localStorage }, { ...window.sessionStorage }])).not.toMatch(/0555000111|filled\.xlsx/);
  });

  it('an outdated row is refused, never written over; a column he may not change is named', async () => {
    const { db, start, filled } = setup();
    const [one, two] = db.employees;
    db.fileUpdate = { refused: ['IBAN'] };
    const file = await filled(['MOBILE', 'IBAN'], { [one!.employee_code]: { MOBILE: '0555000111' }, [two!.employee_code]: { IBAN: NEW_IBAN } });
    one!.mobile = '0555999999';
    const { user } = start();
    await check(user, file);
    const rejected = await screen.findByRole('region', { name: 'Rejected rows' });
    expect(rejected).toHaveTextContent("The employee's data changed after the download, so it was not written over.");
    expect(rejected).toHaveTextContent('download a new file for it from step 1');
    expect(rejected).toHaveTextContent('IBAN: you may not change it.');
    expect(screen.getByText(/The file has columns you may not change: IBAN\./)).toBeInTheDocument();
    expect(screen.getByText('0 files will change')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Save the changes/ })).toBeNull();
  });

  it('says when fewer files were saved than the preview showed', async () => {
    const { db, start, filled } = setup();
    const [one, two] = db.employees;
    const file = await filled(['MOBILE'], { [one!.employee_code]: { MOBILE: '0555000111' }, [two!.employee_code]: { MOBILE: '0555000222' } });
    const { user } = start();
    await check(user, file);
    await user.click(await screen.findByRole('button', { name: 'Save the changes of 2 files' }));
    one!.mobile = '0555999999';
    await user.click(await screen.findByRole('button', { name: 'Yes, save' }));
    expect(await screen.findByText('The changes of 1 file were saved.')).toBeInTheDocument();
    expect(screen.getByText(/The number differs from the preview/)).toBeInTheDocument();
    expect(one!.mobile).toBe('0555999999');
  });

  it('no answer to the save: it does not guess, and a new check shows what is left', async () => {
    let cut = true;
    const lost = http.post(`${PATH}/commit`, () => (cut ? HttpResponse.error() : undefined));
    const { db, start, filled } = setup({ extra: [lost] });
    const one = db.employees[0]!;
    const { user } = start();
    await check(user, await filled(['MOBILE'], { [one.employee_code]: { MOBILE: '0555000111' } }));
    await user.click(await screen.findByRole('button', { name: 'Save the changes of 1 file' }));
    await user.click(await screen.findByRole('button', { name: 'Yes, save' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('we do not know whether the changes were saved');
    expect(screen.queryByRole('button', { name: /Save the changes/ })).toBeNull();
    cut = false;
    await user.click(screen.getByRole('button', { name: 'Check the file again' }));
    expect(await screen.findByText('1 file will change')).toBeInTheDocument();
  });

  it('a slow read of an earlier file never replaces the one that was checked: the save sends the checked bytes', async () => {
    const { db, start, filled } = setup();
    const [one, two] = db.employees;
    const slow = await filled(['MOBILE'], { [one!.employee_code]: { MOBILE: '0555000111' } });
    const bytes = await slow.arrayBuffer();
    let arrive!: (bytes: ArrayBuffer) => void;
    const read = new Promise<ArrayBuffer>((resolve) => (arrive = resolve));
    Object.defineProperty(slow, 'name', { value: 'slow.xlsx' });
    slow.arrayBuffer = () => read;
    const before = one!.mobile;
    const { user } = start();
    const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
    await user.upload(input, slow);
    await check(user, await filled(['MOBILE'], { [two!.employee_code]: { MOBILE: '0555000222' } }));
    await screen.findByText('1 file will change');
    await act(async () => {
      arrive(bytes);
      await read;
    });
    expect(screen.getByText('filled.xlsx')).toBeInTheDocument();
    expect(screen.queryByText('slow.xlsx')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Save the changes of 1 file' }));
    await user.click(await screen.findByRole('button', { name: 'Yes, save' }));
    expect(await screen.findByText('The changes of 1 file were saved.')).toBeInTheDocument();
    expect(two!.mobile).toBe('0555000222');
    expect(one!.mobile).toBe(before);
  });

  it('shows every pay change before the save, and says how many values are cleared', async () => {
    const row = (n: number): FileUpdateRow => ({
      row: n + 1,
      status: 'CHANGED',
      employee_code: `X${n}`,
      employee_id: null,
      problems: [],
      changes: [
        { column: 'IBAN', old_value: '****1111', new_value: n <= 2 ? null : '****2222', sensitive: true },
        { column: 'WORK_EMAIL', old_value: 'a@example.com', new_value: n === 1 ? null : 'b@example.com', sensitive: false },
      ],
    });
    const rows = Array.from({ length: 25 }, (_, index) => row(index + 1));
    const answer = http.post(`${PATH}/check`, () => HttpResponse.json({ committed: false, changed: 25, unchanged: 0, rejected: 0, refused_columns: [], rows }));
    const { user } = setup({ extra: [answer] }).start();
    await check(user, new File(['x'], 'filled.xlsx'));
    const pay = within(await screen.findByRole('region', { name: 'Changes of where the salary goes' }));
    expect(pay.getAllByRole('listitem')).toHaveLength(25);
    expect(within(screen.getByRole('region', { name: 'Other changes' })).getAllByRole('listitem')).toHaveLength(20);
    await user.click(screen.getByRole('button', { name: 'Save the changes of 25 files' }));
    expect(await screen.findByRole('dialog')).toHaveTextContent('3 values will be cleared. 2 of them say where the salary goes.');
  });

  it('refuses a file as a whole in words, with the columns it lacks', async () => {
    const { start } = setup();
    const { user } = start();
    await check(user, new File(['a,b'], 'list.xlsx'));
    expect(await screen.findByRole('alert')).toHaveTextContent('This is not an Excel file of type xlsx.');
    await check(user, workbook([['الرقم الوظيفي'], ['E1001']]));
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('The file lacks columns: Version code, any column to update.'));
  });
});
