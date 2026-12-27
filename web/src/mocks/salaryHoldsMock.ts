import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { shiftMonth } from '@/modules/leave/leaveModel';
import type { PayLine, PayrollRun, Payslip, PayslipEmployee } from '@/modules/payroll/payrollTypes';
import type { PayrollDb } from './payrollHandlers';

/**
 * Court-order salary holds and the people a run leaves out (T-0244 S7), with the rules of
 * `backend/crates/payroll/src/holds.rs` and `exclusions.rs`: the same checks in the same order, the same error codes.
 * Simplified: the half of the wage (Art. 93) is taken of the gross, with every deduction but the GOSI share counted in
 * it, and a court decision that allows more than half is not read. Synthetic only.
 */

type Hold = Schemas['SalaryHold'];
type HoldInput = Schemas['SalaryHoldInput'];
type ReleaseInput = Schemas['SalaryHoldReleaseInput'];
type HoldMonth = Schemas['SalaryHoldMonth'];
type Reason = Schemas['PayrollExclusionReason'];

interface HoldsMock {
  holds: Hold[];
  /** Reasons the mock calculation does not find by itself (NO_CONTRACT, CONTRACT_ENDED), by run → employee. */
  reasons: Map<string, Map<string, Reason>>;
  /** LOCKED months given back by a release: the corrections the next run pays. */
  givenBack: Array<HoldMonth & { employee_id: string }>;
  /** Every release body, for tests. */
  releases: ReleaseInput[];
  seq: number;
}

const stores = new WeakMap<PayrollDb, HoldsMock>();

export function holdsOf(db: PayrollDb): HoldsMock {
  let store = stores.get(db);
  if (!store) {
    store = { holds: [], reasons: new Map(), givenBack: [], releases: [], seq: 0 };
    stores.set(db, store);
  }
  return store;
}

export const LINE = 'SALARY_HELD';
export const LIMITED = 'SALARY_HOLD_LIMITED';
const REASONS: readonly Reason[] = ['SALARY_HELD', 'NO_CONTRACT', 'CONTRACT_ENDED', 'NET_ZERO', 'NET_NEGATIVE'];
const T0 = '2026-12-01T07:00:00Z';
const MONTH = /^\d{4}-(0[1-9]|1[0-2])$/;
const isOpen = (run: Pick<PayrollRun, 'status'>) => run.status === 'DRAFT' || run.status === 'CALCULATED';

/** The hold that applies to `month`: from its first month, not cancelled, open or released after the month was sent. */
export function holdFor(db: PayrollDb, employeeId: string, month: string): Hold | undefined {
  return holdsOf(db).holds.find(
    (hold) =>
      hold.employee_id === employeeId &&
      hold.from_month <= month &&
      hold.cancel_reference === null &&
      (hold.released_at === null || (hold.to_month !== null && month <= hold.to_month)),
  );
}

/** A test sets a reason that the mock calculation cannot reach. */
export function leaveOut(db: PayrollDb, runId: string, employeeId: string, reason: Reason): void {
  const store = holdsOf(db);
  const run = store.reasons.get(runId) ?? new Map<string, Reason>();
  run.set(employeeId, reason);
  store.reasons.set(runId, run);
}

/**
 * `holds::withhold` on the lines of one payslip, after every other line: a SALARY_HELD deduction of what the order
 * asks, within the half of the wage less what is deducted already, within the cap of the debt kind, never past the
 * net. True = less than ordered was kept (SALARY_HOLD_LIMITED).
 */
export function withhold(db: PayrollDb, run: Pick<PayrollRun, 'month'>, employeeId: string, lines: PayLine[]): boolean {
  const hold = holdFor(db, employeeId, run.month);
  if (!hold) return false;
  const sum = (pick: (line: PayLine) => boolean) => lines.filter(pick).reduce((total, line) => total + line.amount, 0);
  const wage = Math.max(sum((line) => line.kind === 'EARNING'), 0);
  const deducted = sum((line) => line.kind === 'DEDUCTION');
  const taken = sum((line) => line.kind === 'DEDUCTION' && line.code !== 'GOSI_EMPLOYEE');
  const ordered = hold.month_amount !== null ? Math.min(hold.month_amount, wage) : Math.floor((wage * (hold.share_bp ?? 0)) / 10_000);
  const cap = hold.debt_kind === 'NAFAQA' ? Math.floor(wage / 2) : Math.floor(wage / 3);
  const room = Math.max(Math.min(Math.floor(wage / 2) - taken, cap), 0);
  const kept = Math.min(ordered, room, Math.max(wage - deducted, 0));
  if (kept > 0) lines.push({ code: LINE, kind: 'DEDUCTION', amount: kept, quantity: null, unit: null, rate_bp: null });
  return kept < ordered;
}

