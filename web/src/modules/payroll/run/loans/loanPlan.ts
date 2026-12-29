import { shiftMonth } from '@/modules/leave/leaveModel';
import type { InstallmentState, Loan, LoanInstallment, LoanSkippedMonth } from '@/modules/loans/loanTypes';

// What skipping months, taking a skip back and changing amounts will do to a loan, before anything is saved (T-0279 S2).
// The same rule as the server's `backend/crates/loans/src/month_plan.rs`, tested with the cases of its tests: the preview
// is only shown, the server works out what it stores. What only the server knows (runs of other months, the end of
// service, the employee's consent) is not guessed here: it refuses, and the page says why. Integer halalas.

/** An installment that is still open, as it is or as it would be. */
export interface OpenRow {
  month: string;
  amount: number;
  /** The skip it was added for; the id of an unsaved change when that skip is not saved yet. */
  skip: string | null;
  state: InstallmentState;
  runId: string | null;
  /** The stored installment; null = it would be written by an unsaved change. */
  seq: number | null;
}

export interface SkippedRow {
  /** Of the stored skip, or of the unsaved change. */
  id: string;
  month: string;
  /** What the month would have taken. */
  amount: number;
  canUndo: boolean;
  stored: LoanSkippedMonth | null;
}

export interface Plan {
  open: OpenRow[];
  skipped: SkippedRow[];
  /** The last month that was deducted or settled. */
  lastClosed: string | null;
}

/** One change that is not saved yet. A month, not a `seq`: the server gives new ones with every change. */
export type LoanChange =
  | { id: string; kind: 'skip'; month: string }
  | { id: string; kind: 'undo'; month: string; skipId: string }
  | { id: string; kind: 'amount'; month: string; amount: number };

/** The server's own codes. */
export type PlanRefusal =
  | 'NOT_OPEN'
  | 'ZERO_IS_SKIP'
  | 'OUT_OF_RANGE'
  | 'NOTHING_CHANGED'
  | 'LAST_INSTALLMENT'
  | 'ABOVE_BALANCE'
  | 'LAST_INSTALLMENT_TOO_SMALL'
  | 'MONTH_SKIPPED'
  | 'UNDO_LATER_FIRST'
  | 'UNDO_TOO_LATE';

export type Planned = { ok: true; plan: Plan } | { ok: false; code: PlanRefusal };

const refuse = (code: PlanRefusal): Planned => ({ ok: false, code });
const byMonth = (a: { month: string }, b: { month: string }) => a.month.localeCompare(b.month);
const isOpen = (item: LoanInstallment) => item.status === 'SCHEDULED';

export function planOf(loan: Pick<Loan, 'installments' | 'skipped_months'>): Plan {
  const closed = loan.installments.filter((item) => item.status === 'DEDUCTED' || item.status === 'SETTLED').map((item) => item.due_month);
  return {
    open: loan.installments
      .filter(isOpen)
      .map((item) => ({ month: item.due_month, amount: item.amount, skip: item.added_by_skip_id ?? null, state: item.state, runId: item.payroll_run_id, seq: item.seq }))
      .sort((a, b) => byMonth(a, b) || a.seq - b.seq),
    skipped: (loan.skipped_months ?? []).map((skip) => ({ id: skip.id, month: skip.month, amount: skip.skipped_amount, canUndo: skip.can_undo, stored: skip })).sort(byMonth),
    lastClosed: closed.sort().at(-1) ?? null,
  };
}

/** A new or moved row: no run holds it. */
const written = (row: OpenRow, change: Partial<OpenRow>): OpenRow => ({ ...row, runId: null, seq: null, state: 'SCHEDULED', ...change });

/** As the next read gives it: in order, and no 0 beside an installment of the same month or after the last one. */
function tidy({ open, skipped, lastClosed }: Plan): Plan {
  const rows = [...open].sort(byMonth);
  const last = [rows.at(-1)?.month, lastClosed].filter((month) => month != null).sort().at(-1) ?? '';
  return {
    open: rows,
    skipped: skipped.filter((skip) => skip.month < last && !rows.some((row) => row.month === skip.month)).sort(byMonth),
    lastClosed,
  };
}

/** The month takes 0, and an installment of the same amount comes after the last month. */
function skip(plan: Plan, change: LoanChange): Planned {
  const row = plan.open.find((one) => one.month === change.month);
  if (!row) return refuse('NOT_OPEN');
  const last = [plan.open.at(-1)!.month, plan.lastClosed ?? ''].sort().at(-1)!;
  return {
    ok: true,
    plan: tidy({
      ...plan,
      open: [...plan.open.filter((one) => one !== row), written(row, { month: shiftMonth(last, 1), skip: change.id })],
      skipped: [...plan.skipped, { id: change.id, month: row.month, amount: row.amount, canUndo: true, stored: null }],
    }),
  };
}

/**
 * The month takes its amount again, the month added for it goes, and the added months after it move one month earlier. What the
 * added month had taken from a change of amount goes to the new last installment.
 */
