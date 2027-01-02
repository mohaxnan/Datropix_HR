import { ChevronDownIcon, ChevronLeftIcon, ExternalLinkIcon, InfoIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PersonByHand } from '../outsidePayments/outsidePaymentsUi';
import { OutsideRunSection } from '../OutsideRun';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import type { ItemGroups } from '../amountParts';
import { PayDetails, PayLines, PayNotice, PayWarnings } from '../EmployeePayPanel';
import { BaseProblems } from '../formula/LineFormula';
import { isOpenRun } from '../entryMonth';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import { itemKey, partOf, withName } from '../payrollModel';
import type { EntryKind, PayLine, Payslip, PayslipEmployee, PayslipPage, RunEstablishment, RunGroupTotals } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { IDENTITY_FACTS, factText, identityGap, identityText } from '../runSelectionModel';
import type { UncalculatedChanges } from '../runEntries';
import type { TableDesign } from '../tableView';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { DrawerPerson } from './AmountDrawer';
import { InsuranceBasis, WageCommission } from './InsuranceBasis';
import { type RunMonth, panelMonth } from './runMonth';
import { Establishment, NoValue } from './NoValue';
import { PersonHead, SideDrawer, Steps } from './SideDrawer';
import { useRecordRights } from '../groupRights';

export type TableNumbers = 'reading' | 'read' | 'failed' | null;

/** An amount of one group; undefined = the server did not say how the earnings are split. */
interface Sums {
  pay: number | undefined;
  additions: number | undefined;
}

/**
 * One person of the run (T-0278 S3), as each look of the page shows him: the new one with his data, the old one with his
 * items, each leading to its own drawer. Whatever else belongs to his month stands folded under it, in both.
 */
