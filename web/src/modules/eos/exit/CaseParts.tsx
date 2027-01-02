import { CheckIcon } from 'lucide-react';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { useEosTranslation } from '../useEosTranslation';
import { type ExitCase, type Stage, outcomeOf, progressOf, unknownOf } from './exitModel';
import { ProgressBar } from './exitUi';

/** How far the exit has come: the same bar as in the list, and the stages one by one. */
export function CaseProgress({ exitCase, stages }: { exitCase: ExitCase; stages: readonly Stage[] }) {
  const { t } = useEosTranslation();
  const done = stages.filter((stage) => stage.done).length;
  const unknown = unknownOf(stages).length;
  const { percent, tasks } = progressOf(exitCase, stages);
  const ofStages = `${t('exit.path.done', { done, all: stages.length })}${unknown > 0 ? ` · ${t('exit.path.unknownCount', { number: unknown })}` : ''}`;
  return (
    <section aria-labelledby="exit-progress" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <h2 id="exit-progress" className="text-base font-semibold">
        {t('exit.path.title')}
      </h2>
      <ProgressBar percent={percent} label={`${percent}% · ${tasks ? t('exit.list.tasks', { done: tasks.done, total: tasks.total }) : ofStages}`} />
      {tasks ? (
        <p className="text-sm">
          {t('exit.path.label')}: {ofStages}
        </p>
      ) : null}
      <ol aria-label={t('exit.path.label')} className="flex flex-wrap gap-x-6 gap-y-3">
        {stages.map((stage, index) => (
          <li key={stage.key} className="flex items-center gap-2 text-sm">
            <span aria-hidden="true" className={cn('inline-flex size-6.5 shrink-0 items-center justify-center rounded-badge text-xs', stage.done ? 'bg-primary text-primary-foreground' : 'bg-muted')}>
              {stage.done ? <CheckIcon className="size-3.5" /> : stage.done === undefined ? '–' : index + 1}
            </span>
            <span className={stage.done ? 'font-medium' : 'text-muted-foreground'}>{t(`exit.path.${stage.key}`)}</span>
            {stage.done === undefined ? <span className="text-xs text-muted-foreground">({t('exit.path.unknown')})</span> : <span className="sr-only">({t(stage.done ? 'exit.step.done' : 'exit.path.open')})</span>}
          </li>
        ))}
      </ol>
    </section>
  );
}

type Change = { from?: unknown; to?: unknown; changed?: boolean };
/** Only a case closed by hand says what became of the amount. */
const closeReason = (changes: object) => (changes as Record<string, Change>).close_reason?.to;
const DATES = ['notice_date', 'last_working_day', 'resignation_submitted_on', 'deferred_until', 'objection_heard_on', 'consent_on', 'art87_date'];
const WORDS: Record<string, string> = { initiated_by: 'by', legal_reason: 'reason', art87_case: 'art87', access_ends: 'access' };
const FIELDS = [...Object.keys(WORDS), ...DATES, 'notice_days', 'rehire_eligible', 'takeover_employee_id', 'internal_reason', 'deferral_reason'];

/** What happened to the case, newest first, and who did it. */
export function CaseHistory({ exitCase: c, onClose }: { exitCase: ExitCase; onClose: () => void }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const pick = usePick();
  const say = (field: string, value: unknown): string => {
    if (value === null || value === undefined || value === '') return t('exit.history.empty');
    if (field === 'rehire_eligible') return t(`exit.rehire.${value ? 'yes' : 'no'}`);
    if (field === 'takeover_employee_id') return directory.name(String(value)) || t('common.unknownEmployee');
    if (field === 'notice_days') return t('exit.days', { count: Number(value) });
    return WORDS[field] ? t(`exit.${WORDS[field]}.${String(value)}`) : dates.civil(String(value));
  };
  // The server sends the oldest first; two may have the same time.
  const events = [...c.events].reverse();
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DrawerContent closeLabel={t('exit.history.close')} className="gap-4 overflow-y-auto p-6 text-sm">
        <div>
          <DialogTitle>{t('exit.history.title')}</DialogTitle>
          <DialogDescription>{t('exit.history.text')}</DialogDescription>
        </div>
        {events.length === 0 ? <p>{t('exit.history.none')}</p> : null}
      <ol className="flex flex-col gap-3">
        {events.map((event) => (
          <li key={event.id} className="border-s-2 border-border ps-3">
            <p className="font-medium">{t(`exit.history.kind.${event.kind}`)}</p>
            <p className="text-xs text-muted-foreground">
              {dates.instant(event.created_at)}
              {' · '}
              {event.actor ? (
                <>
                  {pick(event.actor.full_name_ar, event.actor.full_name_en)} <bdi dir="ltr">{event.actor.employee_code}</bdi>
                </>
              ) : (
                t(event.actor_membership_id ? 'exit.history.noRecord' : 'exit.history.system')
              )}
            </p>
            {event.kind === 'COMPLETED' && typeof closeReason(event.changes) === 'string' ? <p className="mt-1">{outcomeOf(c, String(closeReason(event.changes))) ? t(`exit.close.reasons.${closeReason(event.changes)}`) : t('exit.case.closedOnly')}</p> : null}
            {event.kind === 'CHANGED' ? (
              <ul className="mt-1 flex flex-col gap-1">
                {FIELDS.filter((field) => field in event.changes).map((field) => {
                  const change = (event.changes as Record<string, Change>)[field]!;
                  return (
                    <li key={field} className="wrap-anywhere">
                      {change.changed ? t('exit.history.textChanged', { field: t(`exit.field.${field}`) }) : t('exit.history.change', { field: t(`exit.field.${field}`), from: say(field, change.from), to: say(field, change.to) })}
                    </li>
                  );
                })}
              </ul>
            ) : null}
          </li>
        ))}
      </ol>
      </DrawerContent>
    </Dialog>
  );
}
