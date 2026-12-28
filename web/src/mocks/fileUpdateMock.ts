import { http, HttpResponse, type RequestHandler } from 'msw';
import { ibanChecksumOk } from '@/modules/people/employeeForm';
import { ALL_COLUMNS, type FileUpdateColumn, type FileUpdateResult, type FileUpdateRow, fieldOf } from '@/modules/people/fileUpdate/fileUpdateModel';
import type { Employee } from '@/modules/people/peopleTypes';
import { mask, payrollDetailsMock, setDetails, storedDetails } from './payrollDetailsMock';
import type { PeopleDb } from './peopleData';
import { asText, error, gate, matchKey, unfit, workbook } from './rosterImportHandlers';

/**
 * `/v1/people/employees/file-update/*` on a real .xlsx (T-0151, `people::file_update`): export, check, commit and the
 * rejected rows, with the server's rules: an empty cell keeps, `-` clears, a masked number keeps, a stamp over the
 * values of the export (OUTDATED). Only the common formats are checked here, and the reasons in the rejected file are
 * codes. `db.fileUpdate.refused` names columns the caller may not change. SYNTHETIC data only.
 */

type Problem = { field: string; code: string };
type Values = Record<FileUpdateColumn, string | null>;

const HEADERS: Record<FileUpdateColumn, string> = {
  WORK_EMAIL: 'بريد العمل',
  WORK_PHONE: 'هاتف العمل',
  WORK_PHONE_EXTENSION: 'التحويلة',
  MOBILE: 'الجوال',
  PERSONAL_EMAIL: 'البريد الشخصي',
  ADDRESS_BUILDING_NO: 'العنوان الوطني: رقم المبنى',
  ADDRESS_STREET: 'العنوان الوطني: الشارع',
  ADDRESS_DISTRICT: 'العنوان الوطني: الحي',
  ADDRESS_CITY: 'العنوان الوطني: المدينة',
  ADDRESS_POSTAL_CODE: 'العنوان الوطني: الرمز البريدي',
  ADDRESS_ADDITIONAL_NO: 'العنوان الوطني: الرقم الإضافي',
  ADDRESS_SHORT: 'العنوان الوطني المختصر',
  EMERGENCY_NAME: 'جهة اتصال الطوارئ: الاسم',
  EMERGENCY_RELATIONSHIP: 'جهة اتصال الطوارئ: صلة القرابة',
  EMERGENCY_PHONE: 'جهة اتصال الطوارئ: الهاتف',
  IBAN: 'الآيبان',
  SALARY_DESTINATION: 'طريقة صرف الراتب',
  PAYROLL_CARD_NUMBER: 'رقم بطاقة الرواتب',
  FOREIGN_ACCOUNT: 'الحساب البنكي الخارجي',
  FOREIGN_BANK_BIC: 'رمز سويفت للبنك الخارجي',
  FOREIGN_BANK_NAME: 'اسم البنك الخارجي',
};
const CODE = 'الرقم الوظيفي';
const NAME = 'الاسم (للقراءة فقط)';
const STAMP = 'رمز النسخة (لا تعدّله)';
const REASON = 'سبب الرفض';
const SHEET = 'تحديث الملفات';
const MAX_ROWS = 1000;