function undo(plan: Plan, skipId: string): Planned {
  const gone = plan.skipped.find((one) => one.id === skipId);
  const added = plan.open.find((row) => row.skip === skipId);
  if (!gone) return refuse('UNDO_TOO_LATE');
  // The month added for it was skipped too, or a later month is: that skip is taken back first.
  if (!added) return refuse(plan.skipped.some((one) => one.month > gone.month) ? 'UNDO_LATER_FIRST' : 'UNDO_TOO_LATE');
  if (plan.skipped.some((one) => one.month > added.month)) return refuse('UNDO_LATER_FIRST');
  // Which skip the installment had been added for before, the server does not say; its next answer does.
  const back = written(added, { month: gone.month, amount: gone.amount, skip: null });
  const open = plan.open
    .filter((row) => row !== added)
    .map((row) => (row.month > added.month ? written(row, { month: shiftMonth(row.month, -1) }) : row))
    .concat(back)
    .sort(byMonth);
  const difference = added.amount - gone.amount;
  if (difference !== 0) {
    const last = open.at(-1)!;
    if (last.amount + difference < 1) return refuse('LAST_INSTALLMENT_TOO_SMALL');
    open[open.length - 1] = written(last, { amount: last.amount + difference });
  }
  return { ok: true, plan: tidy({ ...plan, open, skipped: plan.skipped.filter((one) => one !== gone) }) };
}

/** Only the month and the last installment change: that one takes the difference. */
function changeAmount(plan: Plan, month: string, amount: number): Planned {
  const row = plan.open.find((one) => one.month === month);
  if (!row) return refuse(plan.skipped.some((one) => one.month === month) ? 'MONTH_SKIPPED' : 'NOT_OPEN');
  if (amount === 0) return refuse('ZERO_IS_SKIP');
  if (amount < 0) return refuse('OUT_OF_RANGE');
  if (amount === row.amount) return refuse('NOTHING_CHANGED');
  const last = plan.open.at(-1)!;
  if (last === row) return refuse('LAST_INSTALLMENT');
  if (amount > sumOf(plan.open)) return refuse('ABOVE_BALANCE');
  const rest = last.amount + row.amount - amount;
  if (rest < 1) return refuse('LAST_INSTALLMENT_TOO_SMALL');
  return { ok: true, plan: { ...plan, open: plan.open.map((one) => (one === row ? written(one, { amount }) : one === last ? written(one, { amount: rest }) : one)) } };
}

export const sumOf = (rows: ReadonlyArray<{ amount: number }>) => rows.reduce((sum, row) => sum + row.amount, 0);

export function applyChange(plan: Plan, change: LoanChange): Planned {
  if (change.kind === 'skip') return skip(plan, change);
  if (change.kind === 'undo') return undo(plan, change.skipId);
  return changeAmount(plan, change.month, change.amount);
}

/** All of them, one after the other, as they will be sent. */
export function applyAll(plan: Plan, changes: readonly LoanChange[]): Planned {
  let result: Planned = { ok: true, plan };
  for (const change of changes) {
    if (!result.ok) break;
    result = applyChange(result.plan, change);
  }
  return result;
}

/** The most one month can take: the last installment keeps at least one halala. */
export function mostOf(plan: Plan, month: string): number | null {
  const row = plan.open.find((one) => one.month === month);
  const last = plan.open.at(-1);
  return row && last && row !== last ? row.amount + last.amount - 1 : null;
}

export type Staged = { ok: true; changes: LoanChange[] } | { ok: false; code: PlanRefusal | 'BUILT_ON' };

const staged = (plan: Plan, changes: LoanChange[]): Staged => {
  const result = applyAll(plan, changes);
  return result.ok ? { ok: true, changes } : result;
};

/** Without one of the unsaved changes; refused when another one is built on it. */
export function withoutChange(plan: Plan, changes: readonly LoanChange[], id: string): Staged {
  const rest = staged(plan, changes.filter((change) => change.id !== id));
  return rest.ok ? rest : { ok: false, code: 'BUILT_ON' };
}

/**
 * With one more. What takes an unsaved change of the same month back removes that change, so that nothing is sent only to be
 * undone; another amount for the same month takes the place of the first one.
 */
export function withChange(plan: Plan, changes: readonly LoanChange[], next: LoanChange): Staged {
  const opposite = next.kind === 'skip' ? changes.find((one) => one.kind === 'undo' && one.month === next.month) : next.kind === 'undo' ? changes.find((one) => one.id === next.skipId) : undefined;
  if (opposite) {
    const rest = withoutChange(plan, changes, opposite.id);
    if (rest.ok || next.kind === 'undo') return rest;
  }
  const earlier = next.kind === 'amount' ? changes.map((one) => one.kind === 'amount' && one.month === next.month).lastIndexOf(true) : -1;
  if (next.kind === 'amount' && earlier >= 0) {
    const before = applyAll(plan, changes.slice(0, earlier));
    const was = before.ok ? before.plan.open.find((row) => row.month === next.month)?.amount : undefined;
    const replaced = was === next.amount ? withoutChange(plan, changes, changes[earlier]!.id) : staged(plan, changes.map((one, index) => (index === earlier ? { ...next, id: one.id } : one)));
    if (replaced.ok) return replaced;
    if (was === next.amount) return replaced;
  }
  return staged(plan, [...changes, next]);
}

/** Do two schedules take the same in the same months? */
export const sameSchedule = (a: Plan, b: Plan): boolean =>
  JSON.stringify(a.open.map(({ month, amount }) => [month, amount])) === JSON.stringify(b.open.map(({ month, amount }) => [month, amount])) &&
  JSON.stringify(a.skipped.map(({ month }) => month)) === JSON.stringify(b.skipped.map(({ month }) => month));
