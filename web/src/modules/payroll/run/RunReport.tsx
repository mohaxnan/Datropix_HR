import type { Schemas } from '@datropix/api-client';
import { ArrowDownIcon, ArrowUpIcon, MinusIcon, XIcon } from 'lucide-react';
import { Dialog as DialogPrimitive, Tooltip } from 'radix-ui';
import { type ReactNode, useId, useState } from 'react';
import { RiyalSign } from '@/components/common/Riyal';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useThemeScope } from '@/lib/themeScope';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { formatSar } from '../payrollModel';
import type { PayrollRun } from '../payrollTypes';
import { RunStatusBadge, Sar } from '../payrollUi';
import { type LoadedRunSummary, type RunSummaryData, type SummaryGroup, type SummaryItem, groupTotalOf, summaryGroupOf } from '../RunSummary';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { OutsideApart } from '../OutsideRun';
import { LoansApart } from './LoansApart';
import { useRunName, useRunPeriod } from './RunHeader';
import { RowNoteProvider, noteClasses } from './RowNote';
import { costOf, inPayOrder, percentChange, shortSar } from './runPageModel';
import '@/modules/payroll/words/run';
import '@/modules/payroll/words/work';

/**
 * The report of a calculated run over the whole screen (T-0278 S4, before it the summary drawer of T-0244 S1): what it
 * costs and pays, what that is made of, how and to whom it is paid, and what changed since the last locked run. Every
 * amount is the server's. Made here are only the percentages, and the sum in the insurance ring: the company's share and the
 * employees' share, which is in the deductions too.
 */
export function RunReport({ run, entityName, company, summary, outdated, download, onClose }: { run: PayrollRun; entityName: string; /** The legal entity of the run; missing for who may not read it. */ company?: Company; summary: LoadedRunSummary; /** Changed after the calculation. */ outdated: boolean; /** The button that makes the PDF, at the head and at the end; null = not this reader's. */ download: ReactNode; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const scope = useThemeScope();
  const monthLabel = useMonthLabel();
  const period = useRunPeriod(run);
  const name = useRunName(run, entityName);
  const [opener] = useState(() => document.activeElement);
  const { state } = summary;
  const counts = state.status === 'ready' ? state.data?.counts : undefined;
  return (
    <DialogPrimitive.Root open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Content
          data-theme-scope={scope}
          data-slot="run-report"
          className="fixed inset-0 z-40 overflow-y-auto bg-muted text-foreground outline-none print:static print:overflow-visible print:bg-card"
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
          }}
        >
          <header className="sticky top-0 z-10 flex flex-wrap items-center justify-between gap-x-4 gap-y-3 border-b border-border bg-card px-4 py-4 md:px-8 md:py-5 print:static print:px-0 print:pt-0">
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <DialogPrimitive.Title className="text-xl font-semibold wrap-anywhere md:text-2xl">
                  {name} — {monthLabel(run.month)}
                </DialogPrimitive.Title>
                <RunStatusBadge status={run.status} />
              </div>
              <DialogPrimitive.Description className="mt-1 text-sm text-muted-foreground">
                {period}
                {counts ? (
                  <>
                    {' · '}
                    <span data-report-count="paid">{t('tools.report.inRun', { count: counts.included - counts.left_out })}</span>
                    {counts.left_out > 0 ? (
                      <>
                        {' · '}
                        <span data-report-count="left_out">{t('tools.report.leftOut', { count: counts.left_out })}</span>
                      </>
                    ) : null}
                  </>
                ) : null}
              </DialogPrimitive.Description>
              {company ? <CompanyLine company={company} title={name} /> : null}
            </div>
            <div className="flex flex-wrap items-center gap-3 print:hidden">
              {download}
              <DialogPrimitive.Close
                aria-label={t('tools.report.close')}
                className={cn('inline-flex size-(--button-height) cursor-pointer items-center justify-center rounded-input border border-input bg-card hover:bg-accent max-md:size-11', focusRingClasses)}
              >
                <XIcon className="size-4" aria-hidden="true" />
              </DialogPrimitive.Close>
            </div>
          </header>
          <div className="mx-auto flex w-full max-w-(--content-max-width) flex-col gap-5 px-4 py-6 md:px-8 print:max-w-none print:gap-3 print:px-0 print:py-4">
            <ReportState summary={summary} outdated={outdated} />
            <div className="flex flex-wrap justify-end gap-3 print:hidden">
              {download}
              <Button type="button" className="max-md:h-11" onClick={onClose}>
                {t('tools.report.exit')}
              </Button>
            </div>
          </div>
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  );
}

