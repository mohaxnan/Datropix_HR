import { BanIcon, CircleCheckIcon, InfoIcon, OctagonXIcon, RefreshCwIcon, TriangleAlertIcon, UsersIcon } from 'lucide-react';
import { type RefObject, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { usePermissions } from '@/lib/permissions';
import { usePick } from '@/modules/approvals/approvalsUi';
import { AttendanceSourceHelp } from './AttendanceSourceHelp';
import { type CheckPerson, type CheckReason, type MonthCheck, WAITING, fixOf, groupsOf, isMonthNote, isSent, reasonChoices, reasonKey } from './monthModel';
import { leaveForRow } from './returnToRow';
import { Fold } from './RunAttendanceBlock';
import { type Checked, isPayrollBusy } from './useMonthCheck';
import { usePayrollTranslation } from './usePayrollTranslation';
import { MonthLateLeave } from './lateLeave/LateLeaveParts';
import { MonthOpenDifferences } from './waiting/OpenDifferences';

/** So many people at once; the rest on request. */
const STEP = 50;

/** Why the check gave no answer. Busy is said calmly: nothing is broken. */
export function CheckFailure({ failure }: { failure: ApiFailure }) {
  const { t } = usePayrollTranslation();
  if (!isPayrollBusy(failure)) return <SaveFailureMessage failure={failure} />;
  return (
    <InlineMessage tone="info" role="status">
      {t('payMonth.busy')}
    </InlineMessage>
  );
}

/** Who is not paid, or not rightly, each reason with the button to its place (T-0202 slice 1). */
export function MonthCheckList({
  last,
  busy,
  failure,
  onCheck,
  wanted,
  onWanted,
  headingRef,
}: {
  last: Checked | null;
  busy: boolean;
  failure: ApiFailure | null;
  onCheck: () => void;
  /** The chosen reason; '' = all. */
  wanted: string;
  onWanted: (next: string) => void;
  /** The action "show the waiting requests" leads here. */
  headingRef: RefObject<HTMLHeadingElement | null>;
}) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const whole = failure && !last && !isPayrollBusy(failure);
  return (
    <section aria-labelledby="month-check">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 id="month-check" ref={headingRef} tabIndex={-1} className="text-lg font-semibold outline-none">
            {t('payMonth.check.title')}
          </h2>
          <p role="status" className="text-sm text-muted-foreground">
            {busy ? t('payMonth.check.running') : last ? t('payMonth.check.at', { time: dates.instant(last.at) }) : null}
          </p>
        </div>
        <Button type="button" variant="outline" className="max-md:h-11" disabled={busy} onClick={onCheck}>
          <RefreshCwIcon aria-hidden="true" />
          {t('payMonth.check.again')}
        </Button>
      </div>
      {failure && !whole ? (
        <div className="mb-3">
          <CheckFailure failure={failure} />
          {last ? <p className="mt-1 text-sm text-muted-foreground">{t('payMonth.check.old')}</p> : null}
        </div>
      ) : null}
      {whole ? <ApiFailureState failure={failure} onRetry={onCheck} /> : null}
      {last ? <Found check={last.data} wanted={wanted} onWanted={onWanted} /> : busy ? <LoadingState lines={6} /> : null}
    </section>
  );
}

