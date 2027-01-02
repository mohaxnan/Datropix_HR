import type { GroupedItems } from '../groupedTable';
import { ENTRY_TYPES, type RunItem, itemKey } from '../payrollModel';
import type { EntryKind, RunColumn } from '../payrollTypes';
import type { TableDesign } from '../tableView';
import { type PayPlace, apartPlace, payPlaceOf } from './runPageModel';

// Every pay item of the company as a column of the run, also when nobody has it this month (T-0278 S8): the server lists
// those nobody has (`items_nobody_has`, S11), for everybody who reads the run.

/** Where the company's own names, and every other item of the run, stand in an order. */
const NAMES = 'names';
const REST = 'rest';

const FIXED_PAY: readonly PayPlace[] = ['BASIC', 'HOUSING', 'TRANSPORT', 'PHONE', 'OTHER'];
/** The ready additions of T-0280 S3f, whose names say all. */
const READY = ENTRY_TYPES.ADDITION.filter((code) => code.startsWith('ADD_READY_'));
const DIFFERENCES = ['ALLOWANCE_DIFFERENCE', 'PRIOR_UNDERPAYMENT'];
const ADDITIONS: Readonly<Record<TableDesign, readonly string[]>> = {
  new: ['COMMISSION', 'BONUS', ...READY, NAMES, 'OVERTIME', ...DIFFERENCES, 'WORK_DAYS_ADDED', REST, 'OTHER_ADDITION'],
  // What is owed from earlier months first, then the overtime, and the differences after the company's own.
  old: ['PRIOR_UNDERPAYMENT', 'OVERTIME', 'COMMISSION', 'BONUS', ...READY, NAMES, 'WORK_DAYS_ADDED', 'ALLOWANCE_DIFFERENCE', REST, 'OTHER_ADDITION'],
};
const FROM_ATTENDANCE = ['ABSENCE', 'EARLY_LEAVE', 'LATE', 'MISSING_PUNCH', 'SHORT_HOURS'];
const TYPED = ['WORK_DAYS_DEDUCTED', 'DAMAGE_OR_LOSS', NAMES, 'TRAFFIC_FINE', 'PHONE_BILL', 'PRIOR_OVERPAYMENT'];
const DEDUCTIONS: Readonly<Record<TableDesign, readonly string[]>> = {
  new: [...FROM_ATTENDANCE, 'SICK_LEAVE_REDUCED', 'UNPAID_LEAVE', 'CUSTODY_DAMAGE', 'DISCIPLINARY_DEDUCTION', 'LOAN_INSTALLMENT', 'ADVANCE_RECOVERY', ...TYPED, 'DED_READY_PENALTY', 'DED_READY_ADJUSTMENT', REST, 'OTHER_DEDUCTION', 'GOSI_EMPLOYEE'],
  // The social insurance among the first, before the violations and the loans; the absence after the penalty.
  old: ['UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'GOSI_EMPLOYEE', 'DISCIPLINARY_DEDUCTION', 'LOAN_INSTALLMENT', 'ADVANCE_RECOVERY', 'DED_READY_PENALTY', ...FROM_ATTENDANCE, 'CUSTODY_DAMAGE', ...TYPED, 'DED_READY_ADJUSTMENT', REST, 'OTHER_DEDUCTION'],
};

/** The listed types of an entry. An advance that is taken back is also a line of the loans, so it always has its column. */
const TYPES: Readonly<Record<Exclude<EntryKind, 'OVERTIME'>, ReadonlySet<string>>> = {
  ADDITION: new Set(ENTRY_TYPES.ADDITION),
  DEDUCTION: new Set(ENTRY_TYPES.DEDUCTION.filter((code) => code !== 'ADVANCE_RECOVERY')),
};

/**
 * `found` in the order of `codes`, and each of these codes that is not in the run as an item without an amount, unless
 * the company turned it off: then it is not among `nobody` (undefined: an older server does not say).
 * `elsewhere`: items of the same kind that the server put in another group, as a monthly allowance with the code of a
 * listed addition. One code has one column in the table, where the server put it.
 */
function complete(found: readonly RunItem[], kind: RunItem['kind'], order: readonly string[], nobody: readonly RunColumn[] | undefined, elsewhere: readonly RunItem[] = []): RunItem[] {
  const taken = new Set(elsewhere.map(({ code }) => code));
  const codes = order.filter((code) => !taken.has(code));
  const types = TYPES[kind === 'DEDUCTION' ? 'DEDUCTION' : 'ADDITION'];
  const names = (nobody ?? []).filter(({ code }) => !taken.has(code) && !order.includes(code));
  const inUse = nobody && new Set(nobody.map(({ code }) => code));
  const inRun = new Map(found.map((item) => [item.code, item]));
  const others = found.filter(({ code }) => !codes.includes(code));
  const isOwn = ({ code }: RunItem) => code.startsWith('NAME_');
  return codes.flatMap((code): RunItem[] => {
    if (code === NAMES) return [...others.filter(isOwn), ...names.map(({ code: own, name_ar, name_en }) => ({ code: own, kind, name_ar, name_en }))];
    if (code === REST) return others.filter((item) => !isOwn(item));
    const item = inRun.get(code);
    if (item) return [item];
    return types.has(code) && inUse?.has(code) === false ? [] : [{ code, kind }];
  });
}

/** The company's own allowances first in the new look, last in the old one, always before the days shown apart. */
const PAY_PLACES: Readonly<Record<TableDesign, Readonly<Record<string, number>>>> = {
  new: { BASIC: 0, OWN: 1, HOUSING: 2, PHONE: 3, OTHER: 4, TRANSPORT: 5 },
  old: { BASIC: 0, HOUSING: 1, TRANSPORT: 2, PHONE: 3, OTHER: 4, OWN: 5 },
};

/**
 * The fixed pay: the usual items always, unless the run has one that is the same under a code of the company's own; then
 * the company's others, those nobody has too.
 */
function fixedPay(found: readonly RunItem[], printed: readonly RunColumn[], nobody: readonly RunColumn[], design: TableDesign): RunItem[] {
  const columns = new Map([...printed, ...nobody].map((column) => [itemKey(column), column]));
  const unused = nobody.map(({ code, name_ar, name_en }) => ({ code, kind: 'EARNING' as const, name_ar, name_en }));
  const placed = [...found, ...unused].map((item) => ({ item, place: payPlaceOf(columns.get(itemKey(item)) ?? { code: item.code, name_ar: '', name_en: '' }) }));
  const taken = new Set(placed.map(({ place }) => place));
  // Not when the run has the code already, in whatever group.
  const usual = FIXED_PAY.filter((code) => !taken.has(code) && !columns.has(`EARNING:${code}`)).map((code) => ({ item: { code, kind: 'EARNING' as const }, place: code }));
  const at = ({ item, place }: { item: RunItem; place: string }) => apartPlace(item.code) ?? PAY_PLACES[design][place]!;
  return [...placed, ...usual].sort((a, b) => at(a) - at(b)).map(({ item }) => item);
}

/**
 * The items of the run and those nobody has, in the order of the look. Only with the server's groups: without them an
 * item may be missing because it is not known, and nothing is added. Two codes of one name stay two columns.
 */
export function allItems(found: GroupedItems, printed: readonly RunColumn[], nobody: readonly RunColumn[] | undefined, design: TableDesign): GroupedItems {
  if (!found.split) return found;
  const of = (group: RunColumn['group']) => nobody?.filter((column) => column.group === group);
  const split = {
    fixedPay: fixedPay(found.split.fixedPay, printed, of('FIXED_PAY') ?? [], design),
    additions: complete(found.split.additions, 'EARNING', ADDITIONS[design], of('ADDITION'), found.split.fixedPay),
  };
  return { earnings: [...split.fixedPay, ...split.additions], deductions: complete(found.deductions, 'DEDUCTION', DEDUCTIONS[design], of('DEDUCTION')), split };
}
