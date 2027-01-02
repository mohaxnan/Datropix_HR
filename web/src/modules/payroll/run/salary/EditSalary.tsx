import { useEffect, useRef, useState } from 'react';
import { addDays, isCivilDate } from '@datropix/date-utils';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel, useMyEmployee } from '@/modules/time/timeUi';
import { reasonFits } from '../../lateJoiners/lateJoinersModel';
import { formatSar, reasonError } from '../../payrollModel';
import type { PayrollRun } from '../../payrollTypes';
import { RiyalText, typed as asTyped } from '../../RiyalText';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import type { DrawerPerson } from '../AmountDrawer';
import { DrawerForm, PersonHead, SideDrawer } from '../SideDrawer';
import { BeforeAfter, LaterPay, Saved, usePartName } from './salaryParts';
import { KindChoice, PastChoice } from './ChangeKind';
import { LoweredMonths, PastMonths } from './PastMonths';
import { shownFor, startsInClosedMonth } from './pastModel';
import { type Salary, type SalaryChange, type SalaryChangeKind, type SalaryPreview, salaryApi } from './salaryApi';
import {
  type FieldKey,
  type Moved,
  type Part,
  type PartKey,
  type Said,
  type Typed,
  goesOn,
  isChanged,
  laterShown,
  movedEnds,
  movedParts,
  newParts,
  readAmount,
  refusalOf,
  sameLater,
  toInput,
} from './salaryModel';
import { type Lost, type PreviewResult, type Settled, lookFor, previewSalary, readFirst, saveSalary } from './saveSalary';
import '@/modules/payroll/words/run';

/** The answer to the last press on "save", when it was not saved. */
type Problem =
  | { kind: 'stale'; moved: Moved[]; ends: Part[]; on: string; laterMoved: boolean; afterLost: boolean }
  | { kind: 'unknown'; seen: boolean }
  | { kind: 'said'; said: Said }
  | { kind: 'failed'; failure: ApiFailure };

/**
 * "Edit salary" of a row (T-0278 S6): what he is paid from a date on. It changes his contract pay and his allowances, never this
 * run alone; what closed months owe by it is shown by the server before it is saved, and what a run pays by the
 * run itself, once it is calculated again. Nothing of it is predicted here.
 */
