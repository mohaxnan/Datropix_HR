import { http, HttpResponse, type RequestHandler } from 'msw';
import type { EntryFileCheck, EntryFileRow } from '@/modules/payroll/useEntryFile';
import type { EntryKind, PayrollRun, RunEntry, RunEntryInput } from '@/modules/payroll/payrollTypes';
import { listedName, matchKey, nameRefusal, printedName, takenBySystem } from './entryNames';
import { waysOfItem } from './formulaMock';
import { groupIdOfRun } from './payGroupsMock';
import type { PayrollDb } from './payrollHandlers';
import type { Employee } from '@/modules/people/peopleTypes';

/**
 * The entries of a run from one file, as `backend/crates/payroll/src/entry_import.rs` (T-0170): the
 * same rules, answers and refusals. One difference: nothing here can read or write a real workbook, so
 * the "Excel file" of the mock is plain text with commas, with the headings of the real template.
 */

const HEADERS: Array<{ field: string; names: string[]; needed: boolean }> = [
  { field: 'employee_code', names: ['الرقم الوظيفي', 'employee code'], needed: true },
  { field: 'employee_name', names: ['اسم الموظف', 'employee name'], needed: false },
  { field: 'kind', names: ['النوع', 'kind'], needed: true },
  { field: 'name', names: ['اسم البند', 'name'], needed: true },
  { field: 'amount', names: ['المبلغ (ر.س)', 'المبلغ', 'amount'], needed: true },
  { field: 'overtime_minutes', names: ['دقائق الوقت الإضافي', 'overtime minutes'], needed: false },
  { field: 'note', names: ['ملاحظة', 'note'], needed: false },
  // The real template has it before the note.
  { field: 'overtime_hours', names: ['ساعات العمل الإضافي (مثل 2:30)', 'overtime hours'], needed: false },
];
const KINDS: Array<[EntryKind, string[]]> = [
  ['ADDITION', ['إضافة', 'addition']],
  ['DEDUCTION', ['خصم', 'حسم', 'deduction']],
  ['OVERTIME', ['وقت إضافي', 'عمل إضافي', 'overtime']],
];
export const MOCK_FILE_HEADER = HEADERS.map(({ names }) => names[0]).join(',');
const MAX_ROWS = 1000;

type Problem = { field: string; code: string };
interface Rules {
  paidIn: (db: PayrollDb, run: PayrollRun) => Employee[];
  addEntry: (db: PayrollDb, run: PayrollRun, input: RunEntryInput) => { entry: RunEntry } | { problems: Problem[] };
}
interface Judged {
  shown: EntryFileRow;
  typed: string;
  ready: RunEntryInput | null;
}

const error = (status: number, code: string, details: Problem[] = []) =>
  HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
const unfit = (code: string, fields: string[] = [], each = '') =>
  error(400, 'VALIDATION_FAILED', [{ field: 'file', code }, ...fields.map((field) => ({ field, code: each }))]);