const heldOf = (slip: Pick<Payslip, 'lines'>) => slip.lines.reduce((sum, line) => sum + (line.code === LINE && line.kind === 'DEDUCTION' ? line.amount : 0), 0);

/** `Payslip.held_amount`: what a hold kept back of the payslip; left out when nothing was kept (as the server). */
export function heldAmountField(lines: Payslip['lines']): { held_amount?: number } {
  const held = heldOf({ lines });
  return held > 0 ? { held_amount: held } : {};
}

/** `exclusions::list`: who the calculated run does not pay, by reason in the server's order. */
export function exclusionsOf(db: PayrollDb, run: PayrollRun, facts: (slip: Payslip) => PayslipEmployee): Schemas['PayrollRunExclusions'] {
  const slips = db.payslips.get(run.id) ?? [];
  const seeded = holdsOf(db).reasons.get(run.id);
  const people = new Map<Reason, Schemas['PayrollExcludedPerson'][]>();
  for (const slip of slips) {
    const held = heldOf(slip);
    const reason: Reason | null =
      seeded?.get(slip.employee_id) ??
      (held > 0 && slip.net_amount === 0 ? 'SALARY_HELD' : slip.net_amount === 0 ? 'NET_ZERO' : slip.net_amount < 0 ? 'NET_NEGATIVE' : null);
    if (!reason) continue;
    const hold = reason === 'SALARY_HELD' ? holdFor(db, slip.employee_id, run.month) : undefined;
    const list = people.get(reason) ?? [];
    // The net of the payslip for every reason, as exclusions.rs (zero when a hold kept it all).
    // `given_back`: a release of a cancelled order gave this month's kept part back (`held_amount` stays what the run kept).
    const givenBack = held > 0 && holdsOf(db).givenBack.some((one) => one.run_id === run.id && one.employee_id === slip.employee_id);
    list.push({ employee: facts(slip), hold_id: hold?.id ?? null, net_amount: slip.net_amount, held_amount: held > 0 ? held : null, given_back: givenBack });
    people.set(reason, list);
  }
  const groups = REASONS.flatMap((reason) => {
    const list = (people.get(reason) ?? []).sort((a, b) => a.employee.employee_code.localeCompare(b.employee.employee_code));
    return list.length > 0 ? [{ reason, count: list.length, people: list }] : [];
  });
  return { run_id: run.id, month: run.month, status: run.status, total: groups.reduce((sum, group) => sum + group.count, 0), groups };
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: code, request_id: 'mock', details } }, { status });
}
const invalid = (field: string, code: string) => error(400, 'VALIDATION_FAILED', [{ field, code }]);
const conflict = (field: string, code: string) => error(409, 'CONFLICT', [{ field, code }]);

function checkedReference(reference: string | null | undefined, field: string) {
  const trimmed = (reference ?? '').trim();
  if (!trimmed) return invalid(field, 'REQUIRED');
  if ([...trimmed].length > 120) return invalid(field, 'TOO_LONG');
  return null;
}
const reasonRefused = (reason: string) => {
  const count = [...reason.trim()].length;
  return count < 10 || count > 300 ? invalid('reason', 'LENGTH') : null;
};

interface Fate {
  /** STOP: the last month that keeps the hold; null for GIVE_BACK. */
  toMonth: string | null;
  kept: HoldMonth[];
  given_back: HoldMonth[];
  recalculate: HoldMonth[];
  /** GIVE_BACK: a held month sent and not locked (HELD_RUN_SENT). The mock has no TOO_MANY_CORRECTIONS. */
  blocked: Schemas['SalaryHoldReleaseBlock'] | null;
}

/**
 * `holds::fate`, shared by the release and its preview: every month the hold kept something back of, and what ending
 * it now does with each. STOP keeps every month up to the legal entity's last sent month; GIVE_BACK gives the LOCKED
 * months back and is refused by a REVIEWED / APPROVED one.
 */