type Company = Pick<Schemas['LegalEntity'], 'name_ar' | 'name_en' | 'cr_number' | 'mhrsd_establishment_no'>;

/** Whose report it is, for whoever gets it on paper: the recorded numbers of the legal entity, and its name where the title has another one. */
function CompanyLine({ company, title }: { company: Company; title: string }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const numbers = [
    ['cr', company.cr_number],
    ['mhrsd', company.mhrsd_establishment_no],
  ] as const;
  const name = pick(company.name_ar, company.name_en);
  const parts = [
    ...(name === title ? [] : [<span key="name">{name}</span>]),
    ...numbers.flatMap(([key, number]) =>
      number
        ? [
            <span key={key}>
              {t(`tools.report.${key}`)} <bdi dir="ltr">{number}</bdi>
            </span>,
          ]
        : [],
    ),
  ];
  return parts.length === 0 ? null : (
    <p data-report-company="" className="mt-1 text-sm text-muted-foreground">
      {parts.flatMap((part, index) => (index > 0 ? [' · ', part] : [part]))}
    </p>
  );
}

/** What the report holds, in every state. */
export function ReportState({ summary, outdated }: { summary: LoadedRunSummary; outdated: boolean }) {
  const { t } = usePayrollTranslation();
  const { state, problem, reload } = summary;
  if (state.status === 'loading') return <LoadingState lines={8} label={t('runSummary.loading')} />;
  if (state.status === 'ready') return state.data ? <ReportBody summary={state.data} outdated={outdated} /> : null;
  if (problem === 'hidden') return null;
  if (problem === 'notFound') return <InlineMessage tone="warning" role="status">{t('runSummary.notFound')}</InlineMessage>;
  if (problem === 'notCalculated') return <InlineMessage tone="info" role="status">{t('runSummary.notCalculated')}</InlineMessage>;
  return (
    <div role="alert" className="flex flex-wrap items-center gap-3">
      <InlineMessage tone="danger">{t('runSummary.failed')}</InlineMessage>
      <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={reload}>
        {t('runSummary.retry')}
      </Button>
    </div>
  );
}

/** Cash has a line of its own: the server counts it with "no bank account", and by destination apart. */
function byMethod(summary: RunSummaryData): Array<{ method: string; people: number; net: number }> {
  const cash = summary.by_salary_destination?.find(({ destination }) => destination === 'CASH');
  if (!cash?.people) return summary.by_payment_method;
  return summary.by_payment_method.flatMap((row) =>
    row.method === 'NO_BANK_ACCOUNT' ? [{ method: 'CASH', people: cash.people, net: cash.net }, { ...row, people: row.people - cash.people, net: row.net - cash.net }] : [row],
  );
}

