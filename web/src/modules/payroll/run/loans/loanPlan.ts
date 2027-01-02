import { shiftMonth } from '@/modules/leave/leaveModel';
import type { InstallmentState, Loan, LoanInstallment, LoanSkippedMonth } from '@/modules/loans/loanTypes';

// What skipping months, taking a skip back and changing amounts will do to a loan, before anything is saved (T-0279 S2).
// The same rule as the server's `backend/crates/loans/src/month_plan.rs`, tested with the cases of its tests: the preview
// is only shown, the server works out what it stores. What only the server knows (runs of other months, the end of
// service, the employee's consent) is not guessed here: it refuses, and the page says why. Integer halalas.

/** An installment that is still open, as it is or as it would be. */
export interface OpenRow {
  /** Names this very installment through all unsaved changes: two can stand in one month. A stored one is named by its `seq`. */
  key: string;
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
  /** The months that read 0. */
  skipped: SkippedRow[];
  /** Every skip, the latest last: one is not shown while an installment stands in its month, and is again once that one goes. */
  skips: SkippedRow[];
  /** The months with a deducted, settled or forgiven installment, in order. */
  closed: string[];
}

/** One change that is not saved yet; `month` = where it is seen with all unsaved changes made ([`named`]), `row` = the `key` of the installment. The added or returned one has the id of its change as key. */
export type LoanChange =
  | { id: string; kind: 'skip'; month: string; row: string }
  | { id: string; kind: 'undo'; month: string; skipId: string }
  | { id: string; kind: 'amount'; month: string; row: string; amount: number };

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
  | 'UNDO_TOO_LATE'
  | 'MONTH_HAS_INSTALLMENT';

export type Planned = { ok: true; plan: Plan } | { ok: false; code: PlanRefusal };

const refuse = (code: PlanRefusal): Planned => ({ ok: false, code });
const byMonth = (a: { month: string }, b: { month: string }) => a.month.localeCompare(b.month);
/** In one month what is written later comes later, as its `seq` on the server will. */
const inOrder = (rows: OpenRow[]) => [...rows].sort((a, b) => byMonth(a, b) || (a.seq ?? Infinity) - (b.seq ?? Infinity) || 0);
export const keyOf = (item: Pick<LoanInstallment, 'seq'>) => String(item.seq);
const isOpen = (item: LoanInstallment) => item.status === 'SCHEDULED';

/**
 * The money of an early payment, written beside the new plan of the rest: no installment of its month. The server does not mark
 * it, but writes it as the first row of a schedule version, in the month of the first installment of that version.
 */
export const isEarlyPayment = (item: LoanInstallment, all: readonly LoanInstallment[]) =>
  item.status === 'SETTLED' && all.some((other) => other.schedule_version === item.schedule_version && other.due_month === item.due_month && other.seq > item.seq);

/**
 * The first month of the deductions, for a list. Of a loan that was forgiven before a month took anything the server names the first
 * month that was forgiven; after an early payment that is a later one than the schedule began with.
 */
export function firstMonthOf(loan: Pick<Loan, 'installments' | 'forgiven' | 'first_deduction_month'>): string | null {
  const months = loan.installments.filter((item) => !isEarlyPayment(item, loan.installments));
  const nothingTaken = months.every((item) => item.status === 'FORGIVEN' || item.status === 'CANCELLED');
  const began = loan.forgiven && nothingTaken ? months.map((item) => item.due_month).sort()[0] : undefined;
  return began ?? loan.first_deduction_month ?? null;
}

export function planOf(loan: Pick<Loan, 'installments' | 'skipped_months'>): Plan {
  const closed = loan.installments.filter((item) => item.status === 'DEDUCTED' || item.status === 'FORGIVEN' || (item.status === 'SETTLED' && !isEarlyPayment(item, loan.installments)));
  const skipped = (loan.skipped_months ?? []).map((skip): SkippedRow => ({ id: skip.id, month: skip.month, amount: skip.skipped_amount, canUndo: skip.can_undo, stored: skip }));
  return {
    open: loan.installments
      .filter(isOpen)
      .map((item) => ({ key: keyOf(item), month: item.due_month, amount: item.amount, skip: item.added_by_skip_id ?? null, state: item.state, runId: item.payroll_run_id, seq: item.seq }))
      .sort((a, b) => byMonth(a, b) || a.seq - b.seq),
    skipped: [...skipped].sort(byMonth),
    skips: skipped,
    closed: [...new Set(closed.map((item) => item.due_month))].sort(),
  };
}

/** A new or moved row: no run holds it. */
const written = (row: OpenRow, change: Partial<OpenRow>): OpenRow => ({ ...row, runId: null, seq: null, state: 'SCHEDULED', ...change });

