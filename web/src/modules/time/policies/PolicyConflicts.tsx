import { useId } from 'react';
import { InlineMessage } from '@/components/ui/field';
import { usePersonLabel } from '@/modules/approvals/approvalsUi';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { useScheduleTranslation } from '../useScheduleTranslation';
import { type TimePolicyConflicts, UNSAVED_POLICY_ID, conflictLines } from './policyModel';

/** How many names one line of the report spells out; the rest is a number. */
const NAMES_SHOWN = 12;

/**
 * Who more than one policy of a kind names, and which policy applies to them (T-0237 slice 2). Nothing is refused
 * for it: the report only says for whom the order decides. `hidden`: a policy names a group that reads personal
 * data the reader may not see, so the server counts and lists nobody. `draftName`: the report is about a policy that
 * is not saved yet (or about the changes being typed), named by what the form holds.
 */
export function PolicyConflicts({
  conflicts,
  names,
  draftName,
}: {
  conflicts: TimePolicyConflicts;
  /** Policy id → its name, for every saved policy of the kind. */
  names: ReadonlyMap<string, string>;
  draftName?: string;
}) {
  const { t } = useScheduleTranslation();
  const headingId = useId();
  const draft = draftName !== undefined;
  if (conflicts.hidden) {
    return (
      <InlineMessage tone="warning">
        <p className="font-medium">{t('policies.conflicts.hiddenTitle')}</p>
        <p className="mt-1">{t(draft ? 'policies.conflicts.hiddenDraft' : 'policies.conflicts.hidden')}</p>
      </InlineMessage>
    );
  }
  if (conflicts.count === 0) return null;
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2 rounded-card border border-warning-border bg-warning-bg p-4 text-sm text-warning-fg">
      <h3 id={headingId} className="font-semibold">
        {t(draft ? 'policies.conflicts.titleDraft' : 'policies.conflicts.title', { n: conflicts.count })}
      </h3>
      <p>{t('policies.conflicts.rule')}</p>
      <ConflictLines conflicts={conflicts} names={names} draftName={draftName} />
      {conflicts.count > conflicts.items.length ? (
        <p className="text-xs">{t('policies.conflicts.limited', { shown: conflicts.items.length, n: conflicts.count })}</p>
      ) : null}
    </section>
  );
}

/** The lines themselves: mounted only when somebody is listed, so the employee names are read only then. */
function ConflictLines({ conflicts, names, draftName }: { conflicts: TimePolicyConflicts; names: ReadonlyMap<string, string>; draftName?: string }) {
  const { t } = useScheduleTranslation();
  const person = usePersonLabel();
  const employees = useVisibleEmployees({ activeOnly: true });
  const people = employees.state.status === 'ready' ? employees.state.data.items : [];
  const quoted = (id: string) => {
    if (id === UNSAVED_POLICY_ID) return t('policies.conflicts.unsaved', { name: draftName ?? '' });
    const name = names.get(id);
    return name === undefined ? t('policies.conflicts.unknownPolicy') : t('policies.conflicts.quoted', { name });
  };

  return (
    <ul aria-label={t('policies.conflicts.list')} className="flex flex-col gap-3">
      {conflictLines(conflicts.items).map((line) => {
        const known = line.employeeIds.flatMap((id) => {
          const found = people.find((employee) => employee.id === id);
          return found ? [person(found)] : [];
        });
        const shown = known.slice(0, NAMES_SHOWN);
        const rest = line.employeeIds.length - shown.length;
        return (
          <li key={[line.winnerId, ...line.otherIds].join('|')} className="flex flex-col gap-1 rounded-input border border-warning-border bg-card p-3 text-foreground">
            <p className="font-medium">
              {t('policies.conflicts.line', {
                n: line.employeeIds.length,
                winner: quoted(line.winnerId),
                others: line.otherIds.map(quoted).join(t('common.list')),
              })}
            </p>
            {employees.state.status === 'loading' ? <p className="text-xs text-muted-foreground">{t('policies.form.reading')}</p> : null}
            {shown.length > 0 ? <p className="break-words text-muted-foreground">{shown.join(t('common.list'))}</p> : null}
            {employees.state.status !== 'loading' && rest > 0 ? (
              <p className="text-xs text-muted-foreground">{t(shown.length > 0 ? 'policies.conflicts.more' : 'policies.conflicts.unnamed', { n: rest })}</p>
            ) : null}
          </li>
        );
      })}
    </ul>
  );
}
