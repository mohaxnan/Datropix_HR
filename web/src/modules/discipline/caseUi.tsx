import {
  BadgeCheckIcon,
  BanknoteIcon,
  CircleAlertIcon,
  CircleCheckIcon,
  CircleDotIcon,
  CircleIcon,
  CircleMinusIcon,
  CircleXIcon,
  ClockIcon,
  HourglassIcon,
  type LucideIcon,
  MegaphoneIcon,
  MessageSquareIcon,
  PauseCircleIcon,
  Undo2Icon,
} from 'lucide-react';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { Badge } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { type MoneyKey, type MoneyState, STEPPER, type Stage, daysLeft, stepOf } from './caseModel';
import type { ViolationEvent } from './disciplineTypes';
import { useDisciplineTranslation } from './useDisciplineTranslation';

type Tone = 'muted' | 'info' | 'success' | 'danger' | 'warning';

const STAGE_LOOK: Record<Stage, { tone: Tone; icon: LucideIcon }> = {
  S0: { tone: 'warning', icon: MegaphoneIcon },
  S1: { tone: 'info', icon: MessageSquareIcon },
  S2: { tone: 'info', icon: HourglassIcon },
  S3: { tone: 'warning', icon: ClockIcon },
  S4: { tone: 'warning', icon: CircleAlertIcon },
  S5: { tone: 'success', icon: CircleCheckIcon },
  S6: { tone: 'success', icon: Undo2Icon },
  S7: { tone: 'muted', icon: CircleXIcon },
  S8: { tone: 'muted', icon: CircleMinusIcon },
  S9: { tone: 'success', icon: Undo2Icon },
};

/** The case stage (spec 09 §0.1): icon + words; `employee` = the words the employee reads (`me.disc.stage.*`). */
export function StageBadge({ stage, audience = 'hr', overdue = false }: { stage: Stage; audience?: 'hr' | 'employee'; overdue?: boolean }) {
  const { t } = useDisciplineTranslation();
  const look = STAGE_LOOK[stage];
  return (
    <span className="inline-flex flex-wrap items-center gap-1.5">
      <Badge tone={look.tone} icon={look.icon}>
        {t(`stage.${audience}.${stage}`)}
      </Badge>
      {overdue ? <OverdueChip /> : null}
    </span>
  );
}

/** «متأخر الرد»: danger tone + icon + words. */
export function OverdueChip() {
  const { t } = useDisciplineTranslation();
  return (
    <Badge tone="danger" icon={CircleAlertIcon}>
      {t('overdue')}
    </Badge>
  );
}

const MONEY_LOOK: Record<MoneyKey, { tone: Tone; icon: LucideIcon }> = {
  none: { tone: 'muted', icon: CircleMinusIcon },
  pending: { tone: 'info', icon: ClockIcon },
  scheduled: { tone: 'warning', icon: ClockIcon },
  in_payroll: { tone: 'info', icon: BanknoteIcon },
  deducted: { tone: 'success', icon: BadgeCheckIcon },
  on_hold: { tone: 'warning', icon: PauseCircleIcon },
  refund: { tone: 'info', icon: Undo2Icon },
  cancelled: { tone: 'muted', icon: CircleMinusIcon },
  exempted: { tone: 'muted', icon: CircleMinusIcon },
  exempted_kept: { tone: 'warning', icon: BadgeCheckIcon },
  exempted_refunded: { tone: 'success', icon: Undo2Icon },
};

/** Money status chip (payroll truth, spec 09 §0.1). */
export function MoneyChip({ money }: { money: MoneyState }) {
  const { t } = useDisciplineTranslation();
  const look = MONEY_LOOK[money.key];
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`money.${money.key}`, { month: money.month ?? '', amount: formatSar(money.amount ?? 0) })}
    </Badge>
  );
}

/** "3 days left" / "Ends today" / "Deadline passed" (Arabic plural forms via i18next `count`). */
export function useDaysLeftText() {
  const { t } = useDisciplineTranslation();
  return (today: string, due: string) => {
    const n = daysLeft(today, due);
    if (n < 0) return t('days.passed');
    if (n === 0) return t('days.today');
    return t('days.left', { count: n });
  };
}