export function PersonDrawer({
  month,
  person,
  payslip,
  facts,
  tableNumbers,
  establishment,
  sums,
  groups,
  design,
  leftOut,
  changes,
  lineLabel,
  itemLabels,
  onAdd,
  onItem,
  onLoans,
  onNotes,
  notes,
  listItems,
  before,
  after,
  onPerson,
  onClose,
}: {
  month: RunMonth;
  person: DrawerPerson;
  payslip: Payslip;
  /** His data as recorded today; undefined from a server that does not send it. */
  facts: PayslipEmployee | undefined;
  /** Where the table is with the masked numbers; null = it does not read them. */
  tableNumbers: TableNumbers;
  establishment: RunEstablishment | undefined;
  sums: RunGroupTotals | undefined;
  groups: ItemGroups;
  design: TableDesign;
  /** Why the run does not pay him; null = it does. */
  leftOut: string | null;
  changes: UncalculatedChanges;
  lineLabel: (line: PayLine) => string;
  /** The names of the columns, by the key of the item. */
  itemLabels: ReadonlyMap<string, string>;
  onAdd: ((kind: EntryKind) => void) | null;
  onItem: (item: string, label: string) => void;
  /** Opens his loans, also when this run takes none; null = not for this reader. */
  onLoans: (() => void) | null;
  /** Opens the notes on him, of which there are `notes`; null = the server has none. */
  onNotes: (() => void) | null;
  notes: number;
  /** The table shows no column per item (a phone): his items stand here in both looks, each leading to its history. */
  listItems: boolean;
  /** The people before and after him in the table; null = at its end. */
  before: string | null;
  after: string | null;
  onPerson: (id: string) => void;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const { run } = month;
  const old = design === 'old';
  /** Whose folded part was opened: in the old look his numbers stand there, and each reading of them is recorded. */
  const [openedFor, setOpenedFor] = useState<string | null>(null);
  const pay = { ...panelMonth(month), employeeId: person.id, name: person.name, payslip, changes, onAdd };
  const split: Sums = { pay: sums?.fixed_pay, additions: sums?.additions };
  const code = <bdi dir="ltr">{person.code}</bdi>;
  const steps = <Steps onPrevious={before === null ? null : () => onPerson(before)} onNext={after === null ? null : () => onPerson(after)} />;
  const byHand = run.status === 'LOCKED' ? <PersonByHand run={run} employeeId={person.id} /> : null;
  const data = (
    <>
      <EmployeeData key={person.id} runId={run.id} employeeId={person.id} facts={facts} code={person.code} table={tableNumbers} seen={!old || openedFor === person.id} />
      <Insurance payslip={payslip} establishment={establishment} />
    </>
  );
  return (
    <SideDrawer
      title={person.name}
      hideTitle={!old}
      description={
        old ? (
          <>
            {t('person.code')}: {code}
          </>
        ) : undefined
      }
      back={old}
      onClose={onClose}
    >
      {old ? <div className="flex justify-end">{steps}</div> : <PersonHead {...person}>{steps}</PersonHead>}
      {leftOut !== null ? (
        <InlineMessage tone="warning">
          {t('person.leftOut')} {leftOut}
        </InlineMessage>
      ) : null}
      <PayNotice {...pay} />
      {old ? (
        <>
          <Figures payslip={payslip} split={split} paid={leftOut === null} />
          {leftOut !== null && payslip.net_amount < 0 ? <CalculatedNet halalas={payslip.net_amount} /> : null}
          <ItemLists payslip={payslip} groups={groups} split={split} lineLabel={lineLabel} itemLabels={itemLabels} onItem={onItem} />
          <OutsideRunSection facts={payslip.facts}>{byHand}</OutsideRunSection>
        </>
      ) : (
        <>
          <Total payslip={payslip} split={split} paid={leftOut === null} />
          {listItems ? <ItemLists payslip={payslip} groups={groups} split={split} lineLabel={lineLabel} itemLabels={itemLabels} onItem={onItem} /> : null}
          <OutsideRunSection facts={payslip.facts}>{byHand}</OutsideRunSection>
          {data}
          <FileButton employeeId={person.id} />
        </>
      )}
      <PayWarnings payslip={payslip} open={isOpenRun(run)} />
      <BaseProblems payslip={payslip} locked={run.status === 'LOCKED'} />
      {/* A phone has no column of them: they are not folded away. */}
      {onNotes ? (
        <Button type="button" variant="outline" className="w-fit max-md:h-11" aria-haspopup="dialog" onClick={onNotes}>
          {t('notes.title')} <bdi className="tabular-nums">({notes})</bdi>
        </Button>
      ) : null}
      <More key={person.id} onOpen={() => setOpenedFor(person.id)}>
        <Link href={PAYROLL_PATHS.payslip(run.id, person.id)} className="w-fit text-sm text-primary underline-offset-4 hover:underline max-md:py-3">
          {t('panel.payslip')}
        </Link>
        {onLoans ? (
          <Button type="button" variant="outline" className="w-fit max-md:h-11" aria-haspopup="dialog" onClick={onLoans}>
            {t('runLoans.title')}
          </Button>
        ) : null}
        {old ? data : null}
        {old ? null : <PayLines {...pay} lineLabel={lineLabel} />}
        <PayDetails {...pay} />
      </More>
    </SideDrawer>
  );
}

/** The run does not pay him, and what was calculated is below zero: that is what the warning is about. */
function CalculatedNet({ halalas }: { halalas: number }) {
  const { t } = usePayrollTranslation();
  return (
    <p data-calculated-net="" className="px-4 pb-3 text-sm text-muted-foreground">
      {t('person.calculatedNet')} <Sar halalas={halalas} unit />
    </p>
  );
}

/** The new look: what he gets, and on asking what it is made of. */
function Total({ payslip, split, paid }: { payslip: Payslip; split: Sums; paid: boolean }) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  const id = useId();
  const parts = [
    ...(split.pay === undefined || split.additions === undefined
      ? [{ label: t('payslip.earnings'), halalas: payslip.gross_amount }]
      : [
          { label: t('person.pay'), halalas: split.pay },
          { label: t('person.additions'), halalas: split.additions },
        ]),
    { label: t('person.deductions'), halalas: payslip.deduction_amount },
  ];
  return (
    <div className="rounded-card border border-border">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={id}
        className={cn('flex w-full cursor-pointer items-center justify-between gap-3 rounded-card px-4 py-3.5 text-start hover:bg-accent', focusRingClasses)}
        onClick={() => setOpen(!open)}
      >
        <span>
          <span className="block text-sm text-muted-foreground">{t('person.total')}</span>{' '}
          <span className="text-xl font-bold">
            <Sar halalas={paid ? payslip.net_amount : 0} unit />
          </span>
        </span>
        <ChevronDownIcon className={cn('size-4 shrink-0', open && 'rotate-180')} aria-hidden="true" />
      </button>
      {!paid && payslip.net_amount < 0 ? <CalculatedNet halalas={payslip.net_amount} /> : null}
      <div id={id} hidden={!open} className="px-4 pb-4">
        <dl className="flex flex-col gap-3 rounded-card border border-border px-3.5 py-3 text-sm">
          {parts.map(({ label, halalas }) => (
            <div key={label} className="flex justify-between gap-4">
              <dt className="text-muted-foreground">{label}</dt>
              <dd>
                <Sar halalas={halalas} unit />
              </dd>
            </div>
          ))}
        </dl>
      </div>
    </div>
  );
}