const WORDS: Partial<Record<FileUpdateColumn, Record<string, string>>> = {
  EMERGENCY_RELATIONSHIP: { SPOUSE: 'زوج / زوجة', PARENT: 'والد / والدة', SIBLING: 'أخ / أخت', CHILD: 'ابن / ابنة', RELATIVE: 'قريب', FRIEND: 'صديق', OTHER: 'أخرى' },
  SALARY_DESTINATION: { BANK_ACCOUNT_KSA: 'حساب بنكي سعودي', PAYROLL_CARD: 'بطاقة رواتب', FOREIGN_BANK_ACCOUNT: 'حساب بنكي خارجي', CASH: 'نقدًا' },
};
const MASKED: readonly FileUpdateColumn[] = ['IBAN', 'PAYROLL_CARD_NUMBER', 'FOREIGN_ACCOUNT'];
const SENSITIVE: readonly FileUpdateColumn[] = [...MASKED, 'SALARY_DESTINATION', 'FOREIGN_BANK_BIC', 'FOREIGN_BANK_NAME'];
/** The way of paying a number belongs to. */
const WAY_OF: Partial<Record<FileUpdateColumn, string>> = {
  IBAN: 'BANK_ACCOUNT_KSA',
  PAYROLL_CARD_NUMBER: 'PAYROLL_CARD',
  FOREIGN_ACCOUNT: 'FOREIGN_BANK_ACCOUNT',
  FOREIGN_BANK_BIC: 'FOREIGN_BANK_ACCOUNT',
  FOREIGN_BANK_NAME: 'FOREIGN_BANK_ACCOUNT',
};
const ADDRESS = [
  ['ADDRESS_BUILDING_NO', 'building_no'],
  ['ADDRESS_STREET', 'street'],
  ['ADDRESS_DISTRICT', 'district'],
  ['ADDRESS_CITY', 'city'],
  ['ADDRESS_POSTAL_CODE', 'postal_code'],
  ['ADDRESS_ADDITIONAL_NO', 'additional_no'],
  ['ADDRESS_SHORT', 'short_address'],
] as const;
const EMERGENCY = ['EMERGENCY_NAME', 'EMERGENCY_RELATIONSHIP', 'EMERGENCY_PHONE'] as const;

const EMAIL = /^[^@\s]+@[^@\s]+\.[^@\s]+$/;
const PHONE = /^\+?[0-9]{9,15}$/;
const FORMATS: Partial<Record<FileUpdateColumn, RegExp>> = {
  WORK_EMAIL: EMAIL,
  PERSONAL_EMAIL: EMAIL,
  WORK_PHONE: PHONE,
  MOBILE: PHONE,
  EMERGENCY_PHONE: PHONE,
  ADDRESS_BUILDING_NO: /^[0-9]{4}$/,
  ADDRESS_ADDITIONAL_NO: /^[0-9]{4}$/,
  ADDRESS_POSTAL_CODE: /^[0-9]{5}$/,
  ADDRESS_SHORT: /^[A-Za-z]{4}[0-9]{4}$/,
  IBAN: /^SA[0-9]{22}$/,
  PAYROLL_CARD_NUMBER: /^[0-9]{20}$/,
};

function valuesOf(db: PeopleDb, e: Employee): Values {
  const contact = db.file.contacts.get(e.id);
  const home = db.file.homes.get(e.id);
  const first = db.file.emergency.get(e.id)?.[0];
  const paid = storedDetails(db, e.id);
  const values = Object.fromEntries(ALL_COLUMNS.map((code) => [code, null])) as Values;
  for (const [code, field] of ADDRESS) values[code] = home?.national_address?.[field] ?? null;
  return {
    ...values,
    WORK_EMAIL: contact?.work_email ?? null,
    WORK_PHONE: contact?.work_phone ?? null,
    WORK_PHONE_EXTENSION: contact?.work_phone_extension ?? null,
    MOBILE: e.mobile ?? null,
    PERSONAL_EMAIL: home?.personal_email ?? null,
    EMERGENCY_NAME: first?.name ?? null,
    EMERGENCY_RELATIONSHIP: first?.relationship ?? null,
    EMERGENCY_PHONE: first?.phone ?? null,
    IBAN: e.iban ?? null,
    SALARY_DESTINATION: paid.salary_destination,
    PAYROLL_CARD_NUMBER: paid.payroll_card_number,
    FOREIGN_ACCOUNT: paid.foreign_account,
    FOREIGN_BANK_BIC: paid.foreign_bank_bic,
    FOREIGN_BANK_NAME: paid.foreign_bank_name,
  };
}