function fateOf(db: PayrollDb, hold: Hold, sentMonths: readonly string[], giveBack: boolean): Fate & { held: Array<{ run: PayrollRun; month: HoldMonth }> } {
  const held = db.runs
    .filter((run) => run.month >= hold.from_month)
    .flatMap((run) => {
      const slip = db.payslips.get(run.id)?.find((one) => one.employee_id === hold.employee_id);
      const amount = slip ? heldOf(slip) : 0;
      return amount > 0 ? [{ run, month: { run_id: run.id, month: run.month, amount } }] : [];
    })
    .sort((a, b) => a.run.month.localeCompare(b.run.month));
  const toMonth = giveBack ? null : (sentMonths.at(-1) ?? shiftMonth(hold.from_month, -1));
  const fate: Fate = { toMonth, kept: [], given_back: [], recalculate: [], blocked: null };
  for (const { run, month } of held) {
    if (isOpen(run) && !(toMonth !== null && run.month <= toMonth)) fate.recalculate.push(month);
    else if (!giveBack) fate.kept.push(month);
    else if (run.status === 'LOCKED') fate.given_back.push(month);
    else if (run.status === 'REVIEWED' || run.status === 'APPROVED') fate.blocked ??= { ...month, code: 'HELD_RUN_SENT' };
  }
  return { ...fate, held };
}