/**
 * His masked numbers, read for him alone when the table did not read them (T-0278 S11). Each reading is recorded, so not
 * before they are `seen`, and not beside the table's own. Null for who may not see them: then nothing is said about them.
 */
export function useNumbers(runId: string, employeeId: string, facts: PayslipEmployee | undefined, table: TableNumbers, seen: boolean) {
  const client = useApiClient();
  const may = useRecordRights().can(PERMISSION.employeeRead);
  const known = facts?.identity || facts?.identity_unreadable ? facts : null;
  const waits = !seen || table === 'reading';
  const ask = may && !known && !waits && table !== 'read';
  const { state } = useApiLoad<PayslipPage | null>(
    async () => (ask ? payrollApi.listPayslips(client, runId, { employee_id: employeeId, with_identity: true, limit: 1 }) : { data: null, response: new Response() }),
    [client, runId, employeeId, ask],
  );
  if (!may) return null;
  if (!known && (waits || (ask && state.status === 'ready' && !state.data))) return { person: undefined, asked: 'reading' } as const;
  const person = known ?? (state.status === 'ready' ? state.data?.employees?.find((one) => one.employee_id === employeeId) : undefined);
  const asked = known || state.status === 'ready' ? 'read' : state.status === 'failed' ? 'failed' : 'reading';
  return asked === 'read' && !person?.identity && !person?.identity_unreadable ? null : ({ person, asked } as const);
}

