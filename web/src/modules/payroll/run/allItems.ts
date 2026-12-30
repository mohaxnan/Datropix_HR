import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import type { GroupedItems } from '../groupedTable';
import { payrollApi } from '../payrollApi';
import { ENTRY_TYPES, type RunItem, itemKey } from '../payrollModel';
import { useRunRights } from '../groupRights';
import type { EntryKind, PayrollRun, RunColumn } from '../payrollTypes';
import type { TableDesign } from '../tableView';
import { type PayPlace, payPlaceOf } from './runPageModel';

// Every pay item of the company as a column of the run, also when nobody has it this month (T-0278 S8).

/** A name the company made for an addition or a deduction, and still uses. */
export type CompanyItem = Pick<RunItem, 'code' | 'name_ar' | 'name_en'> & { kind: EntryKind };
export interface CompanyItems {
  items: readonly CompanyItem[];
  /** False: the company may have more names than these, which this reader does not get. */
  complete: boolean;
}

/** `entry-names` answers with at most this many names of the company. */
const MOST_NAMES = 50;
const KINDS = ['ADDITION', 'DEDUCTION'] as const;

async function readOffered(client: ApiClient) {
  const answers = await Promise.all(KINDS.map((kind) => payrollApi.entryNames(client, kind, '')));
  const own = answers.map(({ data }) => data?.items.filter(({ listed }) => !listed) ?? []);
  const failed = answers.find(({ data }) => !data);
  return failed ? { ...failed, data: undefined } : { ...answers[0]!, data: { items: own.flat(), complete: own.every((names) => names.length < MOST_NAMES) } };
}

/** The names in use, by what the reader may ask for: all of them, those offered for an entry, or none. Read again with every calculation. */
export function useCompanyItems({ calculated_at: calculatedAt, pay_group_id }: Pick<PayrollRun, 'calculated_at' | 'pay_group_id'>) {
  const client = useApiClient();
  const permissions = usePermissions();
  const all = permissions.can(PERMISSION.payrollRunManage);
  const offered = useRunRights({ pay_group_id })('EDIT_AMOUNTS');
  return useApiLoad<CompanyItems>(async () => {
    if (!calculatedAt || (!all && !offered)) return { data: { items: [], complete: false }, response: new Response() };
    if (!all) return readOffered(client);
    const answer = await payrollApi.companyNames(client);
    return answer.data ? { ...answer, data: { items: answer.data.items.filter((name) => !name.stopped_at), complete: true } } : { ...answer, data: undefined };
  }, [client, calculatedAt, all, offered]);
}

/** Where the company's own names, and every other item of the run, stand in an order. */
const NAMES = 'names';
const REST = 'rest';

const FIXED_PAY: readonly PayPlace[] = ['BASIC', 'HOUSING', 'TRANSPORT', 'PHONE', 'OTHER'];
const [BONUS, COMMISSION, ...DIFFERENCES] = ENTRY_TYPES.ADDITION.filter((code) => code !== 'OTHER_ADDITION');
const ADDITIONS = [COMMISSION!, BONUS!, NAMES, 'OVERTIME', ...DIFFERENCES, 'WORK_DAYS_ADDED', REST, 'OTHER_ADDITION'];
const FROM_ATTENDANCE = ['ABSENCE', 'EARLY_LEAVE', 'LATE', 'SHORT_HOURS', 'SICK_LEAVE_REDUCED'];
const TYPED = ['WORK_DAYS_DEDUCTED', 'DAMAGE_OR_LOSS', NAMES, 'TRAFFIC_FINE', 'PHONE_BILL', 'PRIOR_OVERPAYMENT', REST, 'OTHER_DEDUCTION', 'GOSI_EMPLOYEE'];
const DEDUCTIONS: Readonly<Record<TableDesign, readonly string[]>> = {
  new: [...FROM_ATTENDANCE, 'UNPAID_LEAVE', 'CUSTODY_DAMAGE', 'DISCIPLINARY_DEDUCTION', 'LOAN_INSTALLMENT', 'ADVANCE_RECOVERY', ...TYPED],
  old: ['UNPAID_LEAVE', 'DISCIPLINARY_DEDUCTION', 'LOAN_INSTALLMENT', 'ADVANCE_RECOVERY', ...FROM_ATTENDANCE, 'CUSTODY_DAMAGE', ...TYPED],
};

