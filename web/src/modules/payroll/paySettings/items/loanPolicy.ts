import { readUnits } from '@/lib/numbers';
import { formatSettingValue } from '@/modules/settings/SettingControl';
import { type SettingChange, type SettingView, sameValue } from '@/modules/settings/settingsModel';
import { sarInputValue } from '../../payrollModel';

/** The company's rules for loans (contract group `LOANS`), in the order of the form. The limits are those of the server. */
export const LOAN_FIELDS = [
  { key: 'loans.max_wage_multiple', kind: 'select', min: 0, max: 25 },
  { key: 'loans.wage_basis', kind: 'choice' },
  { key: 'loans.one_active', kind: 'flag' },
  { key: 'loans.min_amount', kind: 'money', min: 100, max: 1_000_000_000 },
  { key: 'loans.max_amount', kind: 'money', min: 100, max: 1_000_000_000 },
  { key: 'loans.max_installments', kind: 'count', min: 1, max: 120 },
  { key: 'loans.min_service_months', kind: 'count', min: 0, max: 120 },
  { key: 'loans.max_installment_pct', kind: 'count', min: 1, max: 100 },
  { key: 'loans.max_postpones_per_year', kind: 'count', min: 0, max: 12 },
  { key: 'loans.block_on_probation', kind: 'flag' },
] as const satisfies ReadonlyArray<{ key: string; kind: 'select' | 'money' | 'count'; min: number; max: number } | { key: string; kind: 'choice' | 'flag' }>;
export type LoanField = (typeof LOAN_FIELDS)[number];
export type LoanKey = LoanField['key'];
/** The smallest and the largest amount of a loan. */
export const AMOUNTS: readonly LoanKey[] = ['loans.min_amount', 'loans.max_amount'];
/** Typed, not chosen from a list. */
export const isNumber = ({ kind }: LoanField) => kind === 'money' || kind === 'count';
/** Read by the server for loans that exist already too (`loans::lifecycle`, `loans::consent`): the texts say when. */
export const REACHES_RUNNING: readonly LoanKey[] = ['loans.max_installments', 'loans.max_installment_pct', 'loans.max_postpones_per_year'];

/** A choice of a list. The label of the first one says that it counts monthly wages, so a number alone is enough. */
export const wageOption = (t: Parameters<typeof formatSettingValue>[0], key: string, value: string | number) => (typeof value === 'number' && value > 0 ? String(value) : formatSettingValue(t, key, value));

/** While it is off, no type that follows the rule of an advance is offered; the table of the types turns it on again. */
export const ADVANCE_KEY = 'loans.advance_enabled';

/** What is typed and not saved yet; a field without a draft shows the saved value. */
export type LoanDrafts = Partial<Record<LoanKey, string | boolean>>;

export function savedText(field: LoanField, value: unknown): string | boolean {
  if (field.kind === 'flag') return value === true;
  if (field.kind === 'choice') return typeof value === 'string' ? value : '';
  if (typeof value !== 'number') return '';
  return field.kind === 'money' ? sarInputValue(value) : String(value);
}

/** The number, the choice or the yes/no a field holds; null = not one within its limits. */
export function readField(field: LoanField, typed: string | boolean): number | string | boolean | null {
  if (field.kind === 'flag') return typed === true;
  if (field.kind === 'choice') return String(typed);
  const value = readUnits(String(typed), field.kind === 'money' ? { decimals: 2, digits: 8, money: true } : { decimals: 0, digits: 3 });
  return value === null || value < field.min || value > field.max ? null : value;
}

export interface LoanCheck {
  changes: SettingChange[];
  /** Fields whose text is not a value within the limits, or `order`: the smallest amount is over the largest. */
  errors: Partial<Record<LoanKey, 'range' | 'order'>>;
}

export function checkPolicy(settings: readonly SettingView[], drafts: LoanDrafts): LoanCheck {
  const errors: LoanCheck['errors'] = {};
  const changes: SettingChange[] = [];
  const held = new Map<LoanKey, unknown>();
  for (const field of LOAN_FIELDS) {
    const setting = settings.find(({ key }) => key === field.key);
    if (!setting) continue;
    const draft = drafts[field.key];
    const value = draft === undefined ? setting.value : readField(field, draft);
    if (value === null) errors[field.key] = 'range';
    else if (!sameValue(value, setting.value)) changes.push({ key: field.key, value });
    held.set(field.key, value);
  }
  const [min, max] = [held.get('loans.min_amount'), held.get('loans.max_amount')];
  if (typeof min === 'number' && typeof max === 'number' && min > max) {
    errors[changes.some(({ key }) => key === 'loans.max_amount') ? 'loans.max_amount' : 'loans.min_amount'] = 'order';
  }
  return { changes, errors };
}