function store(db: PeopleDb, e: Employee, v: Values): void {
  db.file.contacts.set(e.id, { work_email: v.WORK_EMAIL, work_phone: v.WORK_PHONE, work_phone_extension: v.WORK_PHONE_EXTENSION });
  const address = Object.fromEntries(ADDRESS.map(([code, field]) => [field, v[code]]));
  db.file.homes.set(e.id, {
    personal_email: v.PERSONAL_EMAIL,
    national_address: Object.values(address).some(Boolean) ? address : null,
    home_country_address: db.file.homes.get(e.id)?.home_country_address ?? null,
  });
  if (v.EMERGENCY_NAME && v.EMERGENCY_PHONE && v.EMERGENCY_RELATIONSHIP) {
    const contacts = db.file.emergency.get(e.id) ?? [];
    const first = contacts[0] ?? { id: `01000000-0000-4000-8000-${e.id.slice(-12)}`, call_order: 1, second_phone: null };
    const relationship = v.EMERGENCY_RELATIONSHIP as (typeof contacts)[number]['relationship'];
    db.file.emergency.set(e.id, [{ ...first, name: v.EMERGENCY_NAME, phone: v.EMERGENCY_PHONE, relationship }, ...contacts.slice(1)]);
  }
  Object.assign(e, { mobile: v.MOBILE, iban: v.IBAN });
  setDetails(db, e.id, {
    salary_destination: v.SALARY_DESTINATION as ReturnType<typeof storedDetails>['salary_destination'],
    payroll_card_number: v.PAYROLL_CARD_NUMBER,
    foreign_account: v.FOREIGN_ACCOUNT,
    foreign_bank_bic: v.FOREIGN_BANK_BIC,
    foreign_bank_name: v.FOREIGN_BANK_NAME,
  });
}

/** The covered columns and a hash of their values (the server: a keyed MAC). */
function stampOf(columns: readonly FileUpdateColumn[], values: Values): string {
  let hash = 7;
  for (const char of JSON.stringify(columns.map((code) => values[code]))) hash = (Math.imul(hash, 31) + char.codePointAt(0)!) >>> 0;
  return `1-${columns.map((code) => ALL_COLUMNS.indexOf(code)).join('.')}-${hash.toString(16)}`;
}

function stampColumns(stamp: string): FileUpdateColumn[] | null {
  const codes = /^1-([0-9.]+)-[0-9a-f]+$/.exec(stamp)?.[1]!.split('.').map((index) => ALL_COLUMNS[Number(index)]);
  return codes?.every(Boolean) ? (codes as FileUpdateColumn[]) : null;
}

const lacks = (columns: readonly FileUpdateColumn[], v: Values) =>
  columns.some((code) => v[code] === null && code !== 'WORK_PHONE_EXTENSION' && (!WAY_OF[code] || WAY_OF[code] === v.SALARY_DESTINATION));