/**
 * `found` in the order of `codes`, and each of these codes that is not in the run as an item without an amount.
 * `elsewhere`: items of the same kind that the server put in another group, as a monthly allowance with the code of a
 * listed addition. One code has one column in the table, where the server put it.
 */
function complete(found: readonly RunItem[], kind: RunItem['kind'], order: readonly string[], company: readonly CompanyItem[], elsewhere: readonly RunItem[] = []): RunItem[] {
  const taken = new Set(elsewhere.map(({ code }) => code));
  const codes = order.filter((code) => !taken.has(code));
  const names = company.filter(({ code }) => !taken.has(code));
  const inRun = new Map(found.map((item) => [item.code, item]));
  const known = new Set([...codes, ...names.map(({ code }) => code)]);
  const others = found.filter(({ code }) => !known.has(code));
  const isOwn = ({ code }: RunItem) => code.startsWith('NAME_');
  return codes.flatMap((code): RunItem[] => {
    if (code === NAMES) return [...names.map((name) => inRun.get(name.code) ?? { code: name.code, kind, name_ar: name.name_ar, name_en: name.name_en }), ...others.filter(isOwn)];
    if (code === REST) return others.filter((item) => !isOwn(item));
    return [inRun.get(code) ?? { code, kind }];
  });
}

/** The company's own allowances first in the new look, last in the old one, always before what a joiner is not paid. */
const PAY_PLACES: Readonly<Record<TableDesign, Readonly<Record<string, number>>>> = {
  new: { BASIC: 0, OWN: 1, HOUSING: 2, PHONE: 3, OTHER: 4, TRANSPORT: 5 },
  old: { BASIC: 0, HOUSING: 1, TRANSPORT: 2, PHONE: 3, OTHER: 4, OWN: 5 },
};

/**
 * The fixed pay: the usual items always, unless the run has one that is the same under a code of the company's own; the
 * company's others as far as the run has them (the server has no list of them).
 */
function fixedPay(found: readonly RunItem[], printed: readonly RunColumn[], design: TableDesign): RunItem[] {
  const columns = new Map(printed.map((column) => [itemKey(column), column]));
  const placed = found.map((item) => ({ item, place: payPlaceOf(columns.get(itemKey(item)) ?? { code: item.code, name_ar: '', name_en: '' }) }));
  const taken = new Set(placed.map(({ place }) => place));
  // Not when the run has the code already, in whatever group.
  const usual = FIXED_PAY.filter((code) => !taken.has(code) && !columns.has(`EARNING:${code}`)).map((code) => ({ item: { code, kind: 'EARNING' as const }, place: code }));
  const at = ({ item, place }: { item: RunItem; place: string }) => {
    if (item.code === 'JOINER_DIFFERENCE_BASIC') return 0.5;
    return item.code.startsWith('JOINER_DIFFERENCE') ? 9 : PAY_PLACES[design][place]!;
  };
  return [...placed, ...usual].sort((a, b) => at(a) - at(b)).map(({ item }) => item);
}

/**
 * The items of the run and those nobody has, in the order of the look. Only with the server's groups: without them an
 * item may be missing because it is not known, and nothing is added. Two codes of one name stay two columns.
 */
export function allItems(found: GroupedItems, printed: readonly RunColumn[], company: readonly CompanyItem[], design: TableDesign): GroupedItems {
  if (!found.split) return found;
  const names = (kind: EntryKind) => company.filter((name) => name.kind === kind);
  const split = {
    fixedPay: fixedPay(found.split.fixedPay, printed, design),
    additions: complete(found.split.additions, 'EARNING', ADDITIONS, names('ADDITION'), found.split.fixedPay),
  };
  return { earnings: [...split.fixedPay, ...split.additions], deductions: complete(found.deductions, 'DEDUCTION', DEDUCTIONS[design], names('DEDUCTION')), split };
}
