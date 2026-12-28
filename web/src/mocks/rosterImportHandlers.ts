import type { Schemas } from '@datropix/api-client';
import { addDays, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ScheduleDb } from './scheduleHandlers';

/**
 * The roster from one Excel file, as `backend/crates/attendance/src/roster_import.rs` (T-0262 S2): the
 * same columns, rules, answers and refusals, on a real .xlsx read with SheetJS. Nothing is published; the
 * file is not kept. The mock has no permissions: a 403 is only seen against the real API.
 */

type Assignment = Schemas['RosterAssignment'];
type ImportRow = Schemas['RosterImportRow'];
type Problem = { field: string; code: string };

const XLSX_TYPE = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';
const MAX_FILE = 2 * 1024 * 1024;
const MAX_ROWS = 1000;
const DAYS_AHEAD = 366;

const COLUMNS: Array<{ field: 'employee_code' | 'date' | 'pattern'; header: string; aliases: string[] }> = [
  { field: 'employee_code', header: 'الرقم الوظيفي', aliases: ['رقم الموظف', 'الموظف', 'employee', 'employee code', 'employee number'] },
  { field: 'date', header: 'التاريخ (مثل 2027-01-31)', aliases: ['التاريخ', 'اليوم', 'date', 'day'] },
  { field: 'pattern', header: 'النمط (الرمز أو الاسم، أو راحة)', aliases: ['النمط', 'نمط الدوام', 'الوردية', 'pattern', 'shift'] },
];
const REST_WORDS = ['راحة', 'يوم راحة', 'rest', 'rest day', 'off'];
/** Parts of a package that refuse it as a whole (macros, ActiveX, embedded objects). */
const MACRO_PARTS = [/vbaProject\.bin$/i, /^xl\/macrosheets\//i, /^xl\/dialogsheets\//i, /^xl\/activeX\//i, /^xl\/embeddings\//i];

/** The part names of a ZIP package, from its central directory (no unpacking). */
function partNames(bytes: Uint8Array): string[] {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const names: string[] = [];
  for (let at = 0; at + 46 <= bytes.length; at += 1) {
    if (view.getUint32(at, true) !== 0x02014b50) continue;
    const length = view.getUint16(at + 28, true);
    names.push(new TextDecoder().decode(bytes.subarray(at + 46, at + 46 + length)));
    at += 45 + length;
  }
  return names;
}

/** The Arabic reason of the rejected-rows file, worded as the server's. */
function reasonOf({ field, code }: Problem): string {
  const reasons: Record<string, string> = {
    'employee_code.REQUIRED': 'الرقم الوظيفي مطلوب',
    'employee_code.NOT_EMPLOYED': 'الموظف ليس على رأس العمل في هذا التاريخ',
    'employee_code.NOT_FOUND': 'لا يوجد موظف بهذا الرقم ضمن صلاحيتك',
    'date.REQUIRED': 'التاريخ مطلوب',
    'date.PAST_DATE': 'التاريخ مضى، الرفع لليوم وما بعده فقط',
    'date.OUT_OF_RANGE': 'التاريخ أبعد من سنة من اليوم',
    'date.INVALID_DATE': 'التاريخ غير مقروء، اكتبه مثل 2027-01-31',
    'pattern.REQUIRED': 'النمط مطلوب، أو اكتب راحة',
    'pattern.AMBIGUOUS': 'أكثر من نمط بهذا الاسم، اكتب رمز النمط',
    'pattern.NOT_FOUND': 'لا يوجد نمط فعّال بهذا الرمز أو الاسم',
    'row.REPEATED_IN_FILE': 'الموظف والتاريخ مكرران في الملف',
    'row.DRAFT_EXISTS': 'توجد مسودة مؤقتة لعدة أيام تشمل هذا اليوم، احذفها أو عدّلها من الجدول',
  };
  return reasons[`${field}.${code}`] ?? 'الصف غير صالح';
}

export const error = (status: number, code: string, details: Problem[] = []) =>
  HttpResponse.json({ error: { code, message: 'mock', request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });
export const unfit = (code: string, fields: string[] = [], each = '') =>
  error(400, 'VALIDATION_FAILED', [{ field: 'file', code }, ...fields.map((field) => ({ field, code: each }))]);

/** Lower case, inner spaces as one, no tatweel (the server's `match_key`). */
export const matchKey = (text: string) => text.replaceAll('\u0640', '').toLowerCase().split(/\s+/).filter(Boolean).join(' ');
export const asText = (cell: unknown) => (cell === null || cell === undefined ? '' : String(cell).trim());
const latinDigits = (text: string) => text.replace(/[٠-٩]/g, (digit) => String(digit.charCodeAt(0) - 0x0660));

/** A date cell (Excel serial day) or 2027-01-31 / 2027/01/31. */
function civilDate(cell: unknown): string | 'REQUIRED' | 'INVALID_DATE' {
  if (typeof cell === 'number') {
    if (!Number.isInteger(cell) || cell <= 0) return 'INVALID_DATE';
    return new Date(Date.UTC(1899, 11, 30) + cell * 86_400_000).toISOString().slice(0, 10);
  }
  const text = latinDigits(asText(cell)).replaceAll('/', '-');
  if (!text) return 'REQUIRED';
  const parts = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(text);
  if (!parts) return 'INVALID_DATE';
  const iso = `${parts[1]}-${parts[2]!.padStart(2, '0')}-${parts[3]!.padStart(2, '0')}`;
  const back = new Date(`${iso}T00:00:00Z`);
  return Number.isNaN(back.getTime()) || back.toISOString().slice(0, 10) !== iso ? 'INVALID_DATE' : iso;
}

/** The gate of `files::workbook`: type from the content, size, no macros. */
export function gate(bytes: Uint8Array): Response | null {
  if (bytes.length > MAX_FILE) return error(413, 'PAYLOAD_TOO_LARGE', [{ field: 'file', code: 'TOO_LARGE' }]);
  if (bytes.length === 0) return unfit('EMPTY_FILE');
  const zip = bytes[0] === 0x50 && bytes[1] === 0x4b && bytes[2] === 0x03 && bytes[3] === 0x04;
  const names = zip ? partNames(bytes) : [];
  if (!names.includes('[Content_Types].xml') || !names.includes('xl/workbook.xml')) {
    return error(415, 'UNSUPPORTED_MEDIA_TYPE', [{ field: 'file', code: 'NOT_XLSX' }]);
  }
  // The server also refuses a macro-enabled content type; the mock looks at the part names only.
  if (names.some((name) => MACRO_PARTS.some((part) => part.test(name)))) {
    return error(415, 'UNSUPPORTED_MEDIA_TYPE', [{ field: 'file', code: 'MACROS_NOT_ALLOWED' }]);
  }
  return null;
}

interface Judged {
  shown: ImportRow;
  typed: unknown[];
}

interface Sheet {
  header: unknown[];
  judged: Judged[];
}

async function read(db: ScheduleDb, request: Request, today: string): Promise<Response | Sheet> {
  const bytes = new Uint8Array(await request.arrayBuffer());
  const refused = gate(bytes);
  if (refused) return refused;
  const XLSX = await import('xlsx');
  let rows: unknown[][];
  try {
    // Blank rows kept, so a row number is the one Excel shows; dates stay serial numbers.
    const book = XLSX.read(bytes, { type: 'array', cellDates: false, cellFormula: false, cellHTML: false, dense: true });
    const first = book.SheetNames[0];
    rows = first ? XLSX.utils.sheet_to_json<unknown[]>(book.Sheets[first]!, { header: 1, raw: true, defval: '', blankrows: true }) : [];
  } catch {
    return error(415, 'UNSUPPORTED_MEDIA_TYPE', [{ field: 'file', code: 'NOT_XLSX' }]);
  }
  const [header = [], ...body] = rows;
  const fields = header.map((title) => COLUMNS.find((def) => [def.header, ...def.aliases].some((name) => matchKey(name) === matchKey(asText(title))))?.field);
  const missing = COLUMNS.filter(({ field }) => !fields.includes(field)).map(({ field }) => field);
  if (missing.length > 0) return unfit('MISSING_COLUMNS', missing, 'MISSING_COLUMN');
  const repeated = COLUMNS.filter(({ field }) => fields.filter((one) => one === field).length > 1).map(({ field }) => field);
  if (repeated.length > 0) return unfit('REPEATED_COLUMNS', repeated, 'REPEATED_COLUMN');
  const cellOf = (row: unknown[], field: string) => row[fields.findIndex((one) => one === field)];
  const filled = body
    .map((typed, index) => ({ row: index + 2, typed }))
    .filter(({ typed }) => COLUMNS.some(({ field }) => asText(cellOf(typed, field))));
  if (filled.length === 0) return unfit('EMPTY_FILE');
  if (filled.length > MAX_ROWS) return unfit('TOO_MANY_ROWS');

  const active = db.patterns.filter((pattern) => pattern.active);
  const lastDay = addDays(today, DAYS_AHEAD);
  const seen = new Set<string>();
  const judged = filled.map(({ row, typed }): Judged => {
    const problems: Problem[] = [];
    const code = asText(cellOf(typed, 'employee_code'));
    const employee = code ? db.employees.find((candidate) => matchKey(candidate.employee_code) === matchKey(code)) : undefined;
    if (!code) problems.push({ field: 'employee_code', code: 'REQUIRED' });
    else if (!employee) problems.push({ field: 'employee_code', code: 'NOT_FOUND' });
    else if (employee.status !== 'ACTIVE') problems.push({ field: 'employee_code', code: 'NOT_EMPLOYED' });
    const date = civilDate(cellOf(typed, 'date'));
    const known = date !== 'REQUIRED' && date !== 'INVALID_DATE';
    if (!known) problems.push({ field: 'date', code: date });
    else if (date < today) problems.push({ field: 'date', code: 'PAST_DATE' });
    else if (date > lastDay) problems.push({ field: 'date', code: 'OUT_OF_RANGE' });
    const typedPattern = matchKey(asText(cellOf(typed, 'pattern')));
    const byCode = active.find((pattern) => matchKey(pattern.code) === typedPattern);
    const byName = active.filter((pattern) => [pattern.name_ar, pattern.name_en].some((name) => matchKey(name) === typedPattern));
    const shift = byCode ?? (byName.length === 1 ? byName[0] : undefined);
    const rest = !shift && byName.length === 0 && REST_WORDS.includes(typedPattern);
    if (!typedPattern) problems.push({ field: 'pattern', code: 'REQUIRED' });
    else if (!shift && byName.length > 1) problems.push({ field: 'pattern', code: 'AMBIGUOUS' });
    else if (!shift && !rest) problems.push({ field: 'pattern', code: 'NOT_FOUND' });
    if (problems.length === 0) {
      const key = `${employee!.id}|${date}`;
      if (seen.has(key)) problems.push({ field: 'row', code: 'REPEATED_IN_FILE' });
      else if (
        db.assignments.some(
          (item) =>
            item.status === 'DRAFT' &&
            item.kind === 'TEMPORARY' &&
            item.employee_id === employee!.id &&
            item.effective_from <= date &&
            (item.effective_to ?? date) >= date &&
            item.effective_from !== item.effective_to,
        )
      ) {
        problems.push({ field: 'row', code: 'DRAFT_EXISTS' });
      }
      seen.add(key);
    }
    const ok = problems.length === 0;
    return {
      typed,
      shown: {
        row,
        status: ok ? 'DRAFTED' : 'REJECTED',
        employee_code: code,
        employee_id: ok ? employee!.id : null,
        date: known ? date : null,
        shift_id: shift?.id ?? null,
        rest_day: rest,
        assignment_id: null,
        problems,
      },
    };
  });
  return { header, judged };
}

export async function workbook(rows: unknown[][], name = 'الجدول'): Promise<Response> {
  const XLSX = await import('xlsx');
  const book = XLSX.utils.book_new();
  XLSX.utils.book_append_sheet(book, XLSX.utils.aoa_to_sheet(rows), name);
  const bytes = XLSX.write(book, { type: 'array', bookType: 'xlsx' }) as ArrayBuffer;
  return new HttpResponse(bytes, { headers: { 'Content-Type': XLSX_TYPE } });
}

let sequence = 0;
const uuid = () => `5c4e1000-0000-4000-8000-${String((sequence += 1)).padStart(12, '0')}`;

/** `today` is a function so a long-open demo moves with the clock. */
export function createRosterImportHandlers(db: ScheduleDb, today: () => string = todayCivilDate): RequestHandler[] {
  return [
    http.get('*/v1/time/roster/import/template', () =>
      workbook([
        COLUMNS.map(({ header }) => header),
        [],
        ...db.patterns.filter((pattern) => pattern.active).map((pattern) => ['', '', pattern.code]),
      ]),
    ),
    http.post('*/v1/time/roster/import', async ({ request }) => {
      const sheet = await read(db, request, today());
      if (sheet instanceof Response) return sheet;
      let replaced = 0;
      for (const { shown } of sheet.judged) {
        if (shown.status !== 'DRAFTED') continue;
        const same = (item: Assignment) =>
          item.status === 'DRAFT' && item.kind === 'TEMPORARY' && item.employee_id === shown.employee_id && item.effective_from === shown.date && item.effective_to === shown.date;
        if (db.assignments.some(same)) {
          replaced += 1;
          db.assignments = db.assignments.filter((item) => !same(item));
        }
        const id = uuid();
        db.assignments.push({
          id,
          employee_id: shown.employee_id,
          org_unit_id: null,
          kind: 'TEMPORARY',
          status: 'DRAFT',
          shift_id: shown.shift_id,
          rest_day: shown.rest_day,
          effective_from: shown.date!,
          effective_to: shown.date,
          weekdays: null,
          note: null,
          change_reason: null,
          drafted_by_membership_id: null,
          published_by_membership_id: null,
          published_at: null,
          publish_batch_id: null,
          work_location_id: null,
        });
        shown.assignment_id = id;
      }
      const rows = sheet.judged.map(({ shown }) => shown);
      const drafted = rows.filter((row) => row.status === 'DRAFTED').length;
      return HttpResponse.json({ drafted, rejected: rows.length - drafted, replaced, rows } satisfies Schemas['RosterImportResult']);
    }),
    http.post('*/v1/time/roster/import/rejected', async ({ request }) => {
      const sheet = await read(db, request, today());
      if (sheet instanceof Response) return sheet;
      const rejected = sheet.judged.filter(({ shown }) => shown.status === 'REJECTED');
      return workbook([
        [...sheet.header, 'سبب الرفض'],
        ...rejected.map(({ typed, shown }) => [...sheet.header.map((_, index) => typed[index] ?? ''), shown.problems.map(reasonOf).join(' · ')]),
      ]);
    }),
  ];
}
