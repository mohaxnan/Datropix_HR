import { http, HttpResponse } from 'msw';
import type {
  CompanyEntryName,
  CompanyEntryNamePatch,
  DeductionBasis,
  EntryLegalWarning,
  EntryName,
  EntryNameJoinInput,
  EntryNameJoinPreview,
  PayrollRun,
  RunEntry,
} from '@/modules/payroll/payrollTypes';
import { listedName, matchKey, nameRefusal } from './entryNames';
import type { PayrollDb } from './payrollHandlers';

/** The company's own names in the payroll mock, as backend `company_names.rs` (T-0170). */

/** A remembered name; `stopped_at` is set while the company does not use it. */
export type MockEntryName = EntryName & {
  stopped_at?: string | null;
  joined_into?: string | null;
  legal_basis?: DeductionBasis | null;
  legal_basis_note?: string | null;
  description?: string | null;
  /** Goes up with every change (T-0280 S2). */
  version?: number;
};

const isOpen = (run: PayrollRun) => run.status === 'DRAFT' || run.status === 'CALCULATED';

function refused(status: 400 | 404 | 409, details: Array<{ field: string; code: string }> = []) {
  const code = { 400: 'VALIDATION_FAILED', 404: 'NOT_FOUND', 409: 'CONFLICT' }[status];
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

function viewOf(db: PayrollDb, name: MockEntryName): CompanyEntryName {
  const entries = db.entries.filter((entry) => entry.code === name.code);
  const months = db.runs.filter((run) => entries.some((entry) => entry.run_id === run.id)).map((run) => run.month);
  return {
    code: name.code,
    kind: name.kind,
    name_ar: name.name_ar,
    name_en: name.name_en,
    stopped_at: name.stopped_at ?? null,
    entry_count: entries.length,
    last_month: months.sort().at(-1) ?? null,
    joined_into: name.joined_into ?? null,
    legal_basis: name.legal_basis ?? null,
    legal_basis_note: name.legal_basis_note ?? null,
    created_at: '2026-12-01T07:00:00Z',
  };
}

/** Open runs take the new name at once; a calculated one with it must be calculated again. */
function renameInOpenRuns(db: PayrollDb, name: MockEntryName) {
  for (const run of db.runs.filter(isOpen)) {
    const entries = db.entries.filter((entry) => entry.run_id === run.id && entry.code === name.code);
    for (const entry of entries) Object.assign(entry, { name_ar: name.name_ar, name_en: name.name_en ?? undefined });
    if (entries.length > 0 && run.status === 'CALCULATED') run.needs_recalculation = true;
  }
}

/** The hints about a missing basis or paper. The three limits need the server's calculation: a test sends them. */
export function legalWarnings(db: PayrollDb, entries: readonly RunEntry[]): EntryLegalWarning[] {
  return entries.flatMap((entry): EntryLegalWarning[] => {
    const name = db.entryNames.find((item) => item.code === entry.code);
    if (!name || name.kind !== 'DEDUCTION') return [];
    const gap = !name.legal_basis ? 'BASIS_MISSING' : name.legal_basis === 'WRITTEN_CONSENT' && entry.file_count === 0 ? 'CONSENT_FILE_MISSING' : null;
    return gap ? [{ entry_id: entry.id, gap, amount: null, limit: null }] : [];
  });
}

/** Both names, or why they cannot be joined. */
function pairOf(db: PayrollDb, code: string, intoCode: string): { from: MockEntryName; into: MockEntryName } | Response {
  const [from, into] = [code, intoCode].map((one) => db.entryNames.find((item) => item.code === one));
  if (!from) return refused(404);
  if (!into) return refused(400, [{ field: 'into', code: 'NOT_FOUND' }]);
  if (from === into) return refused(400, [{ field: 'into', code: 'SAME_NAME' }]);
  if (from.kind !== into.kind) return refused(400, [{ field: 'into', code: 'OTHER_KIND' }]);
  if (from.joined_into) return refused(409, [{ field: 'code', code: 'NAME_JOINED' }]);
  if (into.joined_into) return refused(409, [{ field: 'into', code: 'NAME_JOINED' }]);
  if (into.stopped_at) return refused(409, [{ field: 'into', code: 'NAME_STOPPED' }]);
  return { from, into };
}

function joinEffect(db: PayrollDb, from: MockEntryName, into: MockEntryName): EntryNameJoinPreview {
  const runs = db.runs
    .map((run) => {
      const inRun = db.entries.filter((entry) => entry.run_id === run.id);
      const mine = inRun.filter((entry) => entry.code === from.code);
      const people = new Set(inRun.filter((entry) => entry.code === into.code).map((entry) => entry.employee_id));
      return {
        run_id: run.id,
        legal_entity_id: run.legal_entity_id,
        month: run.month,
        status: run.status,
        moves: isOpen(run),
        entry_count: mine.length,
        employees_with_both: new Set(mine.map((entry) => entry.employee_id).filter((id) => people.has(id))).size,
      };
    })
    .filter((run) => run.entry_count > 0)
    .sort((a, b) => b.month.localeCompare(a.month));
  const count = (moves: boolean) => runs.filter((run) => run.moves === moves).reduce((sum, run) => sum + run.entry_count, 0);
  return {
    from: viewOf(db, from),
    into: viewOf(db, into),
    moving_entries: count(true),
    staying_entries: count(false),
    runs,
    // The server sends a SHA-256; here any text that changes with the effect will do.
    check: JSON.stringify([from.name_ar, into.name_ar, runs.map((run) => [run.run_id, run.moves, run.entry_count, run.employees_with_both])]),
  };
}

export function companyNameHandlers(db: PayrollDb) {
  return [
    http.get('*/v1/payroll/company-entry-names', () =>
      HttpResponse.json({
        items: db.entryNames
          .map((name) => viewOf(db, name))
          .sort((a, b) => a.kind.localeCompare(b.kind) || a.name_ar.localeCompare(b.name_ar, 'ar')),
      }),
    ),
    http.get('*/v1/payroll/company-entry-names/:code/join', ({ params, request }) => {
      const pair = pairOf(db, String(params.code), new URL(request.url).searchParams.get('into') ?? '');
      return pair instanceof Response ? pair : HttpResponse.json(joinEffect(db, pair.from, pair.into));
    }),
    http.post('*/v1/payroll/company-entry-names/:code/join', async ({ params, request }) => {
      const { into: intoCode, check } = (await request.json()) as EntryNameJoinInput;
      const code = String(params.code);
      const [gone, stayed] = [code, intoCode].map((one) => db.entryNames.find((item) => item.code === one));
      if (gone && stayed && gone.joined_into === intoCode) {
        return HttpResponse.json({ from: viewOf(db, gone), into: viewOf(db, stayed), moved_entries: 0, runs_to_calculate: 0 });
      }
      const pair = pairOf(db, code, intoCode);
      if (pair instanceof Response) return pair;
      const { from, into } = pair;
      const effect = joinEffect(db, from, into);
      if (effect.check !== check) return refused(409, [{ field: 'check', code: 'CHANGED' }]);
      const moving = db.runs.filter((run) => isOpen(run) && effect.runs.some((one) => one.run_id === run.id));
      for (const entry of db.entries.filter((item) => item.code === code && moving.some((run) => run.id === item.run_id))) {
        Object.assign(entry, { code: into.code, name_ar: into.name_ar, name_en: into.name_en ?? undefined, version: (entry.version ?? 1) + 1 });
      }
      const again = moving.filter((run) => run.status === 'CALCULATED');
      for (const run of again) run.needs_recalculation = true;
      for (const name of db.entryNames.filter((item) => item.joined_into === code)) name.joined_into = into.code;
      Object.assign(from, { version: (from.version ?? 1) + 1, joined_into: into.code, stopped_at: from.stopped_at ?? new Date().toISOString() });
      return HttpResponse.json({ from: viewOf(db, from), into: viewOf(db, into), moved_entries: effect.moving_entries, runs_to_calculate: again.length });
    }),
    http.patch('*/v1/payroll/company-entry-names/:code', async ({ params, request }) => {
      const name = db.entryNames.find((item) => item.code === params.code);
      if (!name) return refused(404);
      if (name.joined_into) return refused(409, [{ field: 'code', code: 'NAME_JOINED' }]);
      const patch = (await request.json()) as CompanyEntryNamePatch;
      const basis = patch.legal_basis === undefined ? (name.legal_basis ?? null) : patch.legal_basis;
      const note = (patch.legal_basis_note === undefined ? name.legal_basis_note : patch.legal_basis_note)?.trim() || null;
      if (basis && name.kind !== 'DEDUCTION') return refused(400, [{ field: 'legal_basis', code: 'NOT_ALLOWED' }]);
      if (!basis && patch.legal_basis_note?.trim()) return refused(400, [{ field: 'legal_basis', code: 'REQUIRED' }]);
      if (note && [...note].length > 500) return refused(400, [{ field: 'legal_basis_note', code: 'TOO_LONG' }]);
      if (patch.name_ar != null || patch.name_en != null) {
        const clean = (text: string) => text.replace(/\s+/g, ' ').trim();
        const name_ar = clean(patch.name_ar ?? name.name_ar);
        const name_en = clean(patch.name_en ?? name.name_en ?? '') || null;
        if (listedName(name.kind, name_ar)) return refused(409, [{ field: 'name_ar', code: 'LISTED_NAME' }]);
        const problems = [...nameRefusal.name('name_ar', name_ar, name.kind), ...(name_en ? nameRefusal.name('name_en', name_en, name.kind) : [])];
        if (problems.length > 0) return refused(400, problems);
        const same = db.entryNames.some((item) => item !== name && item.kind === name.kind && matchKey(item.name_ar) === matchKey(name_ar));
        if (same) return refused(409, [{ field: 'name_ar', code: 'NAME_TAKEN' }]);
        const changed = name_ar !== name.name_ar || name_en !== name.name_en;
        Object.assign(name, { name_ar, name_en });
        if (changed) renameInOpenRuns(db, name);
      }
      Object.assign(name, { version: (name.version ?? 1) + 1, legal_basis: basis, legal_basis_note: basis ? note : null });
      if (patch.stopped != null) name.stopped_at = patch.stopped ? (name.stopped_at ?? new Date().toISOString()) : null;
      return HttpResponse.json(viewOf(db, name));
    }),
  ];
}

/** Names for the demo: two that mean the same, one stopped. */
export function seedCompanyNames(db: PayrollDb): void {
  db.entryNames.push(
    { code: 'NAME_DEMO1', kind: 'DEDUCTION', name_ar: 'عجز الصندوق', name_en: 'Till shortage', listed: false },
    { code: 'NAME_DEMO2', kind: 'DEDUCTION', name_ar: 'نقص الكاشير', name_en: null, listed: false },
    { code: 'NAME_DEMO3', kind: 'ADDITION', name_ar: 'بدل مناسبة', name_en: 'Occasion allowance', listed: false },
    { code: 'NAME_DEMO4', kind: 'DEDUCTION', name_ar: 'زي العمل', name_en: 'Uniform', listed: false, stopped_at: '2026-12-01T07:00:00Z' },
  );
}
