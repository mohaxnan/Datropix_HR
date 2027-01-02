import { ArrowLeftIcon, FunnelIcon } from 'lucide-react';
import { Fragment, type ReactNode, useMemo, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type LoadState, useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { runGroupTotals } from '../groupedTable';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import { formatSar } from '../payrollModel';
import type { PayrollRun, PayslipEmployee, RunColumns } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { type RunSummaryData, useRunSummary } from '../RunSummary';
import { factText } from '../runSelectionModel';
import { type FilterOptions, type Filters, type TableDesign, validFilters } from '../tableView';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { usePayrunTranslation } from '../usePayrunTranslation';
import { OutsideApart } from '../OutsideRun';
import { MAX_VALUES, chosenText, figureOptions, queryOf } from './figuresFilter';
import { FilterDrawer } from './FilterDrawer';
import { LoansApart } from './LoansApart';
import { LineButton, RunLine } from './RunLine';
import { type Part, type RunCost, type Segment, costItems, costOf, costTotals, differsFromRun, hasParts, inPayOrder, keepsThemInAdditions, partTotal, percentChange, segmentsOf } from './runPageModel';

// Tells TypeScript about the one runtime CSS variable of this file: the length of a piece of the bar.
declare module 'react' {
  interface CSSProperties {
    '--piece'?: number;
  }
}

/** Figure sizes: the riyal symbol stands smaller and quieter beside the number. */
const figureClasses = 'font-semibold [&_[data-slot=riyal]]:size-4 [&_[data-slot=riyal]]:font-normal [&_[data-slot=riyal]]:text-muted-foreground';

/** One figure of the page: its amount, and the same figure of the last run where there is one. */
interface Figure {
  key: Part;
  amount: number;
  before: number | undefined;
}

/**
 * The run in figures, above the table: an equation whose parts can be opened (new view) or four cards (old view). The net
 * comes from the one answer the table is made of (`/columns`), so the two always belong together; the cost (T-0278 S3)
 * is one answer of its own, the summary, of the people the run pays.
 */
interface FiguresProps {
  run: PayrollRun;
  columns: LoadState<RunColumns | null>;
  /** The run summary: its cost, and the last locked run before this month; null = not for this reader, or not known (yet). */
  summary: RunSummaryData | null;
  /** The first answer is on its way: it says which figures there are. */
  summaryLoading: boolean;
  comparisonFailed: boolean;
  onCompareAgain: () => void;
  design: TableDesign;
  /** Something changed after the calculation: the figures are quieter, and the bar at the bottom says why. */
  outdated: boolean;
  /** A new calculation is read: these are still the figures of the last one. */
  refreshing: boolean;
  /** People of the run who are not paid: the server's figures hold their amounts too. */
  leftOut: number;
  /** Opens the run summary; null = this reader has none. */
  onSummary: (() => void) | null;
  /** The figures are of another calculation than the page: read the run again. */
  onNewer: () => void;
}

/**
 * The figures of the whole run, or of the people their own filter finds (T-0280 S5). That filter is apart from the one of
 * the table, is remembered nowhere and always stands over the figures in words. Its sums are the server's: nothing is added here.
 */
export function RunFigures({ people, ...props }: FiguresProps & { /** What each person of the run is filtered by; undefined = not read (yet). */ people: ReadonlyMap<string, PayslipEmployee> | undefined }) {
  const { t, i18n } = usePayrollTranslation();
  const pick = usePick();
  const { run, summary, design } = props;
  const [chosen, setChosen] = useState<Filters>({});
  const [choosing, setChoosing] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  // Who reads only the totals of the run as an approver may ask for no part of it. The old view never had the filter.
  const offers = design === 'new' && summary !== null && !summary.breakdown_withheld && people !== undefined && people.size > 0;
  const options = useMemo<FilterOptions>(
    () => (offers ? figureOptions(people, (person, fact) => factText(person, fact, pick, t), { notRecorded: t('view.notRecorded'), nonSaudi: t('view.nonSaudi') }, i18n.language) : {}),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `pick` and `t` follow the language
    [offers, people, i18n.language],
  );
  const filters = validFilters(chosen, options);
  const query = queryOf(filters);
  const on = Object.keys(query).length > 0;
  const part = useRunSummary({ id: run.id, calculated_at: on ? run.calculated_at : null }, query);
  const found = on && part.state.status === 'ready' ? part.state.data : null;
  const count = Object.values(filters).reduce((sum, values) => sum + values.length, 0);
  const clear = () => {
    setChosen({});
    // The button that was pressed goes with the filter.
    button.current?.focus();
  };
  const tool = offers ? (
    <Button ref={button} type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => setChoosing(true)}>
      <FunnelIcon aria-hidden="true" />
      {t('runPage.figures.filter')}
      {count > 0 ? <span className="tabular-nums">{`(${count})`}</span> : null}
    </Button>
  ) : null;
  const about = on ? (
    <div role="status" data-figures-filter="" className="flex min-w-0 grow basis-72 flex-wrap items-center gap-x-4 gap-y-1 rounded-input bg-muted px-4 py-1 text-sm">
      <span className="min-w-0 wrap-anywhere">
        {found ? <strong className="font-semibold">{t('runPage.figures.filtered', { n: found.counts.included, all: summary?.counts.included ?? people?.size ?? 0 })} </strong> : null}
        {chosenText(filters, options, (fact) => t(`facts.${fact}`), t('common.comma')).join(' · ')}
      </span>
      <Button type="button" variant="ghost" size="sm" className="ms-auto max-md:h-11" onClick={clear}>
        {t('runPage.figures.filterClear')}
      </Button>
    </div>
  ) : null;
  return (
    <>
      {on ? (
        <Figures
          {...props}
          tool={tool}
          about={about}
          part={part.state.status === 'failed' ? { failed: part.reload } : {}}
          columns={part.state.status === 'loading' ? { status: 'loading' } : { status: 'ready', data: found && columnsOf(found) }}
          summary={found}
          summaryLoading={part.state.status === 'loading'}
          comparisonFailed={false}
          leftOut={found?.counts.left_out ?? 0}
        />
      ) : (
        <Figures {...props} tool={tool} about={null} part={null} />
      )}
      {choosing ? <FilterDrawer title={t('runPage.figures.filterTitle')} about={t('runPage.figures.filterAbout')} filters={filters} options={options} limit={MAX_VALUES} onFilters={setChosen} onClose={() => setChoosing(false)} /> : null}
    </>
  );
}