/** What the filled cells of a row ask for, laid over the stored values. */
function asked(db: PeopleDb, columns: readonly FileUpdateColumn[], cellOf: (code: FileUpdateColumn) => string, before: Values) {
  const after = { ...before };
  const problems: Problem[] = [];
  const refuse = (column: FileUpdateColumn, code: string) => problems.push({ field: fieldOf(column), code });
  for (const code of columns) {
    const typed = cellOf(code);
    if (!typed) continue;
    const words = WORDS[code];
    const listed = words && Object.entries(words).find((pair) => pair.some((one) => matchKey(one) === matchKey(typed)))?.[0];
    const value = typed === '-' ? null : words ? listed : typed;
    const stored = before[code];
    if (value === stored || (MASKED.includes(code) && stored !== null && typed === mask(stored))) continue;
    if (db.fileUpdate?.refused.includes(code)) refuse(code, 'NOT_ALLOWED');
    else if (value === undefined) refuse(code, 'INVALID_VALUE');
    else if (value === null && (words || code === 'EMERGENCY_NAME' || code === 'EMERGENCY_PHONE')) refuse(code, 'CANNOT_CLEAR');
    else if (value !== null && (FORMATS[code]?.test(value) === false || (code === 'IBAN' && !ibanChecksumOk(value)))) refuse(code, 'INVALID_FORMAT');
    else if (value === 'CASH' && !payrollDetailsMock(db).cashExempt) refuse(code, 'CASH_NOT_EXEMPT');
    else after[code] = value;
  }
  if (EMERGENCY.some((code) => after[code] !== before[code])) {
    for (const code of EMERGENCY) if (after[code] === null && !problems.some(({ field }) => field === fieldOf(code))) refuse(code, 'REQUIRED');
  }
  // Leaving a way of paying drops its number; a number of another way is refused. The IBAN stays on the record.
  for (const code of SENSITIVE) {
    if (code === 'IBAN' || !WAY_OF[code] || WAY_OF[code] === after.SALARY_DESTINATION || after[code] === null) continue;
    if (after[code] !== before[code]) refuse(code, 'NOT_FOR_DESTINATION');
    else after[code] = null;
  }
  return { after, problems };
}

interface Judged {
  shown: FileUpdateRow;
  typed: unknown[];
  save: (() => void) | null;
}

async function read(db: PeopleDb, request: Request) {
  const bytes = new Uint8Array(await request.arrayBuffer());
  const refused = gate(bytes);
  if (refused) return refused;
  const XLSX = await import('xlsx');
  const book = XLSX.read(bytes, { type: 'array', cellFormula: false, cellHTML: false });
  const sheet = book.Sheets[SHEET] ?? book.Sheets[book.SheetNames[0]!]!;
  // Blank rows kept, so a row number is the one Excel shows.
  const [header = [], ...body] = XLSX.utils.sheet_to_json<unknown[]>(sheet, { header: 1, raw: true, defval: '', blankrows: true });
  const at = (...names: string[]) => header.findIndex((title) => names.some((name) => matchKey(name) === matchKey(asText(title))));
  const place = new Map(ALL_COLUMNS.map((code) => [code, at(HEADERS[code], code)]));
  const columns = ALL_COLUMNS.filter((code) => place.get(code)! >= 0);
  const [codeAt, stampAt] = [at(CODE, 'employee_code'), at(STAMP, 'stamp')];
  const missing = [...(codeAt < 0 ? ['employee_code'] : []), ...(stampAt < 0 ? ['stamp'] : []), ...(columns.length === 0 ? ['columns'] : [])];
  if (missing.length > 0) return unfit('MISSING_COLUMNS', missing, 'MISSING_COLUMN');
  const filled = body.map((typed, index) => ({ row: index + 2, typed })).filter(({ typed }) => typed.some((cell) => asText(cell)));
  if (filled.length === 0) return unfit('EMPTY_FILE');
  if (filled.length > MAX_ROWS) return unfit('TOO_MANY_ROWS');

  const codes = filled.map(({ typed }) => asText(typed[codeAt]));
  const judged = filled.map(({ row, typed }): Judged => {
    const code = asText(typed[codeAt]);
    const employee = db.employees.find((one) => one.employee_code === code);
    const shown = { row, employee_code: code, employee_id: employee?.id ?? null, changes: [], problems: [] };
    const rejected = (...problems: Problem[]): Judged => ({ shown: { ...shown, status: 'REJECTED', problems }, typed, save: null });
    if (!code) return rejected({ field: 'employee_code', code: 'REQUIRED' });
    if (!employee) return rejected({ field: 'employee_code', code: 'NOT_FOUND' });
    if (codes.filter((one) => one === code).length > 1) return rejected({ field: 'row', code: 'REPEATED_IN_FILE' });
    const before = valuesOf(db, employee);
    const { after, problems } = asked(db, columns, (one) => asText(typed[place.get(one)!]), before);
    const changed = ALL_COLUMNS.filter((one) => before[one] !== after[one]);
    if (problems.length === 0 && changed.length === 0) return { shown: { ...shown, status: 'UNCHANGED' }, typed, save: null };
    const stamp = asText(typed[stampAt]);
    const covered = stampColumns(stamp);
    if (!covered) return rejected({ field: 'stamp', code: stamp ? 'INVALID_VALUE' : 'REQUIRED' });
    if (stampOf(covered, before) !== stamp) return rejected({ field: 'row', code: 'OUTDATED' });
    if (problems.length > 0) return rejected(...problems);
    const seen = (one: FileUpdateColumn, value: string | null) => (value !== null && MASKED.includes(one) ? mask(value) : value);
    const changes = changed.map((one) => ({ column: one, old_value: seen(one, before[one]), new_value: seen(one, after[one]), sensitive: SENSITIVE.includes(one) }));
    return { shown: { ...shown, status: 'CHANGED', changes }, typed, save: () => store(db, employee, after) };
  });
  return { header, judged, refused: columns.filter((code) => db.fileUpdate?.refused.includes(code)) };
}

