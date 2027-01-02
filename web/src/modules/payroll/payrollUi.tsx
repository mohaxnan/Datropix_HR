import {
  CircleCheckIcon,
  FileEditIcon,
  CalculatorIcon,
  LockIcon,
  type LucideIcon,
  SendIcon,
  TriangleAlertIcon,
} from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { Riyal } from '@/components/common/Riyal';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { readAllPages } from '@/lib/apiPages';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useThemeScope } from '@/lib/themeScope';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { entryRefusalOf } from './entryMonth';
import { useGroupRights } from './groupRights';
import { payrollApi } from './payrollApi';
import { formatHours, formatSar, isKnownLineCode, isSystemLine, readableCode } from './payrollModel';
import type { PayLine, PayrollRun, Payslip, RunEntry, RunStatus } from './payrollTypes';
import { isCorrected } from './runEntries';
import { usePayrollTranslation } from './usePayrollTranslation';

export const thClasses = 'px-3 py-2.5 text-start font-medium';
export const tdClasses = 'px-3 py-2.5 text-start align-top';
/** Money columns: numbers line up on the end side, in tabular digits. */
export const moneyClasses = 'px-3 py-2.5 text-end align-top tabular-nums whitespace-nowrap';

const STATUS_LOOK: Record<RunStatus, { tone: 'muted' | 'info' | 'warning' | 'success'; icon: LucideIcon }> = {
  DRAFT: { tone: 'muted', icon: FileEditIcon },
  CALCULATED: { tone: 'info', icon: CalculatorIcon },
  REVIEWED: { tone: 'warning', icon: SendIcon },
  APPROVED: { tone: 'success', icon: CircleCheckIcon },
  LOCKED: { tone: 'muted', icon: LockIcon },
  SKIPPED: { tone: 'muted', icon: LockIcon },
};

/** Run status = icon shape + text (never colour alone). */
export function RunStatusBadge({ status }: { status: RunStatus }) {
  const { t } = usePayrollTranslation();
  const look = STATUS_LOOK[status] ?? STATUS_LOOK.DRAFT;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`status.${status}`)}
    </Badge>
  );
}

/**
 * An amount in SAR from halalas: "12,345.67" kept left-to-right inside Arabic text. `unit` adds the
 * currency ("ر.س" / "SAR"); tables say it once in the caption instead.
 */
export function Sar({ halalas, unit = false, signed = false }: { halalas: number; unit?: boolean; signed?: boolean }) {
  const { t } = usePayrollTranslation();
  const amount = formatSar(halalas, { signed });
  const scope = useThemeScope();
  // The riyal symbol belongs to the payroll pages; an amount of ours on another page keeps the letters.
  if (unit && scope) return <Riyal amount={amount} unit={t('common.sar')} />;
  return (
    <span className="whitespace-nowrap tabular-nums">
      <bdi dir="ltr">{amount}</bdi>
      {unit ? <> {t('common.sar')}</> : null}
    </span>
  );
}

/** A payslip line or an entry: its own free name comes first (T-0180). */
export interface NamedLine {
  code: string;
  name_ar?: string | null;
  name_en?: string | null;
  /** Of the days before joining, of annual leave and before a salary change: of which allowance. */
  of_code?: string | null;
  /** Of the days before a salary change, above zero = the salary was cut: such a line is no increase (q1145-2). */
  amount?: number | null;
}

/**
 * A payslip / entry line's name. A line with a free name shows that name as it was saved; without an
 * English name the Arabic one is shown everywhere. Any other line is a code, named from the one
 * shared list (payrollModel `isKnownLineCode`): system lines, loans and penalties, the one-off entry
 * types. Any other code (a company component, an older free entry code) shows readable, `_` as a
 * space. `names` = the company's own names that came with ONE payslip or with the run's columns. `facts` = of ONE payslip: what
 * it froze of the names, and whether it is from before three of ours changed (T-0280 S3c). It keeps what its PDF says.
 */
