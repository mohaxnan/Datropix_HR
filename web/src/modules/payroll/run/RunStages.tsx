import { BellIcon, CircleAlertIcon, CircleCheckBigIcon, CircleIcon, CircleXIcon, EyeIcon, InfoIcon, LockIcon, type LucideIcon, Undo2Icon, UserRoundIcon } from 'lucide-react';
import { todayCivilDate } from '@datropix/date-utils';
import { Popover } from 'radix-ui';
import { type ReactNode, type RefObject, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { type BadgeTone, badgeVariants } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { isOpenRun } from '../entryMonth';
import type { PayGroup } from '../payGroups/payGroupsModel';
import { PayGroupBadge } from '../payGroups/PayGroupUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun, RunAttendance } from '../payrollTypes';
import { RunStatusBadge, useLegalEntities } from '../payrollUi';
import { reopenedSinceSent } from '../reopen/reopenModel';
import type { RunRequest, RunReturn } from '../ReturnedRun';
import { Unread } from '../RunAttendanceBlock';
import { sheetLinks } from '../sheetLinks';
import { type LoadedRunAttendance, reminderRefusalOf } from '../runAttendance';
import { TrialBadge } from '../trial/TrialUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { ApprovalChip } from './ApprovalChip';
import { PayNotes, type PayNotesOfRun } from './payNotes';
import { RUN_STAGES_ID } from './RunDrawer';
import { type SheetLook, sheetLookOf, stagesOf } from './runPageModel';
import { useRecordRights, useRunRights } from '../groupRights';

interface SheetProps {
  run: PayrollRun;
  attendance: LoadedRunAttendance;
  /** What the calculation says about the attendance of the whole run. */
  notes: PayNotesOfRun;
  onDetails: (returnTo: RefObject<HTMLElement | null>) => void;
}

const stripClasses =
  '-mx-4 mb-6 flex min-h-14 flex-wrap items-center justify-between gap-x-8 gap-y-2 border-y border-border bg-muted px-4 py-2 outline-none md:-mx-8 md:px-8 focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring';

/** Across the page under its head: the stages of the run, what they do not tell, and what its attendance sheet is waiting for. */
export function RunStages({ returned, request, groups, ...sheet }: SheetProps & { returned: RunReturn; request: RunRequest; groups: readonly PayGroup[] }) {
  const { t } = usePayrollTranslation();
  const { run } = sheet;
  const stages = stagesOf(run);
  return (
    <div id={RUN_STAGES_ID} tabIndex={-1} className={stripClasses}>
      <div className="flex flex-wrap items-center gap-x-8 gap-y-2">
        <ol aria-label={t('run.steps')} className="flex flex-wrap items-center gap-x-8 gap-y-2 text-sm">
          {stages.map(({ stage, state }) => {
            const Icon = state === 'done' ? CircleCheckBigIcon : CircleIcon;
            return (
              <li
                key={stage}
                aria-current={state === 'current' ? 'step' : undefined}
                className={cn('inline-flex items-center gap-2', state === 'current' ? 'font-semibold' : state === 'done' ? 'text-success-fg' : 'text-muted-foreground')}
              >
                {state === 'todo' ? null : <Icon className="size-5" aria-hidden="true" />}
                {t(`runPage.stage.${stage}`)}
                {state === 'done' ? <span className="sr-only"> {t('run.stepDone')}</span> : null}
                {stage === 'pay' && run.payment?.state === 'PARTLY' ? <span className="font-normal text-muted-foreground">{t('payments.state.PARTLY')}</span> : null}
              </li>
            );
          })}
        </ol>
        <BesideStages run={run} groups={groups}>
          <RunState run={run} returned={returned} hasPay={stages.some(({ stage }) => stage === 'pay')} />
          <ApprovalChip run={run} request={request} />
        </BesideStages>
      </div>
      <SheetChip {...sheet} />
    </div>
  );
}

/** A skipped month has no stages: its state stands in their place. */
export function SkippedStages({ run, groups }: { run: PayrollRun; groups: readonly PayGroup[] }) {
  return (
    <div id={RUN_STAGES_ID} tabIndex={-1} className={stripClasses}>
      <BesideStages run={run} groups={groups}>
        <RunStatusBadge status={run.status} />
      </BesideStages>
    </div>
  );
}

function BesideStages({ run, groups, children }: { run: PayrollRun; groups: readonly PayGroup[]; children: ReactNode }) {
  return (
    <div data-run-state="" className="flex flex-wrap items-center gap-2 empty:hidden">
      {children}
      <TrialBadge run={run} />
      <PayGroupBadge run={run} groups={groups} />
    </div>
  );
}

/** The state the stages do not tell: sent back, opened again, approved and not locked, locked without a payment to follow. */
function RunState({ run, returned, hasPay }: { run: PayrollRun; returned: RunReturn; hasPay: boolean }) {
  const { t } = usePayrollTranslation();
  const badge = (tone: BadgeTone, icon: LucideIcon, text: string) => (
    <Badge tone={tone} icon={icon}>
      {text}
    </Badge>
  );
  if (returned.kind === 'returned') return badge('warning', Undo2Icon, t('runPage.state.returned'));
  if (returned.kind === 'rejected') return badge('danger', CircleXIcon, t('runPage.state.rejected'));
  if (reopenedSinceSent(run) || (returned.kind === 'unreadable' && run.status === 'CALCULATED')) return badge('warning', Undo2Icon, t('runPage.state.reopened'));
  if (run.status === 'APPROVED') return badge('success', CircleCheckBigIcon, t('runPage.state.approved'));
  return run.status === 'LOCKED' && !hasPay ? badge('muted', LockIcon, t('status.LOCKED')) : null;
}

const LOOK: Record<SheetLook, { tone: BadgeTone; icon: LucideIcon }> = {
  OPEN: { tone: 'warning', icon: InfoIcon },
  CONFIRMED: { tone: 'success', icon: CircleCheckBigIcon },
  CHANGED: { tone: 'warning', icon: CircleAlertIcon },
  LIVE: { tone: 'muted', icon: InfoIcon },
  NONE: { tone: 'muted', icon: InfoIcon },
};

/** The state of the sheet in a word; pressed, it says what that means and leads to the sheet. */
function SheetChip({ run, attendance, notes, onDetails }: SheetProps) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  const chip = useRef<HTMLButtonElement>(null);
  const { state } = attendance;
  /** A reminder without an answer, while the sheet cannot be read either. */
  const [lost, setLost] = useState(false);
  useEffect(() => {
    if (state.status === 'ready') setLost(false);
  }, [state]);
  const look = state.status === 'ready' ? sheetLookOf(state.data.state) : null;
  const usual = look ? LOOK[look] : { tone: state.status === 'failed' ? ('warning' as const) : ('muted' as const), icon: InfoIcon };
  const waiting = state.status === 'ready' ? (state.data.waiting_differences?.length ?? 0) : 0;
  // Something about attendance deserves a look, whatever the sheet's own state.
  const { tone, icon: Icon } = usual.tone !== 'warning' && (notes.attendance.length > 0 || waiting > 0) ? { tone: 'warning' as const, icon: CircleAlertIcon } : usual;
  const details = () => {
    setOpen(false);
    onDetails(chip);
  };
  return (
    <div className="flex items-center gap-2.5 text-sm text-muted-foreground">
      <span aria-hidden="true">{t('runPage.sheet.label')}</span>
      <Popover.Root open={open} onOpenChange={setOpen}>
        <Popover.Trigger asChild>
          <button ref={chip} type="button" className={cn('group inline-flex cursor-pointer items-center rounded-badge max-md:min-h-11', focusRingClasses)}>
            <span className="sr-only">{t('runPage.sheet.label')}: </span>
            <span className={badgeVariants({ tone })}>
              <Icon className="size-3.5" aria-hidden="true" />
              {t(`runPage.sheet.${look ?? (state.status === 'failed' ? 'failed' : 'loading')}`)}
            </span>
          </button>
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content
            data-theme-scope="payroll"
            align="end"
            sideOffset={8}
            collisionPadding={16}
            aria-label={t('runPage.sheet.label')}
            className="z-40 flex w-80 max-w-(--radix-popover-content-available-width) flex-col gap-3 rounded-card border border-border bg-popover p-4 text-sm text-popover-foreground shadow-lg outline-none"
          >
            {state.status === 'ready' ? (
              <>
                <SheetSentence run={run} data={state.data} />
                <div className="flex flex-col gap-2 text-warning-fg empty:hidden">
                  <PayNotes run={run} notes={{ ...notes, notPriced: null, carried: null }} />
                  {waiting > 0 ? (
                    <p>
                      {t('waiting.title', { count: waiting })}{' '}
                      <button type="button" aria-haspopup="dialog" className={cn('cursor-pointer rounded-input font-medium underline underline-offset-4 max-md:min-h-11', focusRingClasses)} onClick={details}>
                        {t('runPage.line.details')}
                      </button>
                    </p>
                  ) : null}
                </div>
                {waitsForSomebody(run, state.data) ? <SheetWaits run={run} data={state.data} onAgain={attendance.refresh} onLost={() => setLost(true)} /> : null}
                <SheetWay run={run} data={state.data} onDetails={details} />
              </>
            ) : (
              <>
                {lost ? (
                  <p role="status" className="text-warning-fg">
                    {t('runPage.sheet.refused.unknown')}
                  </p>
                ) : null}
                <Unread attendance={attendance} />
              </>
            )}
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
    </div>
  );
}

