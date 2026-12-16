import { http, HttpResponse } from 'msw';
import type { CompanyEntryName, CompanyEntryNamePatch, EntryName, PayrollRun } from '@/modules/payroll/payrollTypes';
import { listedName, matchKey, nameRefusal } from './entryNames';
import type { PayrollDb } from './payrollHandlers';

/** The company's own names in the payroll mock, as backend `company_names.rs` (T-0170). */

/** A remembered name; `stopped_at` is set while the company does not use it. */
export type MockEntryName = EntryName & { stopped_at?: string | null };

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

export function companyNameHandlers(db: PayrollDb) {
  return [
    http.get('*/v1/payroll/company-entry-names', () =>
      HttpResponse.json({
        items: db.entryNames
          .map((name) => viewOf(db, name))
          .sort((a, b) => a.kind.localeCompare(b.kind) || a.name_ar.localeCompare(b.name_ar, 'ar')),
      }),
    ),
    http.patch('*/v1/payroll/company-entry-names/:code', async ({ params, request }) => {
      const name = db.entryNames.find((item) => item.code === params.code);
      if (!name) return refused(404);
      const patch = (await request.json()) as CompanyEntryNamePatch;
      if (patch.name_ar != null || patch.name_en != null) {
        const clean = (text: string) => text.replace(/\s+/g, ' ').trim();
        const name_ar = clean(patch.name_ar ?? name.name_ar);
        const name_en = clean(patch.name_en ?? name.name_en ?? '') || null;
        if (listedName(name.kind, name_ar)) return refused(409, [{ field: 'name_ar', code: 'LISTED_NAME' }]);
        const problems = [...nameRefusal.name('name_ar', name_ar), ...(name_en ? nameRefusal.name('name_en', name_en) : [])];
        if (problems.length > 0) return refused(400, problems);
        const same = db.entryNames.some((item) => item !== name && item.kind === name.kind && matchKey(item.name_ar) === matchKey(name_ar));
        if (same) return refused(409, [{ field: 'name_ar', code: 'NAME_TAKEN' }]);
        const changed = name_ar !== name.name_ar || name_en !== name.name_en;
        Object.assign(name, { name_ar, name_en });
        if (changed) renameInOpenRuns(db, name);
      }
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
