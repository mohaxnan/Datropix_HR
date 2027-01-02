import { CircleCheckIcon, CircleMinusIcon, ClockAlertIcon, type LucideIcon, TriangleAlertIcon } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useLocationSearch } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { toLatinDigits } from '@/lib/digits';
import { Badge, FormDialog, LoadMore, Ltr } from '@/modules/approvals/approvalsUi';
import { readDifference } from '../paths';
import { useMonthLabel } from '../timeUi';
import { acceptedMinutes } from './confirmModel';
import { sheetApi } from './sheetApi';
import { REASON_MAX, differenceProposal, reasonProblem } from './sheetModel';
import type { SheetDifference, SheetDifferenceAction, SheetDifferenceStatus } from './sheetTypes';
import { useFollowChanges, useSheet, useSheetAccess, useSheetList, useSheetText } from './sheetUi';
import { useSheetTranslation } from './useSheetTranslation';

const STATUSES: readonly SheetDifferenceStatus[] = ['PENDING', 'ADDED', 'IGNORED', 'SETTLED_OUTSIDE', 'VOID'];
const LOOK: Record<SheetDifferenceStatus, { tone: 'warning' | 'success' | 'muted'; icon: LucideIcon }> = {
  PENDING: { tone: 'warning', icon: ClockAlertIcon },
  ADDED: { tone: 'success', icon: CircleCheckIcon },
  IGNORED: { tone: 'muted', icon: CircleMinusIcon },
  SETTLED_OUTSIDE: { tone: 'success', icon: CircleCheckIcon },
  VOID: { tone: 'muted', icon: CircleMinusIcon },
};

/**
 * Days that changed after their sheet was confirmed. On an open sheet: those of earlier months, which must be
 * decided before it can be confirmed. On a confirmed one: its own. Each is decided alone, and finally.
 */