/** Who he is and where his salary goes, as recorded today; what nobody recorded with a line. His numbers only masked. */
function EmployeeData({ runId, employeeId, facts, code, table, seen }: { runId: string; employeeId: string; facts: PayslipEmployee | undefined; code: string; table: TableNumbers; seen: boolean }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const numbers = useNumbers(runId, employeeId, facts, table, seen);
  const heading = useId();
  if (!facts) return null;
  const place = pick(facts.work_location_name_ar ?? '', facts.work_location_name_en ?? '');
  const rows: Array<[key: string, value: ReactNode]> = [
    ['job', factText(facts, 'jobTitle', pick, t)],
    ['hired', facts.hire_date ? dates.civil(facts.hire_date) : null],
    ['code', <bdi key="code" dir="ltr">{code}</bdi>],
    ['nationality', factText(facts, 'nationality', pick, t)],
    ['department', factText(facts, 'department', pick, t)],
    ['place', place || null],
    ['unit', factText(facts, 'businessUnit', pick, t)],
    ['kind', facts.employment_kind ? t(`person.kind.${facts.employment_kind}`) : null],
    ...(numbers
      ? IDENTITY_FACTS.map((fact): [string, ReactNode] => {
          const text = identityText(numbers.person, fact, pick);
          if (text === null) return [fact, <NoValue key={fact} why={t(`facts.none.${identityGap(numbers.person, fact, numbers.asked)}`)} />];
          return [fact, fact === 'bank' ? text : <bdi key={fact} dir="ltr">{text}</bdi>];
        })
      : []),
    ['payment', factText(facts, 'payment', pick, t)],
  ];
  return (
    <section aria-labelledby={heading} className="rounded-card border border-border bg-muted px-4 py-3.5">
      <h3 id={heading} className="font-semibold">
        {t('person.data')}
      </h3>
      <dl className="mt-2 grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
        {rows.map(([key, value]) => (
          <div key={key} className="min-w-0">
            <dt className="text-muted-foreground">{t(`person.fact.${key}`)}</dt>
            <dd className="font-semibold wrap-anywhere">{value ?? '—'}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

/** What his social insurance is counted on, both shares, and where he is registered (T-0278 S11). */
export function Insurance({ payslip, establishment }: { payslip: Payslip; establishment: RunEstablishment | undefined }) {
  const { t } = usePayrollTranslation();
  const mayReadNumber = usePermissions().can(PERMISSION.companyRead);
  const heading = useId();
  const insurance = payslip.social_insurance;
  const amount = (halalas: number) => <Sar halalas={halalas} unit />;
  return (
    <section aria-labelledby={heading} className="rounded-card border border-border bg-muted px-4 py-3.5">
      <h3 id={heading} className="font-semibold">
        {t('runPage.band.insurance')}
      </h3>
      {insurance ? (
        <dl className="mt-2 grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
          {[
            ['wage', insurance.insurable_wage === null ? <NoValue key="wage" why={t('facts.none.insurableWage')} /> : amount(insurance.insurable_wage)] as const,
            ['employee', amount(insurance.employee_share)] as const,
            ['employer', amount(insurance.employer_share)] as const,
            ['total', amount(insurance.total)] as const,
            ...(payslip.gosi_regime ? [['law', t(`gosi.${payslip.gosi_regime}`)] as const] : []),
            ...(establishment ? [['establishment', <Establishment key="establishment" establishment={establishment} mayReadNumber={mayReadNumber} />] as const] : []),
          ].map(([key, value]) => (
            <div key={key} className="min-w-0">
              <dt className="text-muted-foreground">{t(`person.insurance.${key}`)}</dt>
              <dd className="font-semibold wrap-anywhere">{value}</dd>
            </div>
          ))}
        </dl>
      ) : (
        <p className="mt-2 text-sm text-muted-foreground">{t('person.insurance.none')}</p>
      )}
      {insurance?.branches?.length ? (
        <table className="mt-3 w-full text-sm">
          <caption className="mb-1 text-start font-semibold">{t('person.insurance.branches')}</caption>
          <thead className="text-muted-foreground">
            <tr>
              <th scope="col" className="py-1 text-start font-normal">{t('person.insurance.branch.title')}</th>
              <th scope="col" className="py-1 text-end font-normal">{t('person.insurance.employee')}</th>
              <th scope="col" className="py-1 text-end font-normal">{t('person.insurance.employer')}</th>
            </tr>
          </thead>
          <tbody>
            {insurance.branches.map((one) => (
              <tr key={one.branch} className="border-t border-border">
                <th scope="row" className="py-1 text-start font-normal">{t(`person.insurance.branch.${one.branch}`)}</th>
                <td className="py-1 text-end"><Sar halalas={one.employee_share} /></td>
                <td className="py-1 text-end"><Sar halalas={one.employer_share} /></td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : null}
      <div className="mt-3 flex flex-col gap-3 empty:hidden">
        <WageCommission halalas={payslip.facts.insurable_commission} />
        <InsuranceBasis payslip={payslip} />
      </div>
    </section>
  );
}

/** To the pay of the employee in his file, for who may open it. */
export function FileButton({ employeeId }: { employeeId: string }) {
  const { t } = usePayrollTranslation();
  if (!useRecordRights().can(PERMISSION.employeeRead)) return null;
  return (
    <Button asChild variant="outline" className="w-full max-md:h-11">
      <Link href={PEOPLE_PATHS.employeePay(employeeId)}>
        {t('rowMenu.file')}
        <ExternalLinkIcon aria-hidden="true" />
      </Link>
    </Button>
  );
}

/** The old look: the net and what it is made of, in one frame. */
function Figures({ payslip, split, paid }: { payslip: Payslip; split: Sums; paid: boolean }) {
  const { t } = usePayrollTranslation();
  const known = split.pay !== undefined && split.additions !== undefined;
  const figures = [
    { key: 'net', label: t('payslip.net'), halalas: paid ? payslip.net_amount : 0, look: 'bg-muted' },
    ...(known
      ? [
          { key: 'pay', label: t('person.pay'), halalas: split.pay!, look: '' },
          { key: 'additions', label: t('person.additionsTotal'), halalas: split.additions!, look: 'text-success-fg' },
        ]
      : [{ key: 'gross', label: t('payslip.earnings'), halalas: payslip.gross_amount, look: '' }]),
    { key: 'deductions', label: t('person.deductionsTotal'), halalas: payslip.deduction_amount, look: 'text-danger-fg' },
  ];
  return (
    <dl className="grid grid-cols-2 overflow-hidden rounded-card border border-border">
      {figures.map(({ key, label, halalas, look }) => (
        <div key={key} data-figure={key} className={cn('px-4 py-3', key === 'net' && look)}>
          <dt className="text-sm text-muted-foreground">{label}</dt>
          <dd className={cn('text-base font-bold', key !== 'net' && look)}>
            <Sar halalas={halalas} unit />
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** The old look: his items in three lists, or in two when the server sent no groups. */
function ItemLists({ payslip, groups, split, lineLabel, itemLabels, onItem }: { payslip: Payslip; groups: ItemGroups; split: Sums; lineLabel: (line: PayLine) => string; itemLabels: ReadonlyMap<string, string>; onItem: (item: string, label: string) => void }) {
  const { t } = usePayrollTranslation();
  const earnings = payslip.lines.filter((line) => line.kind === 'EARNING');
  const isAddition = (line: PayLine) => groups.get(itemKey(line)) === 'ADDITION';
  const lists = [
    ...(split.pay === undefined
      ? [{ key: 'earnings', title: t('payslip.earnings'), lines: earnings }]
      : [
          { key: 'pay', title: t('person.pay'), lines: earnings.filter((line) => !isAddition(line)) },
          { key: 'additions', title: t('person.additions'), lines: earnings.filter(isAddition) },
        ]),
    { key: 'deductions', title: t('person.deductionList'), lines: payslip.lines.filter((line) => line.kind === 'DEDUCTION') },
  ];
  return lists.map(({ key, title, lines }) => <ItemList key={key} title={title} lines={lines} lineLabel={lineLabel} itemLabels={itemLabels} onItem={onItem} />);
}

function ItemList({ title, lines, lineLabel, itemLabels, onItem }: { title: string; lines: readonly PayLine[]; lineLabel: (line: PayLine) => string; itemLabels: ReadonlyMap<string, string>; onItem: (item: string, label: string) => void }) {
  const { t } = usePayrollTranslation();
  const heading = useId();
  // Two lines of one item are one row, as they are one cell of the table.
  const items = new Map<string, { line: PayLine; halalas: number }>();
  for (const line of lines) {
    const item = items.get(itemKey(line));
    items.set(itemKey(line), { line: item ? withName(item.line, line) : line, halalas: (item?.halalas ?? 0) + line.amount });
  }
  // Several lines of one part have no name of their own together, and the code has more than one part: then as its column (q1196-3).
  const nameOf = (key: string, line: PayLine) => (partOf(line) && !line.name_ar && itemLabels.get(key)) || lineLabel(line);
  return (
    <section aria-labelledby={heading} className="rounded-card border border-border px-3.5 py-3.5">
      <h3 id={heading} className="font-semibold">
        {title}
      </h3>
      {items.size === 0 ? (
        <p className="mt-2 text-sm text-muted-foreground">{t('person.nothing')}</p>
      ) : (
        <ul className="mt-2.5 flex flex-col gap-2">
          {[...items].map(([key, { line, halalas }]) => (
            <li key={key}>
              <button
                type="button"
                aria-haspopup="dialog"
                className={cn('flex min-h-11 w-full cursor-pointer items-center justify-between gap-3 rounded-input border border-border px-3.5 py-2 text-start text-sm hover:bg-accent', focusRingClasses)}
                onClick={() => onItem(key, nameOf(key, line))}
              >
                <span className="min-w-0 wrap-anywhere">{nameOf(key, line)}</span>{' '}
                <span className="flex shrink-0 items-center gap-3 font-semibold">
                  <Sar halalas={halalas} unit />
                  <ChevronLeftIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** Folded, so that the drawer opens as it was agreed: his entries with their files, days, attendance, how he is paid. */
function More({ onOpen, children }: { onOpen: () => void; children: ReactNode }) {
  const { t } = usePayrollTranslation();
  return (
    <details className="group/more rounded-card border border-border" onToggle={({ currentTarget }) => (currentTarget.open ? onOpen() : undefined)}>
      <summary className={cn('flex min-h-11 cursor-pointer list-none items-center justify-between gap-3 rounded-card px-4 py-2 text-sm font-medium hover:bg-accent [&::-webkit-details-marker]:hidden', focusRingClasses)}>
        <span className="flex items-center gap-2">
          <InfoIcon className="size-4 text-muted-foreground" aria-hidden="true" />
          {t('person.more')}
        </span>
        <ChevronDownIcon className="size-4 shrink-0 group-open/more:rotate-180" aria-hidden="true" />
      </summary>
      <div className="flex flex-col gap-6 px-4 pt-2 pb-4">{children}</div>
    </details>
  );
}