function ReportBody({ summary, outdated }: { summary: RunSummaryData; outdated: boolean }) {
  const { t } = usePayrollTranslation();
  const { totals, counts, in_run: inRun } = summary;
  // No amount below is larger than these.
  const hasShort = [totals.gross, totals.net, totals.deductions, totals.employer, summary.previous?.totals.gross ?? 0].some((amount) => shortSar(amount) !== null);
  const whole = { people: counts.included, net: totals.net };
  // Somebody is left out: the rows are of the whole run, the figure on top of those who are paid. The last rows name both.
  const paid = counts.left_out > 0 && inRun ? { people: counts.included - counts.left_out, net: inRun.net } : null;
  return (
    <RowNoteProvider>
      {outdated ? (
        <InlineMessage tone="warning" role="status">
          {t('totals.old')}
        </InlineMessage>
      ) : null}
      <Headline summary={summary} />
      {/* A reader who is only a party to the run's approval gets totals and counts (the server leaves the rest out). */}
      {summary.breakdown_withheld ? (
        <>
          <WithheldTotals totals={totals} />
          <p className="text-sm text-muted-foreground">{t('runSummary.withheld')}</p>
        </>
      ) : (
        <>
          {/* The items are known for the whole run only: said, because the two figures above are of those who are paid. */}
          {counts.left_out > 0 ? <p className="text-sm text-muted-foreground">{t('tools.report.wholeBelow', { count: counts.left_out })}</p> : null}
          {hasShort ? <p className="text-sm text-muted-foreground print:hidden">{t('tools.report.rounded')}</p> : null}
          <Shares summary={summary} />
          <div className="grid items-start gap-5 lg:grid-cols-2">
            <PeopleTable
              name="methods"
              title={t('runSummary.methods')}
              column={t('runSummary.method')}
              rows={byMethod(summary).map(({ method, people, net }) => ({ key: method, label: t(`facts.method.${method}`, { defaultValue: method }), people, net }))}
              whole={whole}
              paid={paid}
            />
            <PeopleTable
              name="kinds"
              title={t('runSummary.kinds')}
              column={t('runSummary.kindsColumn')}
              rows={(summary.by_employment_kind ?? []).map(({ kind, people, net }) => ({ key: kind, label: t(`runSummary.kind.${kind}`, { defaultValue: kind }), people, net }))}
              whole={whole}
              paid={paid}
            />
            <PeopleTable
              name="destinations"
              title={t('runSummary.destinations')}
              column={t('runSummary.destinationsColumn')}
              rows={(summary.by_salary_destination ?? []).map(({ destination, people, net }) => ({ key: destination, label: t(`runSummary.destination.${destination}`, { defaultValue: destination }), people, net }))}
              whole={whole}
              paid={paid}
            />
            <Comparison summary={summary} />
          </div>
        </>
      )}
    </RowNoteProvider>
  );
}

function Card({ title, className, children, ...rest }: { title: string; className?: string; children: ReactNode } & { 'data-summary-group'?: SummaryGroup | 'GOSI' }) {
  const heading = useId();
  return (
    <section aria-labelledby={heading} className={cn('min-w-0 rounded-card border border-border bg-card p-4 md:p-5 print:break-inside-avoid print:p-3', className)} {...rest}>
      <h3 id={heading} className="mb-3 font-semibold">
        {title}
      </h3>
      {children}
    </section>
  );
}

/**
 * An amount in a ring or a table: from a million on it is short ("1.2M"), and whole under the pointer, at the keyboard's
 * focus, at a tap, for a screen reader and on paper.
 */
