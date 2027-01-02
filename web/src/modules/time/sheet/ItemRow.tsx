import { ChevronDownIcon, InfoIcon, TriangleAlertIcon } from 'lucide-react';
import { memo } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { Ltr } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { ClockRange } from '../timeUi';
import { type ActionCode, REFUSAL_CODES, actionsOf, costsNothing, hasMinutes, isBulkRow, itemKey, offerDiffers, offeredOf, opinionsFor } from './sheetModel';
import type { SheetEmployee, SheetItem, SheetOpinionCode } from './sheetTypes';
import { useSheetAccess, useSheetText } from './sheetUi';
import type { RowNote } from './useItemActions';
import { useSheetTranslation } from './useSheetTranslation';

type Run = (action: ActionCode | 'OPINION', item: SheetItem) => void;

interface ItemActionsProps {
  item: SheetItem;
  busy: boolean;
  /** The row no longer waits for a decision: shown until the list is read again. */
  gone: boolean;
  run: Run;
  giveOpinion: (item: SheetItem, opinion: SheetOpinionCode) => void;
}

/** The one main action of a row and «خيارات أخرى»; for a manager his two answers. */
function ItemActions({ item, busy, gone, run, giveOpinion }: ItemActionsProps) {
  const { t } = useSheetTranslation();
  const { canDecide, canReview, isOwner, rights } = useSheetAccess();
  const text = useSheetText();
  const subject = text.subject(item);

  if (gone) return null;
  if (item.own_record && (canReview || (canDecide && !isOwner))) {
    return <p className="max-w-xs text-xs text-muted-foreground">{t('own.row')}</p>;
  }
  if (canReview) {
    const answers = item.state === 'OPEN' ? opinionsFor(item) : null;
    if (!answers) return null;
    return (
      <div role="group" aria-label={t('opinion.group', { subject })} className="flex flex-wrap items-center gap-2">
        {answers.map((answer, index) => (
          <Button
            key={answer}
            type="button"
            size="sm"
            className="max-sm:h-11"
            variant={item.opinion?.opinion === answer ? 'secondary' : 'outline'}
            aria-pressed={item.opinion?.opinion === answer}
            data-main={index === 0 ? '' : undefined}
            disabled={busy}
            onClick={() => giveOpinion(item, answer)}
          >
            {t(`opinion.${answer}`)}
          </Button>
        ))}
        <Button
          type="button"
          size="sm"
          variant="ghost"
          className="max-sm:h-11"
          disabled={busy}
          aria-label={t('act.for', { action: t(item.opinion?.note ? 'opinion.editNote' : 'opinion.addNote'), subject })}
          onClick={() => run('OPINION', item)}
        >
          {t(item.opinion?.note ? 'opinion.editNote' : 'opinion.addNote')}
        </Button>
      </div>
    );
  }
  if (!canDecide) return null;
  const [main, ...others] = actionsOf(item, rights);
  if (!main) return null;
  // With an approved request "accept" takes the offer, so the button names it (T-0207).
  const label = (action: ActionCode) =>
    action === 'ACCEPT' && offerDiffers(item) ? t('act.ACCEPT_OFFER', { value: text.duration(offeredOf(item)) }) : t(`act.${action}`);
  return (
    <div className="flex flex-wrap items-center gap-2">
      {item.own_record ? <p className="w-full text-xs text-muted-foreground">{t('own.owner')}</p> : null}
      <Button
        type="button"
        size="sm"
        className="max-sm:h-11"
        variant={main === 'UNDO' || item.type === 'POLICY' || item.state === 'SETTLED' ? 'outline' : 'default'}
        data-main=""
        disabled={busy}
        aria-label={t('act.for', { action: label(main), subject })}
        onClick={() => run(main, item)}
      >
        {busy ? t('act.saving') : label(main)}
      </Button>
      {others.length > 0 ? (
        // Not modal: its items open dialogs, which take the focus themselves.
        <DropdownMenu modal={false}>
          <DropdownMenuTrigger asChild>
            <Button
              type="button"
              size="sm"
              variant="ghost"
              className="max-sm:h-11"
              disabled={busy}
              aria-label={t('act.for', { action: t('act.other'), subject })}
            >
              {t('act.other')}
              <ChevronDownIcon aria-hidden="true" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            {others.map((action) => (
              <DropdownMenuItem key={action} className="max-sm:min-h-11" onSelect={() => run(action, item)}>
                {label(action)}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      ) : null}
    </div>
  );
}

/** What is known about the day: overtime, correction, the manager's answer, the decision, the effect. */
function ItemDetails({ item }: { item: SheetItem }) {
  const { t } = useSheetTranslation();
  const { canReview } = useSheetAccess();
  const text = useSheetText();
  const dates = useDateFormatters();
  const lines: string[] = [];
  const { overtime, correction, opinion, decision } = item;
  if (overtime) {
    const kind = item.day_status === 'HOLIDAY' ? 'row.holiday' : item.day_status === 'WEEKEND' ? 'row.restDay' : 'row.normalDay';
    lines.push(
      [
        t(kind),
        ...(overtime.accepted_by_pattern ? [t('row.byPattern')] : []),
        t('row.year', { value: text.duration(overtime.accepted_this_year_minutes) }),
        ...(overtime.over_cap_minutes > 0 ? [t('row.overCap', { value: text.duration(overtime.over_cap_minutes) })] : []),
      ].join(' · '),
    );
  }
  if (correction) lines.push(`${t('row.asked')} ${text.times(correction.check_in_at, correction.check_out_at).join(' · ')}`);
  // The manager sees his own answer on the buttons.
  if (opinion && !canReview) lines.push(t('row.opinion', { value: t(`opinion.${opinion.opinion}`) }));
  if (opinion?.note) lines.push(t('row.opinionNote', { note: opinion.note }));
  if (costsNothing(item)) lines.push(t('effect.exempt'));
  else if (item.type === 'POLICY') {
    const effect =
      item.state === 'DECIDED'
        ? t('effect.waived')
        : !hasMinutes(item)
          ? t('effect.excused')
        : item.deducted_minutes > 0
          ? t('effect.minutes', { minutes: text.duration(item.deducted_minutes) })
          : t('effect.none');
    lines.push(`${t('row.effect')}: ${effect}`);
  }
  if (decision) {
    const date = dates.instant(decision.decided_at);
    lines.push(t('row.decision', { value: text.decision(item) }));
    lines.push(text.decidedBy(decision.decided_by, item.employee, date));
    if (decision.reason) lines.push(t('row.reason', { reason: decision.reason }));
  }
  return (
    <>
      {lines.map((line) => (
        <p key={line} className="text-xs text-muted-foreground">
          {line}
        </p>
      ))}
    </>
  );
}

/**
 * The short absences of the day beside what the clock recorded (T-0207): the approved hours, the punches, and
 * how many minutes the approval really covered. The way to the request is always there.
 */
function ItemShortAbsences({ item }: { item: SheetItem }) {
  const { t } = useSheetTranslation();
  const { isConfirmed } = useSheetAccess();
  const text = useSheetText();
  const absences = item.short_absences ?? [];
  const covered = item.excused_minutes ?? 0;
  if (absences.length === 0 && covered === 0) return null;
  const approved = absences.some((absence) => absence.status === 'APPROVED');
  const punches = text.times(item.check_in, item.check_out).join(' · ') || t('short.noPunch');
  const nothing = isConfirmed ? 'confirmed' : item.day_status === 'ABSENT' ? 'absent' : item.type === 'MISSING_PUNCH' ? 'missing' : 'none';
  return (
    <div className="flex flex-col gap-1 border-s-2 border-border ps-3 text-xs">
      {absences.map((absence) => (
        <p key={absence.id} className="flex flex-wrap items-center gap-x-2">
          <span>
            {t(absence.status === 'APPROVED' ? 'short.approved' : 'short.pending')} <ClockRange from={absence.starts_at} to={absence.ends_at} />
          </span>
          {absence.approval_request_id ? (
            <Link
              href={APPROVALS_PATHS.request(absence.approval_request_id)}
              className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0"
              aria-label={t('act.for', { action: t('short.open'), subject: text.subject(item) })}
            >
              {t('short.open')}
            </Link>
          ) : null}
        </p>
      ))}
      {approved ? <p>{t('short.punches', { value: punches })}</p> : null}
      {covered > 0 ? (
        <p className="font-medium">{t('short.covered', { value: text.duration(covered) })}</p>
      ) : approved ? (
        <p className="text-muted-foreground">{t(`short.nothing.${nothing}`)}</p>
      ) : null}
    </div>
  );
}

const REQUEST_WORDS = { PENDING: 'ot.request.pending', APPROVED: 'ot.request.approved', REJECTED: 'ot.request.rejected' } as const;

/**
 * The overtime requests of the day beside the worked minutes (T-0207 slice 2): what was asked, its state, the
 * way to it, and what the sheet offers. A refused one stays in sight; the decision is still HR's.
 */
function ItemOvertimeRequests({ item }: { item: SheetItem }) {
  const { t } = useSheetTranslation();
  const text = useSheetText();
  const requests = (item.overtime_requests ?? []).filter(
    (request): request is typeof request & { status: keyof typeof REQUEST_WORDS } => request.status in REQUEST_WORDS,
  );
  const requested = item.overtime?.requested_minutes ?? null;
  if (requests.length === 0 && requested === null) return null;
  const worked = item.overtime?.minutes ?? 0;
  const offered = offeredOf(item);
  return (
    <div className="flex flex-col gap-1 border-s-2 border-border ps-3 text-xs">
      {requests.map((request) => (
        <p key={request.id} className="flex flex-wrap items-center gap-x-2">
          <span>{t(REQUEST_WORDS[request.status], { value: text.duration(request.minutes) })}</span>
          {request.approval_request_id ? (
            <Link
              href={APPROVALS_PATHS.request(request.approval_request_id)}
              className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0"
              aria-label={t('act.for', { action: t('ot.request.open'), subject: text.subject(item) })}
            >
              {t('ot.request.open')}
            </Link>
          ) : null}
        </p>
      ))}
      {item.overtime && requested !== null ? (
        <>
          <p>{t('ot.request.sideBySide', { worked: text.duration(worked), requested: text.duration(requested) })}</p>
          <p className="font-medium">{t('ot.request.offered', { value: text.duration(offered) })}</p>
          {worked > requested ? <p className="text-muted-foreground">{t('ot.request.more', { value: text.duration(worked - requested) })}</p> : null}
        </>
      ) : null}
      {requests.some((request) => request.status === 'REJECTED') && requested === null ? (
        <p className="text-muted-foreground">{t('ot.request.rejectedNote')}</p>
      ) : null}
    </div>
  );
}

function ItemWarning({ item, note }: { item: SheetItem; note: RowNote | undefined }) {
  const { t } = useSheetTranslation();
  if (!note && !item.day_changed) return null;
  const refusal = note ? (REFUSAL_CODES.has(note.code) ? t(`refused.${note.code as 'OWN_RECORD'}`) : t('refused.other')) : null;
  const Icon = note?.gone ? InfoIcon : TriangleAlertIcon;
  return (
    <p
      role={note ? 'alert' : undefined}
      className={cn('flex items-start gap-1.5 text-xs font-medium', note?.gone ? 'text-info-fg' : 'text-warning-fg')}
    >
      <Icon className="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
      <span>
        {refusal ?? t('changed.day')}
        {note?.action && note.code === 'DAY_CHANGED' && !note.gone ? ` ${t('refused.chosen', { action: t(`act.${note.action}`) })}` : null}
      </span>
    </p>
  );
}

export interface ItemRowProps extends Omit<ItemActionsProps, 'gone'> {
  note: RowNote | undefined;
  /** undefined = this list has no bulk selection. */
  selected?: boolean;
  onSelect?: (item: SheetItem, selected: boolean) => void;
  /** undefined inside the side panel, which is about one person. */
  onOpenPerson?: (employee: SheetEmployee['employee']) => void;
}

/** One row of the sheet. A list item, not a table row: it reads the same on a phone and on a wide screen. */
export const ItemRow = memo(function ItemRow({ item, note, selected, onSelect, onOpenPerson, ...actions }: ItemRowProps) {
  const { t } = useSheetTranslation();
  const text = useSheetText();
  const subject = text.subject(item);
  return (
    <li
      data-row={itemKey(item)}
      className="flex scroll-mb-32 scroll-mt-24 flex-col gap-3 border-t border-border px-4 py-3 first:border-t-0 sm:flex-row sm:items-start"
    >
      <div className="flex min-w-0 grow items-start gap-3">
        {onSelect ? (
          <label className="-m-3 flex shrink-0 p-3.5">
            <input
              type="checkbox"
              className="size-4 accent-primary"
              checked={selected ?? false}
              disabled={!isBulkRow(item)}
              aria-label={t('bulk.pick', { subject })}
              onChange={(event) => onSelect(item, event.target.checked)}
            />
          </label>
        ) : null}
        <div className="flex min-w-0 flex-col gap-1">
          <p className="flex flex-wrap items-baseline gap-x-3 gap-y-0.5 text-sm">
            {onOpenPerson ? (
              <>
                <Button
                  type="button"
                  variant="link"
                  className="h-auto whitespace-normal px-0 text-start font-semibold"
                  aria-label={t('people.open', { name: text.name(item.employee) })}
                  onClick={() => onOpenPerson(item.employee)}
                >
                  {text.name(item.employee)}
                </Button>
                <Ltr>{item.employee.employee_code}</Ltr>
              </>
            ) : null}
            <span className={onOpenPerson ? undefined : 'font-semibold'}>{text.day(item.work_date)}</span>
          </p>
          <p className="text-sm">{text.facts(item)}</p>
          <ItemDetails item={item} />
          <ItemShortAbsences item={item} />
          {item.type === 'OVERTIME' ? <ItemOvertimeRequests item={item} /> : null}
          <ItemWarning item={item} note={note} />
        </div>
      </div>
      <div className="shrink-0 sm:max-w-sm">
        <ItemActions item={item} gone={note?.gone ?? false} {...actions} />
      </div>
    </li>
  );
});
