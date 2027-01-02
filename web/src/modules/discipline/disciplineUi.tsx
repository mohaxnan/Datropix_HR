import {
  BadgeCheckIcon,
  BanknoteIcon,
  ChevronDownIcon,
  ChevronUpIcon,
  CircleAlertIcon,
  CircleCheckIcon,
  CircleMinusIcon,
  CircleXIcon,
  ClockIcon,
  EqualIcon,
  HistoryIcon,
  MegaphoneIcon,
  MegaphoneOffIcon,
  type LucideIcon,
  TriangleAlertIcon,
} from 'lucide-react';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { penaltyText } from './disciplineModel';
import type { DeductionStatus, Penalty, ViolationLogState, ViolationSeverity, ViolationStatus, ViolationTelling } from './disciplineTypes';
import type { OwnSeverityName, Severities, SeverityRank } from './severities';
import { useDisciplineTranslation } from './useDisciplineTranslation';

export const thClasses = 'px-3 py-2.5 text-start font-medium';
export const tdClasses = 'px-3 py-2.5 text-start align-top';
export const moneyClasses = 'px-3 py-2.5 text-end align-top tabular-nums whitespace-nowrap';

/** An amount in SAR from halalas (left-to-right inside Arabic); `unit` adds "ر.س" / "SAR". */
export function Money({ halalas, unit = false }: { halalas: number; unit?: boolean }) {
  const { t } = useDisciplineTranslation();
  return (
    <span className="whitespace-nowrap tabular-nums">
      <bdi dir="ltr">{formatSar(halalas)}</bdi>
      {unit ? <> {t('common.sar')}</> : null}
    </span>
  );
}

type Tone = 'muted' | 'info' | 'success' | 'danger' | 'warning';

const STATUS_LOOK: Record<ViolationStatus, { tone: Tone; icon: LucideIcon }> = {
  PENDING_APPROVAL: { tone: 'info', icon: ClockIcon },
  APPROVED: { tone: 'success', icon: CircleCheckIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

/** Violation status = icon shape + text (never colour alone). */
export function ViolationStatusBadge({ status }: { status: ViolationStatus }) {
  const { t } = useDisciplineTranslation();
  const look = STATUS_LOOK[status] ?? STATUS_LOOK.PENDING_APPROVAL;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`status.${status}`)}
    </Badge>
  );
}

const DEDUCTION_LOOK: Record<DeductionStatus, { tone: Tone; icon: LucideIcon }> = {
  NONE: { tone: 'muted', icon: CircleMinusIcon },
  PENDING: { tone: 'info', icon: ClockIcon },
  SCHEDULED: { tone: 'warning', icon: ClockIcon },
  IN_PAYROLL: { tone: 'info', icon: BanknoteIcon },
  DEDUCTED: { tone: 'success', icon: BadgeCheckIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
  ON_HOLD: { tone: 'warning', icon: ClockIcon },
};

export function DeductionStatusBadge({ status }: { status: DeductionStatus }) {
  const { t } = useDisciplineTranslation();
  const look = DEDUCTION_LOOK[status] ?? DEDUCTION_LOOK.NONE;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`deduction.${status}`)}
    </Badge>
  );
}

/** "Written warning", "Deduction of 25% of a day's wage", "Suspension 2 days without pay"… */
export function usePenaltyLabel() {
  const { t } = useDisciplineTranslation();
  return (penalty: Penalty) => {
    const { key, values } = penaltyText(penalty);
    return t(key, values ?? {});
  };
}

/**
 * Which time it is, from `prior_count + 1`: the `occurrence` of the server is the step of the rule and stops at its last.
 * "1st time" … "10th time", then "Time 11".
 */
export function useOccurrenceLabel() {
  const { t } = useDisciplineTranslation();
  return (occurrence: number) => t(`occurrence.${occurrence}`, { defaultValue: t('occurrence.more', { n: occurrence }) });
}

const SEVERITY_LOOK: Record<SeverityRank, { tone: Tone; icon: LucideIcon }> = {
  lowest: { tone: 'muted', icon: ChevronDownIcon },
  middle: { tone: 'warning', icon: EqualIcon },
  highest: { tone: 'danger', icon: ChevronUpIcon },
};

/** How serious it is: shape and word; nothing stated is said as such. */
export function SeverityBadge({ severity, severities, own }: { severity: ViolationSeverity | null | undefined; severities: Severities; own?: OwnSeverityName }) {
  const { t } = useDisciplineTranslation();
  if (!severity) return <span className="text-muted-foreground">{t('severity.none')}</span>;
  // Without the list nobody knows where it stands: only its word is shown.
  const rank = severities.rank(severity);
  const look = rank ? SEVERITY_LOOK[rank] : null;
  return (
    <Badge tone={look?.tone ?? 'muted'} icon={look?.icon ?? EqualIcon}>
      {severities.name(severity, own)}
    </Badge>
  );
}

const LOG_STATE_LOOK: Record<ViolationLogState, { tone: Tone; icon: LucideIcon }> = {
  OPEN: { tone: 'info', icon: ClockIcon },
  CLOSED: { tone: 'success', icon: CircleCheckIcon },
  EXEMPTED: { tone: 'muted', icon: CircleMinusIcon },
  EXPIRED: { tone: 'muted', icon: HistoryIcon },
};

export function LogStateBadge({ state }: { state: ViolationLogState }) {
  const { t } = useDisciplineTranslation();
  const look = LOG_STATE_LOOK[state];
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`log.state.${state}`)}
    </Badge>
  );
}

/** The employee does not know of it yet; for HR only. */
export function TellingBadge({ telling }: { telling: ViolationTelling | null | undefined }) {
  const { t } = useDisciplineTranslation();
  if (!telling) return null;
  return (
    <Badge tone="warning" icon={telling === 'TO_TELL' ? MegaphoneIcon : MegaphoneOffIcon}>
      {t(`telling.badge.${telling}`)}
    </Badge>
  );
}

/** A violation type's name in the active language (the other language when one is missing). */
export function useTypeName() {
  const pick = usePick();
  return (item: { name_ar?: string | null; name_en?: string | null; violation_name_ar?: string | null; violation_name_en?: string | null; code?: string; violation_code?: string }) =>
    pick(item.name_ar ?? item.violation_name_ar ?? '', item.name_en ?? item.violation_name_en ?? '') || item.code || item.violation_code || '';
}

/** The server's warnings, each explained in words. */
export function WarningsList({ warnings }: { warnings: readonly string[] }) {
  const { t } = useDisciplineTranslation();
  if (warnings.length === 0) return null;
  return (
    <ul className="flex flex-col gap-1.5">
      {warnings.map((code) => (
        <li key={code} className="flex items-start gap-2 text-sm text-warning-fg">
          {code === 'DISMISSAL_NEEDS_EOS' ? (
            <CircleAlertIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
          ) : (
            <TriangleAlertIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
          )}
          <span>{t(`warning.${code}`, { defaultValue: t('warning.other', { code }) })}</span>
        </li>
      ))}
    </ul>
  );
}