/** What the state means for the salaries. Confirming a sheet changes no salary by itself: the run is calculated by hand. */
function SheetSentence({ run, data: { state, source, sheets } }: { run: PayrollRun; data: RunAttendance }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const look = sheetLookOf(state);
  // A closed run keeps what it was calculated from: nothing is left to do for it.
  const said = state === 'OPEN' && isOpenRun(run) ? (run.calculated_at ? 'OPEN' : 'OPEN_DRAFT') : state === 'READY' || state === 'USED' ? state : null;
  const other = state === 'CHANGED' && source !== 'CONFIRMED_SHEET' ? 'SOURCE_CHANGED' : state === 'LIVE' && !isOpenRun(run) ? 'KEPT_LIVE' : state;
  return (
    <div className="flex flex-col gap-1">
      {said ? <p className="font-semibold">{t(`runPage.sheet.titles.${look}`)}</p> : null}
      <p className={said ? 'text-muted-foreground' : undefined}>{said ? t(`runPage.sheet.say.${said}`) : t(`runAttendance.state.${other}`, { month: monthLabel(run.month) })}</p>
      {sheets.map((sheet) =>
        sheet.confirmed_at ? (
          <p key={sheet.legal_entity_id} className="text-muted-foreground">
            {t(sheet.confirmed_by ? 'runAttendance.confirmedBy' : 'runAttendance.confirmedAt', {
              name: sheet.confirmed_by ? pick(sheet.confirmed_by.full_name_ar, sheet.confirmed_by.full_name_en) : '',
              date: dates.instant(sheet.confirmed_at),
              n: sheet.version_no ?? 1,
            })}
            {sheet.without_effect ? ` ${t('runAttendance.withoutEffect')}` : null}
          </p>
        ) : null,
      )}
    </div>
  );
}

