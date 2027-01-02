import { ArrowLeftRightIcon, ChevronDownIcon, DoorOpenIcon, EyeIcon, NotebookPenIcon, PlusIcon, SearchIcon, UserPlusIcon, UserXIcon, UsersIcon } from 'lucide-react';
import { Fragment, type ReactNode, Suspense, lazy, useId, useMemo, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Input, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useIsWide } from '@/lib/useIsWide';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { AmountButton, AmountPanel, TotalPanel } from '../AmountPanel';
import type { ItemGroups } from '../amountParts';
import { useCarryReason } from '../CarriedForward';
import { type Band, type BandColumns, extraOffered, groupTotal, groupedColumns, groupedItems, isAllowance, isOfPayslip, isPayout, isPayInfo, isWithheld, rowGroupTotals, runGroupTotals, totalAmount } from '../groupedTable';
import { isOpenRun } from '../entryMonth';
import { isOutside } from '../EntryWayField';
import { ByHandExcess } from '../OutsideRun';
import { byHandSums, isOutsideOvertime, overtimeMinutes } from '../overtimeHours';
import { moneyWarnings } from '../MoneyWarnings';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import {
  ENTRY_TYPES,
  carriedOf,
  carriedTotal,
  carryReasons,
  comparedItems,
  comparisonByEmployee,
  distinctLabels,
  formatHours,
  formatSar,
  type ItemGroup,
  isChanged,
  isSalaryChange,
  itemAmounts,
  itemColumns,
  itemKey,
  partOf,
  payslipColumns,
  warningText,
} from '../payrollModel';
import type { ComparisonItem, EntryKind, PayrollRun, Payslip, RunComparison, RunEntry } from '../payrollTypes';
import { PhoneNet, Sar, moneyClasses, tdClasses, thClasses, useLineLabel } from '../payrollUi';
import { lineSource } from '../lineSource';
import { leftRowOf, useReturnToRow } from '../returnToRow';
import { type ChangedEntry, uncalculatedChanges } from '../runEntries';
import { RunRowMenu } from '../RunRowMenu';
import { PrintResult, usePayslipPrint } from '../RunSelection';
import { ROW_FACTS, type RowFact, factText, identityGap, isIdentityFact, payMethodOf, sendsFact } from '../runSelectionModel';
import { RunTableActions } from '../RunTableActions';
import { AddEntryButton, EntryMarks, OUTSIDE_KINDS, PhoneEntries } from '../RunTableEntries';
import { type FilterCheck, SortButton, TableTools, ariaSort, type useTableView } from '../RunTableView';
import {
  type ColumnId,
  DEFAULT_VIEW,
  type ExtraColumn,
  FILTER_FACTS,
  type FilterOptions,
  type ItemColumn,
  type LinkColumn,
  type SortBy,
  type TotalColumn,
  extraOf,
  filterOptions,
  hidesEmpty,
  isFactColumn,
  isItemColumn,
  isLinkColumn,
  isTotalColumn,
  loanTypeOf,
  offeredColumns,
  passes,
  sorted,
  validFilters,
  wholeItem,
} from '../tableView';
import { useIdSearch } from '../useIdSearch';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { hasDayChanges, paidDaysText } from '../WorkDays';
import { allItems } from './allItems';
import { AmountDrawer, type DrawerPerson } from './AmountDrawer';
import { ColumnInfo, CutName, WholeName } from './ColumnHead';
import { columnRule } from './columnRules';
import { CustomiseDrawer } from './CustomiseDrawer';
import { DifferencesDrawer } from './DifferencesDrawer';
import { emptyFor, withoutEmpty } from './emptyColumns';
import { isLoanItem, loanNames, takesLoan } from './loans/loanItems';
import { loanParts, partAmounts, withParts } from './loans/loanParts';
import { Establishment, NoValue } from './NoValue';
import { Pager } from './Pager';
import { CellButton, CellDrawer, type CellSubject } from './CellDrawer';
import { PersonDrawer } from './PersonDrawer';
import { ownWarnings, signWarnings } from './payNotes';
import { type Person, PersonButton, PickAll, PickBar, PickOne, type Picking } from './picking';
import { RowNote, RowNoteProvider, type RowNotes } from './RowNote';
import { PayslipDrawer } from './PayslipDrawer';
import type { RunData } from './runData';
import { LineButton, RunLine } from './RunLine';
import type { AddFor, RunMonth, ShowFor } from './runMonth';
import { ALL_ROWS, WindowedRows } from './WindowedRows';
import { NotesDrawer } from './NotesDrawer';
import { onRowKeys } from './rowKeys';
import { useTablePeople } from './tableAddress';
import { DEFAULT_PAGE_SIZE, type PageSize, type PeopleTab, inTab, pageCount, pageOfRow, pageRows } from './runPageModel';
import { useRunDirectory } from './runDirectory';
import { useRecordRights, useRunRights } from '../groupRights';

/** Only once somebody opens the loans of a person (T-0279 S2): its own chunk. */
const LoanDrawer = lazy(() => import('./loans/LoanDrawer').then((module) => ({ default: module.LoanDrawer })));

const idOfRow = ({ payslip }: { payslip: Payslip }) => payslip.employee_id;
const isItem = (column: string) => /^(EARNING|DEDUCTION):/.test(column);
const OVERTIME_ITEM = 'EARNING:OVERTIME';
/** The line of what a court-order hold keeps back. */
const HOLD_ITEM = 'SALARY_HELD';
const kindOf = ({ code, kind }: { code: string; kind: string }): EntryKind => (code === 'OVERTIME' ? 'OVERTIME' : kind === 'DEDUCTION' ? 'DEDUCTION' : 'ADDITION');

/** An item column of the short table beside its total: quieter, and marked off by a line. */
const itemClasses = cn(moneyClasses, 'border-s border-border font-normal text-muted-foreground');

// The full table draws its own lines and sizes (`data-own-rows`): a pinned cell keeps its line only when borders are not shared.
const gridHead = 'border-border px-3.5 text-center font-semibold whitespace-nowrap';
const gridCell = 'border-b border-border px-3.5 text-center tabular-nums whitespace-nowrap';
/** The line between a pinned column and what moves under it, with a soft edge over the moving side. */
const pinnedStart =
  'sticky start-0 z-10 after:pointer-events-none after:absolute after:inset-y-0 after:start-full after:w-2 after:bg-linear-to-r after:from-foreground/10 rtl:after:bg-linear-to-l';
const pinnedEnd =
  'sticky end-0 z-10 before:pointer-events-none before:absolute before:inset-y-0 before:end-full before:w-2 before:bg-linear-to-l before:from-foreground/10 rtl:before:bg-linear-to-r';
/** With the gross and the cost beside it the net stays alone below `lg`; from there on all of them stay, each as wide as its place. */
const SUMMARY_END = ['lg:end-0', 'lg:end-32', 'lg:end-64'];
const summaryWidth = 'px-2 lg:w-32 lg:max-w-32 lg:min-w-32';
const summaryEdge =
  'lg:before:pointer-events-none lg:before:absolute lg:before:inset-y-0 lg:before:end-full lg:before:block lg:before:w-2 lg:before:bg-linear-to-l lg:before:from-foreground/10 lg:rtl:before:bg-linear-to-r';
function summaryPin(id: ColumnId, summary: readonly ColumnId[]): string | null {
  const place = summary.indexOf(id);
  if (place < 0) return null;
  if (summary.length === 1) return cn('min-w-30', pinnedEnd);
  return cn(id === 'net' ? pinnedEnd : 'lg:sticky lg:z-10', SUMMARY_END[summary.length - 1 - place], summaryWidth, place === 0 ? summaryEdge : 'lg:before:hidden');
}