const workbook = (lines: string[]) =>
  new HttpResponse(new Blob([lines.join('\n')]), {
    headers: { 'Content-Type': 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet' },
  });

function scaled(text: string, decimals: number, tooFine: string): number | string {
  if (!text) return 'REQUIRED';
  const parts = /^(-?)(\d+)(?:\.(\d+))?$/.exec(text);
  if (!parts) return 'INVALID_VALUE';
  const fraction = parts[3] ?? '';
  if (fraction.length > decimals) return tooFine;
  if (parts[1]) return 'OUT_OF_RANGE';
  return Number(parts[2] + fraction.padEnd(decimals, '0'));
}

/** "4" or "2:30" as minutes (T-0226). */
function minutesOf(text: string): number | string {
  if (/^\d+[.,]\d+$/.test(text)) return 'DECIMAL_HOURS';
  const parts = /^(\d+)(?::([0-5]\d))?$/.exec(text);
  return parts ? Number(parts[1]) * 60 + Number(parts[2] ?? 0) : 'INVALID_VALUE';
}

/** What an entry says: the same employee, item, value and note is the same entry. */
const meaning = (employeeId: string, kind: EntryKind, name: string, value: number, note: string | null | undefined) =>
  JSON.stringify([employeeId, kind, matchKey(name), value, (note ?? '').split(/\s+/).join(' ').trim()]);

function judge(db: PayrollDb, run: PayrollRun, rules: Rules, lines: Array<{ row: number; cells: Map<string, string>; typed: string }>): Judged[] {
  const entries = db.entries.filter((entry) => entry.run_id === run.id);
  const nameOf = (entry: RunEntry) => (entry.kind === 'OVERTIME' ? '' : (entry.name_ar ?? printedName(entry.code).name_ar));
  const stored = new Map(entries.map((entry) => [meaning(entry.employee_id, entry.kind, nameOf(entry), entry.amount ?? entry.overtime_minutes ?? 0, entry.note), entry.payment_way ?? 'IN_RUN'] as const));
  const named = new Set(entries.map((entry) => meaning(entry.employee_id, entry.kind, nameOf(entry), 0, '')));
  const inFile = new Set<string>();
  return lines.map(({ row, cells, typed }) => {
    const cell = (field: string) => cells.get(field) ?? '';
    const problems = new Map<string, string>();
    const refuse = (field: string, code: string) => problems.has(field) || problems.set(field, code);
    const employee = rules.paidIn(db, run).find((candidate) => candidate.employee_code.toLowerCase() === cell('employee_code').toLowerCase());
    if (!employee) refuse('employee_code', cell('employee_code') ? 'NOT_IN_RUN' : 'REQUIRED');
    const kind = KINDS.find(([, words]) => words.some((word) => matchKey(word) === matchKey(cell('kind'))))?.[0] ?? null;
    if (!kind) refuse('kind', cell('kind') ? 'INVALID_VALUE' : 'REQUIRED');
    const amount = scaled(cell('amount'), 2, 'TOO_MANY_DECIMALS');
    const timeField = cell('overtime_hours') ? 'overtime_hours' : 'overtime_minutes';
    const minutes = cell('overtime_hours') ? minutesOf(cell('overtime_hours')) : scaled(cell('overtime_minutes'), 0, 'INVALID_VALUE');
    const overtime = kind === 'OVERTIME';
    const listed = kind ? listedName(kind, cell('name')) : null;
    const written = db.entryNames.find((item) => item.kind === kind && matchKey(item.name_ar) === matchKey(cell('name')));
    const known = listed ?? (written?.joined_into ? db.entryNames.find((item) => item.code === written.joined_into) : written);
    if (kind) {
      const [value, field] = overtime ? [minutes, timeField] : [amount, 'amount'];
      for (const other of overtime ? ['amount'] : ['overtime_hours', 'overtime_minutes']) if (cell(other)) refuse(other, 'NOT_ALLOWED');
      if (overtime && cell('overtime_hours') && cell('overtime_minutes')) refuse('overtime_hours', 'BOTH_FILLED');
      if (typeof value === 'string') refuse(field, value);
      else if (value === 0 || (overtime && value > 20_000)) refuse(field, 'OUT_OF_RANGE');
      if (overtime) {
        if (cell('name')) refuse('name', 'NOT_ALLOWED');
      } else if (!listed) for (const { code } of nameRefusal.name('name_ar', cell('name'), kind ?? undefined)) refuse('name', code);
      if (known && 'stopped_at' in known && known.stopped_at) refuse('name', 'NAME_STOPPED');
      if (listed?.code.startsWith('OTHER') && !cell('note')) refuse('note', 'REQUIRED');
      if (cell('note').length > 500) refuse('note', 'TOO_LONG');
    }
    const shown: EntryFileRow = {
      row,
      status: 'READY',
      employee_code: cell('employee_code'),
      employee_id: employee?.id ?? null,
      employee_name_ar: employee?.full_name_ar ?? null,
      employee_name_en: employee?.full_name_en ?? null,
      kind,
      name_ar: known?.name_ar ?? cell('name'),
      name_en: known?.name_en ?? null,
      new_name: !!kind && !overtime && !known,
      amount: typeof amount === 'number' ? amount : null,
      overtime_minutes: typeof minutes === 'number' ? minutes : null,
      note: cell('note') || null,
      payment_way: overtime || (kind === 'ADDITION' && known) ? waysOfItem(db, known?.code ?? 'OVERTIME', groupIdOfRun(db, run)).default : 'IN_RUN',
      same_name_in_run: false,
      ...takenBySystem(kind, known?.code ?? '', known?.name_ar ?? cell('name'), known?.name_en),
      problems: [],
    };
    const refused = (found: Problem[]): Judged => ({ shown: { ...shown, status: 'REFUSED', new_name: false, problems: found }, typed, ready: null });
    if (problems.size > 0) return refused([...problems].sort(([a], [b]) => a.localeCompare(b)).map(([field, code]) => ({ field, code })));
    const value = (overtime ? minutes : amount) as number;
    const said = meaning(employee!.id, kind!, shown.name_ar, value, shown.note);
    if (inFile.has(said)) return refused([{ field: 'row', code: 'REPEATED_IN_FILE' }]);
    inFile.add(said);
    const saved = stored.get(said);
    if (saved) return { shown: { ...shown, status: 'ALREADY_SAVED', payment_way: saved }, typed, ready: null };
    shown.same_name_in_run = named.has(meaning(employee!.id, kind!, shown.name_ar, 0, ''));
    const ready: RunEntryInput = overtime
      ? { employee_id: employee!.id, kind: kind!, overtime_minutes: value, note: shown.note }
      : { employee_id: employee!.id, kind: kind!, name_ar: shown.name_ar, amount: value, note: shown.note };
    return { shown, typed, ready };
  });
}

function result(judged: Judged[]): EntryFileCheck {
  const count = (status: EntryFileRow['status']) => judged.filter(({ shown }) => shown.status === status).length;
  const ready = judged.flatMap((row) => (row.ready ? [row.ready] : []));
  const sum = (kind: EntryKind) => ready.filter((input) => input.kind === kind).reduce((total, input) => total + (input.amount ?? 0), 0);
  // Any text that changes with the ready rows does for the mock; the server sends a SHA-256.
  const text = JSON.stringify(ready);
  const hash = [...text].reduce((value, char) => (Math.imul(value, 31) + char.codePointAt(0)!) >>> 0, 7);
  return {
    rows: judged.map(({ shown }) => shown),
    ready: ready.length,
    refused: count('REFUSED'),
    already_saved: count('ALREADY_SAVED'),
    ready_additions: sum('ADDITION'),
    ready_outside_run: judged.reduce((total, { shown, ready: input }) => total + (input && shown.payment_way === 'OUTSIDE_RUN' ? (shown.amount ?? 0) : 0), 0),
    ready_deductions: sum('DEDUCTION'),
    ready_overtime_minutes: ready.reduce((total, input) => total + (input.overtime_minutes ?? 0), 0),
    check: ready.length > 0 ? hash.toString(16).padStart(64, '0') : null,
  };
}

export function createEntryFileHandlers(db: PayrollDb, rules: Rules): RequestHandler[] {
  const refusedRows = new Map<string, Array<Pick<EntryFileRow, 'row' | 'problems'> & { employee_code: string | null }>>();
  const openRun = (id: string) => {
    const run = db.runs.find((candidate) => candidate.id === id);
    if (!run) return error(404, 'NOT_FOUND');
    return run.status === 'DRAFT' || run.status === 'CALCULATED' ? run : error(409, 'CONFLICT', [{ field: 'status', code: 'RUN_NOT_OPEN' }]);
  };

  /** The run and its judged rows, or the refusal. */
  async function read(runId: unknown, request: Request): Promise<Response | { run: PayrollRun; judged: Judged[] }> {
    const run = openRun(String(runId));
    if (run instanceof Response) return run;
    const text = await request.text();
    if (text.length > 2 * 1024 * 1024) return error(413, 'PAYLOAD_TOO_LARGE', [{ field: 'file', code: 'TOO_LARGE' }]);
    if (!text.trim()) return unfit('EMPTY_FILE');
    const [header, ...rest] = text.split(/\r?\n/);
    if (!header!.includes(',')) return unfit('NOT_XLSX');
    const fields = header!.split(',').map((title) => HEADERS.find(({ names }) => names.some((name) => matchKey(name) === matchKey(title)))?.field);
    const missing = HEADERS.filter(({ field, needed }) => needed && !fields.includes(field)).map(({ field }) => field);
    if (missing.length > 0) return unfit('MISSING_COLUMNS', missing, 'MISSING_COLUMN');
    const repeated = HEADERS.filter(({ field }) => fields.filter((one) => one === field).length > 1).map(({ field }) => field);
    if (repeated.length > 0) return unfit('REPEATED_COLUMNS', repeated, 'REPEATED_COLUMN');
    const lines = rest
      .map((typed, index) => ({ row: index + 2, typed, cells: new Map(typed.split(',').map((value, n) => [fields[n] ?? '', value.trim()] as const)) }))
      .filter(({ cells }) => ['kind', 'name', 'amount', 'overtime_hours', 'overtime_minutes', 'note'].some((field) => cells.get(field)));
    if (lines.length === 0) return unfit('EMPTY_FILE');
    if (lines.length > MAX_ROWS) return unfit('TOO_MANY_ROWS');
    return { run, judged: judge(db, run, rules, lines) };
  }

  return [
    http.get('*/v1/payroll/runs/:runId/entries-excel/template', ({ params }) => {
      const run = openRun(String(params.runId));
      if (run instanceof Response) return run;
      return workbook([MOCK_FILE_HEADER, ...rules.paidIn(db, run).map((employee) => `${employee.employee_code},${employee.full_name_ar},,,,,`)]);
    }),
    http.post('*/v1/payroll/runs/:runId/entries-excel/check', async ({ params, request }) => {
      const file = await read(params.runId, request);
      return file instanceof Response ? file : HttpResponse.json(result(file.judged));
    }),
    http.post('*/v1/payroll/runs/:runId/entries-excel', async ({ params, request }) => {
      const file = await read(params.runId, request);
      if (file instanceof Response) return file;
      const { check, already_saved, refused } = result(file.judged);
      if (!check) return already_saved > 0 ? HttpResponse.json({ saved: 0, already_saved, refused }) : unfit('NOTHING_TO_SAVE');
      if (check !== new URL(request.url).searchParams.get('check')) return error(409, 'CONFLICT', [{ field: 'check', code: 'CHANGED' }]);
      const ready = file.judged.flatMap((row) => (row.ready ? [row.ready] : []));
      for (const input of ready) rules.addEntry(db, file.run, input);
      const at = new Date().toISOString();
      file.run.last_entry_file = { at, by: { id: 'mock-user', employee_code: 'EMP-0001', full_name_ar: 'سارة الاختبارية', full_name_en: 'Sara Test' }, saved: ready.length, already_saved, refused };
      refusedRows.set(file.run.id, file.judged.filter(({ shown }) => shown.status === 'REFUSED').map(({ shown }) => ({ row: shown.row, employee_code: shown.employee_code || null, problems: shown.problems })));
      return HttpResponse.json({ saved: ready.length, already_saved, refused });
    }),
    http.get('*/v1/payroll/runs/:runId/entries-excel/refused', ({ params }) => {
      const run = db.runs.find((candidate) => candidate.id === params.runId);
      if (!run) return error(404, 'NOT_FOUND');
      const open = run.status === 'DRAFT' || run.status === 'CALCULATED';
      return HttpResponse.json({ at: run.last_entry_file?.at ?? null, items: open ? (refusedRows.get(run.id) ?? []) : [] });
    }),
    http.post('*/v1/payroll/runs/:runId/entries-excel/refused', async ({ params, request }) => {
      const file = await read(params.runId, request);
      if (file instanceof Response) return file;
      const rows = file.judged.filter(({ shown }) => shown.status === 'REFUSED');
      if (rows.length === 0) return unfit('NOTHING_REFUSED');
      return workbook([MOCK_FILE_HEADER, ...rows.map(({ typed }) => typed)]);
    }),
  ];
}