/** The last month with an installment; '' = none. */
export const lastMonth = ({ open, closed }: Pick<Plan, 'open' | 'closed'>) => [open.at(-1)?.month ?? '', closed.at(-1) ?? ''].sort().at(-1)!;

/** As the next read gives it: in order, and no 0 beside an installment of the same month, open or closed, or after the last one. */
function tidy({ open, skips, closed }: Omit<Plan, 'skipped'>): Plan {
  const rows = inOrder(open);
  const last = lastMonth({ open: rows, closed });
  return {
    open: rows,
    skipped: skips.filter((skip, index) => skip.month < last && !skips.some((other, at) => at > index && other.month === skip.month) && !closed.includes(skip.month) && !rows.some((row) => row.month === skip.month)).sort(byMonth),
    skips,
    closed,
  };
}

/** The month takes 0, and an installment of the same amount comes after the last month. */
function skip(plan: Plan, change: Extract<LoanChange, { kind: 'skip' }>): Planned {
  const row = plan.open.find((one) => one.key === change.row);
  if (!row) return refuse('NOT_OPEN');
  return {
    ok: true,
    plan: tidy({
      ...plan,
      open: [...plan.open.filter((one) => one !== row), written(row, { key: change.id, month: shiftMonth(lastMonth(plan), 1), skip: change.id })],
      skips: [...plan.skips, { id: change.id, month: row.month, amount: row.amount, canUndo: true, stored: null }],
    }),
  };
}

/**
 * The month takes its amount again, the month added for it goes, and the added months after it move one month earlier. What the
 * added month had taken from a change of amount goes to the new last installment.
 */
function undo(plan: Plan, { id, skipId }: Extract<LoanChange, { kind: 'undo' }>): Planned {
  const gone = plan.skipped.find((one) => one.id === skipId);
  const added = plan.open.find((row) => row.skip === skipId);
  if (!gone) return refuse('UNDO_TOO_LATE');
  // The month added for it was skipped too, or a later month is: that skip is taken back first.
  if (!added) return refuse(plan.skipped.some((one) => one.month > gone.month) ? 'UNDO_LATER_FIRST' : 'UNDO_TOO_LATE');
  if (plan.skipped.some((one) => one.month > added.month)) return refuse('UNDO_LATER_FIRST');
  // Which skip the installment had been added for before, the server does not say; its next answer does.
  const back = written(added, { key: id, month: gone.month, amount: gone.amount, skip: null });
  const stays = plan.open.filter((row) => row !== added && row.month <= added.month);
  const moved = plan.open.filter((row) => row.month > added.month).map((row) => written(row, { month: shiftMonth(row.month, -1) }));
  const open = inOrder([...stays, back, ...moved]);
  const difference = added.amount - gone.amount;
  if (difference !== 0) {
    // Of two in the last month, the one that stays as it is takes it.
    const end = open.at(-1)!.month;
    const last = stays.filter((row) => row.month === end).at(-1) ?? open.at(-1)!;
    if (last.amount + difference < 1) return refuse('LAST_INSTALLMENT_TOO_SMALL');
    open[open.indexOf(last)] = written(last, { amount: last.amount + difference });
  }
  return { ok: true, plan: tidy({ ...plan, open, skips: plan.skips.filter((one) => one.id !== gone.id) }) };
}

/** Only the month and the last installment change: that one takes the difference. */
function changeAmount(plan: Plan, { row: key, month, amount }: Extract<LoanChange, { kind: 'amount' }>): Planned {
  const row = plan.open.find((one) => one.key === key);
  if (!row) return refuse(plan.skipped.some((one) => one.month === month) ? 'MONTH_SKIPPED' : 'NOT_OPEN');
  if (amount === 0) return refuse('ZERO_IS_SKIP');
  if (amount < 0) return refuse('OUT_OF_RANGE');
  if (amount === row.amount) return refuse('NOTHING_CHANGED');
  const last = plan.open.at(-1)!;
  if (last === row) return refuse('LAST_INSTALLMENT');
  if (amount > sumOf(plan.open)) return refuse('ABOVE_BALANCE');
  const rest = last.amount + row.amount - amount;
  if (rest < 1) return refuse('LAST_INSTALLMENT_TOO_SMALL');
  return { ok: true, plan: tidy({ ...plan, open: [...plan.open.filter((one) => one !== row && one !== last), written(row, { amount }), written(last, { amount: rest })] }) };
}

export const sumOf = (rows: ReadonlyArray<{ amount: number }>) => rows.reduce((sum, row) => sum + row.amount, 0);

