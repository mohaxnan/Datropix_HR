import type { ApiClient } from '@datropix/api-client';
import { addDays } from '@datropix/date-utils';
import { type FormEvent, type ReactNode, type Ref, useCallback, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { TIME_PATHS } from '../paths';
import { useMonthLabel } from '../timeUi';
import { type Blocker, type SheetSummary, type WaitingSheet, confirmBlockers, isWithoutPunches, mayLeaveOut, refusedBlockers, summaryOf, waitingDifferencesOf, waitingSheetOf } from './confirmModel';
import { SHEET_MAX, sheetApi } from './sheetApi';
import { REASON_MAX, reasonProblem } from './sheetModel';
import { ownDays } from './sheetEntities';
import type { SheetEmployee, SheetKey, TimeSheet } from './sheetTypes';
import { SECTION, type SectionId, useSheet, useSheetText } from './sheetUi';
import { WaitingDifferences } from './WaitingDifferences';
import { useSheetTranslation } from './useSheetTranslation';

/** Beyond this many pages of people the totals are not added up in the browser (each page is computed live). */
const SUMMARY_PAGES = 10;

type Step =
  | { kind: 'loading' }
  | { kind: 'failed'; failure: ApiFailure }
  | { kind: 'blocked'; sheet: TimeSheet; blockers: readonly Blocker[]; note: string | null }
  | { kind: 'already'; sheet: TimeSheet }
  | { kind: 'ready'; sheet: TimeSheet; summary: SheetSummary | null; before: SheetSummary | null; note: string | null };

interface ReadOptions {
  /** The refusal that made us read again. */
  refusal?: { field: string; code: string; sheet?: WaitingSheet; readonly ids?: readonly string[] };
  /** The numbers the reader saw, when the server said that they changed. */
  before?: SheetSummary | null;
  changed?: boolean;
  note?: string;
}

/** Everybody's totals; null = too many people to add up here. */
async function readSummary(client: ApiClient, key: SheetKey): Promise<CallOutcome<SheetSummary | null>> {
  const rows: SheetEmployee[] = [];
  let cursor: string | undefined;
  for (let page = 0; page < SUMMARY_PAGES; page += 1) {
    const at = cursor;
    const outcome = await callApi(() => sheetApi.employees(client, key, { limit: SHEET_MAX, cursor: at }));
    if (!outcome.ok) return outcome;
    rows.push(...outcome.data.items);
    cursor = outcome.data.page.has_more ? (outcome.data.page.next_cursor ?? undefined) : undefined;
    if (!cursor) return { ok: true, data: summaryOf(rows) };
  }
  return { ok: true, data: null };
}

/**
 * «تأكيد الكشف»: reads the sheet again, then shows either what stops the confirmation (each reason with the
 * way to settle it) or the numbers that will be stored. Nothing is sent before the reader confirms those
 * numbers; when they changed meanwhile the server refuses, and the dialog shows was → is and asks again.
 */
export function ConfirmDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const text = useSheetText();
  const { sheetKey, goTo, changed } = useSheet();
  const { entity, group, month } = sheetKey;
  const [step, setStep] = useState<Step>({ kind: 'loading' });
  const [reason, setReason] = useState('');
  const [reasonError, setReasonError] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  /** The whole sheet is to be left out of pay, in place of confirming its numbers (T-0288). */
  const [leavingOut, setLeavingOut] = useState(false);
  const [opener] = useState(() => document.activeElement);
  const leaving = useRef(false);
  const live = useRef(true);
  const started = useRef(false);
  const titleRef = useRef<HTMLHeadingElement>(null);
  const reasonRef = useRef<HTMLInputElement>(null);
  const name = monthLabel(month);

  /** The sheet first, then the people: after a change between the two, the server refuses the older key. */
  const read = useCallback(
    async ({ refusal, before = null, changed: wasChanged = false, note = undefined }: ReadOptions = {}): Promise<void> => {
      setStep({ kind: 'loading' });
      const outcome = await callApi(() => sheetApi.get(client, { entity, group, month }));
      if (!live.current) return;
      if (!outcome.ok) {
        setStep({ kind: 'failed', failure: outcome.failure });
        return;
      }
      const sheet = outcome.data;
      if (sheet.status === 'CONFIRMED') {
        setStep({ kind: 'already', sheet });
        return;
      }
      const blockers = refusal ? refusedBlockers(sheet, today, refusal) : confirmBlockers(sheet, today);
      if (blockers.length > 0) {
        setStep({ kind: 'blocked', sheet, blockers, note: note ?? null });
        return;
      }
      const people = await readSummary(client, { entity, group, month });
      if (!live.current) return;
      if (!people.ok) {
        setStep({ kind: 'failed', failure: people.failure });
        return;
      }
      const moved = before !== null && people.data !== null && JSON.stringify(before) !== JSON.stringify(people.data);
      setStep({
        kind: 'ready',
        sheet,
        summary: people.data,
        before: moved ? before : null,
        note: note ?? (wasChanged ? t(moved || people.data === null ? 'confirm.changed' : 'confirm.changedSame') : null),
      });
    },
    [client, entity, group, month, today, t],
  );

  useEffect(() => {
    live.current = true;
    if (!started.current) {
      started.current = true;
      void read();
    }
    return () => {
      live.current = false;
    };
  }, [read]);

  // Another content in the same dialog: the focus goes to its title, so nobody is left on a button that is gone.
  useEffect(() => {
    if (step.kind !== 'loading') titleRef.current?.focus();
  }, [step, leavingOut]);

  async function confirm(event: FormEvent) {
    event.preventDefault();
    if (saving || (step.kind !== 'ready' && !(leavingOut && step.kind === 'blocked')) || step.sheet.facts_key === null) return;
    const withoutPunches = isWithoutPunches(step.sheet);
    const problem = withoutPunches || leavingOut ? reasonProblem(reason) : null;
    setReasonError(problem);
    setFailure(null);
    if (problem) {
      reasonRef.current?.focus();
      return;
    }
    setSaving(true);
    const body = { facts_key: step.sheet.facts_key, ...(leavingOut ? { left_out: true, reason: reason.trim() } : withoutPunches ? { without_effect: true, reason: reason.trim() } : {}) };
    const outcome = await callApi(() => sheetApi.confirm(client, sheetKey, body));
    if (!live.current) return;
    setSaving(false);
    if (outcome.ok) {
      onDone();
      return;
    }
    const refusal = outcome.failure.details[0];
    const before = step.kind === 'ready' ? step.summary : null;
    if (refusal) setLeavingOut(false);
    switch (refusal?.code) {
      case 'SHEET_CHANGED':
        changed('confirm');
        await read({ before, changed: true });
        break;
      // He stands on this sheet himself: his own days are not his to leave out.
      case 'OWN_RECORD':
      case 'HAS_PUNCHES':
      case 'PAYROLL_BUSY':
        changed('confirm');
        await read({ note: t(`confirm.refused.${refusal.code}`) });
        break;
      case 'ALREADY_CONFIRMED':
      case 'NOT_OVER':
      case 'ITEMS_OPEN':
      case 'OUT_OF_REACH':
        changed('confirm');
        await read({ refusal: { ...refusal, sheet: waitingSheetOf(outcome.failure.details), ids: waitingDifferencesOf(outcome.failure.details) }, before, changed: true });
        break;
      default:
        setFailure(outcome.failure);
    }
  }

  function jump(section: SectionId) {
    leaving.current = true;
    onClose();
    goTo(section);
  }

  function blockerText(blocker: Blocker, sheet: TimeSheet): string {
    switch (blocker.code) {
      case 'NOT_OVER':
        return t('confirm.block.NOT_OVER', { date: dates.civil(addDays(sheet.closes_on, 1)) });
      case 'DIFFERENCES':
      case 'MUST':
      case 'STOP':
        return t(`confirm.block.${blocker.code}`, { count: blocker.count });
      default:
        return t(`confirm.block.${blocker.code}`);
    }
  }

  function blockerLink(blocker: Blocker): ReactNode {
    const { code } = blocker;
    if (blocker.code === 'EARLIER' && blocker.sheet) {
      const { month: at, group: of } = blocker.sheet;
      return (
        <>
          <span>{t(of === group ? 'confirm.block.sheet' : of ? 'confirm.block.sheetGroup' : 'confirm.block.sheetEntity', { month: monthLabel(at) })}</span>
          <Button asChild size="sm" variant="outline" className="text-foreground max-sm:h-11">
            <Link href={TIME_PATHS.sheet(entity, at, of)}>{t('confirm.block.goSheet')}</Link>
          </Button>
        </>
      );
    }
    // EARLIER: the sheet shows none, so there is no list to lead to.
    if (code === 'NOT_OVER' || code === 'REACH' || code === 'EARLIER') return null;
    const differences = code === 'DIFFERENCES';
    return (
      <Button
        type="button"
        size="sm"
        variant="outline"
        className="text-foreground max-sm:h-11"
        onClick={() => jump(differences ? SECTION.differences : SECTION.decide)}
      >
        {t(differences ? 'confirm.block.goDifferences' : 'confirm.block.goItems')}
      </Button>
    );
  }

  const withoutEffect = step.kind === 'ready' && isWithoutPunches(step.sheet);
  const ofLeaving = leavingOut && (step.kind === 'ready' || step.kind === 'blocked') ? step.sheet : null;
  const title = ofLeaving
    ? t('confirm.leaveOut.title', { month: name })
    : step.kind === 'blocked'
      ? t('confirm.blockedTitle', { month: name })
      : step.kind === 'already'
        ? t('confirm.alreadyTitle', { month: name })
        : t('confirm.title', { month: name });
  let description: string | null = null;
  if (ofLeaving) description = t('confirm.leaveOut.about');
  else if (step.kind === 'loading') description = t('confirm.loading');
  else if (step.kind === 'blocked') description = t('confirm.blockedBody');
  else if (step.kind === 'ready') description = t(withoutEffect ? 'confirm.withoutEffectNote' : 'confirm.summary');
  else if (step.kind === 'already') {
    const { confirmed_by, confirmed_at } = step.sheet;
    const date = confirmed_at ? dates.instant(confirmed_at) : '';
    description = confirmed_by ? t('confirm.alreadyBy', { name: text.name(confirmed_by), date }) : t('confirm.alreadyAt', { date });
  }
  const note =
    (step.kind === 'ready' || step.kind === 'blocked') && step.note ? (
      <InlineMessage tone="warning" role="alert">
        {step.note}
      </InlineMessage>
    ) : null;

  const leaveOut =
    (step.kind === 'ready' || step.kind === 'blocked') && mayLeaveOut(step.sheet, step.kind === 'blocked' ? step.blockers : []) ? (
      <Button type="button" variant="link" className="self-start px-0 text-foreground underline max-sm:h-11" disabled={saving} onClick={() => setLeavingOut(true)}>
        {t('confirm.leaveOut.offer')}
      </Button>
    ) : null;

  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent
        closeLabel={t('panel.close')}
        {...(description ? {} : { 'aria-describedby': undefined })}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (!leaving.current && opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <DialogTitle ref={titleRef} tabIndex={-1} className="outline-none">
          {title}
        </DialogTitle>
        {description ? <DialogDescription role={step.kind === 'loading' ? 'status' : undefined}>{description}</DialogDescription> : null}
        {step.kind === 'failed' ? <SaveFailureMessage failure={step.failure} /> : null}
        {ofLeaving ? (
          <form noValidate className="flex flex-col gap-4" onSubmit={(event) => void confirm(event)}>
            {failure ? <SaveFailureMessage failure={failure} /> : null}
            <Summary sheet={ofLeaving} summary={null} before={null} numbers={false} />
            <InlineMessage tone="warning">{t('confirm.leaveOut.effect')}</InlineMessage>
            <ReasonField label={t('confirm.leaveOut.reason')} error={reasonError} value={reason} onChange={setReason} inputRef={reasonRef} />
            <DialogFooter>
              <Button type="button" variant="outline" disabled={saving} onClick={() => { setLeavingOut(false); setReasonError(null); setFailure(null); }}>
                {t('confirm.leaveOut.back')}
              </Button>
              <Button type="submit" variant="destructive" disabled={saving}>
                {saving ? t('act.saving') : t('confirm.leaveOut.button')}
              </Button>
            </DialogFooter>
          </form>
        ) : null}
        {!ofLeaving && step.kind === 'blocked' ? (
          <>
            {note}
            <ul className="flex flex-col gap-3">
              {step.blockers.map((blocker) => (
                <li
                  key={blocker.code}
                  className="flex flex-col items-start gap-2 rounded-input border border-warning-border bg-warning-bg px-4 py-3 text-sm text-warning-fg"
                >
                  {blockerText(blocker, step.sheet)}
                  {'ids' in blocker && blocker.ids ? <WaitingDifferences ids={blocker.ids} /> : null}
                  {blockerLink(blocker)}
                </li>
              ))}
            </ul>
            {leaveOut}
          </>
        ) : null}
        {ofLeaving ? null : step.kind === 'ready' ? (
          <form noValidate className="flex flex-col gap-4" onSubmit={(event) => void confirm(event)}>
            {failure ? <SaveFailureMessage failure={failure} /> : null}
            {note}
            <Summary sheet={step.sheet} summary={step.summary} before={step.before} numbers={!withoutEffect} />
            {withoutEffect ? (
              <ReasonField label={t('confirm.withoutEffectReason')} error={reasonError} value={reason} onChange={setReason} inputRef={reasonRef} />
            ) : null}
            <p className="text-sm">{t('confirm.after')}</p>
            <p className="text-sm font-medium">{t(`pay.note.${step.sheet.policy.attendance_source}`)}</p>
            {leaveOut}
            <DialogFooter>
              <Button type="button" variant="outline" disabled={saving} onClick={onClose}>
                {t('confirm.back')}
              </Button>
              <Button type="submit" disabled={saving}>
                {saving ? t('act.saving') : t(withoutEffect ? 'confirm.withoutEffect' : 'confirm.button')}
              </Button>
            </DialogFooter>
          </form>
        ) : (
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              {t('confirm.back')}
            </Button>
            {step.kind === 'failed' || (step.kind === 'blocked' && step.blockers.every(({ code }) => code === 'ITEMS' || code === 'EARLIER')) ? (
              <Button type="button" onClick={() => void read()}>
                {t('confirm.again')}
              </Button>
            ) : null}
          </DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}

function ReasonField({ label, error, value, onChange, inputRef }: { label: string; error: string | null; value: string; onChange: (value: string) => void; inputRef: Ref<HTMLInputElement> }) {
  const { t } = useSheetTranslation();
  return (
    <Field label={label} required hint={t('confirm.historyHint')} error={error ? t(error as 'form.reasonRequired') : undefined}>
      {(control) => <Input {...control} ref={inputRef} name="reason" autoComplete="off" maxLength={REASON_MAX} value={value} onChange={(event) => onChange(event.target.value)} />}
    </Field>
  );
}

type SummaryLine = {
  key: 'absent' | 'excused' | 'leave' | 'late' | 'early' | 'short' | 'missing' | 'exempt' | 'accepted' | 'refused' | 'excluded' | 'people';
  show: (from: SheetSummary) => string;
  count: (from: SheetSummary) => number;
  /** Shown at zero too. */
  always?: boolean;
};

/** The sheet in one look: which entity and month, how many people, the numbers, and what stays open. */
function Summary({
  sheet,
  summary,
  before,
  numbers,
}: {
  sheet: TimeSheet;
  summary: SheetSummary | null;
  /** The numbers the reader saw before they changed. */
  before: SheetSummary | null;
  numbers: boolean;
}) {
  const { t } = useSheetTranslation();
  const { entityName, sheetKey } = useSheet();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const text = useSheetText();
  const people = (count: number) => t('unit.employees', { count });
  const days = (count: number) => t('unit.days', { count });
  const withPeople = (value: string, count: number) => (count > 0 ? t('confirm.ofPeople', { value, people: people(count) }) : value);

  const lines: SummaryLine[] = [
    { key: 'people', show: (s) => people(s.people), count: (s) => s.people, always: true },
    { key: 'excluded', show: (s) => people(s.excluded), count: (s) => s.excluded },
  ];
  if (numbers) {
    lines.push(
      { key: 'absent', show: (s) => withPeople(days(s.absent_days), s.absent_people), count: (s) => s.absent_days, always: true },
      { key: 'excused', show: (s) => days(s.excused_days), count: (s) => s.excused_days },
      { key: 'leave', show: (s) => days(s.leave_days), count: (s) => s.leave_days },
      { key: 'late', show: (s) => text.duration(s.late_minutes), count: (s) => s.late_minutes },
      { key: 'early', show: (s) => text.duration(s.early_leave_minutes), count: (s) => s.early_leave_minutes },
      { key: 'short', show: (s) => text.duration(s.short_minutes), count: (s) => s.short_minutes },
      { key: 'missing', show: (s) => days(s.missing_punch_days), count: (s) => s.missing_punch_days },
      { key: 'exempt', show: (s) => days(s.deduction_exempt_days), count: (s) => s.deduction_exempt_days },
      {
        key: 'accepted',
        show: (s) => withPeople(text.duration(s.overtime_accepted_minutes), s.overtime_people),
        count: (s) => s.overtime_accepted_minutes,
        always: true,
      },
      { key: 'refused', show: (s) => text.duration(s.overtime_refused_minutes), count: (s) => s.overtime_refused_minutes },
    );
  }

  const rows: Array<{ key: string; label: string; value: string; was: string | null }> = [];
  if (entityName) rows.push({ key: 'entity', label: t('confirm.row.entity'), value: entityName, was: null });
  rows.push({ key: 'month', label: t('confirm.row.month'), value: monthLabel(sheetKey.month), was: null });
  const own = ownDays(sheet.month, sheet);
  if (own) rows.push({ key: 'days', label: t('confirm.row.days'), value: t('head.days', { from: dates.civil(own.from), to: dates.civil(own.to) }), was: null });
  if (!summary) rows.push({ key: 'people', label: t('confirm.row.people'), value: people(sheet.counts.employees), was: null });
  for (const line of summary ? lines : []) {
    const value = line.show(summary!);
    const was = before && line.show(before) !== value ? line.show(before) : null;
    if (line.always || was !== null || line.count(summary!) > 0) rows.push({ key: line.key, label: t(`confirm.row.${line.key}`), value, was });
  }
  if (sheet.differences.added > 0) {
    rows.push({ key: 'added', label: t('confirm.row.added'), value: String(sheet.differences.added), was: null });
  }

  return (
    <>
      <dl className="flex flex-col divide-y divide-border rounded-input border border-border text-sm">
        {rows.map((row) => (
          <div key={row.key} className="flex flex-wrap items-baseline justify-between gap-x-4 px-4 py-2">
            <dt className="text-muted-foreground">{row.label}</dt>
            <dd className="text-end font-medium">
              {row.value}
              {row.was === null ? null : <span className="block text-xs text-warning-fg">{t('confirm.was', { value: row.was })}</span>}
            </dd>
          </div>
        ))}
      </dl>
      {numbers && summary && summary.deduction_exempt_days > 0 ? <p className="text-sm">{t('people.exemptNote')}</p> : null}
      {summary || !numbers ? null : <InlineMessage tone="info">{t('confirm.large')}</InlineMessage>}
      {numbers && sheet.counts.open_items > 0 ? (
        <InlineMessage tone="warning">{t('confirm.left', { count: sheet.counts.open_items })}</InlineMessage>
      ) : null}
      {numbers && sheet.counts.excluded > 0 ? <p className="text-sm">{t('confirm.excludedNote')}</p> : null}
      {sheet.closes_on < sheet.to ? <p className="text-sm">{t('confirm.laterDays', { date: dates.civil(sheet.closes_on) })}</p> : null}
    </>
  );
}