export function DifferencesSection() {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const { sheet, sheetKey, say, changed, openPerson } = useSheet();
  const { entity, group, month } = sheetKey;
  const { manages, isOwner } = useSheetAccess();
  const monthLabel = useMonthLabel();
  const text = useSheetText();
  const rootRef = useRef<HTMLDivElement>(null);
  const [status, setStatus] = useState<SheetDifferenceStatus>('PENDING');
  const [dialog, setDialog] = useState<{ item: SheetDifference; action: SheetDifferenceAction } | null>(null);
  const own = sheet.status === 'CONFIRMED';

  const list = useSheetList<SheetDifference>(
    (page) => sheetApi.differences(client, entity, { status, month: own ? month : undefined, ...page }),
    [client, entity, month, own, status],
  );
  const { refresh, loadMore } = list;
  useFollowChanges('differences', refresh);
  // Oldest day first: on an open sheet the days of later months come last and belong to another sheet.
  const rows = list.state.status === 'ready' ? list.state.rows.filter((row) => (own ? (row.pay_group_id ?? null) === group : row.month < month)) : [];
  /** The server lists the earlier days of the whole legal entity, without saying on which open sheet each waits. */
  const mixed = !own && (group !== null || rows.some((row) => row.pay_group_id));

  const focusRow = useCallback((id: string | null) => {
    window.setTimeout(() => {
      const root = rootRef.current;
      const row = id ? root?.querySelector<HTMLElement>(`[data-difference="${id}"]`) : null;
      (row?.querySelector<HTMLElement>('button') ?? root)?.focus();
    }, 0);
  }, []);

  // A link leads to one of them (T-0293): its line gets the focus once, also when it is further down the list.
  const wanted = readDifference(useLocationSearch());
  const shown = useRef<string | null>(null);
  const ready = list.state.status === 'ready' ? list.state : null;
  useEffect(() => {
    if (!wanted || !ready || shown.current === wanted || list.more.busy || list.more.failure) return;
    if (!ready.rows.some((row) => row.id === wanted) && ready.cursor !== null) return void loadMore();
    shown.current = wanted;
    focusRow(wanted);
  }, [wanted, ready, list.more, loadMore, focusRow]);

  /** Decided, or found decided: the row leaves the list and the counts are read again. */
  function settled(item: SheetDifference, message: { tone: 'success' | 'warning'; text: string }) {
    const index = rows.findIndex((row) => row.id === item.id);
    const next = rows[index + 1] ?? rows[index - 1] ?? null;
    setDialog(null);
    say(message);
    void refresh().then(() => focusRow(next?.id ?? null));
    changed('differences');
  }

  return (
    <div ref={rootRef} tabIndex={-1} className="flex flex-col gap-4 outline-none">
      <p className="text-sm text-muted-foreground">{t('diff.note')}</p>
      {mixed && <p className="text-sm text-muted-foreground">{t('diff.mixed')}</p>}
      <Field label={t('filter.state')} className="w-full sm:w-56">
        {(control) => (
          <Select {...control} value={status} onChange={(event) => setStatus(event.target.value as SheetDifferenceStatus)}>
            {STATUSES.map((code) => (
              <option key={code} value={code}>
                {t(`diff.status.${code}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {list.state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : (
        <>
          {rows.length === 0 ? (
            <p className="text-sm">{t('diff.none')}</p>
          ) : (
            <ul aria-label={t(own ? 'group.since' : 'group.differences')} className="rounded-card border border-border bg-card">
              {rows.map((item) => (
                <DifferenceRow
                  key={item.id}
                  item={item}
                  canDecide={manages}
                  isOwner={isOwner}
                  onOpen={() => openPerson(item.employee)}
                  showOpen={own}
                  onAct={(action) => setDialog({ item, action })}
                />
              ))}
            </ul>
          )}
          <LoadMore hasMore={list.state.cursor !== null} loading={list.more.busy} failure={list.more.failure} onClick={() => void list.loadMore()} />
        </>
      )}
      {dialog ? (
        <DifferenceDialog
          key={dialog.item.id}
          item={dialog.item}
          action={dialog.action}
          onClose={() => {
            setDialog(null);
            focusRow(dialog.item.id);
          }}
          onGone={(code) => settled(dialog.item, { tone: 'warning', text: t(code === 'ALREADY_DECIDED' || code === 'SHEET_REOPENED' ? `diff.refusal.${code}` : 'diff.gone') })}
          onSaved={(saved) => {
            const salary = saved.added_to_month ?? dialog.item.target_month;
            settled(dialog.item, {
              tone: 'success',
              text: t(`diff.saved.${dialog.action}`, { subject: text.subject(dialog.item), month: salary ? monthLabel(salary) : '' }),
            });
          }}
        />
      ) : null}
    </div>
  );
}

function DifferenceRow({
  item,
  canDecide,
  isOwner,
  showOpen,
  onOpen,
  onAct,
}: {
  item: SheetDifference;
  canDecide: boolean;
  /** The account owner may settle his own day (spec §2). */
  isOwner: boolean;
  /** The side panel is about the sheet on screen, so only its own days open it. */
  showOpen: boolean;
  onOpen: () => void;
  onAct: (action: SheetDifferenceAction) => void;
}) {
  const { t } = useSheetTranslation();
  const text = useSheetText();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const look = LOOK[item.status] ?? LOOK.VOID;
  const subject = text.subject(item);
  const pending = item.status === 'PENDING';
  const actions: SheetDifferenceAction[] = [...(item.target_month ? (['ADD'] as const) : []), 'IGNORE', 'SETTLE_OUTSIDE'];
  const label = (action: SheetDifferenceAction) =>
    action === 'ADD' ? t('diff.act.ADD', { month: item.target_month ? monthLabel(item.target_month) : '' }) : t(`diff.act.${action}`);
  return (
    <li data-difference={item.id} className="flex scroll-mb-32 scroll-mt-24 flex-col gap-3 border-t border-border px-4 py-3 first:border-t-0">
      <div className="flex min-w-0 flex-col gap-1 text-sm">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          {showOpen ? (
            <Button
              type="button"
              variant="link"
              className="h-auto whitespace-normal px-0 text-start font-semibold"
              aria-label={t('people.open', { name: text.name(item.employee) })}
              onClick={onOpen}
            >
              {text.name(item.employee)}
            </Button>
          ) : (
            <span className="font-semibold">{text.name(item.employee)}</span>
          )}
          <Ltr>{item.employee.employee_code}</Ltr>
          <span>{text.day(item.work_date)}</span>
          <Badge tone={look.tone} icon={look.icon}>
            {t(`diff.status.${item.status}`)}
          </Badge>
          {item.against_employee ? (
            <Badge tone="warning" icon={TriangleAlertIcon}>
              {t('diff.against')}
            </Badge>
          ) : null}
        </div>
        <p>{t('diff.was', { value: text.dayValue(item.before) })}</p>
        <p className="font-medium">{t('diff.now', { value: text.dayValue(item.after) })}</p>
        <p className="text-xs text-muted-foreground">{t(`diff.cause.${item.cause}`, { defaultValue: t('diff.cause.other') })}</p>
        {item.added_to_month ? <p className="text-xs text-muted-foreground">{t('diff.addedTo', { month: monthLabel(item.added_to_month) })}</p> : null}
        {item.status === 'VOID' ? <p className="text-xs text-muted-foreground">{t('diff.voidNote')}</p> : null}
        {item.decided_at ? (
          <p className="text-xs text-muted-foreground">
            {text.decidedBy(item.decided_by, item.employee, dates.instant(item.decided_at))}
          </p>
        ) : null}
        {item.reason ? <p className="break-words text-xs text-muted-foreground">{t('row.reason', { reason: item.reason })}</p> : null}
      </div>
      {!pending || !canDecide ? null : item.own_record && !isOwner ? (
        <p className="text-xs text-muted-foreground">{t('diff.own')}</p>
      ) : (
        <>
          {item.own_record ? <p className="text-xs text-muted-foreground">{t('own.owner')}</p> : null}
          {item.target_month ? null : <p className="text-xs text-warning-fg">{t('diff.noTarget')}</p>}
          <div className="flex flex-wrap gap-2">
            {actions.map((action) => (
              <Button
                key={action}
                type="button"
                size="sm"
                className="h-auto min-h-(--control-height) whitespace-normal max-sm:min-h-11"
                variant={action === 'ADD' && !item.against_employee ? 'default' : 'outline'}
                aria-label={t('act.for', { action: label(action), subject })}
                onClick={() => onAct(action)}
              >
                {label(action)}
              </Button>
            ))}
          </div>
        </>
      )}
    </li>
  );
}

const REFUSALS = ['OWN_RECORD', 'IN_SETTLEMENT', 'NO_OPEN_SHEET', 'NOT_ON_SHEET', 'RECOVERY_OFF', 'PAYROLL_BUSY', 'OUT_OF_REACH'] as const;

/** One decision on one difference: what it means, the reason, and the part of the overtime that is accepted. */
function DifferenceDialog({
  item: opened,
  action,
  onSaved,
  onGone,
  onClose,
}: {
  item: SheetDifference;
  action: SheetDifferenceAction;
  onSaved: (saved: SheetDifference) => void;
  /** It no longer waits: somebody decided it, its sheet was reopened, or the day went back to what it was. */
  onGone: (code: string) => void;
  onClose: () => void;
}) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const text = useSheetText();
  const monthLabel = useMonthLabel();
  const [item, setItem] = useState(opened);
  const [changedMeanwhile, setChangedMeanwhile] = useState(false);
  const waiting = action === 'ADD' ? item.after.overtime_waiting_minutes : 0;
  const requested = item.after.overtime_requested_minutes ?? null;
  const proposal = differenceProposal(item.after);
  // With an approved request behind it, its proposal is where HR starts (T-0207).
  const [minutes, setMinutes] = useState(waiting > 0 && requested !== null ? String(proposal) : '');
  const [reason, setReason] = useState('');
  const [errors, setErrors] = useState<{ minutes?: string; reason?: string }>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  // T-0231: HR chooses the salary when more than one may take it; the earliest is chosen beforehand.
  const choices = action === 'ADD' ? (item.open_months ?? []) : [];
  const [salaryMonth, setSalaryMonth] = useState(item.target_month ?? '');
  const [monthGone, setMonthGone] = useState(false);
  const chosen = choices.includes(salaryMonth) ? salaryMonth : (item.target_month ?? '');
  const month = chosen ? monthLabel(chosen) : '';
  const label = action === 'ADD' ? t('diff.act.ADD', { month }) : t(`diff.act.${action}`);
  const typed = waiting > 0 ? acceptedMinutes(minutes, waiting) : null;
  // Only the proposal is accepted without a reason.
  const reasonNeeded = action !== 'ADD' || (typed !== null && typed !== proposal);

  async function submit(): Promise<boolean> {
    const accepted = typed;
    const part = waiting > 0 && accepted !== null && accepted !== proposal;
    const needed = action !== 'ADD' || part;
    const problem = needed || reason.trim() !== '' ? reasonProblem(reason) : null;
    const found = {
      ...(waiting > 0 && accepted === null ? { minutes: t('diff.minutesRange', { n: waiting }) } : {}),
      ...(problem
        ? { reason: part && reason.trim() === '' ? t(accepted! > proposal ? 'diff.reasonMore' : 'diff.reasonPart') : t(problem as 'form.reasonRequired') }
        : {}),
    };
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      sheetApi.decideDifference(client, item.id, {
        action,
        facts_key: item.facts_key,
        ...(accepted !== null ? { accepted_minutes: accepted } : {}),
        ...(reason.trim() ? { reason: reason.trim() } : {}),
        ...(choices.length > 1 && chosen ? { salary_month: chosen } : {}),
      }),
    );
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const code = outcome.failure.details[0]?.code;
    if (code === 'MONTH_NOT_OPEN') {
      // That salary cannot take it any more: the months are read again and HR chooses once more.
      const fresh = await callApi(() => sheetApi.difference(client, item.id));
      setSaving(false);
      if (fresh.ok && fresh.data.status === 'PENDING') {
        setItem(fresh.data);
        setSalaryMonth(fresh.data.target_month ?? '');
        setMonthGone(true);
      } else if (fresh.ok) onGone('ALREADY_DECIDED');
      else if (fresh.failure.code === 'NOT_FOUND') onGone('NOT_FOUND');
      else setFailure(outcome.failure);
      return false;
    }
    if (code === 'ALREADY_DECIDED' || code === 'SHEET_REOPENED' || outcome.failure.code === 'NOT_FOUND') {
      onGone(code ?? 'NOT_FOUND');
      return false;
    }
    if (code === 'DAY_CHANGED') {
      const fresh = await callApi(() => sheetApi.difference(client, item.id));
      setSaving(false);
      if (fresh.ok && fresh.data.status === 'PENDING') {
        setItem(fresh.data);
        setMinutes('');
        setChangedMeanwhile(true);
      } else if (fresh.ok) onGone(fresh.data.status === 'VOID' ? code : 'ALREADY_DECIDED');
      else if (fresh.failure.code === 'NOT_FOUND') onGone('NOT_FOUND');
      else setFailure(outcome.failure);
      return false;
    }
    setSaving(false);
    setFailure(outcome.failure);
    return false;
  }

  const refusal = REFUSALS.find((known) => known === failure?.details[0]?.code);
  return (
    <FormDialog
      title={t('act.for', { action: label, subject: text.subject(item) })}
      description={t(`diff.help.${action}`, { month })}
      saving={saving}
      failure={refusal ? null : failure}
      hasErrors={Boolean(errors.minutes ?? errors.reason)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={label}
    >
      {changedMeanwhile ? (
        <InlineMessage tone="warning" role="alert">
          {t('diff.changedWhileOpen', { value: text.dayValue(item.after) })}
        </InlineMessage>
      ) : null}
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {t(`diff.refusal.${refusal}`)}
        </InlineMessage>
      ) : null}
      <div className="rounded-input border border-border px-4 py-3 text-sm">
        <p>{t('diff.was', { value: text.dayValue(item.before) })}</p>
        <p className="font-medium">{t('diff.now', { value: text.dayValue(item.after) })}</p>
      </div>
      {item.own_record ? <InlineMessage tone="warning">{t('own.owner')}</InlineMessage> : null}
      {monthGone ? (
        <InlineMessage tone="warning" role="alert">
          {t('diff.monthGone')}
        </InlineMessage>
      ) : null}
      {choices.length > 1 ? (
        <Field label={t('diff.salaryMonth')} required hint={t('diff.salaryMonthHint')}>
          {(control) => (
            <Select {...control} name="salary_month" value={chosen} onChange={(event) => setSalaryMonth(event.target.value)}>
              {choices.map((one) => (
                <option key={one} value={one}>
                  {monthLabel(one)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      {action === 'ADD' && item.against_employee ? <InlineMessage tone="warning">{t('diff.againstNote')}</InlineMessage> : null}
      {waiting > 0 ? (
        <Field
          label={t('diff.minutes')}
          required
          hint={requested !== null ? t('diff.minutesHintRequest', { n: waiting, requested, proposal }) : t('diff.minutesHint', { n: waiting })}
          error={errors.minutes}
        >
          {(control) => (
            <Input
              {...control}
              name="minutes"
              inputMode="numeric"
              dir="ltr"
              autoComplete="off"
              className="max-w-40"
              value={minutes}
              onChange={(event) => setMinutes(toLatinDigits(event.target.value).trim())}
            />
          )}
        </Field>
      ) : null}
      <Field label={t('reason.label')} required={reasonNeeded} hint={t('diff.reasonHint')} error={errors.reason}>
        {(control) => (
          <Input {...control} name="reason" autoComplete="off" maxLength={REASON_MAX} value={reason} onChange={(event) => setReason(event.target.value)} />
        )}
      </Field>
      <p className="text-xs text-muted-foreground">{t('diff.final')}</p>
    </FormDialog>
  );
}