export function useLineLabel(names: readonly Payslip['component_names'][number][] = [], facts?: Pick<Payslip['facts'], 'words' | 'component_names'>) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const labelOf = (line: string | NamedLine): string => {
    const { code, name_ar, name_en, of_code, amount }: NamedLine = typeof line === 'string' ? { code: line } : line;
    if (name_ar) return pick(name_ar, name_en ?? '');
    // With the name that allowance has on this payslip, as its PDF.
    if (code === 'JOINER_DIFFERENCE_ALLOWANCE' && of_code) return t('beforeJoining', { name: labelOf(of_code) });
    if (code === 'PAID_LEAVE_ALLOWANCE' && of_code) return t('onLeave', { name: labelOf(of_code) });
    const cut = (amount ?? 0) > 0;
    if (code === 'SALARY_CHANGE_ALLOWANCE' && of_code) return t(cut ? 'beforeCut' : 'beforeChange', { name: labelOf(of_code) });
    if (cut && (code === 'SALARY_CHANGE_BASIC' || code === 'SALARY_CHANGE_ALLOWANCE')) return t(`cutLine.${code}`);
    const frozen = facts?.component_names?.find((name) => name.code === code);
    if (frozen) return pick(frozen.name_ar, frozen.name_en);
    const own = names.find((name) => name.code === code);
    if (facts) {
      const words = facts.words ?? 0;
      if (words < 2 && isRenamedLine(code)) return t(`oldLine.${code}`);
      // A component of the company goes before an entry type of that code, never before a line the system writes.
      if (own && !isSystemLine(code)) return pick(own.name_ar, own.name_en);
      if (words < 1 && isRewordedLine(code)) return t(`oldestLine.${code}`);
      if (words < 3 && isRenamedItem(code)) return t(`oldItemLine.${code}`);
      // Renamed after those (server: `payslip_pdf::OLD_KPI_NAME`).
      if (words < 4 && code === 'ADD_READY_KPI') return t('oldKpiLine');
    }
    // An ordinary allowance of the company that also has a name here: the company's own name goes first.
    if (isKnownLineCode(code) && !(own && code === 'TRANSPORT')) return t(`line.${code}`);
    return own ? pick(own.name_ar, own.name_en) : readableCode(code);
  };
  return labelOf;
}

/** What payslips calculated before T-0280 S3c call by another name (server: `payslip_pdf::OLD_NAMES`). */
const isRenamedLine = (code: string): code is 'BASIC' | 'HOUSING' | 'TRANSPORT' => ['BASIC', 'HOUSING', 'TRANSPORT'].includes(code);

/** Those calculated before T-0278 S10 (server: `payslip_pdf::OLD_WORDS`). */
const REWORDED = ['OTHER_DEDUCTION', 'WORK_DAYS_DEDUCTED', 'ABSENCE', 'SICK_LEAVE_REDUCED', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'CUSTODY_DAMAGE'] as const;
const isRewordedLine = (code: string): code is (typeof REWORDED)[number] => (REWORDED as readonly string[]).includes(code);

