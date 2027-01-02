import type { Schemas } from '@datropix/api-client';
import { HttpResponse, type RequestHandler, http } from 'msw';
import type { PayrollDb } from './payrollHandlers';

type Note = Schemas['PayrollRunNote'];
interface Store {
  /** By run and employee, newest first. */
  notes: Map<string, Note[]>;
  /** The caller's own employee record: nobody reads or writes notes on himself. */
  own: string | null;
  mayWrite: boolean;
  nextId: number;
}

const stores = new WeakMap<PayrollDb, Store>();
/** The notes of the payroll team on people of a run (T-0280 S5), as `run_notes.rs` keeps them. */
export function runNotesOf(db: PayrollDb): Store {
  const store = stores.get(db) ?? { notes: new Map(), own: null, mayWrite: true, nextId: 1 };
  stores.set(db, store);
  return store;
}
const keyOf = (run: string, employee: string) => `${run} ${employee}`;
export const noteCount = (db: PayrollDb, run: string, employee: string) => (runNotesOf(db).own === employee ? 0 : (runNotesOf(db).notes.get(keyOf(run, employee))?.length ?? 0));

const error = (status: number, code: string, details: Array<{ field: string; code: string }> = []) => HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
/** Who writes the notes of the mock. */
export const NOTE_WRITER = { id: '30000000-0000-4000-8000-000000000001', employee_code: 'E1001', full_name_ar: 'أحمد المثالي', full_name_en: 'Ahmad Almithali' };

export function runNotesHandlers(db: PayrollDb): RequestHandler[] {
  const store = runNotesOf(db);
  const path = '*/v1/payroll/runs/:runId/employees/:employeeId/notes';
  /** The run and his notes, or why not. */
  const find = (params: Record<string, unknown>, writes: boolean) => {
    const run = db.runs.find(({ id }) => id === params.runId);
    const employee = String(params.employeeId);
    if (!run || !db.payslips.get(run.id)?.some((slip) => slip.employee_id === employee)) return { refused: error(404, 'NOT_FOUND') };
    if (store.own === employee) return { refused: error(403, 'FORBIDDEN', [{ field: 'employee_id', code: 'OWN_PAYSLIP' }]) };
    const open = run.status === 'DRAFT' || run.status === 'CALCULATED';
    if (writes && !store.mayWrite) return { refused: error(403, 'FORBIDDEN') };
    if (writes && !open) return { refused: error(409, 'CONFLICT', [{ field: 'status', code: 'RUN_NOT_OPEN' }]) };
    const key = keyOf(run.id, employee);
    return { run, employee, key, notes: store.notes.get(key) ?? [], mayAdd: open && store.mayWrite };
  };
  const wrong = (text: unknown) => (typeof text !== 'string' || text.trim() === '' ? 'REQUIRED' : [...text].length > 2000 ? 'TOO_LONG' : null);
  return [
    http.get(path, ({ params }) => {
      const at = find(params, false);
      if (at.refused) return at.refused;
      return HttpResponse.json({ run_id: at.run.id, employee_id: at.employee, items: at.notes.map((note) => ({ ...note, may_change: at.mayAdd })), may_add: at.mayAdd });
    }),
    http.post(path, async ({ params, request }) => {
      const at = find(params, true);
      if (at.refused) return at.refused;
      const { text } = (await request.json()) as { text: string };
      const code = wrong(text);
      if (code) return error(400, 'VALIDATION_FAILED', [{ field: 'text', code }]);
      if (at.notes.length >= 100) return error(409, 'CONFLICT', [{ field: 'text', code: 'TOO_MANY' }]);
      const note: Note = { id: `b0000000-0000-4000-8000-${String(store.nextId++).padStart(12, '0')}`, text, created_by: NOTE_WRITER, created_at: new Date().toISOString(), updated_by: null, updated_at: null, version: 1, may_change: true };
      store.notes.set(at.key, [note, ...at.notes]);
      return HttpResponse.json(note, { status: 201 });
    }),
    http.patch(`${path}/:noteId`, async ({ params, request }) => {
      const at = find(params, true);
      if (at.refused) return at.refused;
      const { text, expected_version } = (await request.json()) as { text: string; expected_version: number };
      const note = at.notes.find(({ id }) => id === params.noteId);
      if (!note) return error(404, 'NOT_FOUND');
      const code = wrong(text);
      if (code) return error(400, 'VALIDATION_FAILED', [{ field: 'text', code }]);
      if (note.version !== expected_version) return error(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
      Object.assign(note, { text, version: note.version + 1, updated_by: NOTE_WRITER, updated_at: new Date().toISOString() });
      return HttpResponse.json(note);
    }),
    http.delete(`${path}/:noteId`, ({ params, request }) => {
      const at = find(params, true);
      if (at.refused) return at.refused;
      const note = at.notes.find(({ id }) => id === params.noteId);
      if (!note) return error(404, 'NOT_FOUND');
      if (String(note.version) !== new URL(request.url).searchParams.get('expected_version')) return error(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
      store.notes.set(at.key, at.notes.filter((one) => one !== note));
      return new HttpResponse(null, { status: 204 });
    }),
    ...(['xlsx', 'pdf'] as const).map((kind) =>
      http.get(`*/v1/payroll/runs/:runId/notes/${kind}`, ({ params }) => {
        if (!db.runs.some(({ id }) => id === params.runId)) return error(404, 'NOT_FOUND');
        const type = kind === 'pdf' ? 'application/pdf' : 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';
        return new HttpResponse(new Blob([kind === 'pdf' ? '%PDF-mock' : 'PK-mock'], { type }), { headers: { 'Content-Type': type } });
      }),
    ),
  ];
}
