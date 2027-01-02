import type { Settlement } from '@/modules/eos/eosTypes';
import { type SalaryMonth, type SalaryMonthInput, isStuck } from '@/modules/eos/salary/salaryModel';
import type { EosDb } from './eosHandlers';

/** The months of the last salary (T-0290 S-F1, `SettlementSalaryMonth`): a test gives them, by settlement, as the server calculated them. Synthetic only. */
export function salaryMonth(month: string, patch: Partial<SalaryMonth> = {}): SalaryMonth {
  const basic = { code: 'BASIC', kind: 'EARNING', amount: 400_000, quantity: null, unit: null, rate_bp: null } as const;
  const absence = { code: 'ABSENCE', kind: 'DEDUCTION', amount: 15_000, quantity: 1, unit: 'DAYS', rate_bp: null } as const;
  return { month, run_id: null, from: `${month}-01`, to: `${month}-20`, state: 'UNPAID', problem: null, decision: null, reason: null, counts: true, paid_days: 20, month_days: 30, attendance: 'MONTHLY_SHEET', attendance_to: `${month}-20`, lines: [basic, absence], held_amount: 0, kept_back: 0, outside_amount: 0, overtime_unpaid_minutes: 0, bank_file_exported: false, component_names: [], words: 3, amount: 385_000, ...patch };
}

const open = ({ state }: SalaryMonth) => state === 'UNPAID' || state === 'SKIPPED';
const counts = (one: SalaryMonth) => open(one) && one.problem === null && (one.state === 'UNPAID' ? one.decision !== 'LEAVE_OUT' : one.decision === 'PAY');

/** What the calculation makes of them. */
export function salaryIn(db: EosDb, id: string | undefined) {
  const months = ((id ? db.salary.get(id) : undefined) ?? []).map((one) => ({ ...one, counts: counts(one) }));
  const sum = (sign: 1 | -1) => months.reduce((all, one) => all + (one.counts ? Math.max(0, sign * one.amount) : 0), 0);
  const [toPay, toTake] = [sum(1), sum(-1)];
  const lines: Settlement['lines'] = [];
  if (toPay > 0) lines.push({ code: 'SALARY_TO_PAY', kind: 'EARNING', amount: toPay, quantity: null, unit: null, rate: null });
  if (toTake > 0) lines.push({ code: 'SALARY_TO_TAKE', kind: 'DEDUCTION', amount: toTake, quantity: null, unit: null, rate: null });
  const fields: Partial<Settlement> = { salary_months: months, salary_to_pay: toPay, salary_to_take: toTake };
  const warnings = [
    ...(months.some(({ state }) => state === 'RUN_NOT_LOCKED') ? ['SALARY_IN_SENT_RUN'] : []),
    ...(isStuck(fields as Settlement) ? ['SALARY_NOT_CALCULATED'] : []),
    ...(months.some(({ state }) => state === 'PAID_TOO_LONG') ? ['SALARY_PAID_TOO_LONG'] : []),
    ...(months.some(({ state }) => state === 'SENT_RUN_TOO_LONG') ? ['SALARY_SENT_RUN_TOO_LONG'] : []),
    ...(months.some((one) => one.counts && one.outside_amount > 0) ? ['SALARY_PART_BY_HAND'] : []),
    ...(months.some((one) => one.counts && one.kept_back > 0) ? ['SALARY_DEDUCTIONS_LEFT'] : []),
    ...(months.some((one) => one.bank_file_exported) ? ['SALARY_BANK_FILE_EXPORTED'] : []),
  ];
  return { fields, lines, net: toPay - toTake, warnings };
}

/** Null = decided. */
export function decideSalary(db: EosDb, s: Settlement, month: string, input: SalaryMonthInput): { status: 400 | 409; field: string; code: string } | null {
  const reason = input.reason?.trim() || null;
  if (input.decision === 'PAY' && reason) return { status: 400, field: 'reason', code: 'NOT_ALLOWED' };
  if (input.decision === 'LEAVE_OUT' && (!reason || [...reason].length < 10 || [...reason].length > 300)) return { status: 400, field: 'reason', code: 'LENGTH' };
  const one = db.salary.get(s.id)?.find((each) => each.month === month && open(each));
  if (!one) return { status: 409, field: 'month', code: 'NOT_IN_SETTLEMENT' };
  if (one.amount !== input.seen_amount) return { status: 409, field: 'seen_amount', code: 'AMOUNTS_CHANGED' };
  Object.assign(one, { decision: input.decision, reason });
  return null;
}
