import { useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { useMyMembershipId } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { type StoredHealth, isPutOff, putOff } from './landing/landingModel';
import { type PayGroup, hasOwnGroups, unrunGroupsOf } from './payGroups/payGroupsModel';
import { PAYROLL_PATHS } from './paths';
import { isPayrollBusy, useMonthChecks } from './useMonthCheck';
import { usePayrollTranslation } from './usePayrollTranslation';

interface Entity {
  id: string;
  name: string;
}

/**
 * On the payroll page: one sentence on how many salaries of the month are stopped, and the way to the list. The
 * number is the last one of this visit; a new one costs a calculation and is asked for. "Remind me later" folds the
 * card until tomorrow, for this reader.
 */
export function MonthCard({ month, entities, groups, stored, nameOf }: { /** From the last calculations; null = there is none. */ stored: StoredHealth | null; nameOf: (group: PayGroup) => string; month: string; entities: readonly Entity[]; /** Null: not known. */ groups: readonly PayGroup[] | null }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const today = useTodayCivilDate();
  const me = useMyMembershipId();
  /** What was chosen on this page; before that, what is remembered. */
  const [chosen, setChosen] = useState<boolean | null>(null);
  if (entities.length === 0) return null;

  function fold(later: boolean) {
    putOff(me, later ? today : null);
    setChosen(later);
  }

  if (chosen ?? isPutOff(me, today)) {
    return (
      <div className="mb-3.5">
        <Button type="button" variant="ghost" className="max-md:h-11" autoFocus={chosen !== null} onClick={() => fold(false)}>
          {t('landing.health.show')}
        </Button>
      </div>
    );
  }
  return (
    <section aria-labelledby="month-card" className="mb-3.5 rounded-card border border-border bg-card px-5 py-4 max-md:px-3.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="month-card" className="text-base font-semibold">
          {t('landing.health.title')} <span className="text-sm font-normal text-muted-foreground">· {monthLabel(month)}</span>
        </h2>
        <Button type="button" variant="ghost" className="max-md:h-11" autoFocus={chosen !== null} onClick={() => fold(true)}>
          {t('landing.health.later')}
        </Button>
      </div>
      <Health entities={entities} month={month} groups={groups} stored={stored} groupName={nameOf} />
    </section>
  );
}

/** From this share of the people without anything that stops their salary on, the month is fair; only without a single one and without a group that has no run, it is good. An open attendance sheet does not lower it: the run may be sent without it (T-0288), and its own sentence says so. */
const FAIR = 70;
const LINE = 17;

/** How many of a hundred checked people have nothing that stops their salary; null = nobody was checked. */
function Ring({ percent, ofPart }: { percent: number | null; /** Not everything on the page is in it: the sentence that says so. */ ofPart: string | null }) {
  const { t } = usePayrollTranslation();
  const text = percent === null ? '—' : `${percent}%`;
  return (
    <svg viewBox="0 0 42 42" className="size-13 shrink-0" role="img" aria-label={percent === null ? t('landing.health.noShare') : ofPart ? t(ofPart, { text: t('landing.health.share', { percent }) }) : t('landing.health.share', { percent })}>
      <circle cx="21" cy="21" r={LINE} fill="none" strokeWidth="4" className="stroke-border" />
      {percent ? <circle cx="21" cy="21" r={LINE} fill="none" strokeWidth="4" pathLength="100" strokeDasharray={`${percent} 100`} strokeDashoffset="25" className="stroke-foreground" /> : null}
      <text x="21" y="24" textAnchor="middle" direction="ltr" fontSize="9" className="fill-foreground font-bold">{text}</text>
    </svg>
  );
}

/** One sentence for the whole page. An entity that was not checked, or could not be, is named and never counted as fine. */
function Health({ entities, month, groups, stored, groupName }: { stored: StoredHealth | null; groupName: (group: PayGroup) => string; entities: readonly Entity[]; month: string; groups: readonly PayGroup[] | null }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const { results, busy, checkAll } = useMonthChecks(entities.map(({ id }) => id), month);
  const nameOf = (id: string) => entities.find((entity) => entity.id === id)?.name ?? '—';
  // After a failed check an older answer would pass for the new one.
  const checked = results.flatMap(({ entity, last, failure }) => (last && !failure ? [{ entity, last }] : []));
  const sum = (count: (data: (typeof checked)[number]['last']['data']) => number) => checked.reduce((total, { last }) => total + count(last.data), 0);
  const stopped = sum((data) => data.stopped_count);
  const people = sum((data) => data.employee_count);
  const changed = sum((data) => data.items.length - data.stopped_count);
  const waiting = sum((data) => data.open_differences?.length ?? 0);
  const unrun = sum((data) => unrunGroupsOf(data).length);
  // Rounded down: one stopped salary among a thousand is not 100%.
  const asked = results.some(({ last, failure }) => last || failure);
  // Before anybody asks for a check, what the last calculations say.
  const last = asked || !stored || stored.people <= 0 ? null : stored;
  const share = (of: number, bad: number) => Math.floor((Math.max(0, of - bad) * 100) / of);
  const percent = busy ? null : last ? share(last.people, last.stopped) : people <= 0 ? null : share(people, stopped);
  // The check calculates the default group of an entity; its other groups are not in the numbers.
  const mainOnly = checked.filter(({ entity }) => !groups || hasOwnGroups(groups, entity)).map(({ entity }) => nameOf(entity));
  // Said with its name, and no part of the word: the run may be sent without the sheet (q1110-2).
  const unconfirmed = checked.filter(({ last }) => last.data.month_notes.includes('ATTENDANCE_NOT_CONFIRMED')).map(({ entity }) => entity);
  const level = percent === null ? null : (last ? last.stopped + last.behind : stopped + unrun) === 0 ? 'good' : percent >= FAIR ? 'fair' : 'poor';
  // The word and the share are of what was checked, and say so when that is not everything (q1098-4).
  const part = last ? last.missing.length + last.trial.length > 0 : checked.length < entities.length || mainOnly.length > 0;
  const ofPart = last ? 'landing.health.ofCalculated' : 'landing.health.ofPart';
  const oldest = checked.map(({ last }) => last.at).sort()[0];
  const missing = (['busy', 'denied', 'failed', 'unchecked'] as const).flatMap((why) => {
    const names = results.filter(({ last, failure }) => (failure ? (isPayrollBusy(failure) ? 'busy' : failure.kind === 'denied' ? 'denied' : 'failed') : last ? null : 'unchecked') === why).map(({ entity }) => nameOf(entity));
    return names.length ? [{ why, names }] : [];
  });
  const single = entities.length === 1 ? entities[0]!.id : null;
  const worst = checked.find(({ last }) => last.data.stopped_count > 0)?.entity ?? unconfirmed[0] ?? null;
  return (
    <div className="mt-2.5 flex flex-wrap items-center justify-between gap-4 rounded-card border border-border px-5 py-4 text-sm max-md:px-3.5">
      <Ring percent={percent} ofPart={part ? ofPart : null} />
      <div role="status" className="min-w-0 flex-1 basis-60">
        {busy ? (
          <p className="text-muted-foreground">{t('payMonth.check.running')}</p>
        ) : last && level ? (
          <>
            <p className="font-semibold">{part ? t(ofPart, { text: t(`landing.health.level.${level}`) }) : t(`landing.health.level.${level}`)}</p>
            <p className={last.stopped > 0 ? 'text-danger-fg' : 'text-muted-foreground'}>{t('payMonth.stopped', { count: last.stopped })}</p>
            {last.behind > 0 ? <p className="font-medium text-warning-fg">{t('landing.health.behind', { count: last.behind })}</p> : null}
            {last.missing.length > 0 ? <p className="font-medium text-warning-fg">{t('landing.health.notCalculated', { names: last.missing.map(groupName).join(t('landing.health.join')) })}</p> : null}
            {(['trial', 'closed'] as const).map((why) => (last[why].length > 0 ? <p key={why}>{t(`landing.health.${why}`, { names: last[why].map(groupName).join(t('landing.health.join')) })}</p> : null))}
            <p className="text-xs text-muted-foreground">{t('landing.health.stored', { time: dates.instant(last.at) })}</p>
          </>
        ) : !asked ? (
          <p className="text-muted-foreground">{t('payMonth.card.unknown')}</p>
        ) : (
          <>
            {level ? <p className="font-semibold">{part ? t(ofPart, { text: t(`landing.health.level.${level}`) }) : t(`landing.health.level.${level}`)}</p> : null}
            {checked.length > 0 ? (
              <p className={stopped > 0 ? 'text-danger-fg' : 'text-muted-foreground'}>
                {checked.length < entities.length ? `${t('landing.health.partial', { checked: checked.length, all: entities.length })} ` : null}
                {[
                  t('payMonth.stopped', { count: stopped }),
                  ...(changed > 0 ? [t('payMonth.changed', { count: changed })] : []),
                  ...(waiting > 0 ? [t('waiting.diff.monthTitle', { count: waiting })] : []),
                  ...(unrun > 0 ? [t('groups.unrun.title', { count: unrun })] : []),
                ].join(t('landing.health.join'))}
              </p>
            ) : null}
            {unconfirmed.length > 0 ? (
              <p className="font-medium text-warning-fg">
                {entities.length > 1 ? `${unconfirmed.map(nameOf).join(t('landing.health.join'))}: ` : null}
                {t('payMonth.note.ATTENDANCE_NOT_CONFIRMED')}
              </p>
            ) : null}
            {mainOnly.length > 0 ? <p>{t('landing.health.mainOnly', { names: mainOnly.join(t('landing.health.join')) })}</p> : null}
            {missing.map(({ why, names }) => (
              <p key={why} className="font-medium text-warning-fg">{t(`landing.health.${why}`, { names: names.join(t('landing.health.join')) })}</p>
            ))}
            {oldest ? <p className="text-xs text-muted-foreground">{t('payMonth.check.at', { time: dates.instant(oldest) })}</p> : null}
          </>
        )}
      </div>
      <div className="flex flex-wrap gap-2">
        <Button type="button" variant="ghost" className="max-md:h-11" aria-disabled={busy || undefined} onClick={() => (busy ? undefined : void checkAll())}>
          {t(asked ? 'payMonth.check.again' : 'landing.health.check')}
        </Button>
        <Button asChild variant="outline" className="max-md:h-11">
          <Link href={PAYROLL_PATHS.month(single ?? worst, month)}>{t('landing.health.details')}</Link>
        </Button>
      </div>
    </div>
  );
}