/** The server knows who can confirm the open sheet: it is said in place of the general sentence. */
const waitsForSomebody = (run: PayrollRun, { state, waits_for_count }: RunAttendance) => state === 'OPEN' && isOpenRun(run) && (waits_for_count ?? 0) > 0;

/** Whom the sheet waits for, and a reminder to them: once a day, and never to the reader himself. */
function SheetWaits({ run, data, onAgain, onLost }: { run: PayrollRun; data: RunAttendance; onAgain: () => Promise<RunAttendance | null>; /** No answer to the reminder, and none about the sheet: this part is gone then. */ onLost: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const mayRemind = useRunRights(run)('PREPARE');
  const [sending, setSending] = useState(false);
  const [said, setSaid] = useState<{ tone: 'success' | 'warning'; text: string } | null>(null);
  const message = useRef<HTMLParagraphElement>(null);
  const { waits_for: named = [], waits_for_count: count = 0, waits_for_you: you = false, reminded_at: at = null } = data;
  const isToday = (instant: string) => todayCivilDate(undefined, new Date(instant)) === todayCivilDate();
  const today = at !== null && isToday(at);
  const others = count - (you ? 1 : 0);

  // Somebody told about two sheets counts twice: only for one sheet is it a number of people.
  const sentTo = (people: number) => (data.sheets.length > 1 ? t('runPage.sheet.remindedAll') : t('runPage.sheet.reminded', { count: people }));
  const refusal = (failure: ApiFailure) => t(`runPage.sheet.refused.${reminderRefusalOf(failure) ?? 'other'}`);
  async function remind(popover: HTMLElement | null) {
    setSending(true);
    const outcome = await callApi(() => payrollApi.remindAttendance(client, run.id));
    // No answer: the reminder may have been sent all the same (q968-1).
    const lost = !outcome.ok && ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(outcome.failure.code);
    if (!lost) setSaid(outcome.ok ? { tone: 'success', text: sentTo(outcome.data.recipient_count) } : { tone: 'warning', text: refusal(outcome.failure) });
    // Reminded today, or confirmed meanwhile: the server says what is true now.
    const now = await onAgain();
    if (lost && !now) onLost();
    else if (lost) {
      const sent = now?.reminded_at != null && isToday(now.reminded_at);
      setSaid(sent ? { tone: 'success', text: t('runPage.sheet.remindedToday') } : { tone: 'warning', text: t('runPage.sheet.refused.notSeen') });
    }
    setSending(false);
    // The button may be gone, and with a sheet confirmed meanwhile all of this: the focus stays in the popover.
    requestAnimationFrame(() => (message.current ?? popover)?.focus());
  }

  return (
    <div data-sheet-waits="" className="flex flex-col gap-2 border-t border-border pt-3">
      <div className="flex items-start justify-between gap-2">
        <ul aria-label={t('runPage.sheet.waitsFor')} className="flex min-w-0 flex-col gap-1.5">
          {named.map((person) => (
            <li key={person.id} className="flex items-center gap-2">
              <UserRoundIcon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
              <span className="wrap-anywhere">{pick(person.full_name_ar, person.full_name_en)}</span>
            </li>
          ))}
          {count > named.length ? (
            <li className="text-muted-foreground">{t(named.length > 0 ? 'runPage.sheet.moreWait' : 'runPage.sheet.someWait', { count: count - named.length })}</li>
          ) : null}
          {you ? <li className="text-muted-foreground">{t('runPage.sheet.you')}</li> : null}
        </ul>
        {mayRemind && others > 0 && !today ? (
          <Button type="button" variant="outline" size="icon" className="size-9 shrink-0 max-md:size-11" aria-label={t('runPage.sheet.remind')} title={t('runPage.sheet.remind')} disabled={sending} onClick={({ currentTarget }) => void remind(currentTarget.closest<HTMLElement>('[role=dialog]'))}>
            <BellIcon aria-hidden="true" />
          </Button>
        ) : null}
      </div>
      {said ? (
        <p ref={message} tabIndex={-1} role="status" className={cn('outline-none', said.tone === 'success' ? 'text-success-fg' : 'text-warning-fg')}>
          {said.text}
        </p>
      ) : null}
      {at !== null && !said ? <p className="text-muted-foreground">{t(today ? 'runPage.sheet.remindedToday' : 'runPage.sheet.remindedAt', { date: dates.instant(at) })}</p> : null}
    </div>
  );
}

/** The one thing to do: open the sheet (each one, when somebody moved between legal entities), else see what the run took. */
function SheetWay({ run, data, onDetails }: { run: PayrollRun; data: RunAttendance; onDetails: () => void }) {
  const { t } = usePayrollTranslation();
  const entities = useLegalEntities();
  const pick = usePick();
  const mayOpen = useRecordRights().can(PERMISSION.timeAttendanceRead);
  const { state, sheets } = data;
  if (sheets.length === 0 && state !== 'OPEN') {
    return (
      <Button type="button" className="w-full max-md:h-11" aria-haspopup="dialog" onClick={onDetails}>
        <EyeIcon aria-hidden="true" />
        {t('runPage.sheet.details')}
      </Button>
    );
  }
  if (!mayOpen) return state === 'OPEN' && !waitsForSomebody(run, data) ? <p className="text-muted-foreground">{t('runAttendance.who')}</p> : null;
  const open = sheets.filter(({ status }) => status === 'OPEN');
  const wanted = sheetLinks(run, open.length > 0 ? open : sheets);
  return wanted.map(({ key, href, entity, group }) => (
    <Button key={key} asChild className="w-full max-md:h-11">
      <Link href={href}>
        <EyeIcon aria-hidden="true" />
        {wanted.length > 1 ? t('runPage.sheet.viewOf', { entity: group && group === run.pay_group_id && run.pay_group ? pick(run.pay_group.name_ar, run.pay_group.name_en ?? '') : entities.name(entity) }) : t('runPage.sheet.view')}
      </Link>
    </Button>
  ));
}
