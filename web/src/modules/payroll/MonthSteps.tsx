import { CheckIcon, CircleDashedIcon, CircleDotIcon, MinusIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { useDateFormatters } from '@/lib/date';
import { usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { type MonthState, type ShownStep, nextAction, nextKey, shownMonth } from './monthModel';
import { PAYROLL_PATHS } from './paths';
import { usePayrollTranslation } from './usePayrollTranslation';

const ICONS = { DONE: CheckIcon, NOW: CircleDotIcon, LATER: CircleDashedIcon, PASSED: MinusIcon, APART: MinusIcon } as const;

/** Whom a step waits for, as a sentence; null when the server cannot know it yet. */
function useWaitsFor() {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  return (step: ShownStep): string | null => {
    const { waits_for_count: all, waits_for: named } = step;
    if (step.waits_for_you) return all > 1 ? t('payMonth.waits.youAndOthers', { n: all - 1 }) : t('payMonth.waits.you');
    if (all === 0) return step.state === 'NOW' ? t('payMonth.waits.nobody') : null;
    const names = named.map((person) => pick(person.full_name_ar, person.full_name_en)).join(t('common.comma'));
    if (!names) return t('payMonth.waits.unnamed', { n: all });
    return all > named.length ? t('payMonth.waits.more', { names, n: all - named.length }) : t('payMonth.waits.names', { names });
  };
}

/** Where the month stands: the one thing to do now with its button, and all six steps (T-0202 slice 2). Nothing here acts by itself. */
export function MonthSteps({ state: month, onShowWaiting }: { state: MonthState; onShowWaiting: () => void }) {
  const state = shownMonth(month);
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const waitsFor = useWaitsFor();
  const action = nextAction(state, usePermissions());
  const now = state.steps.find((step) => step.state === 'NOW');
  const waits = now ? waitsFor(now) : null;
  return (
    <section aria-labelledby="month-steps" className="mb-8 rounded-card border border-border bg-card p-4">
      <h2 id="month-steps" className="text-sm text-muted-foreground">
        {t(now ? 'payMonth.steps.now' : 'payMonth.steps.done')}
      </h2>
      <div className="mt-1 flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1 basis-60">
          <p className="text-lg font-semibold">{t(`payMonth.now.${nextKey(state)}`, { count: now?.waiting_count ?? 0 })}</p>
          {waits ? <p className="text-sm">{waits}</p> : null}
          {now && !now.required ? (
            <p className="mt-1 text-sm text-muted-foreground">
              {t('payMonth.steps.optional')}{' '}
              {state.run ? (
                <Link href={PAYROLL_PATHS.run(state.run.id)} className="text-primary underline underline-offset-4">
                  {t('payMonth.fix.openRun')}
                </Link>
              ) : null}
            </p>
          ) : null}
          {state.month_over ? null : <p className="mt-1 text-sm text-muted-foreground">{t('payMonth.steps.notOver')}</p>}
        </div>
        {!action ? null : 'href' in action ? (
          <Button asChild className="max-md:h-11">
            <Link href={action.href}>{t(`payMonth.fix.${action.label}`)}</Link>
          </Button>
        ) : (
          <Button type="button" className="max-md:h-11" onClick={onShowWaiting}>
            {t('payMonth.fix.list')}
          </Button>
        )}
      </div>
      <ol aria-label={t('payMonth.steps.label')} className="mt-4 grid gap-x-4 gap-y-3 border-t border-border pt-4 sm:grid-cols-2 lg:grid-cols-3">
        {state.steps.map((step) => {
          const Icon = ICONS[step.state];
          const whom = step.state === 'LATER' ? waitsFor(step) : null;
          const color = step.state === 'DONE' ? 'text-success-fg' : step.state === 'NOW' ? 'text-primary' : 'text-muted-foreground';
          return (
            <li key={step.step} aria-current={step.state === 'NOW' ? 'step' : undefined} className="flex items-start gap-2 text-sm">
              <Icon className={cn('mt-0.5 size-4 shrink-0', color)} aria-hidden="true" />
              <div className="min-w-0">
                <p className={step.state === 'NOW' ? 'font-semibold' : undefined}>{t(`payMonth.step.${step.step}`)}</p>
                <p className="text-xs text-muted-foreground">
                  {t(`payMonth.state.${step.state}`)}
                  {step.done_at ? <> · {dates.instant(step.done_at)}</> : null}
                </p>
                {whom ? <p className="text-xs text-muted-foreground">{whom}</p> : null}
              </div>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
