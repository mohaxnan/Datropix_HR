import { ClipboardCheckIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { useDateFormatters } from '@/lib/date';
import { useMonthLabel } from '@/modules/time/timeUi';
import { CheckFailure } from './MonthCheckList';
import { unrunGroupsOf } from './payGroups/payGroupsModel';
import { PAYROLL_PATHS } from './paths';
import { useMonthCheck } from './useMonthCheck';
import { usePayrollTranslation } from './usePayrollTranslation';

interface Entity {
  id: string;
  name: string;
}

/**
 * On the payroll page: how many salaries of this month are stopped, per legal entity, and the way to
 * the list. The number is the last one of this visit; a new one costs a calculation and is asked for.
 */
export function MonthCard({ month, entities }: { month: string; entities: readonly Entity[] }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  if (entities.length === 0) return null;
  return (
    <section aria-labelledby="month-card" className="mb-6 rounded-card border border-border bg-card p-4">
      <h2 id="month-card" className="flex items-center gap-2 font-semibold">
        <ClipboardCheckIcon className="size-5 shrink-0 text-primary" aria-hidden="true" />
        {t('payMonth.card.title', { month: monthLabel(month) })}
      </h2>
      <p className="text-sm text-muted-foreground">{t('payMonth.card.hint')}</p>
      <ul className="mt-2 divide-y divide-border">
        {entities.map((entity) => <EntityRow key={`${entity.id}/${month}`} entity={entity} month={month} />)}
      </ul>
    </section>
  );
}

function EntityRow({ entity, month }: { entity: Entity; month: string }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const { last, busy, failure, check } = useMonthCheck(entity.id, month, false);
  const stopped = last?.data.stopped_count ?? 0;
  const others = (last?.data.items.length ?? 0) - stopped;
  const waiting = last?.data.open_differences?.length ?? 0;
  const unrun = unrunGroupsOf(last?.data).length;
  return (
    <li className="flex flex-wrap items-center justify-between gap-3 py-2 text-sm">
      <div className="min-w-0 flex-1 basis-60">
        <p className="font-medium">{entity.name}</p>
        <div role="status">
          {busy ? (
            <p className="text-muted-foreground">{t('payMonth.check.running')}</p>
          ) : last ? (
            <>
              <p className={stopped > 0 ? 'font-semibold text-danger-fg' : undefined}>{t('payMonth.stopped', { count: stopped })}</p>
              {others > 0 ? <p>{t('payMonth.changed', { count: others })}</p> : null}
              {waiting > 0 ? <p>{t('waiting.diff.monthTitle', { count: waiting })}</p> : null}
              {unrun > 0 ? <p className="font-semibold text-warning-fg">{t('groups.unrun.title', { count: unrun })}</p> : null}
              <p className="text-xs text-muted-foreground">{t('payMonth.check.at', { time: dates.instant(last.at) })}</p>
            </>
          ) : (
            <p className="text-muted-foreground">{t('payMonth.card.unknown')}</p>
          )}
        </div>
        {failure ? <div className="mt-2"><CheckFailure failure={failure} /></div> : null}
      </div>
      <div className="flex flex-wrap gap-2">
        <Button type="button" variant="outline" size="sm" className="max-md:h-11" disabled={busy} onClick={() => void check()}>
          {t(last ? 'payMonth.check.again' : 'payMonth.card.count')} <span className="sr-only">({entity.name})</span>
        </Button>
        <Button asChild size="sm" className="max-md:h-11">
          <Link href={PAYROLL_PATHS.month(entity.id, month)}>
            {t('payMonth.card.open')} <span className="sr-only">({entity.name})</span>
          </Link>
        </Button>
      </div>
    </li>
  );
}