/** A countdown line: "متبقٍ 3 أيام (حتى 16 ديسمبر …)". */
export function Countdown({ today, due, withDate = true }: { today: string; due: string; withDate?: boolean }) {
  const dates = useDateFormatters();
  const { t } = useDisciplineTranslation();
  const text = useDaysLeftText();
  const late = daysLeft(today, due) < 0;
  return (
    <span className={cn('text-xs', late ? 'font-medium text-danger-fg' : 'text-muted-foreground')}>
      {text(today, due)}
      {withDate ? <> {t('days.until', { date: dates.civil(due) })}</> : null}
    </span>
  );
}

/**
 * The 5-step case stepper (text labels, not colour alone). Narrow screens show one line
 * "Step 3 of 5: Decision"; wider screens the whole row.
 */
export function CaseStepper({ stage }: { stage: Stage }) {
  const { t } = useDisciplineTranslation();
  const { current, ended } = stepOf(stage);
  const name = (index: number) => t(`step.${STEPPER[index]}`);
  return (
    <nav aria-label={t('step.label')} className="rounded-card border border-border bg-card p-3">
      <p className="text-sm font-medium sm:hidden">
        {t('step.of', { n: current + 1, total: STEPPER.length, name: name(current) })}
        {ended ? <span className="text-muted-foreground"> · {t(`stage.hr.${stage}`)}</span> : null}
      </p>
      <ol className="hidden flex-wrap items-center gap-x-2 gap-y-1 text-sm sm:flex">
        {STEPPER.map((key, index) => {
          const done = index < current || (index === current && stage === 'S5') || (index === current && (stage === 'S6' || stage === 'S9'));
          const now = index === current && !done;
          const Icon = done ? CircleCheckIcon : now ? CircleDotIcon : CircleIcon;
          const state = done ? t('step.done') : now ? (ended ? t('step.stopped') : t('step.current')) : t('step.upcoming');
          return (
            <li key={key} className="flex items-center gap-2" aria-current={now ? 'step' : undefined}>
              {index > 0 ? <span aria-hidden="true" className="h-px w-4 bg-border" /> : null}
              <Icon className={cn('size-4', done ? 'text-success-fg' : now ? 'text-primary' : 'text-muted-foreground')} aria-hidden="true" />
              <span className={cn(now ? 'font-semibold' : done ? '' : 'text-muted-foreground')}>{t(`step.${key}`)}</span>
              <span className="sr-only">({state})</span>
            </li>
          );
        })}
      </ol>
    </nav>
  );
}

/** The case events, oldest first; employee / company texts open on demand. No actor (not in the contract — T-0143b). */
export function CaseTimeline({ events }: { events: readonly ViolationEvent[] }) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  if (events.length === 0) return <p className="text-sm text-muted-foreground">{t('timeline.empty')}</p>;
  return (
    <ol className="flex flex-col gap-3">
      {events.map((item, index) => (
        <li key={`${item.kind}-${index}`} className="flex flex-col gap-1 border-s-2 border-border ps-3 text-sm sm:flex-row sm:gap-4">
          <time dateTime={item.at} className="shrink-0 text-xs text-muted-foreground sm:w-44">
            {dates.instant(item.at)}
          </time>
          <div className="flex min-w-0 flex-col gap-1">
            <span>
              {t(`event.${item.kind}`, { defaultValue: item.kind })}
              {item.outcome ? <> · {t(`outcome.${item.outcome}`, { defaultValue: item.outcome })}</> : null}
            </span>
            {item.text ? (
              <details>
                <summary className="cursor-pointer text-xs text-primary">{t('timeline.showText')}</summary>
                <p className="mt-1 whitespace-pre-wrap break-words">{item.text}</p>
              </details>
            ) : null}
          </div>
        </li>
      ))}
    </ol>
  );
}