/** `find` = the people the list's filters find. */
export function createFileUpdateHandlers(db: PeopleDb, find: (query: URLSearchParams) => Employee[]): RequestHandler[] {
  const answer = async (request: Request, committed: boolean) => {
    const sheet = await read(db, request);
    if (sheet instanceof Response) return sheet;
    if (committed) for (const { save } of sheet.judged) save?.();
    const rows = sheet.judged.map(({ shown }) => shown);
    const count = (status: FileUpdateRow['status']) => rows.filter((row) => row.status === status).length;
    return HttpResponse.json({
      committed,
      changed: count('CHANGED'),
      unchanged: count('UNCHANGED'),
      rejected: count('REJECTED'),
      refused_columns: sheet.refused,
      rows,
    } satisfies FileUpdateResult);
  };
  return [
    http.get('*/v1/people/employees/file-update/export', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const named = (query.get('columns') ?? '').split(',').filter(Boolean);
      const columns = ALL_COLUMNS.filter((code) => named.length === 0 || named.includes(code));
      const refused = db.list.limited ? columns.filter((code) => SENSITIVE.includes(code)) : [];
      if (refused.length > 0) return error(403, 'FORBIDDEN', refused.map((code) => ({ field: `columns.${code}`, code: 'NOT_ALLOWED' })));
      const people = find(query)
        .map((e) => ({ e, values: valuesOf(db, e) }))
        .filter(({ values }) => query.get('lacking_only') !== 'true' || lacks(columns, values));
      if (people.length > MAX_ROWS) return unfit('TOO_MANY_ROWS');
      const cell = (code: FileUpdateColumn, value: string | null) => (value === null ? '' : MASKED.includes(code) ? mask(value) : (WORDS[code]?.[value] ?? value));
      return workbook(
        [
          [CODE, NAME, ...columns.map((code) => HEADERS[code]), STAMP],
          ...people.map(({ e, values }) => [e.employee_code, e.full_name_ar, ...columns.map((code) => cell(code, values[code])), stampOf(columns, values)]),
        ],
        SHEET,
      );
    }),
    http.post('*/v1/people/employees/file-update/check', ({ request }) => answer(request, false)),
    http.post('*/v1/people/employees/file-update/commit', ({ request }) => answer(request, true)),
    http.post('*/v1/people/employees/file-update/rejected', async ({ request }) => {
      const sheet = await read(db, request);
      if (sheet instanceof Response) return sheet;
      const rejected = sheet.judged.filter(({ shown }) => shown.status === 'REJECTED');
      return workbook(
        [
          [...sheet.header, REASON],
          ...rejected.map(({ typed, shown }) => [...sheet.header.map((_, index) => typed[index] ?? ''), shown.problems.map(({ field, code }) => `${field}: ${code}`).join(' · ')]),
        ],
        SHEET,
      );
    }),
  ];
}