/** Everybody the calculation made a payslip for, in both views of the page: one list, one set of figures. */
export function EmployeesTable({
  month,
  data,
  tableView: { who: reader, view, change: setView },
  changedEntries,
  warningsOnly,
  onWarningsOnly: setWarningsOnly,
  onShow,
  onAdd,
  onUpload,
  onSaid,
  onReport,
  onBankFile,
  picking: choosing,
}: {
  month: RunMonth;
  /** Payslips, columns and left-out people of one calculation, read once for the whole page. */
  data: RunData;
  tableView: ReturnType<typeof useTableView>;
  changedEntries: readonly ChangedEntry[];
  /** Only people with warnings: the filter here, and the run notes, turn it on. */
  warningsOnly: boolean;
  onWarningsOnly: (on: boolean) => void;
  onShow: ShowFor;
  onAdd: AddFor;
  /** Opens the upload of an Excel file; null = nothing can be entered. */
  onUpload: (() => void) | null;
  /** What was saved here, for the page to say. */
  onSaid: (message: string) => void;
  /** Opens the report to print it or save it as PDF; null = not for this reader. */
  onReport: (() => void) | null;
  onBankFile: () => void;
  picking: Picking;
}) {
  const { chosen, onChosen } = choosing;
  const { payslips, columns: named, leftOut } = data;
  const { t, i18n } = usePayrollTranslation();
  const { run, items: entered, changed } = month;
  const [panel, setPanel] = useState<Person | null>(null);
  const pick = usePick();
  const mayInRun = useRunRights(month.run);
  const directory = useRunDirectory();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const comparison = useComparison(run);
  // The server's groups and sums (T-0235 slice 2 server); the columns of another run say nothing about this one.
  const grouping = named.status === 'ready' && named.data?.run_id === run.id ? named.data : null;
  // The order and the printed names of the items; the amounts come from the payslips themselves.
  const printed = grouping?.columns ?? [];
  /** How many notes each has: as the server sent it with the columns, or as his drawer read it since. */
  const sentNotes = new Map((grouping?.rows ?? []).flatMap((row) => (row.note_count === undefined ? [] : [[row.employee_id, row.note_count] as const])));
  const sendsNotes = sentNotes.size > 0;
  const [counted, setCounted] = useState<{ of: typeof grouping; counts: ReadonlyMap<string, number> } | null>(null);
  const notesCount = (id: string) => (counted?.of === grouping ? counted.counts.get(id) : undefined) ?? sentNotes.get(id) ?? 0;
  const runSums = runGroupTotals(grouping, run.id);
  const rowSums = rowGroupTotals(grouping);
  /** The loan items that have a column for each type of loan (T-0280); only the grouped table splits them. */
  const typesOf = loanParts(printed);
  const sentRows = new Map((grouping?.rows ?? []).map((row) => [row.employee_id, row] as const));
  const itemGroups: ItemGroups = new Map(printed.map((column) => [itemKey(column), column.group]));
  // A phone allowance nobody has: it has no line that could name it.
  const ownLabel = useLineLabel([...printed, { code: 'PHONE', name_ar: t('runPage.col.phone'), name_en: t('runPage.col.phone') }]);
  // What the loans take has the name of the type of loan (T-0278 S11).
  const ofLoans = useMemo(() => loanNames(payslips.status === 'ready' ? payslips.data.payslips : []), [payslips]);
  const lineLabel: typeof ownLabel = (line) => {
    if (typeof line === 'string' || line.name_ar) return ownLabel(line);
    const loan = ofLoans.get(line.code);
    // The same word in a month in which nobody pays a loan back.
    return loan ? pick(loan.name_ar, loan.name_en) : line.code === 'LOAN_INSTALLMENT' ? t('runPage.col.loan') : ownLabel(line);
  };
  const carryReason = useCarryReason();
  const wide = useIsWide();
  const [opened, setOpened] = useState<Record<ItemGroup, boolean>>({ allowances: false, deductions: false });
  const { query, tab, filters: wanted, onQuery, onTab, onFilters, clear } = useTablePeople(reader);
  const idSearch = useIdSearch(query, run.legal_entity_id);
  const [changedOnly, setChangedOnly] = useState(false);
  const [moneyOnly, setMoneyOnly] = useState(false);
  const [entriesOnly, setEntriesOnly] = useState(false);
  const [tool, setTool] = useState<'customise' | 'differences' | null>(null);
  const [size, setSize] = useState<PageSize>(DEFAULT_PAGE_SIZE);
  /** The page somebody chose, and for which list: with another search, order or size the first page opens. */
  const [turned, setTurned] = useState<{ list: string; page: number } | null>(null);
  /** Whose payslip was open last: his page of the old view opens. */
  const [returnTo] = useState(() => leftRowOf(run.id));
  const searchId = useId();
  const keysId = useId();
  /** The amount whose parts are open; `person` null = the total of those shown. */
  const [parts, setParts] = useState<{ person: Person | null; column: string; label: string } | null>(null);
  /** The item of one person whose drawer is open, over the table or over his own drawer. */
  const [amount, setAmount] = useState<{ id: string; item: string; label: string } | null>(null);
  /** What is open of one person that is no amount of an item: his payment, insurance, days or cost. */
  const [subject, setSubject] = useState<{ id: string; kind: CellSubject | LinkColumn } | null>(null);
  /** Whose loans are open. */
  const [loans, setLoans] = useState<string | null>(null);
  const records = useRecordRights();
  const readsLoans = records.can(PERMISSION.loansRead);
  const readsPeople = records.can(PERMISSION.employeeRead);
  const readsCompany = usePermissions().can(PERMISSION.companyRead);
  const print = usePayslipPrint(run);
  const tableRef = useReturnToRow(run.id, data.complete && payslips.status === 'ready');

  // Tabs and bands come with the rows, not after them.
  if (payslips.status === 'loading' || !data.complete) return <LoadingState lines={8} />;
  if (payslips.status === 'failed') return <ApiFailureState failure={payslips.failure} onRetry={data.reloadPayslips} />;

  const all = payslips.data.payslips;
  // Beside the payslips on screen: after a recalculation both change together.
  const changes = uncalculatedChanges(entered, changedEntries, payslips.data.calculatedAt, run.needs_recalculation);
  /** The same of what is paid by hand outside the run (T-0280 S3f): in no amount of the table but its own column. */
  const outside = uncalculatedChanges(entered, changedEntries, payslips.data.calculatedAt, run.needs_recalculation, 'OUTSIDE_RUN');
  const anyOutside = all.some(({ facts }) => (facts.outside_run?.length ?? 0) > 0) || entered.some(isOutside);

  const compared = comparedItems(comparison.state.status === 'ready' ? comparison.state.data : null);
  const diffs = comparisonByEmployee(compared);
  const nameOf = (id: string) => {
    const found = directory.byId.get(id);
    return found ? pick(found.full_name_ar, found.full_name_en) : t('common.unknownEmployee');
  };
  const { people, establishment, masked } = payslips.data;
  const factOf = (id: string, fact: RowFact) =>
    fact === 'establishment' ? (establishment ? pick(establishment.name_ar, establishment.name_en) : null) : factText(people.get(id), fact, pick, t, dates.civil);
  /** The masked numbers only for who sees them in the employee file too: another reader has no such column (T-0278 S11). */
  const sendsIdentity = readsPeople && people.size > 0 && (masked !== 'READ' || [...people.values()].some((person) => person.identity || person.identity_unreadable));
  const numbersState = masked === 'READ' ? 'read' : masked === 'FAILED' ? 'failed' : 'reading';
  /** The same for a drawer: null = no column shows the numbers, so the table does not read them. */
  const tableNumbers = masked === 'NO' && !data.asksNumbers ? null : numbersState;
  /** One fact, or why there is none. */
  const factCell = (payslip: Payslip, fact: RowFact): ReactNode => {
    const id = payslip.employee_id;
    // The new table has the number alone; the month it is of stands behind the cell.
    if (fact === 'workDays') return (grouped && !old ? payslip.work_days?.days_paid : dayCount(payslip)) ?? '—';
    if (fact === 'establishment' && !payslip.social_insurance) return <NoValue why={t('facts.none.insurance')} />;
    if (fact === 'establishment' && establishment) return <Establishment establishment={establishment} mayReadNumber={readsCompany} />;
    const text = factOf(id, fact);
    if (isIdentityFact(fact)) return text === null ? <NoValue why={t(`facts.none.${identityGap(people.get(id), fact, numbersState)}`)} /> : fact === 'bank' ? text : <bdi dir="ltr">{text}</bdi>;
    return text ?? (fact === 'businessUnit' ? <NoValue why={t('facts.none.businessUnit')} /> : '—');
  };
  const dayCount = ({ work_days: days }: Payslip) => (days ? paidDaysText(t, days, true) : null);
  const daysOf = ({ work_days: days }: Payslip) => (days ? paidDaysText(t, days) : null);
  // A server without the facts: no empty columns and nothing to choose.
  const offered = ROW_FACTS.filter((fact) =>
    fact === 'workDays' ? all.some((payslip) => payslip.work_days) : fact === 'establishment' ? !!establishment : isIdentityFact(fact) ? sendsIdentity : sendsFact(people.values(), fact),
  );
  const insured = all.some((payslip) => payslip.social_insurance);
  const options: FilterOptions = Object.fromEntries(
    // The bank is sent for this alone: it is no column, and another reader has no such filter.
    FILTER_FACTS.filter((fact) => (fact === 'bank' ? [...people.values()].some(({ bank }) => bank !== undefined) : offered.includes(fact))).map((fact) => [
      fact,
      filterOptions(
        all.map(({ employee_id: id }) => people.get(id)),
        fact,
        (person) => (fact === 'bank' ? (person.bank ? pick(person.bank.name_ar ?? person.bank.name_en, person.bank.name_en) : null) : factText(person, fact, pick, t)),
        { notRecorded: t(fact === 'bank' ? 'view.noBank' : 'view.notRecorded'), nonSaudi: t('view.nonSaudi') },
        i18n.language,
      ),
    ]),
  );
  const filters = validFilters(wanted, options);
  /** People whose amount may be wrong, not only incomplete. */
  const inDoubt = all.filter((payslip) => moneyWarnings(payslip).length > 0);
  /** Whoever this month adds to or takes from, beside his social insurance; also what is entered and not calculated yet. */
  const withEntry = new Set(entered.map((entry) => entry.employee_id));
  /** Without the group of every earning somebody with only an addition would be missed, so nobody is picked out by it. */
  const knowsAdditions = grouping !== null && printed.every(({ kind, group }) => kind !== 'EARNING' || !!group);
  const entriesNow = entriesOnly && knowsAdditions;
  const hasEntries = ({ employee_id: id, lines }: Payslip) =>
    withEntry.has(id) || lines.some((line) => (line.kind === 'EARNING' && (itemGroups.get(itemKey(line)) === 'ADDITION' || line.code === 'OVERTIME')) || (line.kind === 'DEDUCTION' && line.code !== 'GOSI_EMPLOYEE'));
  const needle = query.trim().toLowerCase();
  /** Found by national ID or iqama number; null while the server is asked, or when the search is no such number. */
  const byIdNumber = idSearch.asked && idSearch.state.status === 'ready' ? idSearch.state.data : null;
  const isLeftOut = (id: string) => leftOut?.has(id) ?? false;
  const leftOutReason = (id: string) => {
    const groups = data.exclusions.state.status === 'ready' ? (data.exclusions.state.data?.groups ?? []) : [];
    const reason = groups.find((group) => group.people.some(({ employee }) => employee.employee_id === id))?.reason;
    return reason ? t(`exclusions.reason.${reason}`, { defaultValue: reason }) : '';
  };
  /** Only in the new view (T-0278 S3): a hold may take a part of his pay, so it is known by its line and not by who is left out. */
  const salaryOf = (payslip: Payslip, name: string) => {
    const { onSalary } = month;
    if (!onSalary || view.design !== 'new') return null;
    const held = payslip.lines.some(({ code }) => code === HOLD_ITEM);
    return { held, onChoose: () => onSalary({ id: payslip.employee_id, name }, held) };
  };
  /** As the stop of his salary: only in the new view. */
  const editSalaryOf = (id: string) => {
    const { onEditSalary } = month;
    return onEditSalary && view.design === 'new' ? () => onEditSalary(drawerPerson(id)) : null;
  };
  /** Nothing is added for somebody the run does not pay. */
  const addFor = (id: string, name: string) => (isLeftOut(id) ? null : (onAdd?.(id, name) ?? null));
  const everybody = all
    .map((payslip) => ({
      payslip,
      columns: payslipColumns(payslip),
      // What is withheld stays unknown in the parts too.
      amounts: new Map([...itemAmounts(payslip), ...(isWithheld(payslip) ? [] : partAmounts(sentRows.get(payslip.employee_id), typesOf))]),
      sums: rowSums.get(payslip.employee_id),
      diff: diffs.get(payslip.employee_id),
      name: nameOf(payslip.employee_id),
    }));
  const found = everybody.filter(({ payslip, diff, name }) => {
      if (changedOnly && !isChanged(diff)) return false;
      if (warningsOnly && ownWarnings(payslip).length === 0) return false;
      if (moneyOnly && moneyWarnings(payslip).length === 0) return false;
      if (entriesNow && !hasEntries(payslip)) return false;
      if (!passes(people.get(payslip.employee_id), filters)) return false;
      const texts = [name, payslip.employee_code, factOf(payslip.employee_id, 'department'), factOf(payslip.employee_id, 'jobTitle')];
      if (needle && !texts.some((text) => text?.toLowerCase().includes(needle)) && !byIdNumber?.has(payslip.employee_id)) return false;
      return true;
    });
  // Without the list of the left-out people there are no tabs, and everybody is shown.
  const ofTab = <Row extends { payslip: Payslip }>(list: readonly Row[], which: PeopleTab) => (leftOut ? list.filter(({ payslip }) => inTab(which, isLeftOut(payslip.employee_id))) : list);
  const listedPeople = ofTab(everybody, tab);
  const matching = ofTab(found, tab);
  /** Each tab says how many it shows now: the search and the filters count there too. */
  const tabCounts = { all: found.length, in: ofTab(found, 'in').length, out: ofTab(found, 'out').length };
  const items = itemColumns(all, printed);
  const offeredIds = offeredColumns(offered, items, [...(insured ? (['insurableWage', 'insuranceTotal'] as const) : []), ...(anyOutside ? (['outsideRun'] as const) : [])]);
  // Every item of the company, also when nobody has it (T-0278 S8); two items with one name never look like one column.
  const inRun = groupedItems(all, printed);
  const everyItem = rowSums.size > 0 ? allItems(inRun, printed, grouping?.items_nobody_has, view.design) : inRun;
  /** The items somebody has a line of: the others are 0.00 for everybody, and are not in the file. */
  const withLine = new Set([...inRun.earnings, ...inRun.deductions].map((item) => itemKey(item)));
  const listed = [...everyItem.earnings, ...everyItem.deductions];
  // An allowance nobody has never takes the plain name from an item people work with.
  const isSpare = (item: (typeof listed)[number]) => !withLine.has(itemKey(item)) && !!everyItem.split?.fixedPay.includes(item);
  const inNameOrder = [...listed.filter((item) => !isSpare(item)), ...listed.filter(isSpare)];
  /** A salary cut in the run: then the name of an increase is not true of the whole column (q1145-2). */
  const cuts = new Set(all.flatMap(({ lines }) => lines.filter((line) => isSalaryChange(line) && line.amount > 0).map(({ code }) => code)));
  /** What a part of an item is called, the server says. */
  const printedOf = new Map(printed.map((column) => [itemKey(column), column]));
  const columnLabel = (item: (typeof listed)[number]) => {
    const part = partOf(item) && printedOf.get(itemKey(item));
    return part ? pick(part.name_ar, part.name_en) : lineLabel(cuts.has(item.code) ? { ...item, amount: 1 } : item);
  };
  /** An addition and a deduction may carry one name: only then does the head of its column say which of the two it is. */
  const namesOf = (deductions: boolean) => new Set(inNameOrder.filter(({ kind }) => (kind === 'DEDUCTION') === deductions).map((item) => columnLabel(item)));
  const [earned, deducted] = [namesOf(false), namesOf(true)];
  const onBothSides = new Set(inNameOrder.filter((item) => earned.has(columnLabel(item)) && deducted.has(columnLabel(item))).map((item) => itemKey(item)));
  const labelled = (list: ReadonlyArray<readonly [string, string]>) => distinctLabels(list.map(([, label]) => label)).map((label, index) => [list[index]![0], label] as const);
  // Both stand in one band: what is paid out of a type must not have the name of what is taken back.
  const partLabel = (item: string, { loan_type_id: type, name_ar, name_en }: { loan_type_id: string | null; name_ar: string; name_en: string }) =>
    type && item.startsWith('EARNING') ? t('runPage.col.paidOut', { name: pick(name_ar, name_en) }) : pick(name_ar, name_en);
  const itemLabels = new Map([
    ...labelled(inNameOrder.map((item) => [itemKey(item), columnLabel(item)])),
    ...labelled(inNameOrder.flatMap((item) => typesOf.get(itemKey(item))?.map((part) => [part.id, partLabel(itemKey(item), part)] as const) ?? [[itemKey(item), columnLabel(item)] as const])).filter(([id]) => loanTypeOf(id)),
  ]);
  // The grouped table of a wide screen: every item a column, under its band (T-0235). A phone shows the standard columns.
  const grouped = wide && view.layout === 'grouped';
  const old = view.design === 'old';
  const labelOf = (id: ColumnId) =>
    isLinkColumn(id) || id === 'allowanceTotal' || id === 'cost' || (grouped && !old && (id === 'gross' || id === 'net')) ? t(`runPage.col.${id}`) :
    grouped && id === 'net' ? t('runPage.col.netOld') :
    isItemColumn(id) ? itemLabels.get(id) ?? '' : id === 'deductionTotal' ? t('runPage.col.deductionTotal') : t(isFactColumn(id) ? `facts.${id}` : id === 'employer' ? 'tools.employer' : `col.${id}`);
  // Null while last month is not known: its column keeps its place until the comparison says there is none.
  const previous = comparison.state.status === 'ready' ? compared !== undefined : null;
  // The salary and the additions get a band each only when the server sent the groups and the sums of the rows.
  const split = rowSums.size > 0 ? everyItem.split : null;
  const extras = extraOffered(offered, previous, split !== null, insured, anyOutside, sendsNotes);
  const amountsInRun = new Set([...printed.filter(({ amount }) => amount !== 0), ...all.flatMap(({ lines }) => lines).filter(({ amount }) => amount !== 0)].map((item) => itemKey(item)));
  const emptyItems = listed.map((item) => itemKey(item)).filter(isItemColumn).filter((id) => !amountsInRun.has(id));
  const fullBands = (added: readonly ExtraColumn[], hidden: readonly ItemColumn[]) =>
    groupedColumns({ ...everyItem, split }, added, hidden, view.design).map((band) => ({ ...band, columns: withParts(band.columns, typesOf) }));
  /** The search or a filter hides somebody of the run: the last row then adds up those of this tab who match. A tab or a page alone never changes it. */
  const partial = found.length < everybody.length;
  /** What is typed is of no type of loan: in a split item it belongs to the part without one, which may have no column. */
  const typedIn = (item: string) => (grouped && typesOf.has(item) ? `${item}:rest` : item);
  const itemOf = ({ kind, code }: Pick<RunEntry, 'kind' | 'code'>) => typedIn(`${kind === 'DEDUCTION' ? 'DEDUCTION' : 'EARNING'}:${code}`);
  const onlyWithAmount = (standard: BandColumns[]) => {
    const those = partial ? matching : everybody;
    const ids = new Set(those.map(({ payslip }) => payslip.employee_id));
    const waits = entered.filter((entry) => ids.has(entry.employee_id) && month.isNew(entry) && !isOutside(entry)).map(itemOf);
    const every = new Map(fullBands([], []).map(({ band, columns }) => [band, columns.filter(isItemColumn)] as const));
    const hasTotal = (band: Band) => those.some(({ payslip, sums }) => totalAmount(band === 'additions' ? 'additionTotal' : 'deductionTotal', payslip, sums) !== 0);
    return withoutEmpty(standard, every, emptyFor(those.map(({ payslip, amounts }) => ({ amounts, withheld: isWithheld(payslip) })), waits, amountsInRun), waits, hasTotal);
  };
  const empties = hidesEmpty(view);
  const standardBands = grouped ? fullBands(extraOf(view).filter((id) => extras.includes(id)), empties && !old ? [...view.hidden, ...emptyItems] : view.hidden) : [];
  const bands = empties && old ? onlyWithAmount(standardBands) : standardBands;
  /** Every item under its band, for the drawer that hides them, and how many of them have no column now. */
  const itemBands = groupedColumns({ ...everyItem, split }, [], [], view.design).map(({ band, columns }) => ({ band, items: columns.filter(isItemColumn) }));
  const hiddenItems = grouped ? itemBands.flatMap(({ items: own }) => own).filter((id) => view.hidden.includes(id)).length : 0;
  const bandOf = new Map(bands.flatMap(({ band, columns }) => columns.map((id) => [id, band] as const)));
  const summary = bands.find(({ band }) => band === 'payment')?.columns ?? [];
  const visible = grouped ? bands.flatMap(({ columns }) => columns) : (wide ? view.columns : DEFAULT_VIEW.columns).filter((id) => offeredIds.includes(id));
  const factColumns = visible.filter(isFactColumn);
  const missing = wide && !grouped ? view.columns.filter((id) => isItemColumn(id) && !offeredIds.includes(id)).length : 0;
  const valueOf = (by: SortBy) => ({ payslip, columns, amounts, sums, diff, name }: (typeof matching)[number]) => {
    if (by === 'employee') return name;
    if (by === 'workDays') return payslip.work_days?.days_paid ?? null;
    if (by === 'establishment' && !payslip.social_insurance) return null;
    if (isFactColumn(by)) return factOf(payslip.employee_id, by);
    if (by === 'diff') return diff && diff.change !== 'NEW' ? diff.net_difference : null;
    if (isLinkColumn(by)) return null;
    if (isTotalColumn(by)) return totalAmount(by, payslip, sums) ?? null;
    return isItemColumn(by) ? amounts.get(by) ?? (isWithheld(payslip) ? null : 0) : columns[by];
  };
  // Never sorted by a column that is not on screen.
  const sort = view.sort && (view.sort.by === 'employee' || (wide ? visible : offeredIds).includes(view.sort.by)) ? view.sort : null;
  // Whoever is not paid has no amount to compare: he stands last, whichever way the amounts go. By name he is one of all.
  const notPaidLast = sort !== null && sort.by !== 'employee';
  const rows = sort ? sorted(matching, sort.down, valueOf(sort.by), i18n.language, notPaidLast ? ({ payslip }) => isLeftOut(payslip.employee_id) : undefined) : matching;
  // Pages belong to the old view; the new one scrolls through everybody.
  const list = JSON.stringify([tab, needle, filters, changedOnly, warningsOnly, moneyOnly, entriesNow, sort, size]);
  const pageSize: PageSize = old ? size : 'all';
  const pages = pageCount(rows.length, pageSize);
  const page = Math.min(turned?.list === list ? turned.page : pageOfRow(turned ? -1 : rows.findIndex(({ payslip }) => payslip.employee_id === returnTo), pageSize), pages);
  const onPage = pageRows(rows, pageSize, page);
  const onSort = (next: typeof sort) => setView({ ...view, sort: next });
  const clearAll = (then: PeopleTab = tab) => {
    clear(then);
    setChangedOnly(false);
    setWarningsOnly(false);
    setMoneyOnly(false);
    setEntriesOnly(false);
  };
  /** Whose pay may be wrong but who is not on screen: another page or tab, the search or a filter hides him (q955-7). */
  const onThisPage = new Set(onPage.map(({ payslip }) => payslip.employee_id));
  const unseen = inDoubt.filter(({ employee_id: id }) => !onThisPage.has(id)).length;
  const showInDoubt = () => {
    clearAll('all');
    setMoneyOnly(true);
    // Also those of the next pages.
    setSize('all');
  };
  const shown = rows.map(({ payslip, name }) => ({ id: payslip.employee_id, name }));
  const onScreenPeople = onPage.map(({ payslip, name }) => ({ id: payslip.employee_id, name }));
  /** Whose amounts the last row holds: the whole run, or those the search and the filters found. */
  const summed = partial ? rows : everybody;
  const loansSlip = loans ? all.find((payslip) => payslip.employee_id === loans) : undefined;
  const withLoans = loans ? rows.filter((row) => takesLoan(row.payslip)).map(({ payslip }) => payslip.employee_id) : [];
  const loansPlace = loans ? withLoans.indexOf(loans) : -1;
  const amountSlip = amount ? all.find((payslip) => payslip.employee_id === amount.id) : undefined;
  /** The people of the table who have the open item, in its order, whatever page they are on. */
  const withItem = amount ? rows.filter((row) => (row.amounts.get(amount.item) ?? 0) !== 0).map(({ payslip }) => payslip.employee_id) : [];
  const place = amount ? withItem.indexOf(amount.id) : -1;
  /** The next of the table in this direction; whom the run does not pay is passed by, except in his own tab. */
  const neighbour = (id: string | undefined, by: 1 | -1): string | null => {
    const order = rows.map(({ payslip }) => payslip.employee_id);
    const from = id === undefined ? -1 : order.indexOf(id);
    if (from < 0) return null;
    const beyond = by === 1 ? order.slice(from + 1) : order.slice(0, from).reverse();
    return beyond.find((one) => tab === 'out' || !isLeftOut(one)) ?? null;
  };
  const inSubject = subject ? all.find((payslip) => payslip.employee_id === subject.id) : undefined;
  const inPanel = all.find((payslip) => payslip.employee_id === panel?.id) ?? null;
  const picking: Picking = {
    ...choosing,
    onChosen: (next) => {
      // The last answer was about another selection.
      if (print.scope === 'chosen') print.reset();
      onChosen(next);
    },
  };
  // By employee number, whatever the order of the ticks or of the table is.
  const printable = all.map((payslip) => payslip.employee_id).filter((id) => chosen.has(id));
  /** Ticked before the calculation, which then made no payslip for them (q452-3). */
  const without = [...chosen].filter(([id]) => !printable.includes(id)).map(([, name]) => name);
  const sum = (pickColumn: (c: (typeof rows)[number]['columns']) => number) => summed.reduce((total, row) => total + pickColumn(row.columns), 0);
  const caption = t('table.caption');
  /** The item columns shown beside a total: none while it is closed, and never on a phone. */
  const shownItems = (group: ItemGroup) => {
    if (!wide || grouped || !opened[group]) return [];
    const labels = distinctLabels(items[group].map((item) => columnLabel(item)));
    // An item that is a column of its own is not shown twice.
    return items[group].map((item, index) => ({ key: itemKey(item), label: labels[index]! })).filter(({ key }) => !visible.some((id) => id === key));
  };
  const open = { allowances: shownItems('allowances'), deductions: shownItems('deductions') };
  const anyOpen = open.allowances.length > 0 || open.deductions.length > 0;
  /** Every column on screen in its order, the opened items after their total. */
  const onScreen = visible.flatMap((id): ColumnId[] => (id === 'allowances' || id === 'deductions' ? [id, ...open[id].map(({ key }) => key).filter(isItemColumn)] : [id]));
  /** Behind a fact stands the subject it belongs to, else everything about him. */
  const openFact = (person: Person, fact: RowFact) => {
    if (fact === 'workDays') setSubject({ id: person.id, kind: 'days' });
    else if (fact === 'establishment') setSubject({ id: person.id, kind: 'insurance' });
    else if (isPayInfo(fact)) setSubject({ id: person.id, kind: 'payment' });
    else setPanel(person);
  };
  /** An amount of a loan opens the loans, for who may read them; also a 0.00, because the month may be skipped. Any other its own drawer. */
  const openItem = (id: string, column: string, name: string) => {
    const payslip = all.find((one) => one.employee_id === id);
    // Behind a part stands the whole item, under its own name.
    const item = wholeItem(column);
    const label = item === column ? name : itemLabels.get(item) ?? name;
    const line = payslip?.lines.find((one) => itemKey(one) === item);
    const byLoan = readsLoans && isLoanItem(item) && payslip !== undefined && (!line || (loanTypeOf(column) ?? 'rest') !== 'rest' || lineSource(line, entered.filter((entry) => entry.employee_id === id), payslip.facts) === 'loan');
    if (byLoan) setLoans(id);
    else setAmount({ id, item, label });
  };
  const stoppedItems = new Set(all.flatMap((one) => (one.facts.formula_stops ?? []).map(({ code }) => `${one.employee_id} ${itemKey({ kind: 'EARNING', code })}`)));
  const opensZero = (person: Person | null) => grouped && !old && person !== null;
  const amountOf = (person: Person | null, column: string, label: string, halalas: number, signed = false, zero = false) => (
    <AmountButton
      quiet={grouped}
      // Beside what is added and taken: there is more behind it than a figure. Not at a 0.00, or every cell would have it.
      info={grouped && halalas !== 0 && person !== null && isItem(column) && ['additions', 'deductions', 'loans', 'insurance'].includes(bandOf.get(column as ColumnId) ?? '')}
      halalas={halalas}
      signed={signed}
      // In the new table a 0.00 of somebody opens too: who wonders why there is nothing finds the item and its history.
      zero={zero || opensZero(person)}
      byArrows={halalas === 0 && !zero && opensZero(person)}
      about={[label, person ? person.name : t(partial ? 'amount.ofShown' : 'runPage.foot.run')].join(t('common.comma'))}
      onOpen={() => (person && isItem(column) ? openItem(person.id, column, label) : setParts({ person, column, label }))}
    />
  );
  /** Items that people enter in the run: their cells have a "+". */
  const typedByHand = (item: (typeof listed)[number]) => (split ? !split.fixedPay.includes(item) : true) && (lineSource(item, []) === 'entered' || ENTRY_TYPES.DEDUCTION.some((code) => code === item.code && item.kind === 'DEDUCTION'));
  const byHand = new Map(listed.filter(typedByHand).map((item) => [typedIn(itemKey(item)), { code: item.code, kind: kindOf(item) }]));
  /** What is not calculated yet stands at the item it is for, so that its amount never looks up to date; in the total only what has no column. */
  const shownByHand = new Set(visible.filter((id) => byHand.has(id)) as string[]);
  const changesOf = (belongs: (item: string) => boolean) =>
    uncalculatedChanges(entered.filter((entry) => belongs(itemOf(entry))), changedEntries.filter(({ entry }) => belongs(itemOf(entry))), payslips.data.calculatedAt, run.needs_recalculation);
  const itemsWithEntries = new Set([...entered, ...changedEntries.map(({ entry }) => entry)].map(itemOf).filter((item) => shownByHand.has(item)));
  const waiting = new Map([...itemsWithEntries].map((item) => [item, changesOf((one) => one === item)]));
  const elsewhere = changesOf((item) => !shownByHand.has(item));
  const drawerPerson = (id: string): DrawerPerson => ({ id, name: nameOf(id), code: all.find((one) => one.employee_id === id)?.employee_code ?? '', job: factOf(id, 'jobTitle') });
  const stepParts = (by: 1 | -1) => {
    const id = neighbour(parts?.person?.id, by);
    return parts && id !== null ? () => setParts({ ...parts, person: { id, name: nameOf(id) } }) : null;
  };
  const partsOf = parts?.person ? all.find((payslip) => payslip.employee_id === parts.person?.id) : undefined;
  const itemSums = new Map<string, number>([...printed.map((column) => [itemKey(column), column.amount] as const), ...[...typesOf.values()].flat().map(({ id, amount }) => [id, amount] as const)]);
  /** The total of an item: of the whole run the server's own sum, when it sent one. */
  const sumItem = (key: string): number | undefined => {
    const whole = partial ? undefined : itemSums.get(key);
    if (whole !== undefined) return whole;
    // Not in the columns of the run: nobody has it. Added up here only when every row shows its lines.
    if (!partial && grouping) return 0;
    return summed.some(({ payslip }) => isWithheld(payslip)) ? undefined : summed.reduce((total, row) => total + (row.amounts.get(key) ?? 0), 0);
  };
  /** The sum of an item with what is behind it; nothing is behind an item nobody has, and behind a part only the whole item would be. */
  const itemTotal = (key: string, label: string): ReactNode => {
    const amount = sumItem(key);
    if (amount === undefined) return '—';
    return withLine.has(key) ? amountOf(null, key, label, amount) : <Sar halalas={amount} />;
  };
  const anyInsured = summed.some(({ payslip }) => payslip.social_insurance);
  const netTotal = !partial && runSums ? runSums.net : sum((c) => c.net);
  /**
   * A total of the last row: the whole run is the server's own sum; for a part of it, the server's amounts of the rows
   * that match added up (whole halalas). Unknown when any row's amount is.
   */
  const shownTotal = (id: TotalColumn): number | undefined => {
    if (!partial && runSums && !isOfPayslip(id)) return groupTotal(id, runSums, printed);
    // Nobody here is insured: there is no wage to add up, which is not a sum of 0.
    if (id === 'insurableWage' && !anyInsured) return undefined;
    let total = 0;
    for (const row of summed) {
      if (id === 'insurableWage' && !row.payslip.social_insurance) continue;
      const amount = totalAmount(id, row.payslip, row.sums);
      if (amount === undefined) return undefined;
      total += amount;
    }
    return total;
  };
  // With many columns the table scrolls sideways: the employee stays in view.
  const scrolls = anyOpen || visible.some((id) => isFactColumn(id) || isItemColumn(id));
  const pinned = scrolls ? 'sticky start-0 z-10 border-e border-border' : '';

  const sortable = (by: SortBy, label: ReactNode) => (wide ? <SortButton by={by} sort={sort} onSort={onSort} quiet={grouped}>{label}</SortButton> : label);
  /** The allowances of the salary: how one is worked out stands in the drawer of its amount, not in the head. */
  const monthly = new Set<string>((split?.fixedPay ?? []).filter((item) => isAllowance(item) && !partOf(item)).map((item) => itemKey(item)));
  /** Amounts are entered in it by hand. */
  const isOwn = (id: ColumnId) => !old && isItemColumn(id) && byHand.has(id);
  const codes = new Set(all.flatMap(({ lines }) => lines.map(({ code }) => code)));
  const hasCode = (code: string) => codes.has(code);
  /** Why a column of the new look holds what it holds; on a phone the heads are off the screen. */
  const ruleOf = (id: ColumnId) => (wide && !old ? columnRule(id, run.day_rules, undefined, hasCode) : []);
  /** The sign is no part of the name that is read with every cell of the column. */
  const headName = (id: ColumnId) => (ruleOf(id).length > 0 ? labelOf(id) : undefined);
  const explained = (id: ColumnId, name: ReactNode) => {
    const rule = ruleOf(id);
    if (rule.length === 0) return name;
    return (
      <span className="inline-flex items-center gap-1 align-middle">
        {name}
        <ColumnInfo label={labelOf(id)} rule={rule} />
      </span>
    );
  };
  const isGroup = (id: ColumnId): id is ItemGroup => id === 'allowances' || id === 'deductions';
  const head = (id: ColumnId) => {
    if (isItemColumn(id)) {
      return (
        <th key={id} scope="col" aria-sort={ariaSort(sort, id)} className={itemClasses}>
          {onBothSides.has(id) ? <><span className="block text-xs">{t(`table.itemOf.${id.startsWith('EARNING') ? 'allowances' : 'deductions'}`)}</span> </> : null}
          {explained(id, sortable(id, labelOf(id)))}
        </th>
      );
    }
    if (!isGroup(id)) {
      return (
        <th key={id} scope="col" aria-label={headName(id)} aria-sort={ariaSort(sort, id)} className={cn(isFactColumn(id) ? thClasses : moneyClasses)}>
          {explained(id, sortable(id, labelOf(id)))}
        </th>
      );
    }
    return (
      <Fragment key={id}>
        <th scope="col" aria-sort={ariaSort(sort, id)} className={moneyClasses}>
          <span className="inline-flex items-center">
            {sortable(id, labelOf(id))}
            {wide && items[id].length > 0 ? (
              <button
                type="button"
                aria-expanded={opened[id]}
                aria-label={`${labelOf(id)} ${t('table.byItem')}`}
                onClick={() => setOpened((prev) => ({ ...prev, [id]: !prev[id] }))}
                className="flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-input outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
              >
                <ChevronDownIcon className={cn('size-4', opened[id] && 'rotate-180')} aria-hidden="true" />
              </button>
            ) : null}
          </span>
        </th>
        {open[id].map((item) => (
          <th key={item.key} scope="col" className={itemClasses}>
            {onBothSides.has(item.key) ? <><span className="block text-xs">{t(`table.itemOf.${id}`)}</span> </> : null}
            {item.label}
          </th>
        ))}
      </Fragment>
    );
  };
  /** A total as it stands: behind the cost and the insurance there is no list of items to open. Without an amount, why. */
  const totalText = (id: TotalColumn, amount: number | undefined, payslip: Payslip | null, open: (halalas: number) => ReactNode): ReactNode => {
    if (amount !== undefined) return id === 'cost' || isOfPayslip(id) ? <Sar halalas={amount} /> : open(amount);
    if (id !== 'insurableWage') return '—';
    return <NoValue why={t(`facts.none.${!payslip ? (anyInsured ? 'someWages' : 'nobodyInsured') : payslip.social_insurance ? 'insurableWage' : 'insurance'}`)} />;
  };
  /** The last row: exact sums, in halalas, of the rows on screen. */
  const totalCells = (id: ColumnId) => {
    if (isFactColumn(id) || id === 'diff' || isLinkColumn(id)) return <td key={id} className={tdClasses} />;
    if (isItemColumn(id)) return <td key={id} className={itemClasses}>{itemTotal(id, labelOf(id))}</td>;
    if (isTotalColumn(id)) {
      const amount = shownTotal(id);
      return <td key={id} className={cn(moneyClasses, 'bg-accent')}>{totalText(id, amount, null, (halalas) => amountOf(null, id, labelOf(id), halalas))}</td>;
    }
    return (
      <Fragment key={id}>
        <td className={moneyClasses}>{amountOf(null, id, labelOf(id), id === 'net' ? netTotal : sum((c) => c[id]))}</td>
        {isGroup(id) ? open[id].map((item) => <td key={item.key} className={itemClasses}>{itemTotal(item.key, item.label)}</td>) : null}
      </Fragment>
    );
  };

  const leftOutHere = all.filter((payslip) => isLeftOut(payslip.employee_id)).length;
  /** The last day of somebody whose service ended by the end of the month; null for everybody else. */
  const lastDayOf = ({ employee_id: id, facts }: Payslip): string | null => {
    const calculated = facts.employment?.last_day;
    if (calculated && calculated < run.period_end) return calculated;
    const recorded = people.get(id)?.end_date ?? directory.byId.get(id)?.end_date;
    return recorded && recorded <= run.period_end ? recorded : null;
  };
  /** The run does not pay him: a dash stands for every amount. What was calculated for him is in his drawer. */
  const isNotPaid = (payslip: Payslip) => isLeftOut(payslip.employee_id);
  const joinedNow = (payslip: Payslip) => directory.byId.get(payslip.employee_id)?.hire_date?.slice(0, 7) === run.month;
  const checks: FilterCheck[] = [
    { name: 'entries', label: t('tools.filter.entries'), on: entriesNow, set: setEntriesOnly, off: knowsAdditions ? undefined : t('tools.filter.entriesOff') },
    { name: 'changed', label: t('table.changedOnly'), on: changedOnly, set: setChangedOnly },
    { name: 'warnings', label: t('table.warningsOnly'), on: warningsOnly, set: setWarningsOnly },
    ...(moneyOnly || inDoubt.length > 0 ? [{ name: 'money', label: t('money.only', { n: inDoubt.length }), on: moneyOnly, set: setMoneyOnly }] : []),
  ];

  /** What to know about one pay before its figures; the person's panel says everything. */
  const notesOf = (payslip: Payslip): RowNotes => {
    const id = payslip.employee_id;
    const own = signWarnings(payslip);
    const money = moneyWarnings(payslip);
    const known = people.get(id);
    const noBank = known && payMethodOf(known) === 'NO_BANK_ACCOUNT' && !own.includes('NO_IBAN') && !factColumns.includes('payment') ? factOf(id, 'payment') : null;
    const days = payslip.work_days && hasDayChanges(payslip.work_days) && !factColumns.includes('workDays') ? daysOf(payslip) : null;
    const carried = carriedOf(payslip);
    const lastDay = lastDayOf(payslip);
    const from = known?.moved_from_group;
    const group = from ? pick(from.name_ar ?? '', from.name_en ?? '') : '';
    const movedFrom = from ? (group ? t('runPage.table.movedFrom', { group }) : t('runPage.table.movedNoName')) : null;
    return {
      money: money.map((code) => t(`money.short.${code}`)),
      general: [
        ...(month.newSalaries.has(id) ? [t('editSalary.rowNote')] : []),
        ...own.filter((code) => !money.includes(code)).map((code) => warningText(t, payslip, code, isOpenRun(run))),
        ...(noBank ? [noBank] : []),
      ],
      facts: [
        ...(movedFrom ? [movedFrom] : []),
        ...(lastDay ? [t('runPage.table.lastDay', { date: dates.civil(lastDay) })] : []),
        ...(days ? [days] : []),
        ...(carried.length > 0
          ? [`${t('carried.note')} ${formatSar(carriedTotal(carried))} ${t('common.sar')}${t('common.comma')}${carryReasons(carried).map(carryReason).join(t('carried.and'))}`]
          : []),
      ],
    };
  };

  /** The name with its one sign, and under it who he is. */
  const who = ({ payslip, name }: (typeof matching)[number]) => {
    const id = payslip.employee_id;
    const department = factColumns.includes('department') ? null : factOf(id, 'department');
    const lastDay = lastDayOf(payslip);
    return (
      <>
        <span className="flex items-center gap-1.5">
          <PersonButton id={rowNameId(id)} name={name} quiet={isNotPaid(payslip)} onOpen={() => setPanel({ id, name })} />
          <RowNote name={name} notes={notesOf(payslip)} />
          {!old && joinedNow(payslip) ? (
            <Badge tone="info" icon={UserPlusIcon}>
              {t('diff.NEW')}
            </Badge>
          ) : !old && people.get(id)?.moved_from_group ? (
            <Badge tone="info" icon={ArrowLeftRightIcon}>
              {t('runPage.table.moved')}
            </Badge>
          ) : null}
          {lastDay ? (
            <Badge tone="muted" icon={DoorOpenIcon}>
              {t(lastDay < today ? 'runPage.table.ended' : 'runPage.table.ending')}
            </Badge>
          ) : null}
        </span>
        <span className={dense ? 'sr-only' : 'block text-xs font-normal whitespace-nowrap text-muted-foreground'}>
          <bdi id={rowCodeId(id)} dir="ltr">
            {payslip.employee_code}
          </bdi>
          {department ? (
            // One line: a long name of a department ends in dots, and is whole when pointed at.
            <>
              {' · '}
              <span className="inline-block max-w-40 truncate align-bottom" title={department}>
                {department}
              </span>
            </>
          ) : null}
        </span>
      </>
    );
  };
  /** The sign that he is not paid stands where his net is. */
  const leftOutBadge = (id: string) =>
    isLeftOut(id) ? (
      <Badge tone="muted" icon={UserXIcon}>
        {t('runPage.table.leftOut')}
      </Badge>
    ) : null;
  /**
   * An item that is no part of somebody's pay is zero. Not so when his lines were not sent although he has pay: what
   * is withheld must never look like nothing.
   */
  const nothing = (payslip: Payslip) => <span className="font-normal text-muted-foreground">{isWithheld(payslip) ? '—' : <Sar halalas={0} />}</span>;

  const noAmount = (payslip: Payslip, person: Person, item: string, label: string) =>
    // Its formula could not be worked out: the 0.00 opens the reason.
    (stoppedItems.has(`${person.id} ${item}`) && !isWithheld(payslip)) || (readsLoans && isLoanItem(wholeItem(item)) && payslip.lines.length > 0) ? amountOf(person, item, label, 0, false, true) : opensZero(person) && !isWithheld(payslip) ? amountOf(person, item, label, 0) : nothing(payslip);

  /** What he is paid by hand, with what is not calculated yet; it opens what was entered for him, or for overtime how it was calculated. */
  const outsideCell = (payslip: Payslip, { id, name }: Person, only?: 'changes') => {
    const amount = totalAmount('outsideRun', payslip, undefined) ?? 0;
    const show = onShow(id, name);
    return (
      <span className={cn('inline-flex items-center gap-1.5', !only && 'flex-col items-end')}>
        <AmountButton quiet={grouped} halalas={amount} about={[labelOf('outsideRun'), name].join(t('common.comma'))} onOpen={() => (payslip.facts.outside_run?.some(isOutsideOvertime) ? setPanel({ id, name }) : show('ADDITION'))} />
        {only ? null : <ByHandExcess halalas={byHandSums(payslip.facts.outside_run).excess} short />}
        {OUTSIDE_KINDS.map((kind) => (
          <EntryMarks key={kind} only="changes" changes={outside} employeeId={id} name={name} kind={kind} onShow={show} editable={month.editable} />
        ))}
      </span>
    );
  };

  /** The last row: whose amounts it adds up. The whole run stays the whole run on every tab and page, and says so. */
  const leftOutSummed = summed.filter(({ payslip }) => isLeftOut(payslip.employee_id)).length;
  const footPeople = t('runPage.foot.people', { count: summed.length });
  const footLabel = (
    <>
      {grouped && !old ? (
        <>
          {t(partial ? 'runPage.foot.shown' : 'runPage.foot.all')} <span className="block text-xs font-normal text-muted-foreground">{footPeople}</span>
        </>
      ) : (
        <>
          {footPeople} • {t(partial ? 'runPage.foot.shown' : 'runPage.foot.total')}
        </>
      )}
      {partial && leftOutSummed > 0 ? <span className="block text-xs font-normal text-muted-foreground">{t('runPage.foot.shownLeftOut', { count: leftOutSummed })}</span> : null}
      {!partial && (leftOutHere > 0 || listedPeople.length < all.length) ? (
        <span className="block text-xs font-normal text-muted-foreground">{leftOutHere > 0 ? t('runPage.foot.whole', { count: leftOutHere }) : t('runPage.foot.wholeOnly')}</span>
      ) : null}
    </>
  );
  const gridTotal = (id: ColumnId): ReactNode => {
    if (isFactColumn(id) || id === 'diff' || isLinkColumn(id)) return null;
    if (id === 'net') return amountOf(null, id, labelOf(id), netTotal);
    if (!isTotalColumn(id)) return itemTotal(id, labelOf(id));
    const amount = shownTotal(id);
    return totalText(id, amount, null, (halalas) => amountOf(null, id, labelOf(id), halalas));
  };
  const headSize = old ? 'h-10' : 'h-14';
  const dense = grouped && view.dense;
  const bodySize = dense ? 'h-10.5' : old ? 'h-17' : 'h-16';
  /** The old view tints what is added and what is taken, from its head to its last row. Every cell has a ground: columns move under the pinned ones. */
  const tint = (band?: Band) => (old && band === 'additions' ? 'bg-success-bg' : old && band === 'deductions' ? 'bg-danger-bg' : null);
  const headTint = (band?: Band) => tint(band) ?? (old ? 'bg-card' : 'bg-muted');
  const bodyTint = (band?: Band) => tint(band) ?? 'bg-card group-hover/row:bg-muted';

  const searchLabel = t(idSearch.may ? 'wide.searchWithId' : people.size > 0 ? 'facts.search' : 'table.search');

  return (
    <>
      <RunTableActions
        run={run}
        calculatedAt={payslips.data.calculatedAt}
        shown={shown.map(({ id }) => id)}
        shownByCode={matching.map(({ payslip }) => payslip.employee_id)}
        all={all.map((payslip) => payslip.employee_id)}
        columns={onScreen.filter((id) => !isLinkColumn(id) && (!isItemColumn(id) || withLine.has(wholeItem(id))))}
        emptyColumns={onScreen.some((id) => isItemColumn(id) && !withLine.has(wholeItem(id)))}
        labelOf={labelOf}
        print={print}
        outdated={changed}
        partTotal={partial}
        iconOnly={old}
        nameOf={nameOf}
        onStale={month.onStale}
        onUpload={onUpload}
        onReport={onReport}
        hasNotes={sendsNotes}
        onBankFile={onBankFile}
      >
        {({ menu, messages }) => (
          <>
            <div className="mb-3 flex flex-wrap items-center gap-2.5">
              <div className="relative w-68 max-md:w-full">
                <label htmlFor={searchId} className="sr-only">
                  {searchLabel}
                </label>
                <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4" aria-hidden="true" />
                <Input
                  id={searchId}
                  type="search"
                  className="ps-9 max-md:h-11"
                  placeholder={t('runPage.table.placeholder')}
                  title={searchLabel}
                  value={query}
                  onChange={(event) => onQuery(event.target.value)}
                />
              </div>
              <TableTools
                wide={wide}
                view={{ ...view, sort }}
                offered={offeredIds}
                labelOf={labelOf}
                onView={setView}
                filters={filters}
                options={options}
                onFilters={onFilters}
                onClear={rows.length > 0 ? () => clearAll() : undefined}
                checks={checks}
                tabs={leftOut ? <PeopleTabs tab={tab} onTab={onTab} counts={tabCounts} /> : null}
                actions={menu}
                onCustomise={() => setTool('customise')}
                onDifferences={() => setTool('differences')}
              />
            </div>
            {messages}
          </>
        )}
      </RunTableActions>
      {idSearch.asked && idSearch.state.status !== 'ready' ? (
        <p role="status" className={cn('mb-2 text-sm', idSearch.state.status === 'failed' ? 'text-warning-fg' : 'text-muted-foreground')}>
          {t(idSearch.state.status === 'failed' ? 'wide.idFailed' : 'wide.idSearching')}
        </p>
      ) : null}
      {unseen > 0 ? (
        <RunLine tone="warning" className="mb-3" actions={<LineButton onClick={showInDoubt}>{t('tools.unseen.show')}</LineButton>}>
          {t('tools.unseen.text', { count: unseen })}
        </RunLine>
      ) : null}
      {entriesOnly && !knowsAdditions ? (
        <RunLine tone="warning" className="mb-3">
          {t('tools.filter.entriesOff')}
        </RunLine>
      ) : null}
      {hiddenItems > 0 ? <p className="mb-2 text-sm text-muted-foreground">{t('tools.hidden', { count: hiddenItems })}</p> : null}
      {missing > 0 ? <p className="mb-2 text-sm text-muted-foreground">{t('view.missing', { count: missing })}</p> : null}
      {(anyOpen || grouped) && named.status === 'failed' ? (
        <InlineMessage tone="warning" role="status" className="mb-2">
          <p>{t(grouped ? 'table.columnsFailed' : 'table.namesFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2" onClick={data.reloadColumns}>
            {t('table.namesRetry')}
          </Button>
        </InlineMessage>
      ) : null}
      {masked === 'FAILED' && visible.some(isIdentityFact) ? (
        <RunLine tone="warning" className="mb-3" actions={<LineButton onClick={data.reloadPayslips}>{t('approval.retry')}</LineButton>}>
          {t('facts.numbersFailed')}
        </RunLine>
      ) : null}
      {rows.length === 0 ? (
        <EmptyState
          icon={UsersIcon}
          title={t(listedPeople.length === 0 && all.length > 0 ? `table.nobody.${tab === 'out' ? 'out' : 'in'}` : 'table.emptyTitle')}
          description={t(listedPeople.length === 0 && all.length > 0 ? `table.nobody.${tab === 'out' ? 'outSay' : 'inSay'}` : 'table.empty')}
          action={rows.length < listedPeople.length ? <Button type="button" variant="outline" className="max-md:h-11" onClick={() => clearAll()}>{t('view.clear')}</Button> : undefined}
        />
      ) : (
        <RowNoteProvider>
          {grouped && !old ? (
            <p id={keysId} className="sr-only">
              {t('runPage.table.keys')}
            </p>
          ) : null}
          <RunTableRegion label={caption} bounded={grouped} summary={summary.length}>
            {grouped ? (
              <table ref={tableRef} aria-rowcount={onPage.length > ALL_ROWS ? onPage.length + 3 : undefined} data-own-rows="" data-design={view.design} aria-describedby={old ? undefined : keysId} onKeyDown={old ? undefined : onRowKeys} className="w-full border-separate border-spacing-0 text-sm">
                <caption className="sr-only">{caption}</caption>
                <colgroup>
                  <col />
                </colgroup>
                {bands.map(({ band, columns }) => (
                  <colgroup key={band} span={columns.length} />
                ))}
                {/* Both head rows stay on top of a long run; above the pinned columns of the body. */}
                <thead className="sticky top-0 z-20 bg-muted">
                  <tr data-bands="">
                    <th scope="col" className={cn(gridHead, headSize, 'border-b text-start', pinnedStart, headTint())}>
                      {t('runPage.band.employee')}
                    </th>
                    {bands.map(({ band, columns }) => (
                      <th
                        key={band}
                        scope="colgroup"
                        colSpan={columns.length}
                        className={cn(gridHead, headSize, 'border-b', !(band === 'facts' && !old) && 'border-s', band === 'payment' && (columns.length === 1 ? pinnedEnd : cn('lg:sticky lg:end-0 lg:z-10', summaryEdge)), headTint(band))}
                      >
                        {/* The name of a wide band stays in view while its columns pass. In the new look the facts go on under the head of the pinned name. */}
                        <span className={band === 'facts' && !old ? 'sr-only' : cn(band !== 'payment' && 'sticky inline-block', picking.onEnd ? 'start-76 lg:start-88' : 'start-64 lg:start-76', summary.length > 1 ? 'end-32 lg:end-100' : 'end-36')}>{t(`runPage.band.${band === 'facts' && !old ? 'employee' : band}`)}</span>
                      </th>
                    ))}
                  </tr>
                  <tr>
                    <th scope="col" aria-sort={ariaSort(sort, 'employee')} className={cn(gridHead, headSize, 'border-b text-start', picking.onEnd ? 'min-w-72 lg:min-w-84' : 'min-w-60 lg:min-w-72', pinnedStart, headTint())}>
                      <PickAll shown={onScreenPeople} picking={picking}>
                        {sortable('employee', t('runPage.table.name'))}
                      </PickAll>
                    </th>
                    {visible.map((id) => (
                      <th
                        key={id}
                        data-column={id}
                        aria-describedby={isOwn(id) ? ownWordId(id) : undefined}
                        scope="col"
                        aria-label={headName(id)}
                        aria-sort={ariaSort(sort, id)}
                        className={cn(gridHead, headSize, 'border-s border-b', isFactColumn(id) && 'text-start', summaryPin(id, summary), headTint(bandOf.get(id)))}
                      >
                        {isLinkColumn(id) ? labelOf(id) : isItemColumn(id) ? explained(id, <WholeName label={labelOf(id)}>{sortable(id, <CutName label={labelOf(id)} own={isOwn(id) ? t('runPage.table.own') : undefined} ownId={ownWordId(id)} />)}</WholeName>) : explained(id, sortable(id, labelOf(id)))}
                        {id === 'deductionTotal' && bandOf.has('allowanceTotal') ? <span className="block text-xs font-normal text-muted-foreground"> {t('runPage.col.deductionHolds')}</span> : null}
                        {/* They stand with the loans, and the server's total holds them. */}
                        {id === 'additionTotal' && bandOf.has('allowanceTotal') && split?.additions.some(isPayout) ? <span className="block text-xs font-normal text-muted-foreground"> {t('runPage.col.additionHolds')}</span> : null}
                      </th>
                    ))}
                  </tr>
                </thead>
                <WindowedRows rows={onPage} idOf={idOfRow} start={onPage.findIndex(({ payslip }) => payslip.employee_id === returnTo)} headRows={2} columnKey={visible.join(' ')}>
                  {(row, place) => {
                    const { payslip, columns, amounts, sums, diff, name } = row;
                    const person = { id: payslip.employee_id, name };
                    const add = addFor(payslip.employee_id, name);
                    const show = onShow(payslip.employee_id, name);
                    const notPaid = isNotPaid(payslip);
                    /** A total with what is entered for it and not calculated yet; what it holds already is in the items beside it. */
                    const totalCell = (id: TotalColumn, kinds: readonly EntryKind[]) => {
                      const amount = totalAmount(id, payslip, sums);
                      return (
                        <span className="inline-flex items-center gap-1.5">
                          {/* The row stays the place to work (T-0197): here an item that has no column of its own yet. */}
                          {add ? kinds.filter((kind) => kind !== 'OVERTIME' || !(byHand.has(OVERTIME_ITEM) && visible.includes(OVERTIME_ITEM))).map((kind) => <AddEntryButton key={kind} compact kind={kind} name={name} onAdd={add} />) : null}
                          {notPaid ? <NoPay /> : !old && amount !== undefined && (id === 'cost' || isOfPayslip(id)) ? <CellButton about={[labelOf(id), name].join(t('common.comma'))} onOpen={() => setSubject({ id: person.id, kind: id === 'cost' ? 'cost' : 'insurance' })}><Sar halalas={amount} /></CellButton> : totalText(id, amount, payslip, (halalas) => amountOf(person, id, labelOf(id), halalas))}
                          {kinds.map((kind) => (
                            <EntryMarks key={kind} only="changes" changes={elsewhere} employeeId={payslip.employee_id} name={name} kind={kind} onShow={show} editable={month.editable} />
                          ))}
                        </span>
                      );
                    };
                    /** Where what HR adds lands: the additions when the server groups them, else the gross. */
                    const addsTo: TotalColumn = split ? 'additionTotal' : 'gross';
                    const content = (id: ColumnId): ReactNode => {
                      if (notPaid && (id === 'workDays' || id === 'diff')) return <NoPay />;
                      if (isFactColumn(id)) return old ? factCell(payslip, id) : <CellButton about={[labelOf(id), name].join(t('common.comma'))} onOpen={() => openFact(person, id)}>{factCell(payslip, id)}</CellButton>;
                      if (id === 'notes') {
                        const count = notesCount(person.id);
                        // Nothing to read, and the run is closed for him.
                        if (count === 0 && !month.editable) return <span className="text-muted-foreground">—</span>;
                        return (
                          <CellButton about={name} onOpen={() => setSubject({ id: person.id, kind: 'notes' })}>
                            {count === 0 ? (
                              <span className="inline-flex size-6 items-center justify-center rounded-badge border border-border">
                                <PlusIcon className="size-3.5" aria-hidden="true" />
                                <span className="sr-only">{t('notes.add')}</span>
                              </span>
                            ) : (
                              <span className="inline-flex items-center gap-1.5 font-semibold">
                                <NotebookPenIcon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                                <span aria-hidden="true">{count}</span>
                                <span className="sr-only">{t('notes.count', { count })}</span>
                              </span>
                            )}
                          </CellButton>
                        );
                      }
                      if (id === 'payslip') {
                        if (!old) {
                          return (
                            <CellButton about={[labelOf(id), name].join(t('common.comma'))} onOpen={() => setSubject({ id: person.id, kind: 'payslip' })}>
                              <span className="inline-flex items-center gap-1.5 font-semibold text-primary">
                                <EyeIcon className="size-4 shrink-0" aria-hidden="true" />
                                {t('runPage.payslipOpen')}
                              </span>
                            </CellButton>
                          );
                        }
                        return (
                          <Link href={PAYROLL_PATHS.payslip(run.id, payslip.employee_id)} className={cn('rounded-input font-semibold text-primary underline underline-offset-4', focusRingClasses)}>
                            {t('runPage.payslipOpen')} <span className="sr-only">({name})</span>
                          </Link>
                        );
                      }
                      if (id === 'outsideRun') return outsideCell(payslip, person, 'changes');
                      if (id === 'deductionTotal') return totalCell(id, ['DEDUCTION']);
                      if (isTotalColumn(id)) return totalCell(id, id === addsTo ? ['ADDITION', 'OVERTIME'] : []);
                      if (notPaid && id === 'net') return leftOutBadge(payslip.employee_id) ?? <NoPay />;
                      if (notPaid && isItemColumn(id)) {
                        // What was entered after the calculation is never hidden by the dash.
                        const kind = byHand.get(id)?.kind;
                        return <NoPay>{kind && waiting.has(id) ? <EntryMarks only="changes" changes={waiting.get(id)!} employeeId={payslip.employee_id} name={name} kind={kind} onShow={show} editable={month.editable} /> : null}</NoPay>;
                      }
                      if (id === 'diff') {
                        return (
                          <DiffCell diff={diff} amount={(halalas) => amountOf(person, id, labelOf(id), halalas, true)} joined={joinedNow(payslip)} />
                        );
                      }
                      if (id === 'net') {
                        return (
                          <span className={cn('flex items-center', dense ? 'justify-center gap-2' : 'flex-col gap-1')}>
                            {amountOf(person, id, labelOf(id), columns.net)}
                            {leftOutBadge(payslip.employee_id)}
                          </span>
                        );
                      }
                      const amount = amounts.get(id);
                      const cell = amount === undefined ? noAmount(payslip, person, id, labelOf(id)) : amountOf(person, id, labelOf(id), amount);
                      const item = byHand.get(id);
                      if (!add || !item) return cell;
                      return (
                        <span className="inline-flex items-center gap-1.5">
                          <AddEntryButton compact kind={item.kind} item={labelOf(wholeItem(id) as ColumnId)} name={name} onAdd={(kind) => add(kind, { code: item.code, label: labelOf(wholeItem(id) as ColumnId) })} />
                          {cell}
                          {waiting.has(id) ? <EntryMarks only="changes" changes={waiting.get(id)!} employeeId={payslip.employee_id} name={name} kind={item.kind} onShow={show} editable={month.editable} /> : null}
                        </span>
                      );
                    };
                    return (
                      <tr {...place} data-employee={payslip.employee_id} className="group/row">
                        <th scope="row" className={cn('border-b border-border px-3.5 text-start', dense ? 'py-0.5' : 'py-2', bodySize, pinnedStart, bodyTint())}>
                          <div className="flex items-center justify-between gap-2">
                            <PickOne person={person} picking={picking} avatar={!old && !dense}>
                              {who(row)}
                            </PickOne>
                            <RunRowMenu
                              employeeId={payslip.employee_id}
                              whoseIds={`${rowNameId(payslip.employee_id)} ${rowCodeId(payslip.employee_id)}`}
                              onOpen={() => setPanel(person)}
                              onEditSalary={editSalaryOf(payslip.employee_id)}
                              salary={salaryOf(payslip, name)}
                            />
                          </div>
                        </th>
                        {visible.map((id) => (
                          <td
                            key={id}
                            className={cn(
                              gridCell,
                              bodySize,
                              old && 'border-s',
                              isFactColumn(id) && 'text-start',
                              (isTotalColumn(id) || id === 'net') && 'font-semibold',
                              summaryPin(id, summary),
                              bodyTint(bandOf.get(id)),
                            )}
                          >
                            {content(id)}
                          </td>
                        ))}
                      </tr>
                    );
                  }}
                </WindowedRows>
                <tfoot className="sticky bottom-0 z-20 font-semibold">
                  <tr>
                    <th scope="row" className={cn('h-11 border-t border-border bg-muted px-3.5 py-2 text-start', pinnedStart)}>
                      {footLabel}
                    </th>
                    {visible.map((id) => (
                      <td key={id} className={cn('h-11 border-t border-border bg-muted px-3.5 text-center tabular-nums whitespace-nowrap', old && 'border-s', summaryPin(id, summary))}>
                        {gridTotal(id)}
                      </td>
                    ))}
                  </tr>
                </tfoot>
              </table>
            ) : (
              <table ref={tableRef} className="w-full text-sm [&_td]:px-2 [&_th]:px-2 [&_thead_th]:align-middle [&_thead_th]:whitespace-normal">
                <caption className="sr-only">{caption}</caption>
                <thead className="bg-muted text-muted-foreground">
                  <tr>
                    <th scope="col" aria-sort={ariaSort(sort, 'employee')} className={cn(thClasses, pinned, scrolls && 'bg-muted')}>
                      <PickAll shown={onScreenPeople} picking={picking}>{sortable('employee', t('col.employee'))}</PickAll>
                    </th>
                    {visible.map(head)}
                  </tr>
                </thead>
                <tbody>
                  {onPage.map((row) => {
                    const { payslip, columns, amounts, sums, diff, name } = row;
                    const highlighted = isChanged(diff);
                    const person = { id: payslip.employee_id, name };
                    const add = addFor(payslip.employee_id, name);
                    const show = onShow(payslip.employee_id, name);
                    const notPaid = isNotPaid(payslip);
                    const itemCell = (key: string, label: string) => {
                      const amount = amounts.get(key);
                      return (
                        <td key={key} className={itemClasses}>
                          {notPaid ? <NoPay /> : amount === undefined ? noAmount(payslip, person, key, label) : amountOf(person, key, label, amount)}
                        </td>
                      );
                    };
                    /** A cell HR can add to: the calculated amount, what is not in it yet, and the button. */
                    const entryCell = (kind: EntryKind, id: 'allowances' | 'overtime' | 'deductions', amount: number) => (
                      <td className={moneyClasses}>
                        <div className="flex flex-col items-end gap-1.5">
                          {notPaid ? <NoPay /> : amountOf(person, id, labelOf(id), amount)}
                          {kind === 'OVERTIME' ? <OvertimeRate payslip={payslip} /> : null}
                          {wide ? <EntryMarks changes={changes} employeeId={payslip.employee_id} name={name} kind={kind} onShow={show} editable={month.editable} /> : null}
                          {wide && OUTSIDE_KINDS.includes(kind) && !visible.includes('outsideRun') ? <EntryMarks outside changes={outside} employeeId={payslip.employee_id} name={name} kind={kind} onShow={show} editable={month.editable} /> : null}
                          {wide && add ? <AddEntryButton kind={kind} name={name} onAdd={add} /> : null}
                        </div>
                      </td>
                    );
                    const cells = (id: ColumnId) => {
                      // A column of the full table only.
                      if (isLinkColumn(id)) return null;
                      if (isFactColumn(id)) return <td key={id} className={tdClasses}>{notPaid && id === 'workDays' ? <NoPay /> : factCell(payslip, id)}</td>;
                      // The cells with entries keep the marks of what is not calculated yet beside their dash.
                      if (notPaid && !isItemColumn(id) && !isGroup(id) && id !== 'overtime') {
                        return (
                          <td key={id} className={moneyClasses}>
                            {(id === 'net' && leftOutBadge(payslip.employee_id)) || <NoPay />}
                          </td>
                        );
                      }
                      if (id === 'outsideRun') return <td key={id} className={moneyClasses}>{outsideCell(payslip, person)}</td>;
                      if (isTotalColumn(id)) {
                        const amount = totalAmount(id, payslip, sums);
                        return <td key={id} className={cn(moneyClasses, 'font-semibold')}>{totalText(id, amount, payslip, (halalas) => amountOf(person, id, labelOf(id), halalas))}</td>;
                      }
                      if (isItemColumn(id)) return itemCell(id, labelOf(id));
                      if (isGroup(id)) {
                        return (
                          <Fragment key={id}>
                            {entryCell(id === 'allowances' ? 'ADDITION' : 'DEDUCTION', id, columns[id])}
                            {open[id].map((item) => itemCell(item.key, item.label))}
                          </Fragment>
                        );
                      }
                      if (id === 'overtime') return <Fragment key={id}>{entryCell('OVERTIME', id, columns.overtime)}</Fragment>;
                      if (id === 'diff') {
                        return (
                          <td key={id} className={moneyClasses}>
                            <DiffCell diff={diff} amount={(halalas) => amountOf(person, id, labelOf(id), halalas, true)} joined={joinedNow(payslip)} />
                          </td>
                        );
                      }
                      return (
                        <td key={id} className={cn(moneyClasses, id === 'net' && 'font-semibold')}>
                          <span className="flex flex-col items-end gap-1">
                            {amountOf(person, id, labelOf(id), columns[id])}
                            {id === 'net' ? leftOutBadge(payslip.employee_id) : null}
                          </span>
                        </td>
                      );
                    };
                    return (
                      <tr key={payslip.employee_id} data-employee={payslip.employee_id} className={cn('border-t border-border', highlighted && 'bg-warning-bg')}>
                        <th scope="row" className={cn(thClasses, 'align-top', pinned, scrolls && (highlighted ? 'bg-warning-bg' : 'bg-background'))}>
                          <div className="flex items-start justify-between gap-1">
                            <PickOne person={person} picking={picking}>
                              {who(row)}
                              {notPaid ? null : <PhoneNet halalas={columns.net} />}
                              {/* Without the net column its sign stands here; on a phone that column is off the screen. */}
                              {visible.includes('net') && (wide || !notPaid) ? null : leftOutBadge(payslip.employee_id)}
                            </PickOne>
                            <RunRowMenu
                              employeeId={payslip.employee_id}
                              whoseIds={`${rowNameId(payslip.employee_id)} ${rowCodeId(payslip.employee_id)}`}
                              onOpen={() => setPanel(person)}
                              onEditSalary={editSalaryOf(payslip.employee_id)}
                              salary={salaryOf(payslip, name)}
                            />
                          </div>
                          {wide ? null : <PhoneEntries changes={changes} outside={outside} employeeId={payslip.employee_id} name={name} onShow={show} onAdd={add} />}
                        </th>
                        {visible.map(cells)}
                      </tr>
                    );
                  })}
                </tbody>
                <tfoot className="border-t-2 border-border font-semibold">
                  <tr>
                    <th scope="row" className={cn(thClasses, pinned, scrolls && 'bg-background')}>
                      {footLabel}
                      <PhoneNet halalas={netTotal} />
                    </th>
                    {visible.map(totalCells)}
                  </tr>
                </tfoot>
              </table>
            )}
          </RunTableRegion>
        </RowNoteProvider>
      )}
      {old && rows.length > 0 ? (
        <Pager size={size} page={page} shown={onPage.length} total={rows.length} onSize={setSize} onPage={(next) => setTurned({ list, page: next })} />
      ) : null}
      <PickBar picking={picking} onScreen={onScreenPeople} printing={print.busy} onPrint={printable.length > 0 ? () => print.print('chosen', printable, nameOf) : undefined}>
        {without.length > 0 ? (
          <p className="mt-2 text-warning-fg">{t('print.without', { count: without.length, names: without.join(t('common.comma')) })}</p>
        ) : null}
        <PrintResult print={print} scope="chosen" run={run} outdated={changed} nameOf={nameOf} />
      </PickBar>
      {tool === 'customise' ? (
        <CustomiseDrawer view={{ ...view, sort }} offered={offeredIds} extraOffered={extras} itemBands={itemBands} labelOf={labelOf} splitOf={mayInRun('CHANGE_SETTINGS') ? (run.pay_group_id ?? null) : null} onView={setView} onSaid={onSaid} onClose={() => setTool(null)} />
      ) : null}
      {tool === 'differences' ? (
        <DifferencesDrawer
          comparison={comparison.state}
          onRetry={comparison.reload}
          nameOf={(id) => (directory.byId.has(id) ? nameOf(id) : null)}
          joinedNow={(id) => directory.byId.get(id)?.hire_date?.slice(0, 7) === run.month}
          outdated={changed}
          onClose={() => setTool(null)}
        />
      ) : null}
      {parts && !parts.person ? (
        <TotalPanel run={run} payslips={summed.map(({ payslip }) => payslip)} column={parts.column} columnLabel={parts.label} lineLabel={(line) => lineLabel({ ...line, amount: cuts.has(line.code) ? 1 : 0 })} groups={itemGroups} whole={!partial} onClose={() => setParts(null)} />
      ) : null}
      {parts?.person && partsOf ? (
        <AmountPanel
          run={run}
          payslip={partsOf}
          name={parts.person.name}
          column={parts.column}
          columnLabel={parts.label}
          entries={entered.filter((entry) => entry.employee_id === partsOf.employee_id && !month.isNew(entry))}
          pending={changed}
          lineLabel={lineLabel}
          diff={diffs.get(partsOf.employee_id)}
          comparison={comparison.state.status === 'ready' ? comparison.state.data : null}
          groups={itemGroups}
          onPrevious={stepParts(-1)}
          onNext={stepParts(1)}
          onWhole={() => setPanel(parts.person)}
          onClose={() => setParts(null)}
        />
      ) : null}
      {panel && inPanel ? (
        <PersonDrawer
          month={month}
          person={drawerPerson(panel.id)}
          payslip={inPanel}
          facts={people.get(panel.id)}
          tableNumbers={tableNumbers}
          establishment={establishment}
          sums={rowSums.get(panel.id)}
          groups={itemGroups}
          design={view.design}
          leftOut={isLeftOut(panel.id) ? leftOutReason(panel.id) : null}
          changes={changes}
          lineLabel={lineLabel}
          itemLabels={itemLabels}
          onAdd={addFor(panel.id, panel.name)}
          onItem={(item, label) => openItem(panel.id, item, label)}
          listItems={!wide}
          before={neighbour(panel.id, -1)}
          after={neighbour(panel.id, 1)}
          onPerson={(id) => setPanel({ id, name: nameOf(id) })}
          onLoans={readsLoans ? () => setLoans(panel.id) : null}
          onNotes={sendsNotes ? () => setSubject({ id: panel.id, kind: 'notes' }) : null}
          notes={notesCount(panel.id)}
          onClose={() => setPanel(null)}
        />
      ) : null}
      {subject?.kind === 'payslip' && inSubject ? (
        <PayslipDrawer
          run={run}
          person={drawerPerson(subject.id)}
          payslip={inSubject}
          facts={people.get(subject.id)}
          tableNumbers={tableNumbers}
          leftOut={isLeftOut(subject.id) ? leftOutReason(subject.id) : null}
          lineLabel={lineLabel}
          before={neighbour(subject.id, -1)}
          after={neighbour(subject.id, 1)}
          onPerson={(id) => setSubject({ ...subject, id })}
          onClose={() => setSubject(null)}
        />
      ) : null}
      {subject?.kind === 'notes' && inSubject ? (
        <NotesDrawer
          run={run}
          person={drawerPerson(subject.id)}
          before={neighbour(subject.id, -1)}
          after={neighbour(subject.id, 1)}
          onPerson={(id) => {
            setSubject({ ...subject, id });
            // Opened from his drawer: going back then leads to the person on screen.
            if (panel) setPanel({ id, name: nameOf(id) });
          }}
          onCount={(id, count) => setCounted((prev) => ({ of: grouping, counts: new Map(prev?.of === grouping ? prev.counts : []).set(id, count) }))}
          onStale={month.onStale}
          back={panel !== null}
          onClose={() => setSubject(null)}
        />
      ) : null}
      {subject && !isLinkColumn(subject.kind) && inSubject ? (
        <CellDrawer
          subject={subject.kind}
          runId={run.id}
          person={drawerPerson(subject.id)}
          payslip={inSubject}
          facts={people.get(subject.id)}
          tableNumbers={tableNumbers}
          establishment={establishment}
          sums={rowSums.get(subject.id)}
          leftOut={isLeftOut(subject.id) ? leftOutReason(subject.id) : null}
          before={neighbour(subject.id, -1)}
          after={neighbour(subject.id, 1)}
          onPerson={(id) => setSubject({ ...subject, id })}
          onClose={() => setSubject(null)}
        />
      ) : null}
      {amount && amountSlip ? (
        <AmountDrawer
          month={month}
          person={drawerPerson(amount.id)}
          payslip={amountSlip}
          item={amount.item}
          changes={changes}
          rule={
            !old && monthly.has(amount.item)
              ? columnRule(amount.item as ColumnId, run.day_rules, amountSlip.lines.some((line) => line.formula && itemKey(line) === amount.item) ? 'formula' : 'amount', hasCode)
              : []
          }
          label={amount.label}
          lineLabel={lineLabel}
          before={old ? (withItem[place - 1] ?? null) : neighbour(amount.id, -1)}
          after={old ? (place < 0 ? null : (withItem[place + 1] ?? null)) : neighbour(amount.id, 1)}
          onPerson={(id) => {
            setAmount({ ...amount, id });
            // Opened from his drawer: going back then leads to the person on screen.
            if (panel) setPanel({ id, name: nameOf(id) });
          }}
          onLoans={() => setLoans(amount.id)}
          // The approved drawers of the old view, and the one of the loans, lead "back".
          back={old || panel !== null}
          onClose={() => setAmount(null)}
        />
      ) : null}
      {loans && loansSlip ? (
        <Suspense fallback={null}>
          <LoanDrawer
            month={month}
            person={drawerPerson(loans)}
            payslip={loansSlip}
            before={withLoans[loansPlace - 1] ?? null}
            after={loansPlace < 0 ? null : (withLoans[loansPlace + 1] ?? null)}
            // Over another drawer it stays with its person.
            onPerson={panel || amount ? null : setLoans}
            back
            onClose={() => setLoans(null)}
          />
        </Suspense>
      ) : null}
    </>
  );
}

/** An amount of somebody the run does not pay: a dash, and with the net the word that says why. */
const NoPay = ({ children }: { children?: ReactNode }) => (
  <span className="inline-flex items-center gap-2 font-normal text-muted-foreground">
    —{children}
  </span>
);

/** Everybody, those the run pays, and those it leaves out; each with its number. */
function PeopleTabs({ tab, onTab, counts }: { tab: PeopleTab; onTab: (next: PeopleTab) => void; counts: Record<PeopleTab, number> }) {
  const { t } = usePayrollTranslation();
  return (
    <div role="group" aria-label={t('runPage.tabs.label')} className="inline-flex max-w-full rounded-input border border-border bg-card p-0.5">
      {(['all', 'in', 'out'] as const).map((key) => (
        <button
          key={key}
          type="button"
          aria-pressed={tab === key}
          onClick={() => onTab(key)}
          className={cn(
            'inline-flex h-(--control-height-sm) cursor-pointer items-center gap-2 rounded-input px-3 text-control whitespace-nowrap text-muted-foreground hover:text-foreground aria-pressed:bg-primary aria-pressed:font-semibold aria-pressed:text-primary-foreground max-md:h-11 max-md:px-2',
            focusRingClasses,
          )}
        >
          {t(`runPage.tabs.${key}`)} <span className="text-xs tabular-nums">{counts[key]}</span>
        </button>
      ))}
    </div>
  );
}

function useComparison(run: PayrollRun) {
  const client = useApiClient();
  return useApiLoad<RunComparison>(() => payrollApi.comparison(client, run.id), [client, run.id, run.calculated_at]);
}

/** The word "entered by hand" in the head of this column. */
const ownWordId = (id: ColumnId) => `run-column-own-${id}`;
/** The run's table is on the page once: the employee id makes the ids of his name and number unique. */
const rowNameId = (employeeId: string) => `run-row-name-${employeeId}`;
const rowCodeId = (employeeId: string) => `run-row-code-${employeeId}`;

/**
 * The table's frame. `bounded` (the grouped table): never taller than the screen and scrolling in both directions inside,
 * so that its head and its last row stay while the rows move: a frame that scrolls only sideways would carry the head away
 * with the page. The scroll padding keeps a row reached by the keyboard out from under the head.
 */
function RunTableRegion({ label, bounded, summary, children }: { label: string; bounded: boolean; /** How many columns stay at the end. */ summary: number; children: ReactNode }) {
  return (
    <div
      className={cn(
        'rounded-card border border-border outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background',
        // On paper every row is printed, not one screen of them.
        bounded ? 'max-h-(--below-topbar-height) scroll-ps-60 scroll-pe-32 scroll-pt-28 scroll-pb-14 overflow-auto lg:scroll-ps-72 print:max-h-none print:overflow-visible' : 'overflow-x-auto',
        bounded && summary > 1 && 'lg:scroll-pe-96',
      )}
      role="region"
      aria-label={label}
      tabIndex={0}
      data-bounded={bounded ? '' : undefined}
    >
      {children}
    </div>
  );
}

/** "2:00 hours × 79.34" under the overtime: what one hour was worth, from the payslip itself. By a whole formula of the company the hours alone: one hour can pay more than another. */
function OvertimeRate({ payslip }: { payslip: Payslip }) {
  const { t } = usePayrollTranslation();
  const line = payslip.lines.find((one) => one.kind === 'EARNING' && one.code === 'OVERTIME');
  if (!line?.quantity || line.unit !== 'MINUTES') return null;
  const { sheet: fromSheet } = overtimeMinutes(payslip.facts);
  return (
    <span className="flex flex-col items-end text-xs text-muted-foreground">
      <span>{t('payslip.hours', { h: formatHours(line.quantity) })}</span>{' '}
      {fromSheet > 0 ? <span>{t('runAttendance.accepted', { h: formatHours(fromSheet) })}</span> : null}{' '}
      {line.overtime?.whole_formula ? null : (
        <span>
          × <Sar halalas={Math.round((line.amount * 60) / line.quantity)} />
        </span>
      )}
    </span>
  );
}

/** Net difference vs last month: the signed amount + a word (never colour alone). */
function DiffCell({ diff, amount, joined }: { diff: ComparisonItem | undefined; amount: (halalas: number) => ReactNode; /** Hired in this month: only then is he "new". */ joined: boolean }) {
  const { t } = usePayrollTranslation();
  if (!diff) return <span className="text-muted-foreground">—</span>;
  if (diff.change === 'NEW') {
    return (
      <Badge tone="info" icon={PlusIcon}>
        {t(joined ? 'diff.NEW' : 'diff.NOT_PREVIOUS')}
      </Badge>
    );
  }
  if (diff.net_difference === 0) return <span className="text-muted-foreground">{t('diff.same')}</span>;
  return (
    <span className="font-semibold">
      {amount(diff.net_difference)}{' '}
      <span className="sr-only">{diff.net_difference > 0 ? t('diff.up') : t('diff.down')}</span>
    </span>
  );
}