function Amount({ halalas }: { halalas: number }) {
  const [open, setOpen] = useState(false);
  const short = shortSar(halalas);
  if (!short) return <Sar halalas={halalas} />;
  return (
    <Tooltip.Root open={open} onOpenChange={setOpen}>
      <Tooltip.Trigger asChild>
        <button type="button" data-short="" className={cn('cursor-pointer rounded-input tabular-nums max-md:min-h-11', focusRingClasses)} onPointerDown={(event) => event.preventDefault()} onClick={(event) => { event.preventDefault(); setOpen(true); }}>
          <bdi dir="ltr" className="print:hidden" aria-hidden="true">
            {short}
          </bdi>
          <span className="sr-only print:not-sr-only">
            <Sar halalas={halalas} />
          </span>
        </button>
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content data-theme-scope="payroll" sideOffset={4} collisionPadding={16} className={noteClasses}>
          <Sar halalas={halalas} unit />
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

const amountClasses = 'text-2xl font-semibold [&_[data-slot=riyal]]:size-4 [&_[data-slot=riyal]]:font-normal [&_[data-slot=riyal]]:text-muted-foreground';

/** What the run costs the company and what its people are paid, beside the last locked run. Without the cost only the net. */
function Headline({ summary }: { summary: RunSummaryData }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const cost = costOf(summary);
  const { previous } = summary;
  const figures = [
    ...(cost ? [{ key: 'cost', label: t('tools.report.cost'), amount: cost.amount, before: cost.before?.amount }] : []),
    { key: 'net', label: t('tools.report.net'), amount: (cost?.totals ?? summary.totals).net, before: cost ? cost.before?.totals.net : previous?.totals.net },
  ];
  const list = (
    <dl className={cn('grid gap-5', figures.length > 1 && 'sm:grid-cols-2')}>
      {figures.map(({ key, label, amount, before }) => {
        const change = percentChange(amount, before);
        return (
          <div key={key} data-report-figure={key} className="rounded-card border border-border bg-card px-4 py-4 md:px-5.5 print:break-inside-avoid">
            <dt className="text-sm">{label}</dt>
            <dd className={cn(amountClasses, 'mt-1')}>
              <Sar halalas={amount} unit />
            </dd>
            {change && previous ? (
              <dd className={cn('mt-1 text-sm', change.startsWith('+') ? 'text-success-fg' : change.startsWith('\u2212') ? 'text-danger-fg' : 'text-muted-foreground')}>
                <bdi dir="ltr">{change}</bdi> {t('tools.report.against', { month: monthLabel(previous.month) })}
              </dd>
            ) : null}
          </div>
        );
      })}
    </dl>
  );
  // The sections below hold the loans: without this line they would not lead to the cost.
  return (
    <div className="flex flex-col gap-3">
      {list}
      {/* His net is that of the whole run, while the head counts those who are paid. */}
      {!cost && summary.counts.left_out > 0 ? <p className="text-sm text-muted-foreground">{t('runPage.figures.withLeftOut', { count: summary.counts.left_out })}</p> : null}
      {cost ? <LoansApart loans={cost.loans} /> : null}
      <OutsideApart total={summary.outside_run} excess={summary.outside_run_excess} items={summary.outside_run_items} leftOut={summary.outside_run_left_out} />
    </div>
  );
}

/** For a reader who may not see the items: the server's sums alone. */
function WithheldTotals({ totals }: { totals: RunSummaryData['totals'] }) {
  const { t } = usePayrollTranslation();
  const rows = [
    ['fixed_pay', t('totals.salaries')],
    ['additions', t('totals.additions')],
    ['gross', t('totals.gross')],
    ['deductions', t('totals.deductions')],
    ['employer', t('totals.employer')],
  ] as const;
  return (
    <Card title={t('runSummary.totals')}>
      <dl className="flex flex-col divide-y divide-border text-sm">
        {rows.map(([key, label]) => (
          <div key={key} data-summary-total={key} className="flex items-baseline justify-between gap-4 py-2">
            <dt>{label}</dt>
            <dd className="font-semibold">
              <Sar halalas={totals[key]} />
            </dd>
          </div>
        ))}
      </dl>
    </Card>
  );
}

// --- what the run is made of -----------------------------------------------------------------------

/** One colour for each card, lighter from piece to piece. Never alone: the list under the ring names each with its amount. */
const RING = {
  blue: { stroke: 'stroke-shift-2', dot: 'bg-shift-2' },
  green: { stroke: 'stroke-shift-6', dot: 'bg-shift-6' },
  red: { stroke: 'stroke-destructive', dot: 'bg-destructive' },
  purple: { stroke: 'stroke-shift-3', dot: 'bg-shift-3' },
} as const;
const SHADES = ['opacity-100', 'opacity-80', 'opacity-65', 'opacity-50', 'opacity-40', 'opacity-30'] as const;
/** As much of the ring as can still be seen beside the gap: more would make a small amount look like a large one. */
const SMALLEST_PIECE = 0.015;
const shade = (index: number) => SHADES[Math.min(index, SHADES.length - 1)]!;

interface Slice {
  key: string;
  label: string;
  amount: number;
  people: number;
}

function Shares({ summary }: { summary: RunSummaryData }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const { totals, counts } = summary;
  const wholeRun = counts.left_out > 0;
  const ordered = inPayOrder(summary.by_item);
  const sliceOf = (item: SummaryItem): Slice => ({ key: `${item.kind}:${item.code}`, label: pick(item.name_ar, item.name_en), amount: item.amount, people: item.employee_count });
  const of = (group: SummaryGroup) => ordered.filter((item) => summaryGroupOf(item) === group).map(sliceOf);
  const ungrouped = of('EARNING');
  const employer = of('EMPLOYER');
  const gosi = [
    ...(employer.length === 1 ? employer.map((slice) => ({ ...slice, label: t('runSummary.group.EMPLOYER') })) : employer),
    ...ordered.filter(({ kind, code }) => kind === 'DEDUCTION' && code === 'GOSI_EMPLOYEE').map((item) => ({ ...sliceOf(item), label: t('tools.report.gosiEmployee') })),
  ];
  return (
    <div className="grid items-start gap-5 sm:grid-cols-2 xl:grid-cols-4">
      {/* An older server sends no groups: the earnings are then one card, and never called salary. */}
      {ungrouped.length > 0 ? (
        <Ring group="EARNING" wholeRun={wholeRun} title={t('runSummary.group.EARNING')} tone="blue" slices={[...of('FIXED_PAY'), ...of('ADDITION'), ...ungrouped]} total={totals.gross} />
      ) : (
        <>
          <Ring group="FIXED_PAY" wholeRun={wholeRun} title={t('runPage.figures.earnings')} tone="blue" slices={of('FIXED_PAY')} total={groupTotalOf(totals, 'FIXED_PAY')} />
          <Ring group="ADDITION" wholeRun={wholeRun} title={t('runPage.figures.additions')} tone="green" slices={of('ADDITION')} total={groupTotalOf(totals, 'ADDITION')} />
        </>
      )}
      <Ring group="DEDUCTION" wholeRun={wholeRun} title={t('tools.report.deductions')} tone="red" slices={of('DEDUCTION')} total={groupTotalOf(totals, 'DEDUCTION')} />
      {/* Both shares together: what goes to the insurance for this run. His own share is among the deductions too. */}
      <Ring group="GOSI" wholeRun={wholeRun} title={t('tools.report.gosi')} tone="purple" slices={gosi} total={gosi.reduce((sum, { amount }) => sum + amount, 0)} note={gosi.length > employer.length ? t('tools.report.gosiTwice') : undefined} />
    </div>
  );
}

function Ring({ group, title, tone, slices, total, wholeRun, note }: { /** Under the ring. */ note?: string; /** Somebody is left out: the total says that it has him too. */ wholeRun: boolean; group: SummaryGroup | 'GOSI'; title: string; tone: keyof typeof RING; slices: readonly Slice[]; total: number | null }) {
  const { t } = usePayrollTranslation();
  // The largest first, as the ring is read; an amount below zero has no length, the list still says it.
  const sorted = [...slices].sort((a, b) => b.amount - a.amount || a.label.localeCompare(b.label));
  const added = sorted.reduce((sum, { amount }) => sum + Math.max(0, amount), 0);
  // A very small piece would not be seen: it is drawn with a length of its own, and the list says what it is.
  const drawn = (amount: number) => Math.max(amount, added * SMALLEST_PIECE);
  const whole = sorted.reduce((sum, { amount }) => sum + (amount > 0 ? drawn(amount) : 0), 0);
  let start = 0;
  const arcs = sorted.flatMap(({ key, label, amount }, index) => {
    if (amount <= 0) return [];
    const length = (drawn(amount) / whole) * 100;
    const at = start;
    start += length;
    return [{ key, text: `${label}: ${formatSar(amount)}`, index, at, length }];
  });
  const gap = arcs.length > 1 ? 0.8 : 0;
  return (
    <Card title={title} data-summary-group={group}>
      <div className="relative mx-auto mb-4 size-46">
        <svg viewBox="0 0 100 100" className="size-full -rotate-90" aria-hidden="true">
          <circle cx="50" cy="50" r="43" fill="none" strokeWidth="13" className="stroke-secondary" />
          {arcs.length > 0 ? <circle cx="50" cy="50" r="43" fill="none" strokeWidth="13.5" className="stroke-card" /> : null}
          {arcs.map(({ key, text, index, at, length }) => (
            <circle
              key={key}
              cx="50"
              cy="50"
              r="43"
              fill="none"
              strokeWidth="13"
              pathLength="100"
              strokeDasharray={`${length - gap} 100`}
              strokeDashoffset={-at}
              className={cn(RING[tone].stroke, shade(index))}
            >
              <title>{text}</title>
            </circle>
          ))}
        </svg>
        <p className="absolute inset-0 flex flex-col items-center justify-center text-center">
          {total === null ? null : (
            <span className="text-lg font-semibold" data-summary-total={group}>
              <Amount halalas={total} />
            </span>
          )}
          {wholeRun && total !== null ? <span className="text-xs text-muted-foreground">{t('tools.report.wholeShort')}</span> : null}
        </p>
      </div>
      {note ? <p className="mb-3 text-center text-xs text-muted-foreground">{note}</p> : null}
      {sorted.length === 0 ? (
        <p className="text-center text-sm text-muted-foreground">{t(`tools.report.none.${group}`)}</p>
      ) : (
        <ul className="divide-y divide-border border-t border-border text-sm">
          {sorted.map(({ key, label, amount, people }, index) => (
            <li key={key} className="flex items-center gap-2.5 py-2.5">
              <span className={cn('size-2.5 shrink-0 rounded-badge', RING[tone].dot, shade(index))} aria-hidden="true" />
              <span className="min-w-0 grow wrap-anywhere">
                {label} <span className="text-xs whitespace-nowrap text-muted-foreground">{t('amount.people', { count: people })}</span>
              </span>{' '}
              <span className="font-semibold">
                <Amount halalas={amount} />
              </span>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

// --- the tables ------------------------------------------------------------------------------------

const headClasses = 'px-1.5 py-2 text-start font-medium text-muted-foreground';
const cellClasses = 'px-1.5 py-2.5 text-start tabular-nums';

function ReportTable({ caption, heads, children }: { caption: string; heads: ReadonlyArray<{ key: string; label: ReactNode }>; children: ReactNode }) {
  return (
    <div className="overflow-x-auto">
      <table data-own-rows="" className="w-full text-sm max-sm:text-xs">
        <caption className="sr-only">{caption}</caption>
        <thead>
          <tr className="border-b border-border">
            {heads.map(({ key, label }) => (
              <th key={key} scope="col" className={headClasses}>
                {label}
              </th>
            ))}
          </tr>
        </thead>
        {children}
      </table>
    </div>
  );
}

/**
 * The people and their net by one fact (T-0244 S8): every row the server sent, in its order, also with nobody; nothing
 * when an older server sends none. The last row is the whole run, as the server added it.
 */
function PeopleTable({ name, title, column, rows, whole, paid }: { name: 'methods' | 'kinds' | 'destinations'; title: string; column: string; rows: ReadonlyArray<{ key: string; label: string; people: number; net: number }>; whole: { people: number; net: number }; /** Those of them who are paid, when somebody is left out. */ paid: { people: number; net: number } | null }) {
  const { t } = usePayrollTranslation();
  if (rows.length === 0) return null;
  return (
    <Card title={title}>
      <ReportTable caption={t(`runSummary.${name}Caption`)} heads={[
          { key: 'what', label: column },
          { key: 'people', label: t('runSummary.people') },
          {
            key: 'net',
            label: (
              <>
                {t('totals.net')} <RiyalSign unit={t('common.sar')} />
              </>
            ),
          },
        ]}>
        <tbody>
          {rows.map((row) => (
            <tr key={row.key} data-summary-share={row.key} className="border-b border-border">
              <th scope="row" className={cn(cellClasses, 'font-normal')}>
                {row.label}
              </th>
              <td className={cellClasses}>{row.people}</td>
              <td className={cellClasses}>
                <Amount halalas={row.net} />
              </td>
            </tr>
          ))}
        </tbody>
        <tfoot className="font-semibold">
          {(paid ? [{ key: 'whole', label: t('tools.report.whole'), ...whole }, { key: 'paid', label: t('tools.report.paidOfThem'), ...paid }] : [{ key: 'whole', label: t('table.total'), ...whole }]).map((row) => (
            <tr key={row.key} data-summary-total-of={row.key} className="not-last:border-b not-last:border-border">
              <th scope="row" className={cellClasses}>
                {row.label}
              </th>
              <td className={cellClasses}>{row.people}</td>
              <td className={cellClasses}>
                <Amount halalas={row.net} />
              </td>
            </tr>
          ))}
        </tfoot>
      </ReportTable>
    </Card>
  );
}

/** A difference with its direction as an icon and a word (never colour alone); amounts in SAR, people as a count. */
function Change({ value, money }: { value: number; money: boolean }) {
  const { t } = usePayrollTranslation();
  const Icon = value > 0 ? ArrowUpIcon : value < 0 ? ArrowDownIcon : MinusIcon;
  return (
    <span className="inline-flex items-center gap-1">
      <Icon className="size-4 shrink-0" aria-hidden="true" />
      <span className="sr-only">{t(value > 0 ? 'runSummary.up' : value < 0 ? 'runSummary.down' : 'runSummary.same')} </span>
      {money ? <Sar halalas={value} signed /> : <bdi dir="ltr">{value > 0 ? `+${value}` : value}</bdi>}
    </span>
  );
}

function Comparison({ summary }: { summary: RunSummaryData }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const { previous, change, totals, counts } = summary;
  if (!previous || !change) {
    return (
      <Card title={t('runSummary.compare')}>
        <p className="text-sm text-muted-foreground">{t('runSummary.firstRun')}</p>
      </Card>
    );
  }
  const month = monthLabel(previous.month);
  const rows = [
    ...(['gross', 'deductions', 'net'] as const).map((key) => ({ key, label: t(`totals.${key}`), before: previous.totals[key], now: totals[key], by: change[key], money: true })),
    { key: 'included', label: t('runSummary.employees'), before: previous.included, now: counts.included, by: change.included, money: false },
  ];
  const people = [
    { key: 'new', label: t('runSummary.peopleNew'), value: change.people_new },
    { key: 'removed', label: t('runSummary.peopleRemoved'), value: change.people_removed },
    { key: 'changed', label: t('runSummary.peopleChanged'), value: change.people_changed },
  ];
  const figure = (value: number, money: boolean) => (money ? <Sar halalas={value} /> : value);
  return (
    <Card title={t('runSummary.compare')}>
      {counts.left_out > 0 || (previous.in_run && previous.in_run.net !== previous.totals.net) ? <p className="mb-2 text-sm text-muted-foreground">{t('tools.report.compareWhole')}</p> : null}
      <ReportTable caption={t('runSummary.compareCaption', { month })} heads={[
          { key: 'figure', label: t('runSummary.figure') },
          { key: 'before', label: t('runSummary.previous', { month }) },
          { key: 'now', label: t('runSummary.current') },
          { key: 'by', label: t('runSummary.difference') },
        ]}>
        <tbody>
          {rows.map((row) => (
            <tr key={row.key} data-summary-change={row.key} className="border-b border-border">
              <th scope="row" className={cn(cellClasses, 'font-normal')}>
                {row.label}
              </th>
              <td className={cellClasses}>{figure(row.before, row.money)}</td>
              <td className={cellClasses}>{figure(row.now, row.money)}</td>
              <td className={cellClasses}>
                <Change value={row.by} money={row.money} />
              </td>
            </tr>
          ))}
        </tbody>
      </ReportTable>
      <h4 className="mt-4 mb-1 text-sm font-medium">{t('runSummary.peopleTitle', { month })}</h4>
      <dl className="flex flex-wrap gap-x-8 gap-y-2 text-sm">
        {people.map((fact) => (
          <div key={fact.key} data-summary-people={fact.key} className="flex gap-2">
            <dt className="text-muted-foreground">{fact.label}</dt>
            <dd className="font-semibold tabular-nums">{fact.value}</dd>
          </div>
        ))}
      </dl>
    </Card>
  );
}