export function applyChange(plan: Plan, change: LoanChange): Planned {
  const result = change.kind === 'skip' ? skip(plan, change) : change.kind === 'undo' ? undo(plan, change) : changeAmount(plan, change);
  return result.ok && takesTwo(plan, result.plan) ? refuse('MONTH_HAS_INSTALLMENT') : result;
}

/** Would a month take one more installment beside another, open, deducted or settled? */
function takesTwo(before: Plan, after: Plan): boolean {
  const count = (plan: Plan, month: string) => plan.open.filter((row) => row.month === month).length;
  return after.open.some(({ month }) => count(after, month) > count(before, month) && (count(after, month) > 1 || after.closed.includes(month)));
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
export function mostOf(plan: Plan, key: string): number | null {
  const row = plan.open.find((one) => one.key === key);
  const last = plan.open.at(-1);
  return row && last && row !== last ? row.amount + last.amount - 1 : null;
}

export type Staged = { ok: true; changes: LoanChange[] } | { ok: false; code: PlanRefusal | 'BUILT_ON' };

/**
 * The changes with the months they are seen in once all of them are made: an added month moves when an earlier change is added
 * or taken away. Of an installment that a later change replaced, the month it had when it was changed.
 */
export function named(plan: Plan, changes: readonly LoanChange[]): LoanChange[] {
  const then: string[] = [];
  let now = plan;
  for (const change of changes) {
    then.push((change.kind === 'undo' ? undefined : now.open.find((row) => row.key === change.row)?.month) ?? change.month);
    const result = applyChange(now, change);
    if (!result.ok) return [...changes];
    now = result.plan;
  }
  return changes.map((change, index) => ({ ...change, month: (change.kind === 'amount' ? now.open.find((row) => row.key === change.row)?.month : undefined) ?? then[index]! }));
}

const staged = (plan: Plan, changes: LoanChange[]): Staged => {
  const result = applyAll(plan, changes);
  return result.ok ? { ok: true, changes: named(plan, changes) } : result;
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
  const opposite = next.kind === 'skip' ? changes.find((one) => one.kind === 'undo' && one.id === next.row) : next.kind === 'undo' ? changes.find((one) => one.id === next.skipId) : undefined;
  if (opposite) {
    const rest = withoutChange(plan, changes, opposite.id);
    if (rest.ok || next.kind === 'undo') return rest;
  }
  const earlier = next.kind === 'amount' ? changes.map((one) => one.kind === 'amount' && one.row === next.row).lastIndexOf(true) : -1;
  if (next.kind === 'amount' && earlier >= 0) {
    const before = applyAll(plan, changes.slice(0, earlier));
    const was = before.ok ? before.plan.open.find((row) => row.key === next.row)?.amount : undefined;
    const replaced = was === next.amount ? withoutChange(plan, changes, changes[earlier]!.id) : staged(plan, changes.map((one, index) => (index === earlier ? { ...next, id: one.id } : one)));
    if (replaced.ok) return replaced;
    if (was === next.amount) return replaced;
  }
  return staged(plan, [...changes, next]);
}

/** Do two schedules take the same in the same months? The months with 0 are left out: the server shows none beside a settled installment. */
export function sameSchedule(a: Plan, b: Plan): boolean {
  const taken = (plan: Plan) => JSON.stringify(plan.open.map(({ month, amount }) => [month, amount] as const).sort((x, y) => x[0].localeCompare(y[0]) || x[1] - y[1]));
  return taken(a) === taken(b);
}

/** The changes that wait, on the installments the server wrote for `shown`: every saved change gives new `seq`. */
export function onNewRows(changes: readonly LoanChange[], shown: Plan, stored: Plan): LoanChange[] {
  const free = [...stored.open];
  const names = new Map<string, string>();
  const match = (same: (a: OpenRow, b: OpenRow) => boolean) => {
    for (const row of shown.open) {
      const at = names.has(row.key) ? -1 : free.findIndex((one) => same(row, one));
      if (at >= 0) names.set(row.key, free.splice(at, 1)[0]!.key);
    }
  };
  match((a, b) => a.seq !== null && a.seq === b.seq);
  const alike = (a: OpenRow, b: OpenRow) => a.month === b.month && a.amount === b.amount;
  // Of two alike in one month, the one that stands for a skipped month is told by that (q975-2).
  match((a, b) => alike(a, b) && a.skip === b.skip);
  match((a, b) => alike(a, b) && (a.skip === null) === (b.skip === null));
  match(alike);
  match((a, b) => a.month === b.month);
  return changes.map((change) => (change.kind === 'undo' ? change : { ...change, row: names.get(change.row) ?? change.row }));
}
