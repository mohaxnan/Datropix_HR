import { CalendarCheckIcon, CalendarXIcon, SendIcon, UserRoundPlusIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { FormDialog, Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { textareaClasses } from '@/modules/time/scheduleUi';
import { useSheetTranslation } from '@/modules/time/sheet/useSheetTranslation';
import { isoWeekday } from '@/modules/time/timeModel';
import { Clock, DayStatusBadge, Minutes, NoDeductionNote, useDuration, useEmployeeDirectory, useMonthLabel, useMyEmployee } from '@/modules/time/timeUi';
import { useTimeTranslation } from '@/modules/time/useTimeTranslation';
import { eosApi } from '../eosApi';
import { tdClasses, thClasses } from '../eosUi';
import { PersonSelect } from '../exit/ExitFields';
import { Fact, FactCard } from '../exit/exitUi';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';
import { type Act, type LeaverDay, REASON_MAX, REASON_MIN, type SettlementAttendance, type SheetRequest, type SheetTotals, isDone, overtimeOf, personRefusal, refusalOf } from './attendanceModel';
import { LeftOut } from './LeftOut';
import { SheetBadge } from './SheetBadge';

/**
 * `/eos/settlements/<id>/attendance`: the last days of a leaver that no confirmed month has, reviewed before his settlement is
 * sent. For who manages settlements, and for who confirms attendance: he may not read the settlement, and no amount is here.
 */
export function AttendancePage({ id }: { id: string }) {
  const client = useApiClient();
  const load = useApiLoad(() => eosApi.attendance(client, id), [client, id]);
  if (load.state.status === 'loading') return <LoadingState lines={8} />;
  if (load.state.status === 'failed') return <ApiFailureState failure={load.state.failure} onRetry={load.reload} />;
  return <Review id={id} sheet={load.state.data} onChange={load.setData} onReload={load.reload} />;
}

/** The settlement goes on without days that a confirmed monthly sheet has by now: asking again takes them from there, for good. */
const allInSheet = (sheet: SettlementAttendance) => sheet.state === 'DISMISSED' && sheet.days_over && sheet.days.length === 0;

type Said = { text: string; tone: 'success' | 'warning' };

function Review({ id, sheet, onChange, onReload }: { id: string; sheet: SettlementAttendance; onChange: (now: SettlementAttendance) => void; onReload: () => void }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const { can } = usePermissions();
  const mayRead = can(PERMISSION.eosRead);
  const me = useMyEmployee();
  const mine = me.state.status === 'ready' ? me.state.data.employee_id : null;
  const [said, setSaid] = useState<Said | null>(null);
  const [dialog, setDialog] = useState<Act['kind'] | null>(null);
  const name = (sheet.employee && pick(sheet.employee.full_name_ar, sheet.employee.full_name_en)) || t('common.unknownEmployee');
  const pending = sheet.state === 'PENDING';
  const lastDay = dates.civil(sheet.last_working_day);
  const open = (kind: Act['kind']) => {
    setSaid(null);
    setDialog(kind);
  };
  const close = (next: Said | null, now?: SettlementAttendance) => {
    setDialog(null);
    setSaid(next);
    if (now) onChange(now);
  };
  return (
    <>
      <div className="mb-4 flex flex-wrap gap-x-6 gap-y-2 text-sm">
        {mayRead ? (
          <Link href={EOS_PATHS.settlement(id)} className="inline-block text-primary underline-offset-4 hover:underline">
            {t('attendance.back')}
          </Link>
        ) : null}
        {/* Whoever reaches this sheet, also one named by the pay group or handed to, may ask for the list: the server answers. */}
        <Link href={EOS_PATHS.sheets} className="inline-block text-primary underline-offset-4 hover:underline">
          {t('attendance.sheets.all')}
        </Link>
      </div>
      <PageHeader
        title={t('attendance.pageTitle', { name })}
        subtitle={<SheetBadge sheet={sheet} />}
        actions={
          <>
            {sheet.may_decide && pending ? (
              <>
                <Button type="button" className="max-md:h-11" disabled={!sheet.days_over} onClick={() => open('confirm')}>
                  <CalendarCheckIcon aria-hidden="true" />
                  {t('attendance.confirm.open')}
                </Button>
                <Button type="button" variant="outline" className="max-md:h-11" disabled={!sheet.days_over} onClick={() => open('dismiss')}>
                  <CalendarXIcon aria-hidden="true" />
                  {t('attendance.dismiss.open')}
                </Button>
              </>
            ) : null}
            {sheet.may_hand_over ? (
              <Button type="button" variant="outline" className="max-md:h-11" onClick={() => open('handOver')}>
                <UserRoundPlusIcon aria-hidden="true" />
                {t('attendance.handOver.open')}
              </Button>
            ) : null}
            {sheet.may_ask ? (
              <Button type="button" className="max-md:h-11" onClick={() => open('ask')}>
                <SendIcon aria-hidden="true" />
                {t(sheet.requests.length > 0 ? 'attendance.ask.again' : 'attendance.ask.open')}
              </Button>
            ) : null}
          </>
        }
      />
      {said ? <Notice text={said.text} tone={said.tone} /> : null}
      <div className="flex flex-col gap-4">
        {sheet.changed ? <InlineMessage tone="warning">{`${t('attendance.warning.ATTENDANCE_SHEET_CHANGED')}${sheet.may_ask ? ` ${t('attendance.askAgain')}` : ''}`}</InlineMessage> : null}
        {sheet.may_ask && allInSheet(sheet) ? <InlineMessage tone="info">{t('attendance.ask.allInSheet')}</InlineMessage> : null}
        {pending && !sheet.days_over ? <InlineMessage tone="info">{t('attendance.notOver', { date: lastDay })}</InlineMessage> : null}
        {pending && !sheet.may_decide && mine && sheet.requests[0]?.asked_by?.id === mine ? <InlineMessage tone="info">{t(sheet.requests[0].by_system ? 'attendance.youCaused' : 'attendance.youAsked')}</InlineMessage> : null}
        {sheet.no_reviewer ? <InlineMessage tone="warning">{t(sheet.may_hand_over ? 'attendance.noReviewer' : 'attendance.noReviewerAsk')}</InlineMessage> : null}
        <FactCard title={t('attendance.about')} note={<p className="text-sm text-muted-foreground">{t('attendance.noPay')}</p>}>
          <Fact label={t('attendance.employee')}>
            {name} {sheet.employee ? <bdi dir="ltr" className="font-mono text-xs text-muted-foreground">{sheet.employee.employee_code}</bdi> : null}
          </Fact>
          <Fact label={t('attendance.sheets.fact.kind')}>{t(`attendance.sheets.kind.${sheet.kind}`)}</Fact>
          <Fact label={t('attendance.sheets.fact.payGroup')}>{sheet.pay_group ? pick(sheet.pay_group.name_ar, sheet.pay_group.name_en ?? '') : null}</Fact>
          <Fact label={t('attendance.sheets.fact.from')}>{dates.civil(sheet.from)}</Fact>
          <Fact label={t('attendance.lastDay')}>{lastDay}</Fact>
          <Fact label={t('attendance.condition')}>{t(sheet.required ? 'attendance.required' : 'attendance.notRequired')}</Fact>
          {pending && sheet.waits_for.length > 0 ? <Fact label={t('attendance.waitsFor')}>{sheet.waits_for.map((one) => pick(one.full_name_ar, one.full_name_en)).join(t('attendance.and'))}</Fact> : null}
        </FactCard>
        {sheet.left_out ? (
          <section aria-labelledby="attendance-left-out" className="flex flex-col gap-2 rounded-card border border-border bg-card p-4">
            <h2 id="attendance-left-out" className="text-base font-semibold">
              {t('attendance.leftOut.title')}
            </h2>
            <LeftOut leftOut={sheet.left_out} />
          </section>
        ) : null}
        {sheet.waiting_requests.length > 0 ? <WaitingRequests sheet={sheet} /> : null}
        {sheet.days.length > 0 ? <Days days={sheet.days} totals={sheet.totals} /> : <EmptyState icon={CalendarCheckIcon} title={t('attendance.noDays')} description={t(sheet.days_over ? 'attendance.noDaysText' : 'attendance.noDaysYet')} />}
        {sheet.differences.length > 0 ? <Differences sheet={sheet} /> : null}
        {sheet.requests.length > 0 ? <Requests requests={sheet.requests} /> : null}
      </div>
      {dialog ? <ActDialog key={dialog} kind={dialog} id={id} sheet={sheet} name={name} mine={mine} onClose={close} onDoubt={onReload} /> : null}
    </>
  );
}

const MINUTES = ['planned', 'worked', 'late', 'early', 'short', 'excused', 'overtimeApproved', 'overtimeWaiting'] as const;
const COLUMNS = ['day', 'status', 'in', 'out', ...MINUTES, 'notes'] as const;
/** In the order of `MINUTES`; of one day or of all of them. */
const minutesOf = (of: LeaverDay | SheetTotals) => [of.planned_minutes, of.worked_minutes, of.late_minutes, of.early_leave_minutes, of.short_minutes, of.excused_minutes, of.overtime_approved_minutes, of.overtime_waiting_minutes];

/** His requests that wait and touch these days: decided first, they change the days. */
function WaitingRequests({ sheet }: { sheet: SettlementAttendance }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  return (
    <InlineMessage tone="warning">
      <p>{t('attendance.waiting.text')}</p>
      <ul className="list-disc ps-5">
        {sheet.waiting_requests.map((one) => {
          const words = `${t(`attendance.waiting.kind.${one.kind}`)}: ${one.from === one.to ? dates.civil(one.from) : t('openAttendance.days', { from: dates.civil(one.from), to: dates.civil(one.to) })}`;
          return (
            <li key={one.id}>
              {one.approval_request_id ? (
                <Link href={APPROVALS_PATHS.request(one.approval_request_id)} className="font-medium underline underline-offset-4">
                  {words}
                </Link>
              ) : (
                words
              )}
            </li>
          );
        })}
      </ul>
    </InlineMessage>
  );
}

/** Changed days of closed months: they are no days of this sheet, and deciding it leaves them as they are. */
function Differences({ sheet }: { sheet: SettlementAttendance }) {
  const { t } = useEosTranslation();
  const { t: words } = useSheetTranslation();
  const dates = useDateFormatters();
  const month = useMonthLabel();
  return (
    <section aria-labelledby="attendance-differences" className="flex flex-col gap-2 rounded-card border border-border bg-card p-4 text-sm">
      <h2 id="attendance-differences" className="text-base font-semibold">
        {t('attendance.differences.title', { number: sheet.differences.length })}
      </h2>
      <p className="text-muted-foreground">{t('attendance.differences.text')}</p>
      <ul className="flex flex-col divide-y divide-border">
        {sheet.differences.map((one) => (
          <li key={one.difference_id} className="flex flex-wrap gap-x-3 py-2">
            <span className="font-medium">{dates.civil(one.work_date)}</span>
            <span className="text-muted-foreground">{t('differences.sheetOf', { month: month(one.month) })}</span>
            <span>{words(`diff.cause.${one.cause}`, { defaultValue: words('diff.cause.other') })}</span>
            <span>{t(`differences.state.${one.state}`)}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Days({ days, totals }: { days: readonly LeaverDay[]; totals: SheetTotals }) {
  const { t } = useEosTranslation();
  const { t: sheet } = useSheetTranslation();
  const { t: time } = useTimeTranslation();
  const dates = useDateFormatters();
  const duration = useDuration();
  const caption = t('attendance.days', { number: days.length });
  return (
    <section aria-labelledby="attendance-days" className="flex flex-col gap-2">
      <h2 id="attendance-days" className="text-base font-semibold">
        {caption}
      </h2>
      <TableRegion label={caption}>
        <table className="w-full text-sm">
          <caption className="sr-only">{caption}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              {COLUMNS.map((key) => (
                <th key={key} scope="col" className={thClasses}>
                  {t(`attendance.col.${key}`)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {days.map((day) => (
              <tr key={day.work_date} className="border-t border-border">
                <th scope="row" className={cn(thClasses, 'align-top whitespace-nowrap')}>
                  {time(`weekday.${isoWeekday(day.work_date)}`)}
                  <span className="block text-xs font-normal text-muted-foreground">{dates.civil(day.work_date)}</span>
                </th>
                <td className={tdClasses}>
                  <DayStatusBadge day={{ status: day.day_status, late_minutes: day.late_minutes }} />
                  <NoDeductionNote day={{ status: day.day_status, late_minutes: day.late_minutes, early_leave_minutes: day.early_leave_minutes, missing_punch: day.items.some(({ type }) => type === 'MISSING_PUNCH'), deduction_exempt: day.deduction_exempt }} />
                </td>
                <td className={tdClasses}>
                  <Clock instant={day.check_in} />
                </td>
                <td className={tdClasses}>
                  <Clock instant={day.check_out} />
                </td>
                {minutesOf(day).map((value, index) => (
                  <td key={MINUTES[index]} className={cn(tdClasses, 'whitespace-nowrap')}>
                    <Minutes value={value} />
                  </td>
                ))}
                <td className={cn(tdClasses, 'min-w-32')}>
                  {day.items.length > 0 ? (
                    <ul>
                      {day.items.map((item) => (
                        <li key={item.type}>
                          {sheet(`type.${item.type}`)} <span className="text-xs text-muted-foreground">({t(`attendance.item.${item.state}`)})</span>
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <span className="text-muted-foreground">—</span>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
          {days.length > 1 ? (
            <tfoot className="border-t border-border font-medium">
              <tr>
                <th scope="row" className={thClasses}>
                  {t('attendance.total')}
                </th>
                <td className={tdClasses} colSpan={3}>
                  {totals.absent_days > 0 ? t('attendance.leftOut.absent', { number: totals.absent_days }) : null}
                </td>
                {minutesOf(totals).map((value, index) => (
                  <td key={MINUTES[index]} className={cn(tdClasses, 'whitespace-nowrap')}>
                    {value > 0 ? duration(value) : <span className="text-muted-foreground">—</span>}
                  </td>
                ))}
                <td className={tdClasses} />
              </tr>
            </tfoot>
          ) : null}
        </table>
      </TableRegion>
    </section>
  );
}

/** Dismissed before dismissing meant to go on without the days (T-0326): it was a rejection. */
const rejected = (one: SheetRequest) => one.state === 'DISMISSED' && one.day_count === null;

/** Every request and what became of it, the newest first. */
function Requests({ requests }: { requests: readonly SheetRequest[] }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const who = (one: SheetRequest['asked_by']) => (one ? pick(one.full_name_ar, one.full_name_en) : t('attendance.noRecord'));
  return (
    <section aria-labelledby="attendance-requests" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 text-sm">
      <h2 id="attendance-requests" className="text-base font-semibold">
        {t('attendance.history')}
      </h2>
      <ol className="flex flex-col gap-3">
        {requests.map((one) => (
          <li key={one.id} className="border-s-2 border-border ps-3">
            {one.decided_at && (one.state === 'CONFIRMED' || one.state === 'DISMISSED') ? (
              <p>
                <span className="font-medium">{t(`attendance.did.${rejected(one) ? 'REJECTED' : one.state}`)}</span> {who(one.decided_by)} · {dates.instant(one.decided_at)}
              </p>
            ) : null}
            {one.reason ? <p className="wrap-anywhere whitespace-pre-line">{t('attendance.because', { reason: one.reason })}</p> : null}
            {one.day_count !== null && one.last_day ? <p>{t(one.state === 'DISMISSED' ? 'attendance.leftOutDays' : 'attendance.confirmedDays', { number: one.day_count, date: dates.civil(one.last_day) })}</p> : null}
            {rejected(one) ? <p>{t('attendance.leftNothingOut')}</p> : null}
            {one.handed_to ? <p>{t('attendance.handedTo', { name: who(one.handed_to) })}</p> : null}
            <p className="text-muted-foreground">
              {one.by_system ? `${t('attendance.bySystem')}${one.asked_by ? ` ${t('attendance.becauseOf', { name: who(one.asked_by) })}` : ''}` : `${t('attendance.did.ASKED')} ${who(one.asked_by)}`} · {dates.instant(one.asked_at)}
            </p>
          </li>
        ))}
      </ol>
    </section>
  );
}

/**
 * One step of the review. Whatever is refused or not answered, how it stands is read again: a step that arrived is not sent
 * twice, and days that changed are shown before they are confirmed.
 */
function ActDialog({ kind, id, sheet, name, mine, onClose, onDoubt }: { kind: Act['kind']; id: string; sheet: SettlementAttendance; name: string; mine: string | null; onClose: (said: Said | null, now?: SettlementAttendance) => void; /** Left without knowing: the page is read anew. */ onDoubt: () => void }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const duration = useDuration();
  const overtime = overtimeOf(sheet.totals);
  const [text, setText] = useState('');
  /** He saw that the overtime of these days is not paid by the settlement. */
  const [leaves, setLeaves] = useState(false);
  const [unticked, setUnticked] = useState(false);
  const [person, setPerson] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [doubt, setDoubt] = useState<'unknown' | 'notSaved' | null>(null);

  function check(): Act | string {
    if (kind === 'dismiss') {
      const reason = text.trim();
      const size = [...reason].length;
      return size === 0 ? 'form.required' : size < REASON_MIN || size > REASON_MAX ? 'attendance.dismiss.length' : { kind, reason, leaveOvertime: overtime > 0 && leaves };
    }
    if (kind === 'handOver') return person ? { kind, to: person } : 'form.required';
    return { kind };
  }

  async function submit() {
    const act = check();
    setFailure(null);
    setDoubt(null);
    const open = kind === 'dismiss' && overtime > 0 && !leaves;
    setError(typeof act === 'string' ? act : null);
    setUnticked(open);
    if (typeof act === 'string' || open) return true;
    setSaving(true);
    const outcome = await callApi(() => eosApi.reviewAttendance(client, id, act, sheet.days_key));
    if (outcome.ok) {
      onClose({ text: t(`attendance.${kind}.done`), tone: 'success' }, outcome.data);
      return false;
    }
    const wrong = personRefusal(outcome.failure);
    const refused = refusalOf(outcome.failure);
    if (isUnsure(outcome.failure) || refused) {
      const now = await callApi(() => eosApi.attendance(client, id));
      setSaving(false);
      if (!now.ok) {
        if (refused) onClose({ text: t(`attendance.refused.${refused}`), tone: 'warning' });
        else setDoubt('unknown');
      } else if (isDone(act, sheet, now.data)) onClose({ text: t(`attendance.${kind}.done`), tone: 'success' }, now.data);
      else if (refused) onClose({ text: t(`attendance.refused.${refused}`), tone: 'warning' }, now.data);
      // The same days and the same request: it can be sent again from here.
      else if (now.data.days_key === sheet.days_key && now.data.requests[0]?.id === sheet.requests[0]?.id && now.data.state === sheet.state) setDoubt('notSaved');
      else onClose({ text: t('attendance.moved'), tone: 'warning' }, now.data);
      return false;
    }
    setSaving(false);
    if (wrong) setError(`attendance.person.${wrong}`);
    else if (outcome.failure.details.some(({ field }) => field === 'reason')) setError('attendance.dismiss.length');
    else {
      setFailure(outcome.failure);
      return false;
    }
    return true;
  }

  const lengths = { min: REASON_MIN, max: REASON_MAX };
  const fields: Partial<Record<Act['kind'], ReactNode>> = {
    dismiss: (
      <>
        <Field label={t('attendance.dismiss.reason')} hint={t('attendance.dismiss.hint', lengths)} required error={error ? t(error, lengths) : undefined}>
          {(control) => <textarea {...control} name="reason" rows={3} className={textareaClasses} value={text} onChange={(event) => setText(event.target.value)} />}
        </Field>
        {overtime > 0 ? (
          <div className="flex flex-col gap-2">
            <InlineMessage tone="warning">
              <p>{t('attendance.dismiss.overtime', { approved: duration(sheet.totals.overtime_approved_minutes), waiting: duration(sheet.totals.overtime_waiting_minutes) })}</p>
              <p>{`${t(`attendance.dismiss.overtimeBy.${sheet.attendance_source}`)} ${t('attendance.overtimeUnpaid.after')}`}</p>
            </InlineMessage>
            <label className="flex min-h-11 items-center gap-2 text-sm">
              <input
                type="checkbox"
                name="leave_overtime_unpaid"
                className="size-4 accent-primary"
                checked={leaves}
                aria-invalid={unticked}
                aria-describedby={unticked ? 'attendance-tick' : undefined}
                onChange={(event) => {
                  setLeaves(event.target.checked);
                  setUnticked(false);
                }}
              />
              {t('attendance.dismiss.tick')}
            </label>
            {unticked ? (
              <p id="attendance-tick" role="alert" className="text-sm text-danger-fg">
                {t('attendance.dismiss.tickNeeded')}
              </p>
            ) : null}
          </div>
        ) : null}
      </>
    ),
    handOver: (
      <Field label={t('attendance.handOver.to')} hint={t('attendance.handOver.hint')} required error={error ? t(error) : undefined}>
        {(control) => <PersonSelect control={control} directory={directory} value={person} without={[sheet.employee?.id ?? null, sheet.requests[0]?.asked_by?.id ?? null, mine]} name="person" placeholder={t('calc.pickEmployee')} onChange={setPerson} />}
      </Field>
    ),
  };
  return (
    <FormDialog
      title={t(`attendance.${kind}.title`, { name })}
      description={[t(`attendance.${kind}.text`), ...(kind === 'confirm' ? [t(`attendance.confirm.by.${sheet.attendance_source}`)] : kind === 'ask' && allInSheet(sheet) ? [t('attendance.ask.allInSheet')] : [])].join(' ')}
      saving={saving}
      failure={failure}
      denied={t('attendance.denied')}
      hasErrors={error !== null || unticked}
      onClose={() => {
        onClose(null);
        if (doubt === 'unknown') onDoubt();
      }}
      onSubmit={submit}
      submitLabel={t(`attendance.${kind}.submit`)}
    >
      {fields[kind] ?? null}
      {doubt ? (
        <InlineMessage tone="warning" role="alert">
          {t(`attendance.${doubt}`)}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