/** And what those calculated before T-0280 S3q do (server: `payslip_pdf::OLD_ITEM_NAMES`). */
const RENAMED_ITEMS = [
  ...['OVERTIME', 'UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'MISSING_PUNCH', 'LATE', 'EARLY_LEAVE', 'ABSENCE'] as const,
  ...['ADD_READY_PERFORMANCE', 'ADD_READY_SALES_INCENTIVE', 'ADD_READY_RAMADAN', 'ADD_READY_EID', 'ADD_READY_RETENTION', 'ADD_READY_TRIP_EXPENSES', 'OTHER_ADDITION'] as const,
  ...['DED_READY_ADJUSTMENT', 'DAMAGE_OR_LOSS', 'OTHER_DEDUCTION'] as const,
];
const isRenamedItem = (code: string): code is (typeof RENAMED_ITEMS)[number] => (RENAMED_ITEMS as readonly string[]).includes(code);

type Translate = ReturnType<typeof usePayrollTranslation>['t'];

/** How many days or hours a line is for; null = it is not counted. Half a day is half a day. */
export function quantityText({ quantity, quantity_x100: exact, unit }: Pick<PayLine, 'quantity' | 'quantity_x100' | 'unit'>, t: Translate): string | null {
  if (quantity === null || unit === null) return null;
  return unit === 'DAYS' ? t('payslip.days', { count: exact == null ? quantity : exact / 100 }) : t('payslip.hours', { h: formatHours(quantity) });
}

/** What an entry is worth as text: hours, work days, or riyals. */
export function entryText(entry: Pick<RunEntry, 'kind' | 'amount' | 'overtime_minutes' | 'days'>, t: Translate): string {
  if (entry.kind === 'OVERTIME') return t('entries.hours', { h: formatHours(entry.overtime_minutes ?? 0) });
  if (entry.days) return t('payslip.days', { count: entry.days });
  return `${formatSar(entry.amount ?? 0)} ${t('common.sar')}`;
}

/** The same in a list; `signed` = riyals with their sign, a deduction below zero. */
export function EntryValue({ entry, signed = false }: { entry: RunEntry; signed?: boolean }) {
  const { t } = usePayrollTranslation();
  if (entry.kind === 'OVERTIME' || entry.days) return entryText(entry, t);
  const amount = entry.amount ?? 0;
  return <Sar halalas={signed && entry.kind === 'DEDUCTION' ? -amount : amount} signed={signed} unit />;
}

/** The net under the row's name on a phone, where the net column is off the screen (T-0184). Hidden when the column is in view. */
export function PhoneNet({ halalas }: { halalas: number }) {
  const { t } = usePayrollTranslation();
  return (
    <span className="block text-sm font-semibold whitespace-nowrap text-foreground md:hidden">
      {t('col.net')} <Sar halalas={halalas} unit />
    </span>
  );
}

/**
 * "Items changed after the calculation": the run cannot be sent for approval until it is calculated
 * again (T-0168 G2). On the run page and on the month card of the employee's file.
 */
export function RecalculateNotice({
  run,
  mayManage,
  onRecalculated,
  onStale,
}: {
  run: PayrollRun;
  mayManage: boolean;
  onRecalculated: (run: PayrollRun) => void;
  /** The run closed meanwhile: the screen reads it again. */
  onStale?: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const closed = !!failure && entryRefusalOf(failure.details) === 'closed';

  async function recalculate() {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.calculate(client, run.id));
    setBusy(false);
    if (outcome.ok) return onRecalculated(outcome.data);
    setFailure(outcome.failure);
    if (entryRefusalOf(outcome.failure.details) === 'closed') onStale?.();
  }

  return (
    <div className="flex flex-col gap-2">
      <InlineMessage tone="warning" role="status">
        <p>{t('recalc.need', { month: monthLabel(run.month) })}</p>
        {mayManage ? (
          <>
            <Button type="button" size="sm" className="mt-2 max-sm:h-11 max-sm:w-full" disabled={busy} onClick={() => void recalculate()}>
              <CalculatorIcon aria-hidden="true" />
              {busy ? t('run.calculating') : t('recalc.now')}
            </Button>
            <p className="mt-1 text-xs">{t('recalc.hint')}</p>
          </>
        ) : null}
      </InlineMessage>
      {closed ? (
        <InlineMessage tone="danger" role="alert">
          {t('err.recalcClosed')}
        </InlineMessage>
      ) : failure ? (
        <SaveFailureMessage failure={failure} />
      ) : null}
    </div>
  );
}

/**
 * All legal entities of the company (a run is per entity). Failure leaves the list empty, and so does a role in a pay
 * group alone: it does not open them, so they are not asked for.
 */
export function useLegalEntities() {
  const client = useApiClient();
  const pick = usePick();
  const mayRead = usePermissions().can(PERMISSION.companyRead);
  const closed = useGroupRights().byRole && !mayRead;
  const load = useApiLoad(async () => {
    if (closed) return { data: { items: [] }, response: Response.json({}) };
    const all = await readAllPages((cursor) => client.GET('/v1/tenancy/legal-entities', { params: { query: { limit: 200, cursor } } }));
    return all.data ? { data: { items: all.data }, response: all.response } : { error: all.error, response: all.response };
  }, [client, closed]);
  const list = load.state.status === 'ready' ? load.state.data.items : [];
  const name = (id: string | null | undefined) => {
    const entity = list.find((candidate) => candidate.id === id);
    return entity ? pick(entity.name_ar, entity.name_en) : '—';
  };
  return { load, list, name };
}

/**
 * An entry that was corrected (T-0197). `stale` = the run has changes after its calculation: this may
 * be one of them, which the server does not say; on the screen of the edit itself it is known.
 */
export function CorrectedNote({ entry, stale }: { entry: RunEntry; stale: boolean }) {
  const { t } = usePayrollTranslation();
  if (!isCorrected(entry)) return null;
  return <p className="text-xs text-muted-foreground">{t(stale ? 'edit.correctedStale' : 'edit.corrected')}</p>;
}

/** One line of the payroll page about something that waits, leading to its list. */
export function WarningLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <Link href={href} className={cn('inline-flex w-fit items-center gap-2 rounded-input text-control font-medium text-warning-fg underline underline-offset-4 hover:no-underline max-md:min-h-11', focusRingClasses)}>
      <TriangleAlertIcon className="size-4 shrink-0" aria-hidden="true" />
      {children}
    </Link>
  );
}