/** The figures of some people in the shape of those of the run. */
const columnsOf = (summary: RunSummaryData): RunColumns => ({
  run_id: summary.run_id,
  calculated_at: summary.calculated_at,
  columns: inPayOrder(summary.by_item),
  totals: summary.totals,
  rows: [],
  items_nobody_has: [],
  outside_run: summary.outside_run_items,
  outside_run_total: summary.outside_run ?? undefined,
  outside_run_excess: summary.outside_run_excess ?? undefined,
  outside_run_left_out: summary.outside_run_left_out ?? undefined,
});

function Figures({
  run,
  columns,
  summary,
  summaryLoading,
  comparisonFailed,
  onCompareAgain,
  design,
  outdated,
  refreshing,
  leftOut,
  onSummary,
  onNewer,
  tool,
  about,
  part,
}: FiguresProps & {
  /** Opens the filter of the figures. */
  tool: ReactNode;
  /** Whom they are of. */
  about: ReactNode;
  /** They are of some people of the run; `failed` reads them again. Null = of the whole run. */
  part: { failed?: () => void } | null;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const { t: words } = usePayrunTranslation();
  const [wanted, setWanted] = useState<'cost' | 'net'>('cost');
  const moved = useMovedPay(columns, summary?.previous?.run_id);
  if (!run.calculated_at) {
    return (
      <InlineMessage tone="info" role="status" className="mb-6">
        {t('run.notCalculated')}
      </InlineMessage>
    );
  }
  const filterRow = tool ? (
    <div className="mb-4 flex flex-wrap items-center gap-3">
      {tool}
      {about}
    </div>
  ) : null;
  if (part?.failed) {
    return (
      <section aria-label={t('totals.label')} className="mb-8">
        <h2 className="mb-4 text-lg font-semibold">{t('runPage.figures.title')}</h2>
        {filterRow}
        <InlineMessage tone="danger" role="alert">
          <p>{t('runPage.figures.filterFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={part.failed}>
            {t('approval.retry')}
          </Button>
        </InlineMessage>
      </section>
    );
  }
  const read = columns.status === 'ready' ? columns.data : null;
  const totals = runGroupTotals(read, run.id);
  const old = design === 'old';
  const previous = summary?.previous ?? null;
  const cost = old ? null : costOf(summary);
  const showsCost = cost !== null && wanted === 'cost';
  const loading = columns.status === 'loading' || (!old && summaryLoading);
  // Two answers of two calculations: both are read again, and never shown as one.
  const apart = !refreshing && !summaryLoading && !!summary?.calculated_at && !!read?.calculated_at && summary.calculated_at !== read.calculated_at;
  // The figures of some people are of a newer calculation than the table below them.
  const newerPart = part !== null && !refreshing && !!summary?.calculated_at && summary.calculated_at !== run.calculated_at;
  // Without the server's groups the salary and the additions stay one figure: they are never split here.
  const figures: Figure[] = totals
    ? [
        { key: 'earnings', amount: totals.fixed_pay, before: previous?.totals.fixed_pay },
        { key: 'additions', amount: totals.additions, before: previous?.totals.additions },
        { key: 'deductions', amount: totals.deductions, before: previous?.totals.deductions },
        { key: 'net', amount: totals.net, before: previous?.totals.net },
      ]
    : [
        { key: 'earnings', amount: run.gross_total, before: previous?.totals.gross },
        { key: 'deductions', amount: run.deduction_total, before: previous?.totals.deductions },
        { key: 'net', amount: run.net_total, before: previous?.totals.net },
      ];
  const shownFigures = (showsCost ? costFigures(cost) : figures).map((figure) => (moved !== 'no' && MOVED.has(figure.key) && (totals || showsCost) ? { ...figure, before: undefined } : figure));
  const labelOf = (part: Part) => (part === 'cost' || part === 'employer' ? t(`runPage.figures.${part}`) : part === 'earnings' && !totals && !showsCost ? t('runPage.figures.gross') : part === 'net' ? t('runPage.figures.net') : t(`runPage.figures.${part}${old ? 'Old' : ''}`));
  const againstOf = (key: Part, before: number | undefined) => {
    if (!previous) return t('runPage.figures.noBefore');
    const month = monthLabel(previous.month);
    if (moved === 'yes' && MOVED.has(key)) return words('figures.moved', { month });
    // The one figure of everything earned holds that pay in both runs.
    if (moved === 'unread' && MOVED.has(key) && showsCost) return words('figures.unread', { month });
    return before === undefined ? t('runPage.figures.unknownBefore', { month }) : t('runPage.figures.beforeAmount', { month, amount: formatSar(before) });
  };
  return (
    <section aria-label={t('totals.label')} className="mb-8">
      {/* While the new figures are read the old ones stay: that is no reason to refresh. */}
      {apart || newerPart || (!part && !refreshing && totals && differsFromRun(totals, run)) ? (
        <RunLine tone="warning" className="mb-4" actions={<LineButton onClick={onNewer}>{t('runPage.figures.refresh')}</LineButton>}>
          {t('runPage.figures.newer')}
        </RunLine>
      ) : null}
      <div className="mb-4 flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <h2 className="text-lg font-semibold">{t(old ? 'runPage.figures.titleOld' : 'runPage.figures.title')}</h2>
        {old && onSummary ? (
          <Button type="button" variant="ghost" className="max-md:h-11" aria-haspopup="dialog" onClick={onSummary}>
            {t('runPage.summaryLink')}
            <ArrowLeftIcon className="ltr:rotate-180" aria-hidden="true" />
          </Button>
        ) : null}
        {cost && !loading ? <FigureSwitch wanted={wanted} onWanted={setWanted} /> : null}
      </div>
      {filterRow}
      {loading ? (
        <Waiting old={old} label={t('totals.splitLoading')} />
      ) : old ? (
        <Cards figures={figures} labelOf={labelOf} outdated={outdated} />
      ) : (
        <Equation
          // Its first card is open again after the switch: the cost and the net are not the same sum.
          key={showsCost ? 'cost' : 'net'}
          figures={shownFigures}
          labelOf={labelOf}
          outdated={outdated}
          against={comparisonFailed || !summary ? null : againstOf}
          segments={showsCost ? costSegments(cost, summary!) : read && totals ? (part) => segmentsOf(part, read, totals) : null}
        />
      )}
      {showsCost ? <p className="mt-3 text-sm text-muted-foreground">{part ? t('runPage.figures.costOfPart', { n: cost.people }) : t('runPage.figures.costOf', { count: cost.people })}</p> : null}
      {showsCost ? <LoansApart loans={cost.loans} className="mt-1" /> : null}
      <OutsideApart total={read ? read.outside_run_total : summary?.outside_run} excess={read ? read.outside_run_excess : summary?.outside_run_excess} items={read ? read.outside_run : summary?.outside_run_items} leftOut={read ? read.outside_run_left_out : summary?.outside_run_left_out} className="mt-1">
        {run.status === 'LOCKED' ? (
          <Link href={PAYROLL_PATHS.outsidePayments(run.id)} className="text-primary underline-offset-4 hover:underline max-md:py-3">
            {t('byHand.open')}
          </Link>
        ) : null}
      </OutsideApart>
      {leftOut > 0 && !showsCost ? <p className="mt-3 text-sm text-muted-foreground">{part ? t('runPage.figures.withLeftOutPart', { n: leftOut }) : t('runPage.figures.withLeftOut', { count: leftOut })}</p> : null}
      {/* The month is said only where it is not the one before, which everybody expects. */}
      {!old && previous && previous.month !== shiftMonth(run.month, -1) ? (
        <p className="mt-1 text-sm text-muted-foreground">{t('runPage.figures.against', { month: monthLabel(previous.month) })}</p>
      ) : null}
      {comparisonFailed ? (
        <p className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted-foreground" role="status">
          {t('totals.compareFailed')}
          <Button type="button" variant="outline" size="sm" className="max-md:h-11" onClick={onCompareAgain}>
            {t('totals.compareAgain')}
          </Button>
        </p>
      ) : null}
    </section>
  );
}

/** Earnings + additions − deductions + the employer's share = the cost, all of the people the run pays and without the loans. */
/** Whether the pay of earlier months stands in another figure of the last run than in this one. That run is read only where it can be so; until it is, and when it cannot be, that is not known. Nor is it without the items of this run (`unread`, q1196-2). */
function useMovedPay(columns: LoadState<RunColumns | null>, previousId: string | undefined): 'no' | 'yes' | 'unknown' | 'unread' {
  const client = useApiClient();
  const now = columns.status === 'ready' ? columns.data : null;
  const asked = now && previousId && hasParts(now.columns) ? previousId : null;
  const { state } = useApiLoad<RunColumns | null>(() => (asked ? payrollApi.columns(client, asked) : Promise.resolve({ data: null, response: new Response() })), [client, asked]);
  if (!now) return 'unread';
  if (!asked) return 'no';
  return state.status !== 'ready' || state.data?.run_id !== asked ? 'unknown' : keepsThemInAdditions(state.data.columns) ? 'yes' : 'no';
}
const MOVED: ReadonlySet<Part> = new Set(['earnings', 'additions']);

const costFigures = ({ totals, amount, before }: RunCost): Figure[] => [
  ...(['earnings', 'additions', 'deductions', 'employer'] as const).map((key) => ({ key, amount: partTotal(key, totals), before: before ? partTotal(key, before.totals) : undefined })),
  { key: 'cost', amount, before: before?.amount },
];

/**
 * What the parts of the cost are made of. The server adds the items over the whole run: with somebody left out they are
 * not the items of this part, and null says so.
 */
const costSegments = ({ totals }: RunCost, summary: RunSummaryData) => {
  const whole = costTotals(summary.totals);
  const columns = costItems(inPayOrder(summary.by_item), summary.totals);
  return (part: Part): readonly Segment[] | null => (part === 'cost' || part === 'net' || partTotal(part, totals) === partTotal(part, whole) ? segmentsOf(part, { columns }, totals) : null);
};

/** What the equation leads to: the cost for the company, or what the people are paid. */
function FigureSwitch({ wanted, onWanted }: { wanted: 'cost' | 'net'; onWanted: (next: 'cost' | 'net') => void }) {
  const { t } = usePayrollTranslation();
  return (
    <div role="group" aria-label={t('runPage.figures.switch')} className="inline-flex max-w-full rounded-input border border-border bg-card p-0.5">
      {(['cost', 'net'] as const).map((key) => (
        <button
          key={key}
          type="button"
          aria-pressed={wanted === key}
          onClick={() => onWanted(key)}
          className={cn(
            'inline-flex h-(--control-height-sm) cursor-pointer items-center rounded-input px-4 text-control whitespace-nowrap text-muted-foreground hover:text-foreground aria-pressed:bg-primary aria-pressed:font-semibold aria-pressed:text-primary-foreground max-md:h-11',
            focusRingClasses,
          )}
        >
          {t(key === 'cost' ? 'runPage.figures.costShort' : 'runPage.figures.net')}
        </button>
      ))}
    </div>
  );
}

/** The places of the figures while they load: nothing moves when they come. */
function Waiting({ old, label }: { old: boolean; label: string }) {
  return (
    <div role="status" className={cn('grid grid-cols-2', old ? 'gap-3 md:gap-5 lg:grid-cols-4' : 'gap-3 lg:grid-cols-5 lg:gap-9')}>
      <span className="sr-only">{label}</span>
      {(old ? ['a', 'b', 'c', 'd'] : ['a', 'b', 'c', 'd', 'e']).map((key) => (
        <span key={key} className={cn('block animate-pulse rounded-card bg-muted motion-reduce:animate-none', old ? 'h-26' : 'h-19 max-lg:last:col-span-2')} aria-hidden="true" />
      ))}
    </div>
  );
}

const DASH: Partial<Record<Part, string>> = { earnings: 'bg-foreground', additions: 'bg-success-fg', deductions: 'bg-danger-fg', net: 'bg-foreground' };

/** The old view: four cards; what is added is green with a plus, what is taken red with a minus. */
function Cards({ figures, labelOf, outdated }: { figures: readonly Figure[]; labelOf: (part: Part) => string; outdated: boolean }) {
  return (
    <dl className="grid grid-cols-2 gap-3 md:gap-5 lg:auto-cols-fr lg:grid-flow-col lg:grid-cols-none">
      {figures.map(({ key, amount }) => {
        const sign = amount === 0 ? null : key === 'additions' ? '+' : key === 'deductions' ? '\u2212' : null;
        return (
          <div key={key} data-tile={key} className="flex min-w-0 flex-col gap-2 rounded-card border border-border bg-muted p-3 md:px-6 md:py-5">
            <dt className="flex items-center gap-2 text-sm text-muted-foreground">
              <span className={cn('h-1 w-3 shrink-0 rounded-badge', DASH[key])} aria-hidden="true" />
              {labelOf(key)}
            </dt>
            <dd
              className={cn(
                figureClasses,
                'text-lg md:text-2xl',
                outdated ? 'text-muted-foreground' : key === 'additions' ? 'text-success-fg' : key === 'deductions' ? 'text-danger-fg' : '',
              )}
            >
              <span className="inline-flex items-center gap-1.5">
                {sign ? <span>{sign}</span> : null}
                <Sar halalas={amount} unit />
              </span>
            </dd>
          </div>
        );
      })}
    </dl>
  );
}

const SIGN: Partial<Record<Part, { text: string; key: 'plus' | 'minus' | 'equals' }>> = {
  additions: { text: '+', key: 'plus' },
  deductions: { text: '\u2212', key: 'minus' },
  employer: { text: '+', key: 'plus' },
  net: { text: '=', key: 'equals' },
  cost: { text: '=', key: 'equals' },
};

/** Colours of the bar. Never alone: the legend beside it names each piece with its amount. */
const PART_FILL: Record<Exclude<Part, 'net' | 'cost'>, string> = { earnings: 'bg-shift-2', additions: 'bg-shift-6', deductions: 'bg-destructive', employer: 'bg-shift-3' };
const ITEM_FILLS = ['bg-shift-2', 'bg-shift-5', 'bg-shift-3', 'bg-shift-1', 'bg-shift-4', 'bg-shift-7', 'bg-shift-6', 'bg-shift-8'] as const;

/** The new view: the figures as an equation; the chosen one is taken apart under it. */
function Equation({
  figures,
  labelOf,
  outdated,
  against,
  segments,
}: {
  figures: readonly Figure[];
  labelOf: (part: Part) => string;
  outdated: boolean;
  /** What a percentage is counted from: the same figure of the last run, or that there is none. */
  against: ((key: Part, before: number | undefined) => string) | null;
  /** What a part is made of (null = not known for these people); null when the server sent no groups. */
  segments: ((part: Part) => readonly Segment[] | null) | null;
}) {
  const { t } = usePayrollTranslation();
  const [chosen, setChosen] = useState<Part>(() => figures.at(-1)!.key);
  return (
    <>
      <div className="grid grid-cols-2 gap-3 lg:flex lg:items-center">
        {figures.map(({ key, amount, before }) => {
          const sign = SIGN[key];
          const change = percentChange(amount, before);
          const card = cn(key === 'cost' && 'max-lg:col-span-2', 'flex w-full min-w-0 flex-wrap items-center justify-between gap-x-3 gap-y-1 rounded-card border border-input bg-card px-4 py-3 text-start');
          const content = (
            <>
              <span className="min-w-0 flex-1 text-sm text-muted-foreground">{labelOf(key)}</span>
              <span className={cn(figureClasses, 'order-last basis-full text-lg', outdated && 'text-muted-foreground')}>
                <Sar halalas={amount} unit />
              </span>
              {against ? (
                <span data-change="" className="text-xs text-muted-foreground" title={against(key, before)}>
                  <bdi dir="ltr" aria-hidden={change === null || undefined}>{change ?? '\u2014'}</bdi>
                  <span className="sr-only"> {against(key, before)}</span>
                </span>
              ) : null}
            </>
          );
          return (
            <Fragment key={key}>
              {sign ? (
                <span className="hidden shrink-0 text-xl text-muted-foreground lg:block">
                  <span aria-hidden="true">{sign.text}</span>
                  <span className="sr-only">{t(`runPage.figures.${sign.key}`)}</span>
                </span>
              ) : null}
              {segments ? (
                <button
                  type="button"
                  data-tile={key}
                  aria-pressed={chosen === key}
                  onClick={() => setChosen(key)}
                  className={cn(card, 'cursor-pointer not-aria-pressed:hover:bg-accent aria-pressed:border-foreground aria-pressed:ring-2 aria-pressed:ring-foreground', focusRingClasses)}
                >
                  {content}
                </button>
              ) : (
                <div data-tile={key} className={card}>
                  {content}
                </div>
              )}
            </Fragment>
          );
        })}
      </div>
      {segments ? <Breakdown title={labelOf(chosen)} segments={segments(chosen)} labelOf={labelOf} /> : null}
    </>
  );
}

/** So many pieces are named at once; the others on request. The bar always holds all of them. */
const NAMED = 13;

function Breakdown({ title, segments, labelOf }: { title: string; segments: readonly Segment[] | null; labelOf: (part: Part) => string }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const pieces: Array<{ key: string; label: ReactNode; amount: number; fill: string }> = (segments ?? []).map((segment, index) => ({
    key: segment.key,
    amount: segment.amount,
    label: 'part' in segment ? labelOf(segment.part) : pick(segment.item.name_ar, segment.item.name_en),
    fill: 'part' in segment ? PART_FILL[segment.part] : ITEM_FILLS[index % ITEM_FILLS.length]!,
  }));
  /** Of which figure all pieces are named. */
  const [whole, setWhole] = useState<string | null>(null);
  const folded = pieces.length > NAMED && whole !== title;
  return (
    <section aria-label={title} data-breakdown="" className="mt-5" aria-live="polite">
      <h3 className="mb-2 font-semibold">{title}</h3>
      {pieces.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t(segments ? 'runPage.figures.none' : 'runPage.figures.wholeRunOnly')}</p>
      ) : (
        <>
          <ul className="mb-3 flex flex-wrap gap-x-6 gap-y-1.5 text-sm">
            {(folded ? pieces.slice(0, NAMED) : pieces).map(({ key, label, amount, fill }) => (
              <li key={key} className="flex items-center gap-2">
                <span className={cn('size-2.5 shrink-0 rounded-badge', fill)} aria-hidden="true" />
                <span className="font-semibold">
                  <Sar halalas={amount} />
                </span>
                <span className="text-muted-foreground">{label}</span>
              </li>
            ))}
            {pieces.length > NAMED ? (
              <li>
                <LineButton onClick={() => setWhole(folded ? title : null)}>{folded ? t('runPage.figures.showMore', { n: pieces.length - NAMED }) : t('runPage.figures.showLess')}</LineButton>
              </li>
            ) : null}
          </ul>
          <div className="flex h-4 gap-0.5 overflow-hidden rounded-input" aria-hidden="true">
            {/* An amount below zero has no length; the legend still says it. */}
            {pieces.filter(({ amount }) => amount > 0).map(({ key, amount, fill }) => (
              <span key={key} className={cn('block min-w-1 grow-(--piece) basis-0', fill)} style={{ '--piece': amount }} />
            ))}
          </div>
        </>
      )}
    </section>
  );
}