export function EditSalary({
  person,
  run,
  onClose,
  onSaved,
  onStale,
}: {
  person: DrawerPerson;
  /** Null = opened from his file: it starts with this month, and nothing is said of a run. */
  run: PayrollRun | null;
  /** `unsure`: a save got no answer, or his pay was changed elsewhere meanwhile, so what is shown behind must be read again. */
  onClose: (unsure: boolean) => void;
  /** It is recorded; the text says so. `newSalary`: this run was calculated with another salary, as far as is known. */
  onSaved: (message: string, newSalary: boolean) => void;
  /** The server closed a month meanwhile, perhaps this one. */
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const pick = usePick();
  const partName = usePartName();
  const me = useMyEmployee();
  const thisMonth = monthOf(useTodayCivilDate());
  /** The month the form starts in. */
  const period = run ?? { period_start: `${thisMonth}-01`, period_end: addDays(`${shiftMonth(thisMonth, 1)}-01`, -1) };
  const [day, setDay] = useState(period.period_start);
  /** The pay the form was filled with; while another date is read, the one before. */
  const [salary, setSalary] = useState<Salary | null>(null);
  const [reading, setReading] = useState(true);
  const [unread, setUnread] = useState<ApiFailure | null>(null);
  const [typed, setTyped] = useState<Typed>({});
  const [reason, setReason] = useState('');
  const [keep, setKeep] = useState(false);
  const [kind, setKind] = useState<SalaryChangeKind | null>(null);
  /** The closed months since the date are not paid, on purpose: the change starts on this day, the first one that is open. */
  const [opensOn, setOpensOn] = useState<string | null>(null);
  const [whyNot, setWhyNot] = useState('');
  const notPaid = opensOn !== null && day < opensOn;
  /** The day the pay is read for and changes on. */
  const target = notPaid ? opensOn : day;
  const [errors, setErrors] = useState<Partial<Record<FieldKey, Said>>>({});
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [lost, setLost] = useState<Lost | null>(null);
  /** His pay is no longer what the page behind shows. */
  const [moved, setMoved] = useState(false);
  const [done, setDone] = useState<{ change: SalaryChange | null; now: Salary; shown: SalaryPreview | null } | null>(null);
  /** What the closed months owe, and for which figures it was worked out. `changed`: others than those shown before. */
  const [past, setPast] = useState<{ key: string; preview: SalaryPreview; changed: boolean } | null>(null);
  const differences = useRef<HTMLDivElement>(null);
  /** An answer for a date that was left meanwhile is dropped. */
  const turn = useRef(0);
  /** A second press before the first one is on the screen. */
  const busy = useRef(false);
  const answer = useRef<HTMLDivElement>(null);
  const dayField = useRef<HTMLInputElement>(null);
  // It stands under everything else: what changed, and the way to look again, have to be seen.
  useEffect(() => {
    if (problem) answer.current?.scrollIntoView?.({ block: 'nearest' });
  }, [problem]);
  useEffect(() => {
    if (past) differences.current?.scrollIntoView?.({ block: 'start' });
  }, [past]);
  /** The names of what was typed for, also on a date it is not paid. */
  const names = useRef(new Map<PartKey, string>());

  const say = ({ key, month, status, months = [] }: Said) =>
    t(`editSalary.${key}`, { months: months.map(monthLabel).join(t('common.comma')), month: month ? monthLabel(month) : '', status: status ? t(`editSalary.closed.${status}`, { defaultValue: '' }) : '' });
  const clear = (...keys: FieldKey[]) => setErrors((prev) => ({ ...prev, ...Object.fromEntries(keys.map((key) => [key, undefined])) }));

  function show(next: Salary) {
    for (const { allowance, key } of newParts(next, {})) if (allowance) names.current.set(key, pick(allowance.name_ar, allowance.name_en));
    setSalary(next);
    // It was agreed to for the dates that were shown, not for others.
    if (!salary || !sameLater(salary, next)) setKeep(false);
  }

  function readFailed(failure: ApiFailure) {
    const date = refusalOf(failure)?.fields.effective_from;
    setSalary(null);
    if (date) setErrors((prev) => ({ ...prev, effective_from: date }));
    else setUnread(failure);
  }

  async function read(next: string, first = false) {
    const mine = ++turn.current;
    setReading(true);
    setUnread(null);
    const found = first ? await readFirst(client, person.id, period) : { day: next, outcome: await callApi(() => salaryApi.on(client, person.id, next)) };
    if (mine !== turn.current) return;
    setReading(false);
    if (first) setDay(found.day);
    if (found.outcome.ok) show(found.outcome.data);
    else readFailed(found.outcome.failure);
  }
  const start = useRef(read);
  useEffect(() => {
    void start.current('', true);
    const turns = turn;
    return () => void turns.current++;
  }, []);

  function chooseDay(next: string) {
    setDay(next);
    clear('effective_from');
    // Whether the first try was saved stays an open question on every date.
    setProblem((prev) => (prev?.kind === 'unknown' ? prev : null));
    // A year that is still being typed is no question for the server.
    if (isCivilDate(next) && next >= '2000') {
      const skips = opensOn !== null && next < opensOn;
      if (!skips) setOpensOn(null);
      void read(skips ? opensOn : next);
    } else {
      turn.current++;
      setReading(false);
      setSalary(null);
      setUnread(null);
    }
  }

  const parts = salary ? newParts(salary, typed) : [];
  const later = salary ? laterShown(salary.later) : [];
  const mustKeep = (salary?.later.length ?? 0) > 0;
  const notPaidThen = salary && !reading ? (Object.keys(typed) as PartKey[]).filter((key) => typed[key] !== undefined && !parts.some((part) => part.key === key)) : [];
  const own = me.state.status === 'ready' && me.state.data.employee_id === person.id;

  const closedStart = !!salary && !reading && !notPaid && salary.on === day && startsInClosedMonth(salary);
  /** What the closed months owe is worked out before it is saved. A correction never starts in one of them. */
  const inPast = closedStart && kind !== 'CORRECTION';
  const input = (from: Salary, why: string) => toInput(from, parts, why, keep, { kind: notPaid ? 'RAISE' : kind, past: notPaid ? { agreed_from: day, reason: whyNot.trim() } : null });
  const ready = parts.every(({ next }) => next !== null);
  const current = inPast && salary && past !== null && ready && past.key === shownFor(input(salary, '')) ? past : null;

  /** The form shows the pay of the date in its field, never of another one: after a lost answer the date may have been changed. */
  function refresh(now: Salary) {
    if (now.on === target) show(now);
    else void read(target);
  }

  function chooseKind(next: SalaryChangeKind | null) {
    setKind(next);
    clear('effective_from');
    setProblem((prev) => (prev?.kind === 'unknown' ? prev : null));
    // Only a raise leaves closed months unpaid.
    if (notPaid && next !== 'RAISE') payPast();
  }
  function skipPast(from: string) {
    setKind('RAISE');
    setOpensOn(from);
    setPast(null);
    clear('effective_from');
    setProblem((prev) => (prev?.kind === 'unknown' ? prev : null));
    void read(from);
  }
  function payPast() {
    setOpensOn(null);
    clear('effective_from', 'past_reason');
    setProblem((prev) => (prev?.kind === 'unknown' ? prev : null));
    void read(day);
  }

  function settle(result: Settled, sent: Lost) {
    if (result.kind === 'saved') {
      setLost(null);
      const { change, now } = result;
      const elsewhere = change?.runs.some(({ run_id }) => run_id !== run?.id) ?? true;
      if (change && change.moved_later.length === 0 && !elsewhere && !sent.shown) finish(change, now);
      else setDone({ change, now, shown: sent.shown });
      return;
    }
    if (result.kind === 'unknown') {
      setLost(sent);
      if (result.now) refresh(result.now);
      setProblem({ kind: 'unknown', seen: result.now !== null });
      return;
    }
    const refusal = refusalOf(result.failure, parts.flatMap(({ allowance, key }) => (allowance ? [key] : [])));
    if (refusal) setErrors(refusal.fields);
    if (result.kind === 'stale') {
      setLost(null);
      setMoved(true);
      const { now } = result;
      if (now) refresh(now);
      else readFailed(result.failure.kind === 'error' ? { ...result.failure, details: [] } : result.failure);
      setProblem(now ? { kind: 'stale', moved: movedParts(sent.before, now), ends: movedEnds(sent.before, now), on: now.on, laterMoved: !sameLater(sent.before, now), afterLost: result.afterLost } : null);
      return;
    }
    if (refusal?.fields.effective_from) {
      onStale();
      // The first day that is open is another one now.
      const mine = turn.current;
      void callApi(() => salaryApi.on(client, person.id, sent.sent.effective_from)).then((fresh) => {
        if (!fresh.ok || mine !== turn.current) return;
        const opens = fresh.data.earliest_change;
        // The closed months are still not paid: the raise starts after the one that was closed meanwhile.
        if (notPaid && opens !== opensOn) {
          setOpensOn(opens);
          void read(opens);
        } else show(fresh.data);
      });
    }
    setProblem(refusal ? (refusal.message ? { kind: 'said', said: refusal.message } : null) : { kind: 'failed', failure: result.failure });
  }

  /** What the closed months owe with what is typed now; `changed`: after a save that was refused because of it. */
  async function showPast(from: Salary, changed: boolean): Promise<boolean> {
    const asked = input(from, reason);
    busy.current = true;
    setSaving(true);
    const result: PreviewResult = await previewSalary(client, person.id, asked, lost !== null);
    busy.current = false;
    setSaving(false);
    if (result.kind === 'shown') {
      setPast({ key: shownFor(asked), preview: result.preview, changed });
      return false;
    }
    setPast(null);
    if (result.kind === 'stale') {
      settle(result, { before: from, sent: asked, shown: null });
      return true;
    }
    const refusal = refusalOf(result.failure, parts.flatMap(({ allowance, key }) => (allowance ? [key] : [])));
    if (refusal) setErrors(refusal.fields);
    setProblem(refusal ? (refusal.message ? { kind: 'said', said: refusal.message } : null) : { kind: 'failed', failure: result.failure });
    return true;
  }

  async function submit(): Promise<boolean> {
    if (!salary || reading || busy.current) return !!errors.effective_from;
    // The pay on the screen is of another date: it is read for the one in the field, and nothing is sent.
    if (salary.on !== target) {
      void read(target);
      return false;
    }
    const wrong: Partial<Record<FieldKey, Said>> = {};
    for (const { key, next } of parts) if (next === null) wrong[key] = { key: 'amount' };
    const unclear = reasonError(reason, 'edit');
    // The differences are shown before the reason is asked for.
    if (unclear && (!inPast || current)) wrong.reason = { key: unclear === 'reason.error.length' ? 'reasonLength' : 'reasonMissing' };
    if (closedStart && kind === 'CORRECTION') wrong.effective_from = { key: 'kind.closed' };
    if (notPaid && !reasonFits(whyNot)) wrong.past_reason = { key: 'notPaid.reasonLength' };
    if (mustKeep && !keep) wrong.keep_later_changes = { key: 'later.confirm' };
    const nothing = Object.keys(wrong).length === 0 && !isChanged(parts);
    setErrors(wrong);
    setProblem(nothing ? { kind: 'said', said: { key: 'unchanged' } } : null);
    if (nothing || Object.keys(wrong).length > 0) return !nothing;
    if (inPast && !current) return showPast(salary, false);
    const shown = current?.preview ?? null;
    const sent: Lost = { before: salary, sent: { ...input(salary, reason), ...(shown ? { check: shown.check } : {}) }, shown };
    busy.current = true;
    setSaving(true);
    const result = await saveSalary(client, person.id, salary, sent.sent, lost !== null);
    busy.current = false;
    setSaving(false);
    if (result.kind === 'changed') return showPast(salary, true);
    settle(result, sent);
    return result.kind === 'refused' || result.kind === 'stale';
  }

  async function lookAgain() {
    if (!lost || busy.current) return;
    busy.current = true;
    setSaving(true);
    const result = await lookFor(client, person.id, lost);
    busy.current = false;
    setSaving(false);
    settle(result, lost);
    // The button was locked meanwhile and lost the focus: it gets it back, or what is said instead of it, or the date.
    requestAnimationFrame(() => {
      const at = document.activeElement;
      if (at && at !== document.body && at.matches('input, button, a')) return;
      (answer.current?.querySelector('button') ?? answer.current ?? dayField.current)?.focus({ preventScroll: true });
    });
  }

  /** Closed after it was saved: the page says it, and reads the run again. */
  function finish(change: SalaryChange | null, now: Salary) {
    if (!run) return onSaved(t('editSalary.saved.text', { date: dates.civil(now.on) }), false);
    const mine = change?.runs.find(({ run_id }) => run_id === run.id);
    const what = mine?.needs_recalculation ? 'done.calculate' : mine ? 'done.draft' : 'saved.text';
    // Without the answer it is not known: the run is read again and says whether it has to be calculated.
    onSaved(t(`editSalary.${what}`, { date: dates.civil(now.on) }), !change || mine !== undefined);
  }

  const whose = <PersonHead name={person.name} code={person.code} job={person.job} />;
  if (done) {
    return (
      <SideDrawer title={t('editSalary.title')} onClose={() => finish(done.change, done.now)}>
        {whose}
        <Saved change={done.change} now={done.now} shown={done.shown} employeeId={person.id} />
      </SideDrawer>
    );
  }
  if (own) {
    return (
      <SideDrawer title={t('editSalary.title')} onClose={() => onClose(false)}>
        {whose}
        <InlineMessage>{t('editSalary.refused.own')}</InlineMessage>
      </SideDrawer>
    );
  }
  /** Stopped and given back later, an allowance has no last day any more (q970-14): said before it is stopped. */
  const endOf = (allowance: Salary['allowances'][number], next: number | null) => {
    const { effective_to } = allowance;
    const other = salary && goesOn(salary, allowance);
    if (other) return t('editSalary.goesOn', { date: dates.civil(other) });
    return effective_to ? t(next === 0 ? 'editSalary.endLost' : 'editSalary.endsOn', { date: dates.civil(effective_to) }) : t('editSalary.noEnd');
  };
  const errorOf = (key: FieldKey) => {
    const said = errors[key];
    if (!said) return undefined;
    // A correction has no closed months to work out.
    return say(kind === 'CORRECTION' && (said.key === 'date.closed' || said.key === 'date.closedSomewhere') ? { key: 'kind.closed' } : said);
  };
  return (
    <DrawerForm
      title={t('editSalary.title')}
      saving={saving}
      failure={null}
      onClose={() => onClose(lost !== null || moved)}
      onSubmit={submit}
      submitLabel={t(!inPast ? 'edit.save' : current ? 'editSalary.savePast' : past ? 'editSalary.showPastAgain' : 'editSalary.showPast')}
      savingLabel={inPast && !current ? t('editSalary.counting') : undefined}
      submitDisabled={!salary || reading}
      unsaved={!!reason.trim() || !!whyNot.trim() || Object.values(typed).some((text) => text !== undefined)}
    >
      {whose}
      {/* What is being saved stays what it is until the answer is here. */}
      <fieldset disabled={saving} className="contents">
        <Field
          label={t('editSalary.from')}
          required
          hint={notPaid ? t('editSalary.notPaid.fromHint') : salary ? t('editSalary.fromHint', { date: dates.civil(salary.earliest_change) }) : undefined}
          error={errorOf('effective_from')}
        >
          {(control) => <Input {...control} ref={dayField} type="date" value={day} onChange={(event) => chooseDay(event.target.value)} />}
        </Field>
        <KindChoice value={kind} onChange={chooseKind} />
        {notPaid || inPast ? (
          <PastChoice
            notPaid={notPaid}
            opensOn={notPaid ? opensOn : salary!.earliest_change}
            why={whyNot}
            error={errorOf('past_reason')}
            onPay={payPast}
            onSkip={() => skipPast(salary!.earliest_change)}
            onWhy={(text) => {
              setWhyNot(text);
              clear('past_reason');
            }}
          />
        ) : null}
        {unread ? <ApiFailureState failure={unread} onRetry={() => void read(target)} headingLevel={3} /> : null}
        {reading && !salary ? <LoadingState lines={5} label={t('editSalary.reading')} /> : null}
        {salary ? (
          <>
            <p role="status" className="text-sm text-muted-foreground">
              {reading ? t('editSalary.reading') : t('editSalary.onDay', { date: dates.civil(salary.on) })}
            </p>
            {parts.map(({ key, amount, allowance, next }) =>
              allowance && !salary.can_change_allowances ? null : (
                <Field
                  key={key}
                  label={partName({ key, allowance })}
                  required
                  hint={allowance ? endOf(allowance, next) : undefined}
                  error={errorOf(key)}
                >
                  {(control) => (
                    <Input
                      {...control}
                      inputMode="decimal"
                      dir="ltr"
                      autoComplete="off"
                      value={typed[key] ?? formatSar(amount)}
                      onChange={(event) => {
                        setTyped((prev) => ({ ...prev, [key]: event.target.value }));
                        clear(key);
                      }}
                      onBlur={() => {
                        const text = typed[key];
                        if (text === undefined) return;
                        if (readAmount(text) === null) setErrors((prev) => ({ ...prev, [key]: { key: 'amount' } }));
                        // Back to what it was: it follows the pay of the date again.
                        else if (readAmount(text) === amount) setTyped((prev) => ({ ...prev, [key]: undefined }));
                      }}
                    />
                  )}
                </Field>
              ),
            )}
            {salary.can_change_allowances ? (
              <p className="-mt-1 text-xs text-muted-foreground">{t('editSalary.newAllowance')}</p>
            ) : salary.allowances.length > 0 ? (
              <InlineMessage>{t('editSalary.noAllowances')}</InlineMessage>
            ) : null}
            {notPaidThen.length > 0 ? (
              <InlineMessage tone="warning" role="status">
                {t('editSalary.notPaidThen', { names: notPaidThen.map((key) => names.current.get(key) ?? '').join(t('common.comma')), date: dates.civil(salary.on) })}
              </InlineMessage>
            ) : null}
            <Field label={t('reason.editLabel')} required hint={t('editSalary.reasonHint')} error={errorOf('reason')}>
              {(control) => (
                <Input
                  {...control}
                  autoComplete="off"
                  value={reason}
                  onChange={(event) => {
                    setReason(event.target.value);
                    clear('reason');
                  }}
                />
              )}
            </Field>
            {reading ? null : (
              <>
                <BeforeAfter parts={parts} was={salary.monthly_total} on={salary.on} />
                {/* A date after the month of this run leaves it as it is calculated. */}
                {run && salary.on > run.period_end ? null : <InlineMessage>{t(run ? 'editSalary.recalculate' : 'editSalary.recalculateOpen')}</InlineMessage>}
                {mustKeep ? (
                  <LaterPay
                    later={later}
                    checked={keep}
                    error={errorOf('keep_later_changes')}
                    onChange={(on) => {
                      setKeep(on);
                      clear('keep_later_changes');
                    }}
                  />
                ) : null}
              </>
            )}
          </>
        ) : null}
      </fieldset>
      {inPast ? (
        <div ref={differences} role="status" className="flex flex-col gap-3">
          {current ? <PastMonths preview={current.preview} employeeId={person.id} changed={current.changed} /> : <InlineMessage>{t(past ? 'editSalary.past.outdated' : 'editSalary.past.ask')}</InlineMessage>}
        </div>
      ) : null}
      {problem ? (
        <div ref={answer} tabIndex={-1} className="outline-none">
          {problem?.kind === 'failed' ? <SaveFailureMessage failure={problem.failure} denied={t('editSalary.denied')} /> : null}
          {problem?.kind === 'said' ? (
            <InlineMessage tone="danger" role="alert">
              {say(problem.said)}
              {problem.said.months ? <LoweredMonths months={problem.said.months} employeeId={person.id} /> : null}
            </InlineMessage>
          ) : null}
          {problem?.kind === 'stale' ? (
            <InlineMessage tone="warning" role="alert">
              <p>{t(problem.afterLost ? 'editSalary.stale.afterLost' : 'editSalary.stale.text')}</p>
              <ul className="mt-1 list-disc ps-5">
                {problem.moved.map(({ part, was, now }) => (
                  <li key={part.key}>
                    <RiyalText>{t(was === null ? 'editSalary.stale.added' : now === null ? 'editSalary.stale.gone' : 'editSalary.stale.moved', {
                      item: part.allowance ? asTyped(partName(part)) : partName(part),
                      was: formatSar(was ?? 0),
                      now: formatSar(now ?? 0),
                    })}</RiyalText>
                  </li>
                ))}
                {problem.ends.map((part) => (
                  <li key={`end ${part.key}`}>
                    {t(part.allowance?.effective_to ? 'editSalary.stale.endsOn' : 'editSalary.stale.noEnd', { item: partName(part), date: dates.civil(part.allowance?.effective_to ?? problem.on) })}
                  </li>
                ))}
                {problem.moved.length + problem.ends.length === 0 || problem.laterMoved ? <li>{t(problem.laterMoved ? 'editSalary.stale.later' : 'editSalary.stale.other', { date: dates.civil(problem.on) })}</li> : null}
              </ul>
            </InlineMessage>
          ) : null}
          {problem?.kind === 'unknown' ? (
            <InlineMessage tone="warning" role="alert">
              <p>{t(problem.seen ? 'editSalary.unknown.notSeen' : 'editSalary.unknown.unread')}</p>
              <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" disabled={saving} onClick={() => void lookAgain()}>
                {t('editSalary.unknown.look')}
              </Button>
            </InlineMessage>
          ) : null}
        </div>
      ) : null}
    </DrawerForm>
  );
}
