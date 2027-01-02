import { itemKey } from '@/modules/payroll/payrollModel';
import type { Payslip, RunColumn, RunRowTotals } from '@/modules/payroll/payrollTypes';

// The parts of the loan columns by type of loan, as `loan_columns.rs` makes them (T-0280).

const LOAN_ITEMS: ReadonlySet<string> = new Set(['DEDUCTION:LOAN_INSTALLMENT', 'DEDUCTION:ADVANCE_RECOVERY', 'EARNING:LOAN_PAYOUT']);
type RowPart = NonNullable<RunRowTotals['loan_types']>[number];
type Names = { name_ar: string; name_en: string };

/** A payslip of the mock knows the names of a type only: one id for each name. */
export const mockLoanTypeId = (name: string) => `97000000-0000-4000-8000-${[...name].reduce((sum, letter) => (sum * 31 + letter.codePointAt(0)!) % 0xffffffff, 7).toString(16).padStart(12, '0')}`;

function partsOf(slip: Payslip): Array<RowPart & { names: Names | null }> {
  const items = new Map<string, { code: string; whole: number }>();
  for (const line of slip.lines) if (LOAN_ITEMS.has(itemKey(line))) items.set(itemKey(line), { code: line.code, whole: (items.get(itemKey(line))?.whole ?? 0) + line.amount });
  return [...items.values()].flatMap(({ code, whole }) => {
    const parts = new Map<string, RowPart & { names: Names | null }>();
    for (const { record_kind, code: of, amount, loan_type: type } of slip.facts.sources ?? []) {
      if (record_kind !== 'LOAN' || of !== code || !type || amount === null) continue;
      const id = mockLoanTypeId(type.name_en);
      parts.set(id, { code, loan_type_id: id, amount: (parts.get(id)?.amount ?? 0) + amount, names: type });
    }
    const rest = whole - [...parts.values()].reduce((sum, { amount }) => sum + amount, 0);
    const none = (amount: number) => ({ code, loan_type_id: null, amount, names: null });
    return rest < 0 ? [none(whole)] : rest > 0 || parts.size === 0 ? [...parts.values(), none(rest)] : [...parts.values()];
  });
}

export const rowLoanTypes = (slip: Payslip): RowPart[] => partsOf(slip).map(({ code, loan_type_id, amount }) => ({ code, loan_type_id, amount }));

export function withLoanTypes(columns: readonly RunColumn[], slips: readonly Payslip[]): RunColumn[] {
  const all = slips.flatMap(partsOf);
  return columns.map((column) => {
    const mine = LOAN_ITEMS.has(itemKey(column)) ? all.filter(({ code }) => code === column.code) : [];
    const types = [...new Set(mine.map(({ loan_type_id }) => loan_type_id))].map((id) => {
      const own = mine.filter(({ loan_type_id }) => loan_type_id === id);
      const names = own[0]!.names ?? { name_ar: `${column.name_ar} (بلا نوع سلفة)`, name_en: `${column.name_en} (without a loan type)` };
      return { loan_type_id: id, name_ar: names.name_ar, name_en: names.name_en, amount: own.reduce((sum, { amount }) => sum + amount, 0), employee_count: own.length };
    });
    return { ...column, loan_types: types.sort((a, b) => Number(a.loan_type_id === null) - Number(b.loan_type_id === null) || a.name_ar.localeCompare(b.name_ar)) };
  });
}