export function createSalaryHoldHandlers(db: PayrollDb, { facts }: { facts: (slip: Payslip) => PayslipEmployee }): RequestHandler[] {
  const store = holdsOf(db);
  /** The signed-in user is the first employee (as `sendingStopsMock`); he never holds or releases his own salary. */
  const own = (id: string) => (db.myEmployeeId ?? db.people.employees[0]?.id) === id;
  const employeeOf = (id: string) => db.people.employees.find((employee) => employee.id === id);
  const runsOf = (employeeId: string) => db.runs.filter((run) => run.legal_entity_id === employeeOf(employeeId)?.legal_entity_id);
  const stale = (run: PayrollRun) => {
    if (isOpen(run) && db.payslips.has(run.id)) run.needs_recalculation = true;
  };
  const sentMonthsOf = (id: string, hold: Hold) =>
    runsOf(id)
      .filter((run) => run.month >= hold.from_month && !isOpen(run))
      .map((run) => run.month)
      .sort();
  /** The checks the release and the preview share after the hold is found, in the server's order: 403, then 409. */
  const refusalFor = (id: string, hold: Hold) => {
    if (own(id)) return error(403, 'FORBIDDEN', [{ field: 'employee_id', code: 'OWN_PAYSLIP' }]);
    if (hold.released_at !== null) return conflict('status', 'ALREADY_RELEASED');
    return null;
  };

  return [
    http.get('*/v1/payroll/employees/:employeeId/salary-holds', ({ params }) => {
      const id = String(params.employeeId);
      if (!employeeOf(id)) return error(404, 'NOT_FOUND');
      return HttpResponse.json({ items: store.holds.filter((hold) => hold.employee_id === id).reverse() });
    }),
    http.post('*/v1/payroll/employees/:employeeId/salary-holds', async ({ params, request }) => {
      const id = String(params.employeeId);
      const input = (await request.json()) as HoldInput;
      if (input.reason_code !== 'COURT_ORDER' || (input.debt_kind !== 'NAFAQA' && input.debt_kind !== 'OTHER')) return error(400, 'BAD_REQUEST');
      if (!MONTH.test(input.from_month ?? '')) return invalid('from_month', 'INVALID_FORMAT');
      const reference = checkedReference(input.document_reference, 'document_reference');
      if (reference) return reference;
      const share = input.share_bp ?? null;
      const amount = input.month_amount ?? null;
      if ((share === null) === (amount === null)) return invalid('month_amount', 'ONE_OF_TWO');
      if (share !== null && (share < 1 || share > 10_000)) return invalid('share_bp', 'OUT_OF_RANGE');
      if (amount !== null && (amount < 1 || amount > 100_000_000_000)) return invalid('month_amount', 'OUT_OF_RANGE');
      const reason = reasonRefused(input.reason);
      if (reason) return reason;
      if (!employeeOf(id)) return error(404, 'NOT_FOUND');
      if (own(id)) return error(403, 'FORBIDDEN', [{ field: 'employee_id', code: 'OWN_PAYSLIP' }]);
      const later = runsOf(id).filter((run) => run.month >= input.from_month);
      if (later.some((run) => !isOpen(run))) return conflict('from_month', 'MONTH_SENT');
      if (store.holds.some((hold) => hold.employee_id === id && hold.released_at === null)) return conflict('employee_id', 'ALREADY_HELD');
      // In one transaction on the server: the open runs are marked only when the hold is stored.
      later.forEach(stale);
      const hold: Hold = {
        id: `98000000-0000-4000-8000-${String(++store.seq).padStart(12, '0')}`,
        employee_id: id,
        from_month: input.from_month,
        reason_code: 'COURT_ORDER',
        document_reference: input.document_reference.trim(),
        debt_kind: input.debt_kind,
        share_bp: share,
        month_amount: amount,
        reason: input.reason.trim(),
        created_at: T0,
        created_by: null,
        released_at: null,
        to_month: null,
        released_by: null,
        release_reason: null,
        cancel_reference: null,
      };
      store.holds.push(hold);
      return HttpResponse.json(hold, { status: 201 });
    }),
    http.post('*/v1/payroll/employees/:employeeId/salary-holds/:holdId/release', async ({ params, request }) => {
      const id = String(params.employeeId);
      const input = (await request.json()) as ReleaseInput;
      store.releases.push(input);
      const reason = reasonRefused(input.reason);
      if (reason) return reason;
      const giveBack = input.give_back === true;
      if (giveBack) {
        const reference = checkedReference(input.cancel_reference, 'cancel_reference');
        if (reference) return reference;
      } else if (input.cancel_reference != null) return invalid('cancel_reference', 'NOT_ALLOWED');
      const hold = store.holds.find((one) => one.id === params.holdId && one.employee_id === id);
      if (!hold) return error(404, 'NOT_FOUND');
      const refusal = refusalFor(id, hold);
      if (refusal) return refusal;
      const fate = fateOf(db, hold, sentMonthsOf(id, hold), giveBack);
      if (fate.blocked) return conflict('status', 'HELD_RUN_SENT');
      const { toMonth, given_back, recalculate } = fate;
      for (const { run, month } of fate.held) {
        if (recalculate.includes(month)) run.needs_recalculation = true;
        if (given_back.includes(month)) store.givenBack.push({ ...month, employee_id: id });
      }
      if (given_back.length > 0) runsOf(id).filter((run) => run.month > given_back[0]!.month).forEach(stale);
      Object.assign(hold, {
        released_at: new Date().toISOString(),
        released_by: null,
        release_reason: input.reason.trim(),
        cancel_reference: giveBack ? (input.cancel_reference ?? '').trim() : null,
        to_month: toMonth,
      } satisfies Partial<Hold>);
      return HttpResponse.json({ hold, given_back, recalculate } satisfies Schemas['SalaryHoldRelease']);
    }),
    // Read only, as `holds::preview`: the release's own rule, nothing marked, stored or audited.
    http.get('*/v1/payroll/employees/:employeeId/salary-holds/:holdId/release-preview', ({ params, request }) => {
      const id = String(params.employeeId);
      const mode = new URL(request.url).searchParams.get('mode');
      if (mode !== 'STOP' && mode !== 'GIVE_BACK') return invalid('mode', 'INVALID');
      const hold = store.holds.find((one) => one.id === params.holdId && one.employee_id === id);
      if (!hold) return error(404, 'NOT_FOUND');
      const refusal = refusalFor(id, hold);
      if (refusal) return refusal;
      const giveBack = mode === 'GIVE_BACK';
      const fate = fateOf(db, hold, sentMonthsOf(id, hold), giveBack);
      const lastGiven = fate.given_back.at(-1)?.month;
      const next = lastGiven
        ? runsOf(id)
            .filter((run) => isOpen(run) && run.month > lastGiven)
            .sort((a, b) => a.month.localeCompare(b.month))[0]
        : undefined;
      return HttpResponse.json({
        hold_id: hold.id,
        mode,
        to_month: fate.toMonth,
        stops_from: fate.toMonth === null ? hold.from_month : shiftMonth(fate.toMonth, 1),
        kept: fate.kept,
        given_back: fate.given_back,
        given_back_total: fate.given_back.reduce((sum, one) => sum + one.amount, 0),
        paid_in: next ? { run_id: next.id, month: next.month } : null,
        recalculate: fate.recalculate,
        blocked_by: fate.blocked,
      } satisfies Schemas['SalaryHoldReleasePreview']);
    }),
    http.get('*/v1/payroll/runs/:runId/exclusions', ({ params }) => {
      const run = db.runs.find((one) => one.id === params.runId);
      if (!run) return error(404, 'NOT_FOUND');
      if (run.status === 'DRAFT' || !db.payslips.has(run.id)) return conflict('status', 'NOT_CALCULATED');
      return HttpResponse.json(exclusionsOf(db, run, facts));
    }),
  ];
}