function Found({ check, wanted, onWanted }: { check: MonthCheck; wanted: string; onWanted: (next: string) => void }) {
  const { t } = usePayrollTranslation();
  const choices = reasonChoices(check.items);
  // The last one with this reason was repaired: the whole list again.
  const active = choices.some(({ value }) => value === wanted) ? wanted : '';
  const { blocking, stopped, changed } = groupsOf(check.items, active);
  const waiting = check.open_differences ?? [];
  return (
    <>
      {check.month_notes.filter(isMonthNote).map((note) => (
        <InlineMessage key={note} tone="info" className="mb-3">
          <p>{t(`payMonth.note.${note}`)}</p>
          {note === 'ATTENDANCE_SOURCE_CHANGED' ? (
            <div className="mt-2 rounded-input bg-card text-card-foreground">
              <Fold title={t('runAttendance.help')}>
                <AttendanceSourceHelp upgradeOpen />
              </Fold>
            </div>
          ) : null}
        </InlineMessage>
      ))}
      {isSent(check) ? <InlineMessage tone="info" className="mb-3">{t('payMonth.check.sent')}</InlineMessage> : null}
      {/* Money of earlier months that still waits, whatever month it waits for: above the people (T-0231). */}
      <MonthOpenDifferences items={waiting} sum={check.open_differences_sum} />
      <MonthLateLeave sum={check.late_unpaid_leave} entity={check.legal_entity_id} />
      {check.employee_count === 0 ? (
        <EmptyState icon={UsersIcon} title={t('payMonth.check.nobodyTitle')} description={t('payMonth.check.nobody')} />
      ) : check.items.length === 0 && waiting.length === 0 ? (
        <EmptyState icon={CircleCheckIcon} title={t('payMonth.check.cleanTitle')} description={t('payMonth.check.covers', { count: check.employee_count })} />
      ) : check.items.length === 0 ? (
        <p className="mb-3 text-sm">{t('payMonth.check.peopleClean', { count: check.employee_count })}</p>
      ) : (
        <>
          <p className="mb-3 text-sm">{t('payMonth.check.covers', { count: check.employee_count })}</p>
          {choices.length > 1 ? (
            <Field label={t('payMonth.check.reason')} className="mb-4 max-w-96">
              {(control) => (
                <Select {...control} name="reason" value={active} onChange={({ target }) => onWanted(target.value)}>
                  <option value="">{t('payMonth.check.allReasons')}</option>
                  {choices.map(({ value, count }) => (
                    <option key={value} value={value}>
                      {t(value === WAITING ? 'payMonth.check.waiting' : `payMonth.short.${value}`)} ({count})
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : null}
          <People key={`blocking-${active}`} kind="blocking" people={blocking} check={check} />
          <People key={`stopped-${active}`} kind="stopped" people={stopped} check={check} />
          <People key={`changed-${active}`} kind="changed" people={changed} check={check} />
        </>
      )}
    </>
  );
}

function People({ kind, people, check }: { kind: 'blocking' | 'stopped' | 'changed'; people: CheckPerson[]; check: MonthCheck }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const [limit, setLimit] = useState(STEP);
  if (people.length === 0) return null;
  const Icon = kind === 'blocking' ? BanIcon : kind === 'stopped' ? OctagonXIcon : TriangleAlertIcon;
  return (
    <section aria-labelledby={`month-${kind}`} className="mb-6">
      <h3 id={`month-${kind}`} className="mb-2 flex items-center gap-2 font-semibold">
        <Icon className={kind === 'changed' ? 'size-5 shrink-0 text-warning-fg' : 'size-5 shrink-0 text-danger-fg'} aria-hidden="true" />
        {t(`payMonth.${kind}`, { count: people.length })}
      </h3>
      {kind === 'blocking' ? <p className="mb-2 text-sm text-muted-foreground">{t('payMonth.blockingHint')}</p> : null}
      <ul className="divide-y divide-border rounded-card border border-border bg-card">
        {people.slice(0, limit).map((person) => (
          <li key={person.employee.id} className="grid gap-2 p-4 md:grid-cols-4">
            <p className="text-sm">
              <span className="font-semibold">{pick(person.employee.full_name_ar, person.employee.full_name_en)}</span>
              <span className="block text-xs text-muted-foreground">
                <bdi dir="ltr" className="font-mono">{person.employee.employee_code}</bdi>
              </span>
            </p>
            <ul className="flex flex-col gap-3 md:col-span-3">
              {person.reasons.map((reason, index) => (
                <Reason key={`${reason.code}-${reason.record_id ?? index}`} person={person} reason={reason} check={check} mixed={kind !== 'changed'} />
              ))}
            </ul>
          </li>
        ))}
      </ul>
      {people.length > limit ? (
        <Button type="button" variant="outline" className="mt-3 max-md:h-11" onClick={() => setLimit((n) => n + STEP)}>
          {t('payMonth.check.more', { n: people.length - limit })}
        </Button>
      ) : null}
    </section>
  );
}

function Reason({
  person,
  reason,
  check,
  mixed,
}: {
  person: CheckPerson;
  reason: CheckReason;
  check: MonthCheck;
  /** Beside reasons that stop the salary: say that this one does not. */
  mixed: boolean;
}) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const fix = fixOf(person, reason, check, usePermissions());
  const { from, until } = reason;
  const days = !from || !until ? null : from === until ? dates.civil(from) : t('payMonth.days', { from: dates.civil(from), until: dates.civil(until) });
  return (
    <li className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 text-sm">
      <p className="min-w-0 flex-1 basis-60">
        {reason.blocks_sending ? <strong className="block font-semibold">{t('payMonth.blocksSending')}</strong> : null}
        {t(`payMonth.reason.${reasonKey(reason.code)}`, { date: until ? dates.civil(until) : '' })}
        {reason.article_37 ? <span className="block text-muted-foreground">{t('stops.article37')}</span> : null}
        {days ? <span className="block text-muted-foreground">{days}</span> : null}
        {mixed && reason.effect === 'CHANGES' ? <span className="block text-muted-foreground">{t('payMonth.onlyChanges')}</span> : null}
      </p>
      {fix ? (
        <Button asChild variant="outline" size="sm" className="max-md:h-11">
          <Link href={fix.href} onClick={() => (fix.label === 'run' && check.run_id ? leaveForRow(check.run_id, person.employee.id) : undefined)}>
            {t(`payMonth.fix.${fix.label}`)} <span className="sr-only">({pick(person.employee.full_name_ar, person.employee.full_name_en)})</span>
          </Link>
        </Button>
      ) : (
        <p className="flex items-center gap-1 text-xs text-muted-foreground">
          <InfoIcon className="size-3.5 shrink-0" aria-hidden="true" />
          {t('payMonth.noWayIn')}
        </p>
      )}
    </li>
  );
}
