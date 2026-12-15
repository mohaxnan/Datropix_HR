import {
  CheckIcon,
  CircleCheckIcon,
  FileEditIcon,
  CalculatorIcon,
  LockIcon,
  type LucideIcon,
  SendIcon,
} from 'lucide-react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { formatSar, isKnownLineCode, readableCode, RUN_STEPS } from './payrollModel';
import type { PayrollRun, RunStatus } from './payrollTypes';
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
  return (
    <span className="whitespace-nowrap tabular-nums">
      <bdi dir="ltr">{formatSar(halalas, { signed })}</bdi>
      {unit ? <> {t('common.sar')}</> : null}
    </span>
  );
}

/**
 * A payslip / entry line's name from the one shared list (payrollModel `isKnownLineCode`): system
 * lines, loans and penalties, the one-off entry types. Any other code (a company component, an older
 * free entry code) shows readable, `_` as a space.
 */
export function useLineLabel() {
  const { t } = usePayrollTranslation();
  return (code: string) => (isKnownLineCode(code) ? t(`line.${code}`) : readableCode(code));
}

/** The company's legal entities (a run is per entity). Failure leaves the list empty. */
export function useLegalEntities() {
  const client = useApiClient();
  const pick = usePick();
  const load = useApiLoad(() => client.GET('/v1/tenancy/legal-entities', { params: { query: { limit: 50 } } }), [client]);
  const list = load.state.status === 'ready' ? load.state.data.items : [];
  const name = (id: string | null | undefined) => {
    const entity = list.find((candidate) => candidate.id === id);
    return entity ? pick(entity.name_ar, entity.name_en) : '—';
  };
  return { load, list, name };
}

/** The run's progress: DRAFT → CALCULATED → REVIEWED → APPROVED → LOCKED, the current step marked. */
export function RunSteps({ run }: { run: Pick<PayrollRun, 'status'> }) {
  const { t } = usePayrollTranslation();
  const current = RUN_STEPS.indexOf(run.status);
  return (
    <ol aria-label={t('run.steps')} className="mb-6 flex flex-wrap items-center gap-2 text-xs">
      {RUN_STEPS.map((step, index) => {
        const done = index < current;
        const here = index === current;
        return (
          <li
            key={step}
            aria-current={here ? 'step' : undefined}
            className={cn(
              'inline-flex items-center gap-1.5 rounded-badge border px-2 py-1',
              here
                ? 'border-primary bg-primary text-primary-foreground'
                : done
                  ? 'border-success-border bg-success-bg text-success-fg'
                  : 'border-border text-muted-foreground',
            )}
          >
            {done ? <CheckIcon className="size-3.5" aria-hidden="true" /> : null}
            {t(`status.${step}`)}{done ? ' ' : null}
            {done ? <span className="sr-only">{t('run.stepDone')}</span> : null}
          </li>
        );
      })}
    </ol>
  );
}
