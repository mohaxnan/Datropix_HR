import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PayrollEntryEvent, PayrollEntryRecord, PayslipSource, RunEntry } from '@/modules/payroll/payrollTypes';
import type { PayrollDb } from './payrollHandlers';

// Who entered, changed and deleted the amounts of a run, and why (T-0278 S3), as `payroll::entry_history` reads it from the log.

export interface EntryHistoryMock {
  /** By entry id, in the order of the first event. */
  records: Map<string, { run_id: string; employee_id: string; record: PayrollEntryRecord }>;
  /** The records behind the amounts of other modules, by employee id: written with his next payslip. */
  sources: Map<string, PayslipSource[]>;
}

export const createEntryHistoryMock = (): EntryHistoryMock => ({ records: new Map(), sources: new Map() });

/** 3 to 300 characters when a reason is sent. */
export const reasonProblem = (reason: string | null | undefined) =>
  reason != null && ([...reason.trim()].length < 3 || [...reason.trim()].length > 300) ? [{ field: 'reason', code: 'LENGTH' }] : [];

const valuesOf = (entry: RunEntry) => ({
  code: entry.code,
  name_ar: entry.name_ar ?? null,
  name_en: entry.name_en ?? null,
  amount: entry.amount,
  overtime_minutes: entry.overtime_minutes,
  days: entry.days ?? null,
  consent_on: entry.consent_on ?? null,
  payment_way: entry.payment_way ?? ('IN_RUN' as const),
});

/** The signed-in person, by his employee record. */
function actor(db: PayrollDb): Schemas['EmployeeRef'] | null {
  const me = db.people.employees.find((employee) => employee.id === db.myEmployeeId) ?? db.people.employees[0];
  return me ? { id: me.id, employee_code: me.employee_code, full_name_ar: me.full_name_ar, full_name_en: me.full_name_en } : null;
}

/** Writes one event: `before` null = added, `after` null = deleted. */
export function noteEntry(db: PayrollDb, before: RunEntry | null, after: RunEntry | null, reason: string | null | undefined) {
  const entry = after ?? before;
  if (!entry) return;
  const known = db.history.records.get(entry.id) ?? {
    run_id: entry.run_id,
    employee_id: entry.employee_id,
    record: { entry_id: entry.id, kind: entry.kind, deleted: false, events: [] },
  };
  const event: PayrollEntryEvent = {
    at: new Date().toISOString(),
    action: before === null ? 'ADDED' : after === null ? 'DELETED' : 'CHANGED',
    actor_kind: 'USER',
    by: actor(db),
    source: null,
    before: before && valuesOf(before),
    after: after && valuesOf(after),
    note_changed: before !== null && after !== null && (before.note ?? '') !== (after.note ?? ''),
    reason: reason?.trim() || null,
  };
  known.record.events.push(event);
  known.record.deleted = after === null;
  db.history.records.set(entry.id, known);
}

export function entryHistoryHandlers(db: PayrollDb): RequestHandler[] {
  return [
    http.get('*/v1/payroll/runs/:runId/employees/:employeeId/entry-history', ({ params }) => {
      const { runId, employeeId } = params;
      if (!db.runs.some((run) => run.id === runId) || !db.people.employees.some((employee) => employee.id === employeeId)) {
        return HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'mock', request_id: 'mock-request', details: [] } }, { status: 404 });
      }
      const known = [...db.history.records.values()].filter((one) => one.run_id === runId && one.employee_id === employeeId).map(({ record }) => record);
      // An entry whose changes were not recorded has no events.
      const silent = db.entries
        .filter((entry) => entry.run_id === runId && entry.employee_id === employeeId && !db.history.records.has(entry.id))
        .map((entry): PayrollEntryRecord => ({ entry_id: entry.id, kind: entry.kind, deleted: false, events: [] }));
      return HttpResponse.json({ run_id: runId, employee_id: employeeId, entries: [...silent, ...known] });
    }),
  ];
}
