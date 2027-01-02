import { CheckIcon } from 'lucide-react';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { useEosTranslation } from '../useEosTranslation';
import type { ExitCase } from './exitModel';

/** How far the exit has come. A step that is not known is left out, never shown as open. */
export function CaseSteps({ steps }: { steps: ReadonlyArray<{ key: 'opened' | 'confirmed' | 'settlement' | 'payment' | 'fileClosed'; done: boolean | undefined }> }) {
  const { t } = useEosTranslation();
  const known = steps.filter(({ done }) => done !== undefined);
  return (
    <ol aria-label={t('exit.path.label')} className="flex flex-wrap gap-x-6 gap-y-3 rounded-card border border-border bg-card p-4">
      {known.map(({ key, done }, index) => (
        <li key={key} className="flex items-center gap-2 text-sm">
          <span aria-hidden="true" className={cn('inline-flex size-6.5 shrink-0 items-center justify-center rounded-badge text-xs', done ? 'bg-primary text-primary-foreground' : 'bg-muted')}>
            {done ? <CheckIcon className="size-3.5" /> : index + 1}
          </span>
          <span className={done ? 'font-medium' : 'text-muted-foreground'}>{t(`exit.path.${key}`)}</span>
          <span className="sr-only">({t(done ? 'exit.step.done' : 'exit.path.open')})</span>
        </li>
      ))}
    </ol>
  );
}

type Change = { from?: unknown; to?: unknown; changed?: boolean };
const DATES = ['notice_date', 'last_working_day', 'resignation_submitted_on', 'deferred_until', 'objection_heard_on', 'consent_on', 'art87_date'];
const WORDS: Record<string, string> = { initiated_by: 'by', legal_reason: 'reason', art87_case: 'art87', access_ends: 'access' };
const FIELDS = [...Object.keys(WORDS), ...DATES, 'notice_days', 'rehire_eligible', 'takeover_employee_id', 'internal_reason', 'deferral_reason'];

/** What happened to the case, newest first. The server keeps who did it by a number without a name, so it is not shown. */
export function CaseHistory({ exitCase: c }: { exitCase: ExitCase }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const say = (field: string, value: unknown): string => {
    if (value === null || value === undefined || value === '') return t('exit.history.empty');
    if (field === 'rehire_eligible') return t(`exit.rehire.${value ? 'yes' : 'no'}`);
    if (field === 'takeover_employee_id') return directory.name(String(value)) || t('common.unknownEmployee');
    if (field === 'notice_days') return t('exit.days', { count: Number(value) });
    return WORDS[field] ? t(`exit.${WORDS[field]}.${String(value)}`) : dates.civil(String(value));
  };
  if (c.events.length === 0) return null;
  const events = [...c.events].sort((a, b) => b.created_at.localeCompare(a.created_at));
  return (
    <section aria-labelledby="exit-history" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4 text-sm">
      <h2 id="exit-history" className="text-base font-semibold">
        {t('exit.history.title')}
      </h2>
      <ol className="flex flex-col gap-3">
        {events.map((event) => (
          <li key={event.id} className="border-s-2 border-border ps-3">
            <p className="font-medium">{t(`exit.history.kind.${event.kind}`)}</p>
            <p className="text-xs text-muted-foreground">
              {dates.instant(event.created_at)}
              {event.actor_membership_id ? null : ` · ${t('exit.history.system')}`}
            </p>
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
    </section>
  );
}
